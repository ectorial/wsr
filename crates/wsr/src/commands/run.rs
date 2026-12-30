use std::collections::BTreeMap;
use std::fmt::Write as _;
#[cfg(unix)]
use std::io::{ErrorKind, IsTerminal, Write};
use std::time::Duration;
#[cfg(unix)]
use wsr_sandbox::HelperOutcome;

mod order;

use super::verify_plan::{UNTIMED, decode, read, within};
use wsr_cli::{LinuxArch, OutputFormat, RunArgs};
use wsr_types::inspection::{
    JobSummary, RunDefaults, RunnerRequirement, SourceText, StepSummary, StepSummaryKind, Strategy,
    WorkflowSummary,
};

/// Hosted labels the initial D-020 preflight recognizes; matched exactly as a scalar.
const LINUX_LABELS: [&str; 3] = ["ubuntu-latest", "ubuntu-24.04", "ubuntu-22.04"];

/// GitHub-hosted arm64 Linux labels accepted only with an explicit `--linux-arch arm64`.
const ARM64_LABELS: [&str; 2] = ["ubuntu-24.04-arm", "ubuntu-22.04-arm"];

/// The supported workflow shape, the one text behind both refusals; arm64 only with an explicit
/// `--linux-arch arm64` or for `--job`.
fn literal_shape(arm64: bool) -> String {
    let runner = if arm64 {
        "ubuntu-24.04-arm"
    } else {
        "ubuntu-24.04"
    };
    format!(
        "only unconfigured push and workflow_dispatch triggers (a scalar, a nonempty list without repeats or a nonempty mapping to null or {{}}) with {runner} jobs of one or more literal run steps whose shell is sh by step or exact workflow or job defaults.run.shell, optional needs, optional positive integer job timeout-minutes, optional literal workflow, job and step names, optional empty workflow and job permissions ({{}}, which grants nothing) and no other fields"
    )
}

/// The fixed `--literal-plan` refusal.
fn literal_rule(arm64: bool) -> String {
    format!("--literal-plan accepts {}", literal_shape(arm64))
}

/// Canonical built-in shell names; any other declared shell is redacted as custom.
const KNOWN_SHELLS: [&str; 6] = ["bash", "sh", "pwsh", "powershell", "python", "cmd"];

/// A run step's declared shell, classified without echoing custom or expression text.
#[derive(Debug, PartialEq, Eq)]
enum DeclaredShell {
    Known(&'static str),
    Custom,
    Unevaluated,
}

/// Which declaration supplies a run step's shell.
#[derive(Debug, PartialEq, Eq)]
enum ShellOrigin {
    Step,
    Job,
    Workflow,
}

/// The nearest declared shell of a run step: step, then job `defaults.run.shell`, then the
/// workflow's. An unevaluated default stops the search. None when nothing declares a shell;
/// no platform default is assumed.
fn declared_shell(
    step: &StepSummary,
    job: Option<&RunDefaults>,
    workflow: Option<&RunDefaults>,
) -> Option<(DeclaredShell, ShellOrigin)> {
    if !matches!(step.kind, StepSummaryKind::Run { .. }) {
        return None;
    }
    let classify = |text: &str| {
        let command = text.trim_end();
        KNOWN_SHELLS
            .iter()
            .find(|known| known.eq_ignore_ascii_case(command))
            .map_or(DeclaredShell::Custom, |known| DeclaredShell::Known(known))
    };
    if let Some(shell) = &step.shell {
        return Some((classify(shell), ShellOrigin::Step));
    }
    [(job, ShellOrigin::Job), (workflow, ShellOrigin::Workflow)]
        .into_iter()
        .find_map(|(defaults, origin)| match defaults?.shell.as_ref()? {
            SourceText::Literal(shell) => Some((classify(shell), origin)),
            SourceText::Unevaluated(_) => Some((DeclaredShell::Unevaluated, origin)),
        })
}

fn write_steps(
    out: &mut String,
    job: &JobSummary,
    workflow: Option<&RunDefaults>,
) -> std::fmt::Result {
    if job.call.is_some() {
        return writeln!(out, "  workflow call (unresolved)");
    }
    for (index, step) in job.steps.iter().enumerate() {
        let kind = match &step.kind {
            StepSummaryKind::Run { unevaluated: false } => "run",
            StepSummaryKind::Run { unevaluated: true } => "run (expression unevaluated)",
            StepSummaryKind::Uses(_) => "uses",
        };
        let condition = if step.condition.is_some() {
            " (condition unevaluated)"
        } else {
            ""
        };
        write!(out, "  {}. {kind}{condition}", index + 1)?;
        if let Some((shell, origin)) = declared_shell(step, job.defaults.as_ref(), workflow) {
            let shell = match shell {
                DeclaredShell::Known(name) => name,
                DeclaredShell::Custom => "custom",
                DeclaredShell::Unevaluated => "unevaluated",
            };
            let origin = match origin {
                ShellOrigin::Step => "step",
                ShellOrigin::Job => "job defaults",
                ShellOrigin::Workflow => "workflow defaults",
            };
            write!(out, " (shell {shell} from {origin})")?;
        }
        out.push('\n');
    }
    Ok(())
}

/// Declared job and step timeouts; expressions are labelled unevaluated, never echoed.
fn write_timeouts(out: &mut String, job: &JobSummary) -> std::fmt::Result {
    let value = |text: &SourceText| match text {
        SourceText::Literal(minutes) => minutes.clone(),
        SourceText::Unevaluated(_) => "unevaluated".to_owned(),
    };
    let mut rows = Vec::new();
    if let Some(minutes) = &job.timeout_minutes {
        rows.push(format!("job timeout-minutes: {}", value(minutes)));
    }
    if let Some(minutes) = &job.cancel_timeout_minutes {
        rows.push(format!("job cancel-timeout-minutes: {}", value(minutes)));
    }
    for (index, step) in job.steps.iter().enumerate() {
        if let Some(minutes) = &step.timeout_minutes {
            rows.push(format!(
                "step {} timeout-minutes: {}",
                index + 1,
                value(minutes)
            ));
        }
    }
    if rows.is_empty() {
        return writeln!(out, "  no declared timeouts");
    }
    rows.iter().try_for_each(|row| writeln!(out, "  {row}"))
}

// Read-only probes of the pinned Ubuntu guest, matched whole; D-036's December 28 refinement.
const PROBES: [&str; 6] = [
    "cat /etc/os-release",
    "uname -m",
    "id -u",
    "id -un",
    "ls --version",
    "getconf GNU_LIBC_VERSION",
];

// D-036 admits complete literal lines only. Never normalize the staged bytes.
// A whole-line comment is not a command; the guest shell discards it to the end of its line.
fn admitted_script(script: &str) -> bool {
    let mut seen = false;
    for line in script.split('\n') {
        let line = line.trim_matches([' ', '\t']);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if line
                .bytes()
                .all(|b| b == b'\t' || (b' '..=b'~').contains(&b))
            {
                continue;
            }
            return false;
        }
        seen = true;
        if matches!(line, "true" | "false" | "export -p" | "while :; do :; done")
            || PROBES.contains(&line)
        {
            continue;
        }
        if let Some(code) = line.strip_prefix("exit ") {
            if code.parse::<u8>().is_ok_and(|n| n.to_string() == code) {
                continue;
            }
            return false;
        }
        // `sleep` is GNU `/usr/bin/sleep` in the Ubuntu guest; 300 s is the longest job deadline.
        if let Some(seconds) = line.strip_prefix("sleep ") {
            if seconds
                .parse::<u16>()
                .is_ok_and(|n| n <= 300 && n.to_string() == seconds)
            {
                continue;
            }
            return false;
        }
        let Some(text) = line.strip_prefix("echo ") else {
            return false;
        };
        let text = text.strip_suffix(" >&2").unwrap_or(text);
        if !(bare_text(text) || quoted_text(text)) {
            return false;
        }
    }
    seen
}

fn bare_text(text: &str) -> bool {
    text.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && !text.ends_with(' ')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" _.-".contains(&b))
}

// One whole quoted word with nothing to expand. Backslash stays out because dash's echo expands
// escapes, unlike Bash's or BusyBox's; `-` and runner workflow commands would also print differently.
fn quoted_text(text: &str) -> bool {
    let (quote, inner) = match text.as_bytes() {
        [quote @ (b'"' | b'\''), inner @ .., last] if last == quote => (*quote, inner),
        _ => return false,
    };
    let refused: &[u8] = if quote == b'"' { b"\"$`\\" } else { b"'\\" };
    let start = inner.iter().position(|&b| b != b' ').unwrap_or(inner.len());
    !inner.is_empty()
        && inner[0] != b'-'
        && inner
            .iter()
            .all(|&b| (b' '..=b'~').contains(&b) && !refused.contains(&b))
        && !inner[start..].starts_with(b"::")
        && !inner.windows(3).any(|w| w == b"##[")
}

// D-036: the guest sets no GitHub variables, so a script naming one would expand empty and succeed
// with another answer. A plain byte scan, with no shell parsing: comments and quoted text count, and
// `printenv CI` or a name built at run time is not found. Returns the first match in byte order.
fn guest_variable(script: &str) -> Option<&'static str> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = script.as_bytes();
    (0..bytes.len()).find_map(|i| {
        let rest = &bytes[i..];
        let whole = |prefix: &str| rest.strip_prefix(prefix.as_bytes());
        if i == 0 || !word(bytes[i - 1]) {
            for name in ["GITHUB_", "RUNNER_"] {
                if whole(name).is_some() {
                    return Some(name);
                }
            }
        }
        ["$CI", "${CI", "${#CI"]
            .into_iter()
            .filter_map(whole)
            .any(|after| !after.first().is_some_and(|&b| word(b)))
            .then_some("CI")
    })
}

const GUEST_COMMANDS: &str = "true, false, exit N, export -p, sleep N, echo TEXT, cat /etc/os-release, uname -m, id -u, id -un, ls --version or getconf GNU_LIBC_VERSION";

fn admitted_scripts(mut plan: wsr_gha::LiteralPlan, id: &str) -> anyhow::Result<Vec<String>> {
    let scripts = plan
        .take_scripts(id)
        .ok_or_else(|| anyhow::anyhow!("wsr run: missing job scripts"))?;
    // Job IDs are validated identifiers; the script text is never echoed.
    // Every step is scanned first, so a later step's variable is named even if an earlier step is unsupported.
    let named = scripts
        .iter()
        .enumerate()
        .find_map(|(index, script)| guest_variable(script).map(|name| (index, name)));
    if let Some((index, name)) = named {
        anyhow::bail!(
            "wsr run: job '{id}' step {} names {name}, which the guest does not set; comments and quoted text count too",
            index + 1
        );
    }
    if let Some(index) = scripts.iter().position(|script| !admitted_script(script)) {
        anyhow::bail!(
            "wsr run: job '{id}' step {} uses an unsupported guest command; expected {GUEST_COMMANDS}",
            index + 1
        );
    }
    Ok(scripts)
}

fn assemble_job(scripts: &[String], image: &mut Vec<u8>) -> anyhow::Result<usize> {
    wsr_sandbox::append_ubuntu_job(image, scripts)
        .map_err(|error| anyhow::anyhow!("wsr run: guest image assembly failed: {error}"))?;
    Ok(scripts.len())
}

#[cfg(unix)]
const NOTICE: &str = "warning: wsr run: execution is experimental and isolation is unproven; run only trusted workflows. The guest is WSR's Ubuntu Base 24.04.5 on a pinned kernel, not GitHub's runner image. It has no checkout, network or GitHub variables, and only Ubuntu Base's commands.\n";

/// Whether a step stream has a line GitHub's runner may read as a workflow command (D-036):
/// after one leading UTF-8 BOM, split at CR and LF, decoded lossily, a line starting with `::`
/// after Unicode whitespace or containing `##[`.
#[cfg(unix)]
fn has_workflow_command(log: &[u8]) -> bool {
    let log = log.strip_prefix(b"\xef\xbb\xbf").unwrap_or(log);
    log.split(|&b| b == b'\r' || b == b'\n').any(|line| {
        let line = String::from_utf8_lossy(line);
        line.trim_start().starts_with("::") || line.contains("##[")
    })
}

/// Step log bytes for a stream, unchanged unless it is an interactive terminal (D-036). There, LF,
/// tab and printable characters pass; other characters appear as `escape_debug` shows them and
/// each invalid byte as `\xHH`.
#[cfg(unix)]
fn shown(log: &[u8], terminal: bool) -> std::borrow::Cow<'_, [u8]> {
    if !terminal {
        return log.into();
    }
    let mut text = String::new();
    for chunk in log.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\n' | '\t' => text.push(c),
                _ => text.push_str(&super::inspect::escape_unprintable(
                    c.encode_utf8(&mut [0; 4]),
                )),
            }
        }
        for byte in chunk.invalid() {
            let _ = write!(text, "\\x{byte:02x}");
        }
    }
    text.into_bytes().into()
}

/// `terminal` reports whether stdout and stderr, in that order, are interactive terminals.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn stage_job(
    guest: &wsr_sandbox::PreparedGuest,
    helper: &[u8],
    count: usize,
    deadline: Duration,
    warning: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
    terminal: [bool; 2],
) -> anyhow::Result<String> {
    let files = wsr_sandbox::BootFiles::stage(&guest.kernel, &guest.base_image, helper)
        .map_err(|error| anyhow::anyhow!("wsr run: staging guest boot files failed: {error}"))?;
    // WSR's own text goes only to stderr. No VM starts unwarned, unless stderr is a closed pipe.
    for (text, what) in [
        (NOTICE, "experimental-execution"),
        (warning, "workflow size"),
    ] {
        match err.write_all(text.as_bytes()) {
            Err(e) if e.kind() != ErrorKind::BrokenPipe => {
                anyhow::bail!("wsr run: writing the {what} warning failed: {e}")
            }
            _ => {}
        }
    }
    let steps = std::num::NonZeroUsize::new(count)
        .ok_or_else(|| anyhow::anyhow!("wsr run: missing job scripts"))?;
    let bytes = match files.run_ubuntu_helper(steps, deadline) {
        Ok(HelperOutcome::Stopped(bytes)) => bytes,
        Ok(HelperOutcome::TimedOut) => {
            anyhow::bail!("wsr run: the job timed out after {deadline:?}")
        }
        Ok(HelperOutcome::Failed(Some(124))) => {
            anyhow::bail!("wsr run: the job timed out: the VM helper's watchdog stopped the guest")
        }
        Ok(HelperOutcome::Failed(Some(3))) => {
            anyhow::bail!(
                "wsr run: guest output exceeded a VM helper bound: 256 KiB of console log or about 1 MiB of results"
            )
        }
        Ok(HelperOutcome::Failed(Some(code))) => {
            anyhow::bail!("wsr run: the VM helper failed with exit code {code}")
        }
        Ok(HelperOutcome::Failed(None)) => {
            anyhow::bail!("wsr run: the VM helper was killed by a signal")
        }
        Err(error) => {
            let reason = format!("wsr run: running the VM helper failed: {error}");
            return Err(anyhow::Error::new(error).context(reason));
        }
    };
    // Setup failures and a first child killed within the log limit send nothing.
    anyhow::ensure!(
        !bytes.is_empty(),
        "wsr run: the guest returned no results: guest setup failed or a step could not run or report"
    );
    let job = wsr_shell::read_guest_job_results(&bytes[..], steps)
        .map_err(|e| anyhow::anyhow!("wsr run: unusable guest results: {e}"))?;
    // As in `inspect::report`, only a closed pipe may lose output; a failed step outranks a lost write.
    let lose = |r: std::io::Result<()>| r.err().filter(|e| e.kind() != ErrorKind::BrokenPipe);
    let mut lost = None;
    let (mut command, mut failure) = (None, None);
    for (step, result) in (1..).zip(&job.results) {
        let stdout = shown(result.stdout(), terminal[0]);
        let stdout = lose(out.write_all(&stdout).and_then(|()| out.flush()));
        lost = lost
            .or(stdout)
            .or(lose(err.write_all(&shown(result.stderr(), terminal[1]))));
        // Only the first step that prints one is named.
        if command.is_none()
            && [result.stdout(), result.stderr()]
                .into_iter()
                .any(has_workflow_command)
        {
            command = Some(format!(
                "step {step} printed a line GitHub's runner may read as a workflow command, which WSR does not implement"
            ));
        }
        let code = result.exit_code();
        if code == 127 {
            // The hint gets its own line even when the step's stderr ended without one.
            if result.stderr().last().is_some_and(|&b| b != b'\n') {
                lost = lost.or(lose(err.write_all(b"\n")));
            }
            let hint = "warning: wsr run: exit code 127 often means a command was not found; the guest has Ubuntu Base's packages, not GitHub's runner image\n";
            lost = lost.or(lose(err.write_all(hint.as_bytes())));
        }
        if code != 0 {
            failure = Some(format!("step {step} exited with code {code}"));
            break;
        }
    }
    let step = job.results.len() + 1;
    failure = failure.or(match job.interruption {
        Some(wsr_shell::GuestStepInterruption::Overflow) => Some(format!(
            "step {step} exceeded the {}-byte limit for stdout or stderr",
            wsr_shell::MAX_STEP_STREAM_BYTES
        )),
        Some(wsr_shell::GuestStepInterruption::Signal) => {
            Some(format!("step {step} child was killed by a signal"))
        }
        None => None,
    });
    // A failure, an interruption or a workflow command outranks a lost write.
    let reasons: Vec<_> = command.into_iter().chain(failure).collect();
    anyhow::ensure!(reasons.is_empty(), "wsr run: {}", reasons.join("; "));
    match lost {
        Some(error) => anyhow::bail!("wsr run: writing step output failed: {error}"),
        None => Ok(String::new()),
    }
}

fn prepare_guest(args: RunArgs) -> anyhow::Result<()> {
    let [id] = args.job.as_slice() else {
        anyhow::bail!(
            "wsr run: select exactly one job: wsr run FILE --job ID; list a file's jobs with wsr inspect FILE"
        );
    };
    let file = args
        .file
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("wsr run: --job requires a workflow file"))?;
    anyhow::ensure!(
        args.event.is_none()
            && !args.verbose
            && !args.yes
            && matches!(args.format, OutputFormat::Human),
        "wsr run: guest setup does not support --event, --verbose, --yes or --format gha"
    );
    super::inspect::report(file, "run", true, None, false, |summary, raw| {
        let job = summary
            .jobs
            .iter()
            .find(|job| job.id == *id)
            .ok_or_else(|| anyhow::anyhow!("wsr run: unknown job"))?;
        anyhow::ensure!(
            job.needs.is_empty(),
            "wsr run: jobs with needs are unsupported"
        );
        // The decoder names a step script it refuses (`${{` or NUL) when all else fits; any other
        // cause is not reported, so state the whole accepted shape.
        let plan = wsr_gha::try_literal_plan_arm64(raw).map_err(|refusal| match refusal {
            wsr_gha::Refusal::Script {
                job,
                step,
                construct,
            } => {
                let what = match construct {
                    wsr_gha::Construct::Expression => "a ${{ }} expression",
                    wsr_gha::Construct::Nul => "a NUL byte",
                };
                // Another job may use other literal commands, so only the selected job gets the list.
                let end = if job == *id {
                    format!("; expected {GUEST_COMMANDS}")
                } else {
                    " in any job of the file".to_owned()
                };
                // Job IDs are validated identifiers (inspection ran first); no script text is echoed.
                anyhow::anyhow!("wsr run: job '{job}' step {step} contains {what}, which is not supported{end}")
            }
            wsr_gha::Refusal::Shape => anyhow::anyhow!(
                "wsr run: the whole workflow file, not only the selected job, must have {}; permissions other than {{}} are refused",
                literal_shape(true)
            ),
        })?;
        let deadline = plan.timeout(id).unwrap_or(Duration::from_secs(300));
        anyhow::ensure!(
            deadline <= Duration::from_secs(300),
            "wsr run: job timeout exceeds 5 minutes"
        );
        let lengths = plan
            .script_lens(id)
            .ok_or_else(|| anyhow::anyhow!("wsr run: missing job scripts"))?;
        // Job IDs are validated identifiers; the script text is never echoed.
        anyhow::ensure!(
            lengths.len() <= wsr_sandbox::MAX_JOB_SCRIPTS,
            "wsr run: job '{id}' has {} steps; at most {} steps are allowed",
            lengths.len(),
            wsr_sandbox::MAX_JOB_SCRIPTS
        );
        let total = lengths.iter().sum::<usize>();
        anyhow::ensure!(
            total <= wsr_sandbox::MAX_JOB_SCRIPT_BYTES,
            "wsr run: job '{id}' decoded scripts total {total} bytes; at most {} bytes are allowed",
            wsr_sandbox::MAX_JOB_SCRIPT_BYTES
        );
        let scripts = admitted_scripts(plan, id)?;
        anyhow::ensure!(
            cfg!(all(target_os = "macos", target_arch = "aarch64")),
            "wsr run: guest setup requires macOS on Apple silicon"
        );
        let helper = wsr_sandbox::vm_helper();
        let warning = super::inspect::size_warning(file, "run", raw.len());
        setup_job(&scripts, helper, deadline, &warning, || {
            let home = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|home| home.is_absolute())
                .ok_or_else(|| anyhow::anyhow!("wsr run: guest setup requires an absolute HOME"))?;
            let dir = home.join("Library/Application Support/wsr/guest");
            wsr_sandbox::ensure_ubuntu_guest(&dir)
                .map_err(|error| anyhow::anyhow!("wsr run: guest setup failed: {error:#}"))
        })
    })
}

/// Runs after admission and host gates; `prepare` locates the cache and downloads missing files,
/// so a build without the helper is refused first.
fn setup_job(
    scripts: &[String],
    helper: Option<&[u8]>,
    deadline: Duration,
    warning: &str,
    prepare: impl FnOnce() -> anyhow::Result<wsr_sandbox::PreparedGuest>,
) -> anyhow::Result<String> {
    let helper = helper.ok_or_else(|| {
        anyhow::anyhow!("wsr run: this build has no signed VM helper; build wsr from the repository with Xcode command line tools")
    })?;
    let mut guest = prepare()?;
    let count = assemble_job(scripts, &mut guest.base_image)?;
    #[cfg(unix)]
    {
        let (out, err) = (&mut std::io::stdout().lock(), &mut std::io::stderr().lock());
        let terminal = [out.is_terminal(), err.is_terminal()];
        stage_job(&guest, helper, count, deadline, warning, out, err, terminal)
    }
    #[cfg(not(unix))]
    {
        let _ = (helper, count, deadline, warning);
        unreachable!("guest setup requires macOS on Apple silicon")
    }
}

pub fn run(args: RunArgs) -> anyhow::Result<()> {
    if !args.dry_run {
        return prepare_guest(args);
    }
    let file = args
        .file
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("wsr run: --dry-run requires a workflow file"))?;
    anyhow::ensure!(
        args.event.is_none()
            && !args.verbose
            && !args.yes
            && matches!(args.format, OutputFormat::Human),
        "wsr run: --dry-run does not support --event, --verbose, --yes or --format gha"
    );
    let arm64 = args.linux_arch == Some(LinuxArch::Arm64);
    anyhow::ensure!(
        !(arm64 && args.check_plan),
        "wsr run: --check-plan cannot verify --linux-arch arm64 because plan schemas record no target architecture"
    );
    let hex =
        |pin: &str| pin.len() == 64 && pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    for (pin, flag) in [(&args.source_sha256, "source"), (&args.plan_sha256, "plan")] {
        anyhow::ensure!(
            pin.as_deref().is_none_or(hex),
            "wsr run: --{flag}-sha256 must be 64 lowercase hexadecimal characters"
        );
    }
    let redact = args.check_action_pins || args.check_docker_pins || args.check_shells;
    let pin = args.source_sha256.as_deref();
    super::inspect::report(file, "run", redact, pin, true, |mut summary, raw| {
        let fail = |error: anyhow::Error| {
            anyhow::anyhow!(super::inspect::escape_unprintable(&format!(
                "wsr run: {}: {error}",
                file.display()
            )))
        };
        // After inspection of the same bytes; the decode error is never echoed.
        let rule = || fail(anyhow::anyhow!("{}", literal_rule(arm64)));
        let decode = match arm64 {
            true => wsr_gha::literal_plan_arm64,
            false => wsr_gha::literal_plan,
        };
        let plan = match args.literal_plan {
            true => Some(decode(raw).ok_or_else(rule)?),
            false => None,
        };
        let whole = summary.jobs.len();
        if !args.job.is_empty() {
            select(&mut summary, &args.job).map_err(fail)?;
        }
        let graph: Vec<_> = summary
            .jobs
            .iter()
            .map(|job| (job.id.as_str(), job.needs.as_slice()))
            .collect();
        // Inspection already validated references; this guards the order's own invariants.
        let order = order::order(&graph).map_err(|error| {
            anyhow::anyhow!(super::inspect::escape_unprintable(&format!(
                "wsr run: {error}"
            )))
        })?;
        // The one script --print-script selects, copied before its job moves; None is an absent job.
        let mut printed: Option<Option<String>> = None;
        // Previewed jobs move into the engine plan in FIFO order; any refusal fails closed.
        let literal = match plan {
            Some(mut plan) => {
                let jobs = order.jobs.iter().map(|&index| {
                    let job = &summary.jobs[index];
                    let scripts = plan.take_scripts(&job.id).unwrap_or_default();
                    if let Some((id, step)) = &args.print_script {
                        if *id == job.id {
                            printed = Some(scripts.get(step.get() as usize - 1).cloned());
                        }
                    }
                    (
                        job.id.clone(),
                        job.needs.clone(),
                        scripts,
                        plan.timeout(&job.id),
                    )
                });
                let plan = wsr_engine::ShellPlan::with_timeouts(jobs).ok_or_else(rule)?;
                Some((plan, whole == 1))
            }
            None => None,
        };
        if args.check_linux {
            for job in &summary.jobs {
                if let Some(reason) = linux_refusal(job, args.linux_arch) {
                    let (flag, labels) = match args.linux_arch {
                        None => ("", "ubuntu-latest, ubuntu-24.04 or ubuntu-22.04"),
                        Some(LinuxArch::X64) => (
                            " --linux-arch x64",
                            "ubuntu-latest, ubuntu-24.04 or ubuntu-22.04",
                        ),
                        Some(LinuxArch::Arm64) => (
                            " --linux-arch arm64",
                            "ubuntu-24.04-arm or ubuntu-22.04-arm",
                        ),
                    };
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' {reason}; --check-linux{flag} recognizes only runs-on: {labels}",
                        job.id
                    )));
                }
            }
        }
        if args.check_action_pins {
            for job in &summary.jobs {
                if let Some(place) = unpinned(job) {
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' {place} uses a remote ref that is not a 40-character hexadecimal commit SHA; --check-action-pins does not resolve tags or branches",
                        job.id
                    )));
                }
            }
        }
        if args.check_docker_pins {
            for job in &summary.jobs {
                if let Some(step) = undigested(job) {
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' step {step} uses a docker:// image without a static @sha256: digest of 64 lowercase hexadecimal digits; --check-docker-pins does not resolve tags or verify images",
                        job.id
                    )));
                }
            }
        }
        if args.check_shells {
            for job in &summary.jobs {
                if let Some(reason) = shell_refusal(job, summary.defaults.as_ref()) {
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' {reason}; --check-shells accepts only run steps with a static sh or bash shell",
                        job.id
                    )));
                }
            }
        }
        if args.check_static_graph {
            for job in &summary.jobs {
                let unresolved = unresolved(job);
                if !unresolved.is_empty() {
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' has unevaluated {}; --check-static-graph requires no job or step conditions, matrices, dynamic strategies or reusable workflow calls",
                        job.id,
                        unresolved.join(", ")
                    )));
                }
            }
        }
        if let (Some(limit), Some((plan, _))) = (args.max_job_minutes, &literal) {
            anyhow::ensure!(
                within(plan, limit),
                fail(anyhow::anyhow!(
                    "every selected job must declare a timeout within --max-job-minutes"
                ))
            );
        }
        // Last, so stdin is read only once the workflow itself is accepted.
        let mut checked = None;
        if args.check_plan {
            let (plan, _) = literal.as_ref().ok_or_else(rule)?;
            let schema = check_plan(plan, args.plan_sha256.as_deref())
                .map_err(|error| fail(anyhow::anyhow!("--check-plan: {error}")))?;
            checked = Some(schema);
        }
        // After every check; the script replaces the preview and is never escaped.
        if args.print_script.is_some() {
            return printed
                .ok_or("names a job that is not in the literal plan")
                .and_then(|step| step.ok_or("names a step beyond the job's last step"))
                .map_err(|reason| fail(anyhow::anyhow!("--print-script {reason}")));
        }
        preview(summary, &args, order, literal, checked)
    })
}

/// Compares untrusted compiler output on stdin to the previewed plan and returns its schema.
/// A pin covers the exact bounded bytes before decoding. Never echoes input or digests.
fn check_plan(plan: &wsr_engine::ShellPlan, pin: Option<&str>) -> anyhow::Result<&'static str> {
    let bytes = read(std::io::stdin().lock())?;
    if let Some(pin) = pin {
        use sha2::{Digest as _, Sha256};
        anyhow::ensure!(
            super::hex(&Sha256::digest(&bytes)) == pin,
            "SHA-256 of stdin does not match --plan-sha256"
        );
    }
    let (schema, input) = decode(&bytes)?;
    anyhow::ensure!(
        schema != UNTIMED || plan.timeouts().all(|(_, timeout)| timeout.is_none()),
        "{schema} cannot represent a selected job's timeout-minutes"
    );
    anyhow::ensure!(
        input == *plan,
        "input does not equal the selected literal plan"
    );
    Ok(schema)
}

/// Why the job is not only run steps with a static sh or bash shell. Never echoes source text.
fn shell_refusal(job: &JobSummary, workflow: Option<&RunDefaults>) -> Option<String> {
    if job.call.is_some() {
        return Some("is a reusable workflow call".to_owned());
    }
    job.steps.iter().enumerate().find_map(|(index, step)| {
        let reason = match declared_shell(step, job.defaults.as_ref(), workflow) {
            Some((DeclaredShell::Known("sh" | "bash"), _)) => return None,
            _ if !matches!(step.kind, StepSummaryKind::Run { .. }) => "is not a run step",
            None => "declares no shell",
            Some((DeclaredShell::Custom, _)) => "declares a custom shell",
            Some((DeclaredShell::Unevaluated, _)) => "declares an unevaluated shell",
            Some((DeclaredShell::Known(_), _)) => "declares a shell other than sh or bash",
        };
        Some(format!("step {} {reason}", index + 1))
    })
}

/// Why the job's runner is not a recognized static Linux label for the declared
/// architecture (x64 labels when none is given). Never echoes source text.
fn linux_refusal(job: &JobSummary, arch: Option<LinuxArch>) -> Option<&'static str> {
    let dynamic = |text: &SourceText| matches!(text, SourceText::Unevaluated(_));
    Some(match &job.runner {
        None => "is a reusable workflow call",
        Some(RunnerRequirement::Label(SourceText::Literal(label))) => {
            let (x64, arm64) = (
                LINUX_LABELS.contains(&label.as_str()),
                ARM64_LABELS.contains(&label.as_str()),
            );
            match arch {
                None | Some(LinuxArch::X64) if x64 => return None,
                Some(LinuxArch::Arm64) if arm64 => return None,
                Some(LinuxArch::X64) if arm64 => return Some("requests arm64 Linux"),
                Some(LinuxArch::Arm64) if x64 => return Some("requests x64 Linux"),
                _ => {}
            }
            let lower = label.to_ascii_lowercase();
            if lower.starts_with("macos-") {
                "requests macOS"
            } else if lower.starts_with("windows-") {
                "requests Windows"
            } else {
                "uses an unrecognized runner label"
            }
        }
        Some(RunnerRequirement::Label(_)) => "uses a dynamic runner selector",
        Some(RunnerRequirement::Labels(labels)) if labels.iter().any(dynamic) => {
            "uses a dynamic runner selector"
        }
        Some(RunnerRequirement::Labels(_)) => "uses a runner label list",
        Some(RunnerRequirement::Selector { group: None, .. }) => "uses a runner label mapping",
        Some(RunnerRequirement::Selector { .. }) => "uses a runner group selector",
    })
}

/// The first direct remote step action or workflow call without an exact SHA ref; never echoes it.
fn unpinned(job: &JobSummary) -> Option<String> {
    let pinned = |uses: &str| {
        uses.split_once('@')
            .is_some_and(|(_, sha)| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    if let Some(call) = &job.call {
        return (!call.uses.starts_with("./") && !pinned(&call.uses)).then(|| "call".to_owned());
    }
    job.steps
        .iter()
        .enumerate()
        .find_map(|(index, step)| match &step.kind {
            StepSummaryKind::Uses(uses)
                if !["./", ".\\", "docker://"]
                    .iter()
                    .any(|p| uses.starts_with(p))
                    && !pinned(uses) =>
            {
                Some(format!("step {}", index + 1))
            }
            _ => None,
        })
}

/// The 1-based index of the first direct docker:// step without a static digest; never echoes it.
fn undigested(job: &JobSummary) -> Option<usize> {
    let pinned = |image: &str| {
        image.matches('@').count() == 1
            && image.split_once("@sha256:").is_some_and(|(name, digest)| {
                !name.is_empty()
                    && digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    };
    job.steps
        .iter()
        .position(|step| {
            matches!(&step.kind, StepSummaryKind::Uses(uses)
            if uses.strip_prefix("docker://").is_some_and(|image| !pinned(image)))
        })
        .map(|index| index + 1)
}

/// Job semantics the static preview leaves unevaluated, as stable labels without source text.
fn unresolved(job: &JobSummary) -> Vec<&'static str> {
    let mut unresolved = Vec::new();
    if job.condition.is_some() {
        unresolved.push("condition");
    }
    if job.steps.iter().any(|step| step.condition.is_some()) {
        unresolved.push("step condition");
    }
    match &job.strategy {
        Some(Strategy::Unevaluated(_)) => unresolved.push("strategy"),
        Some(Strategy::Mapping {
            matrix: Some(_), ..
        }) => unresolved.push("matrix"),
        _ => {}
    }
    if job.call.is_some() {
        unresolved.push("call");
    }
    unresolved
}

/// Follow the union of all requested dependency paths, visiting each job once.
fn select(summary: &mut WorkflowSummary, ids: &[String]) -> anyhow::Result<()> {
    let indices: BTreeMap<_, _> = summary
        .jobs
        .iter()
        .enumerate()
        .map(|(i, job)| (job.id.as_str(), i))
        .collect();
    let mut selected = vec![false; summary.jobs.len()];
    let mut pending = Vec::new();
    for id in ids {
        let &index = indices
            .get(id.as_str())
            .ok_or_else(|| anyhow::anyhow!("unknown job '{id}'"))?;
        pending.push(index);
    }
    while let Some(index) = pending.pop() {
        if !selected[index] {
            selected[index] = true;
            // Inspection validated all references before selection.
            pending.extend(
                summary.jobs[index]
                    .needs
                    .iter()
                    .map(|id| indices[id.as_str()]),
            );
        }
    }
    let mut keep = selected.into_iter();
    summary.jobs.retain(|_| keep.next().unwrap());
    Ok(())
}

fn preview(
    summary: WorkflowSummary,
    args: &RunArgs,
    order: order::Order,
    literal: Option<(wsr_engine::ShellPlan, bool)>,
    checked: Option<&str>,
) -> anyhow::Result<String> {
    let mut out = String::from(
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n",
    );
    if args.source_sha256.is_some() {
        out.push_str("Source pin: workflow file bytes match the SHA-256 pin before parsing; referenced actions, calls and images are not covered; not proof of authorship, review or trust\n");
    }
    match (args.check_linux, args.linux_arch) {
        (false, _) => {}
        (true, None) => out.push_str("Linux runner check: static labels only (ubuntu-latest, ubuntu-24.04, ubuntu-22.04); no CPU, image, VM or execution guarantee\n"),
        (true, Some(LinuxArch::X64)) => out.push_str("Linux runner check: static x64 labels only (ubuntu-latest, ubuntu-24.04, ubuntu-22.04); target architecture declared by --linux-arch, not detected; no CPU, image, VM, emulation or execution guarantee\n"),
        (true, Some(LinuxArch::Arm64)) => out.push_str("Linux runner check: static arm64 labels only (ubuntu-24.04-arm, ubuntu-22.04-arm); target architecture declared by --linux-arch, not detected; no CPU, image, VM, emulation or execution guarantee\n"),
    }
    if args.check_action_pins {
        out.push_str("Action pin check: direct remote step and call refs use 40-hex commit SHAs; local ./ and docker:// refs skipped; nothing fetched, resolved or trusted\n");
    }
    if args.check_docker_pins {
        out.push_str("Docker pin check: direct docker:// step refs use @sha256: plus 64 lowercase hex digits; image names, existence and trust not checked; nothing pulled\n");
    }
    if args.check_shells {
        out.push_str("Shell check: run steps declare static sh or bash by step, job or workflow defaults; no platform default assumed; shell availability and behavior not checked; nothing runs\n");
    }
    if args.check_static_graph {
        out.push_str("Static graph check: previewed jobs declare no job or step conditions, matrices, dynamic strategies or reusable calls; graph shape only, not execution readiness; expressions and scripts not validated; nothing runs\n");
    }
    let numbered = |lens: &[usize]| {
        (1..)
            .zip(lens)
            .map(|(n, len)| format!("{n}: {len}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match literal {
        // A one-job file keeps its original line; the engine refuses an empty plan.
        Some((plan, true)) => match plan.jobs().next().map(|job| job.2).unwrap_or_default()[..] {
            [len] => writeln!(
                out,
                "Literal plan: shell {}, script {len} bytes; private plan only, script not shown; nothing runs",
                plan.shell()
            )?,
            ref lens => writeln!(
                out,
                "Literal plan: shell {}, {} steps, script bytes {}; private plan only, scripts not shown; nothing runs",
                plan.shell(),
                lens.len(),
                numbered(lens)
            )?,
        },
        Some((plan, _)) => {
            writeln!(
                out,
                "Literal plan: shell {}, script bytes by job in dependency order; private plan only, scripts not shown; nothing runs",
                plan.shell()
            )?;
            for (id, _, lens) in plan.jobs() {
                writeln!(out, "  {id}: {}", numbered(&lens))?;
            }
        }
        None => {}
    }
    if checked.is_some() && args.plan_sha256.is_some() {
        out.push_str("Plan pin: stdin bytes match the SHA-256 pin before decoding; exact bytes only, not proof of origin, review or trust\n");
    }
    if let Some(schema) = checked {
        let timeouts = if schema == UNTIMED {
            "no timeouts"
        } else {
            "timeouts"
        };
        writeln!(
            out,
            "Plan check: stdin plan equals the previewed literal plan (job order, IDs, prerequisites, scripts, {timeouts}); plan origin, script syntax and safety not checked; nothing executed or granted"
        )?;
    }
    if let Some(limit) = args.max_job_minutes {
        writeln!(
            out,
            "Timeout policy: every selected job declares at most {limit} minutes; declarations only, not enforced"
        )?;
    }
    if args.timeouts {
        out.push_str("Timeouts: declared values only; no defaults inferred; nothing enforced\n");
    }
    if let Some(n) = args.max_parallel {
        writeln!(
            out,
            "Bounded rounds: at most {n} jobs per round in FIFO release order, assuming equal job durations; not a timing, capacity or execution guarantee"
        )?;
    }
    let (label, capacity) = match args.max_parallel {
        Some(n) => ("Round", n.get()),
        None => ("Layer", usize::MAX),
    };
    // FIFO order is sorted by depth and rounds never decrease along it, so the releasing
    // parent holds a job's latest prerequisite round. Unbounded rounds equal depths.
    let mut rounds = args.layers.then(|| vec![0; summary.jobs.len()]);
    let (mut layer, mut used) = (0, 0);
    for &index in &order.jobs {
        if let Some(rounds) = &mut rounds {
            let ready = order.parents[index].map_or(1, |parent| rounds[parent] + 1);
            if ready > layer || used == capacity {
                layer += 1;
                used = 0;
                writeln!(out, "{label} {layer}:")?;
            }
            used += 1;
            rounds[index] = layer;
        }
        let job = &summary.jobs[index];
        write!(out, "{}: needs [{}]", job.id, job.needs.join(", "))?;
        let unresolved = unresolved(job);
        if !unresolved.is_empty() {
            write!(out, " (unevaluated: {})", unresolved.join(", "))?;
        }
        out.push('\n');
        if args.steps {
            write_steps(&mut out, job, summary.defaults.as_ref())?;
        }
        if args.timeouts {
            write_timeouts(&mut out, job)?;
        }
    }
    if let (true, Some(&end)) = (args.longest_chain, order.jobs.last()) {
        let mut chain = std::iter::successors(Some(end), |&i| order.parents[i])
            .map(|i| summary.jobs[i].id.as_str())
            .collect::<Vec<_>>();
        chain.reverse();
        writeln!(out, "Longest chain by job count: {}", chain.join(" -> "))?;
    }
    Ok(out)
}

#[test]
fn assembles_only_selected_scripts_in_step_order() {
    let plan = wsr_gha::literal_plan_arm64(
        b"on: push
defaults: {run: {shell: sh}}
jobs:
  other:
    runs-on: ubuntu-24.04-arm
    steps: [{run: echo excluded}]
  chosen:
    runs-on: ubuntu-24.04-arm
    steps: [{run: echo z}, {run: echo a}]
",
    )
    .unwrap();
    let mut image = b"base".to_vec();
    let mut expected = image.clone();
    wsr_sandbox::append_ubuntu_job(&mut expected, &["echo z", "echo a"]).unwrap();
    assert_eq!(
        assemble_job(&admitted_scripts(plan, "chosen").unwrap(), &mut image).unwrap(),
        2
    );
    assert_eq!(image, expected);
}

#[cfg(all(test, unix))]
fn frame(code: u8, out: &[u8], err: &[u8]) -> Vec<u8> {
    let len = |log: &[u8]| (log.len() as u32).to_be_bytes();
    [&b"WSR\x01"[..], &[code], &len(out), &len(err), out, err].concat()
}

/// A writer failing with a full disk, or with a closed pipe when `FULL` is false.
#[cfg(all(test, unix))]
#[derive(Default)]
struct Fails<const FULL: bool>;

#[cfg(all(test, unix))]
impl<const FULL: bool> Write for Fails<FULL> {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(if FULL {
            ErrorKind::StorageFull
        } else {
            ErrorKind::BrokenPipe
        }
        .into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Takes its first write (the notice), then fails with a full disk.
#[cfg(all(test, unix))]
#[derive(Default)]
struct FullAfterNotice(usize);

#[cfg(all(test, unix))]
impl Write for FullAfterNotice {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += 1;
        match self.0 {
            1 => Ok(buf.len()),
            _ => Err(ErrorKind::StorageFull.into()),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs a two-step job through `stage_job` with a `/bin/sh` stand-in helper that copies `res`,
/// staged as the kernel, to its result file and then runs `sh`.
#[cfg(all(test, unix))]
fn fake_job<O: Write + Default, E: Write + Default>(
    res: &[u8],
    sh: &str,
    ms: u64,
) -> (O, E, Result<String, String>) {
    fake_job_warned(res, sh, ms, "", [false; 2])
}

/// As `fake_job`, for a workflow whose size warning is `warning`, with stdout and stderr
/// treated as terminals as `terminal` says.
#[cfg(all(test, unix))]
fn fake_job_warned<O: Write + Default, E: Write + Default>(
    res: &[u8],
    sh: &str,
    ms: u64,
    warning: &str,
    terminal: [bool; 2],
) -> (O, E, Result<String, String>) {
    let helper = format!("#!/bin/sh\ncat \"$1\" > \"$3/result.bin\"\n{sh}\n");
    let guest = wsr_sandbox::PreparedGuest {
        kernel: res.to_vec(),
        base_image: Vec::new(),
    };
    // Linux: a child forked by a concurrent test can briefly hold the new helper open (ETXTBSY).
    let busy = |e: &anyhow::Error| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == ErrorKind::ExecutableFileBusy)
    };
    for _ in 0..100 {
        let (mut out, mut err) = (O::default(), E::default());
        let deadline = Duration::from_millis(ms);
        let helper = helper.as_bytes();
        let staged = stage_job(
            &guest, helper, 2, deadline, warning, &mut out, &mut err, terminal,
        );
        match staged {
            Err(e) if busy(&e) => {}
            result => return (out, err, result.map_err(|e| e.to_string())),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("staged stand-in stayed busy");
}

#[cfg(unix)]
#[test]
fn step_logs_reach_their_streams_and_decide_the_exit() {
    let notice = |log: &[u8]| [NOTICE.as_bytes(), log].concat();
    let pass = [frame(0, b"one\n", b"warn\n"), frame(0, b"two", b"")].concat();
    assert_eq!(
        fake_job(&pass, "", 10_000),
        (b"one\ntwo".to_vec(), notice(b"warn\n"), Ok(String::new()))
    );
    // Step 1 of 2 fails, so step 2 never starts.
    let failed = Err("wsr run: step 1 exited with code 29".to_owned());
    assert_eq!(
        fake_job(&frame(29, b"a\n", b"b\n"), "", 10_000),
        (b"a\n".to_vec(), notice(b"b\n"), failed)
    );
}

#[cfg(unix)]
#[test]
fn unusable_runs_fail_without_step_output() {
    let ok = [frame(0, b"one\n", b""), frame(0, b"two\n", b"")].concat();
    let over = frame(0, &vec![b'x'; 65_537], b"");
    #[rustfmt::skip]
    let cases: [(&[u8], _, _, _); 10] = [
        (&ok, "exec sleep 30", 100, "the job timed out after 100ms"),
        (&ok, "exit 124", 10_000, "the job timed out: the VM helper's watchdog stopped the guest"),
        (&ok, "exit 3", 10_000, "guest output exceeded a VM helper bound: 256 KiB of console log or about 1 MiB of results"),
        (&over[..13], "", 10_000, "step 1 exceeded the 65536-byte limit for stdout or stderr"),
        (&over, "", 10_000, "unusable guest results: guest result has trailing bytes"),
        (&ok, "exit 1", 10_000, "the VM helper failed with exit code 1"),
        (&ok, "kill -9 $$", 10_000, "the VM helper was killed by a signal"),
        (b"", "", 10_000, "the guest returned no results: guest setup failed or a step could not run or report"),
        (&ok[..20], "", 10_000, "unusable guest results: guest result is truncated"),
        (&[b"X", &ok[1..]].concat(), "", 10_000, "unusable guest results: guest result has an unknown format"),
    ];
    for (res, sh, ms, reason) in cases {
        let expected = (
            Vec::new(),
            NOTICE.as_bytes().to_vec(),
            Err(format!("wsr run: {reason}")),
        );
        assert_eq!(fake_job(res, sh, ms), expected, "{sh}");
    }
    let (out, err, result) = fake_job::<Vec<u8>, Vec<u8>>(&ok, "rm \"$3/result.bin\"", 10_000);
    assert_eq!((out, err), (Vec::new(), NOTICE.as_bytes().to_vec()));
    let error = result.unwrap_err();
    assert!(
        error.starts_with("wsr run: running the VM helper failed: "),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn finished_step_logs_survive_a_later_signal() {
    let res = [&frame(0, b"one\n", b"warn\n")[..], b"WSR-SIGNAL-v1"].concat();
    let err = [NOTICE.as_bytes(), b"warn\n"].concat();
    let step = Err("wsr run: step 2 child was killed by a signal".to_owned());
    assert_eq!(
        fake_job(&res, "", 10_000),
        (b"one\n".to_vec(), err, step.clone())
    );
    assert_eq!(fake_job::<Fails<true>, Vec<u8>>(&res, "", 10_000).2, step);
}

#[cfg(unix)]
#[test]
fn finished_step_logs_survive_a_later_overflow() {
    let over = &frame(0, &vec![b'x'; 65_537], b"")[..13];
    let res = [&frame(0, b"one\n", b"warn\n")[..], over].concat();
    let step = "wsr run: step 2 exceeded the 65536-byte limit for stdout or stderr";
    let err = [NOTICE.as_bytes(), b"warn\n"].concat();
    let want = (b"one\n".to_vec(), err, Err(step.to_owned()));
    assert_eq!(fake_job(&res, "", 10_000), want);
    // The overflow outranks a lost write.
    assert_eq!(fake_job::<Fails<true>, Vec<u8>>(&res, "", 10_000).2, want.2);
}

#[cfg(all(test, unix))]
const COMMAND: &str = "step 1 printed a line GitHub's runner may read as a workflow command, which WSR does not implement";

#[cfg(unix)]
#[test]
fn workflow_commands_fail_the_job_after_its_logs() {
    #[rustfmt::skip]
    let cases: [(&[u8], &[u8], bool); 11] = [
        (b"::warning::x\n", b"", true),
        (b"", b"ok\n::set-output name=a::b", true),
        (b"\xef\xbb\xbf::debug::x\n", b"", true),
        ("\u{3000}\t ::x\n".as_bytes(), b"", true),
        (b"ok\r::x\rok", b"", true),
        (b"\xff\n", b"a ##[group]b\n", true),
        (b"a ::b\n", b"", false),
        (b"# [\n", b":\n", false),
        (b"\xef\xbb\xbfa\n", b"#[\n", false),
        (b"x::y\n", b"## [\n", false),
        (b"", b"", false),
    ];
    for (stdout, stderr, flagged) in cases {
        let res = [frame(0, stdout, stderr), frame(0, b"two\n", b"")].concat();
        let result = match flagged {
            true => Err(format!("wsr run: {COMMAND}")),
            false => Ok(String::new()),
        };
        let logs = (
            [stdout, b"two\n"].concat(),
            [NOTICE.as_bytes(), stderr].concat(),
        );
        assert_eq!(
            fake_job(&res, "", 10_000),
            (logs.0, logs.1, result),
            "{stdout:?} {stderr:?}"
        );
    }
    // A workflow command outranks a lost write.
    let res = [frame(0, b"::x\n", b""), frame(0, b"", b"")].concat();
    let lost = fake_job::<Fails<true>, Vec<u8>>(&res, "", 10_000).2;
    assert_eq!(lost, Err(format!("wsr run: {COMMAND}")));
}

#[cfg(unix)]
#[test]
fn a_workflow_command_and_a_later_failure_are_both_reported() {
    let failed = [
        frame(0, b"one\n", b"::warning::x\n"),
        frame(3, b"two\n", b""),
    ]
    .concat();
    let err = [NOTICE.as_bytes(), b"::warning::x\n"].concat();
    let both = Err(format!("wsr run: {COMMAND}; step 2 exited with code 3"));
    assert_eq!(
        fake_job(&failed, "", 10_000),
        (b"one\ntwo\n".to_vec(), err, both)
    );
    let signal = [&frame(0, b"::x\n", b"")[..], b"WSR-SIGNAL-v1"].concat();
    let both = Err(format!(
        "wsr run: {COMMAND}; step 2 child was killed by a signal"
    ));
    assert_eq!(fake_job::<Vec<u8>, Vec<u8>>(&signal, "", 10_000).2, both);
    // The first command may come from the failing step itself.
    let late = [frame(0, b"one\n", b""), frame(3, b"::x\n", b"")].concat();
    let both = Err(format!(
        "wsr run: {}; step 2 exited with code 3",
        COMMAND.replace("step 1", "step 2")
    ));
    let logs = (b"one\n::x\n".to_vec(), NOTICE.as_bytes().to_vec());
    assert_eq!(fake_job(&late, "", 10_000), (logs.0, logs.1, both));
}

#[cfg(unix)]
#[test]
fn only_exit_code_127_adds_the_command_not_found_hint() {
    let hint = "warning: wsr run: exit code 127 often means a command was not found; the guest has Ubuntu Base's packages, not GitHub's runner image\n";
    for (code, hint) in [(127, hint), (126, ""), (1, ""), (128, "")] {
        let res = frame(code, b"", b"sh: 1: x: not found\n");
        let err = [NOTICE, "sh: 1: x: not found\n", hint]
            .concat()
            .into_bytes();
        let failed = Err(format!("wsr run: step 1 exited with code {code}"));
        assert_eq!(
            fake_job(&res, "", 10_000),
            (Vec::new(), err, failed),
            "{code}"
        );
    }
}

#[cfg(unix)]
#[test]
fn the_127_hint_starts_on_its_own_line() {
    let hint = "warning: wsr run: exit code 127 often means a command was not found; the guest has Ubuntu Base's packages, not GitHub's runner image\n";
    for (stderr, separator) in [(&b"x"[..], "\n"), (b"x\r", "\n"), (b"", "")] {
        let res = frame(127, b"o", stderr);
        let err = [NOTICE, &String::from_utf8_lossy(stderr), separator, hint]
            .concat()
            .into_bytes();
        let failed = Err("wsr run: step 1 exited with code 127".to_owned());
        assert_eq!(
            fake_job(&res, "", 10_000),
            (b"o".to_vec(), err, failed),
            "{stderr:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_terminal_shows_control_characters_and_invalid_bytes_escaped() {
    let log = [
        "\x1b[31m\r\x07\x7f\u{9b}\u{202e}e\u{301}".as_bytes(),
        b"\xff",
        "tab\t\"q\" 'q' \\ café 漢字\n".as_bytes(),
        b"\xe2\x82",
    ]
    .concat();
    let want = "\\u{1b}[31m\\r\\u{7}\\u{7f}\\u{9b}\\u{202e}e\\u{301}\\xfftab\t\"q\" 'q' \\ café 漢字\n\\xe2\\x82";
    assert_eq!(String::from_utf8_lossy(&shown(&log, true)), want);
    assert_eq!(&shown(&log, false)[..], &log[..]);
}

#[cfg(unix)]
#[test]
fn each_stream_is_escaped_only_when_it_is_a_terminal() {
    let res = [frame(0, b"\x1bo\n", b"\x1be\n"), frame(0, b"", b"")].concat();
    let notice = |log: &[u8]| [NOTICE.as_bytes(), log].concat();
    let job = |terminal| fake_job_warned::<Vec<u8>, Vec<u8>>(&res, "", 10_000, "", terminal);
    let (raw_out, raw_err) = (b"\x1bo\n".to_vec(), notice(b"\x1be\n"));
    let (shown_out, shown_err) = (b"\\u{1b}o\n".to_vec(), notice(b"\\u{1b}e\n"));
    let ok = Ok(String::new());
    assert_eq!(
        job([true, false]),
        (shown_out.clone(), raw_err.clone(), ok.clone())
    );
    assert_eq!(job([false, true]), (raw_out.clone(), shown_err, ok.clone()));
    assert_eq!(job([false, false]), (raw_out, raw_err, ok));
}

#[cfg(unix)]
#[test]
fn only_a_closed_pipe_may_lose_step_output() {
    let pass = [frame(0, b"x", b"y"), frame(0, b"", b"")].concat();
    let fail = frame(1, b"x", b"y");
    let step = Err("wsr run: step 1 exited with code 1".to_owned());
    let closed = fake_job::<Fails<false>, Fails<false>>;
    assert_eq!(closed(&pass, "", 10_000).2, Ok(String::new()));
    assert_eq!(closed(&fail, "", 10_000).2, step);
    let lost = Err("wsr run: writing step output failed: no storage space".to_owned());
    let full = fake_job::<Fails<true>, Vec<u8>>;
    assert_eq!(full(&pass, "", 10_000).2, lost);
    assert_eq!(full(&fail, "", 10_000).2, step);
}

#[cfg(unix)]
#[test]
fn an_unwritable_notice_refuses_before_boot() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let (out, _, result) =
        fake_job::<Vec<u8>, Fails<true>>(b"", &format!("touch '{}'", ran.display()), 10_000);
    let refused = "wsr run: writing the experimental-execution warning failed: no storage space";
    assert_eq!((out, result), (Vec::new(), Err(refused.to_owned())));
    assert!(!ran.exists(), "the helper ran");
}

#[cfg(unix)]
#[test]
fn the_size_warning_is_written_once_before_the_job_starts() {
    let pass = [frame(0, b"one\n", b"warn\n"), frame(0, b"two", b"")].concat();
    let warning = "warning: wsr run: big.yml: too big\n";
    let (out, err, result) =
        fake_job_warned::<Vec<u8>, Vec<u8>>(&pass, "", 10_000, warning, [false; 2]);
    assert_eq!((out, result), (b"one\ntwo".to_vec(), Ok(String::new())));
    assert_eq!(err, [NOTICE, warning, "warn\n"].concat().into_bytes());
    // A closed pipe may lose it; the job still runs.
    let closed =
        fake_job_warned::<Fails<false>, Fails<false>>(&pass, "", 10_000, warning, [false; 2]);
    assert_eq!(closed.2, Ok(String::new()));
}

#[cfg(unix)]
#[test]
fn an_unwritable_size_warning_refuses_before_boot() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let helper = format!("touch '{}'", ran.display());
    let pass = [frame(0, b"one\n", b""), frame(0, b"two", b"")].concat();
    let (out, _, result) = fake_job_warned::<Vec<u8>, FullAfterNotice>(
        &pass,
        &helper,
        10_000,
        "warning\n",
        [false; 2],
    );
    let error = result.unwrap_err();
    let refused = "wsr run: writing the workflow size warning failed: ";
    assert!(error.starts_with(refused), "{error}");
    assert!(out.is_empty());
    assert!(!ran.exists(), "the helper ran");
}

#[test]
fn missing_helper_refuses_before_guest_preparation() {
    let mut prepared = false;
    let error = setup_job(&["true".to_owned()], None, Duration::MAX, "", || {
        prepared = true;
        anyhow::bail!("cache or network touched")
    })
    .unwrap_err();
    assert!(!prepared, "{error}");
    assert_eq!(
        error.to_string(),
        "wsr run: this build has no signed VM helper; build wsr from the repository with Xcode command line tools"
    );
}

/// Proves only that the helper never ran; it does not observe staged files.
#[cfg(unix)]
#[test]
fn failed_guest_preparation_returns_its_error_and_never_runs_the_helper() {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let ran = dir.path().join("ran");
    let helper = format!("#!/bin/sh\ntouch '{}'\nexit 1\n", ran.display());
    let setup = |prepare: fn() -> anyhow::Result<wsr_sandbox::PreparedGuest>| {
        let scripts = ["true".to_owned()];
        // Linux: a child forked by a concurrent test can briefly hold the new helper open (ETXTBSY).
        for _ in 0..100 {
            let result = setup_job(
                &scripts,
                Some(helper.as_bytes()),
                Duration::from_secs(10),
                "",
                prepare,
            );
            match result {
                Err(e)
                    if e.downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == ErrorKind::ExecutableFileBusy) =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                result => return result.map_err(|e| e.to_string()),
            }
        }
        panic!("staged stand-in stayed busy");
    };
    let failure = setup(|| anyhow::bail!("guest download failed"));
    assert!(!ran.exists(), "the helper ran");
    assert_eq!(failure, Err("guest download failed".to_owned()));
    // Control: the same helper with a successful `prepare` does run, so the absent marker means something.
    let guest = || {
        Ok(wsr_sandbox::PreparedGuest {
            kernel: Vec::new(),
            base_image: b"base".to_vec(),
        })
    };
    let control = setup(guest);
    assert_eq!(
        control,
        Err("wsr run: the VM helper failed with exit code 1".to_owned())
    );
    assert!(ran.exists(), "the control helper did not run");
}

// D-036 step 6 deletes this test with the command list.
// The smoke's job-builtins and job-builtin-false modes run these admitted jobs on the pinned guest sh.
#[test]
fn guest_smoke_builtin_jobs_are_admitted() {
    let workflow = include_bytes!("../../../../tools/guest-smoke/workflow.yml");
    let admitted = |id| admitted_scripts(wsr_gha::literal_plan_arm64(workflow).unwrap(), id);
    assert_eq!(admitted("builtins").unwrap().len(), 3);
    assert_eq!(admitted("builtin-false").unwrap().len(), 1);
    assert!(admitted("unresolved").is_err());
}

// D-036 step 6 deletes this test with the command list.
#[test]
fn guest_command_refusal_names_the_first_bad_step_without_its_text() {
    let workflow = include_bytes!("../../../../tools/guest-smoke/workflow.yml");
    let error = admitted_scripts(wsr_gha::literal_plan_arm64(workflow).unwrap(), "passing")
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "wsr run: job 'passing' step 1 uses an unsupported guest command; expected true, false, exit N, export -p, sleep N, echo TEXT, cat /etc/os-release, uname -m, id -u, id -un, ls --version or getconf GNU_LIBC_VERSION"
    );
}

// D-036 step 6 deletes this test with the command list.
#[test]
fn guest_command_boundaries() {
    for script in [
        "true",
        "false",
        "exit 0",
        "exit 255",
        "export -p",
        " \texport -p \t\ntrue",
        "while :; do :; done",
        " \twhile :; do :; done \t",
        "echo ready\nwhile :; do :; done\necho never",
        "sleep 0",
        "sleep 300",
        " \tsleep 1 \t\necho after",
        "cat /etc/os-release",
        "uname -m",
        "id -u",
        "id -un",
        "ls --version",
        "getconf GNU_LIBC_VERSION",
        " \tuname -m \t\nid -u\n\n# note\nls --version",
        "\t echo 1_a.-  b >&2 \t\n\ntrue\n",
        "echo 'x'",
        "echo \"=== Build: 50% (a/b) [x], 'ok'! ===\"",
        "echo '=== Build: 50% (a/b) [x], \"ok\"! ==='",
        "echo '$HOME `id` \"q\"'",
        "echo \"it's\" >&2",
        "echo 'a >&2'",
        "echo \" a b \"",
        "echo '# ; | & > * ~'",
        "echo \"# ; | & > * ~\"",
        "echo \"a::b\"\necho 'x ::y ##z'",
        "# note\ntrue",
        "true\n \t# indented\n",
        "#\ntrue",
        "#!/bin/sh\necho a",
        "# \"q\" 'q' $(id) `id` ; | & > \t x\ntrue",
        "# ends with a backslash \\\necho a",
    ] {
        assert!(admitted_script(script), "{script:?}");
    }
    for script in [
        "",
        " \t\n",
        "true\r\n",
        "false #",
        "exit +1",
        "exit 00",
        "exit  2",
        "export",
        "export  -p",
        "export -p >&2",
        "export -p A",
        "export A=1",
        "export -n A",
        "export -p; id",
        "export -p #x",
        "while",
        "while :; do :; done >&2",
        "while :; do :; done; id",
        "while :; do id; done",
        "while true; do :; done",
        "while :;do :;done",
        "while :; do :; done #x",
        "while :; do :; done\nid",
        "sleep",
        "sleep 301",
        "sleep 65536",
        "sleep 1s",
        "sleep 0.5",
        "sleep infinity",
        "sleep 01",
        "sleep +1",
        "sleep -1",
        "sleep 1 2",
        "sleep  1",
        "sleep\t1",
        "sleep 1 >&2",
        "sleep 1 #x",
        "sleep 1; id",
        "cat /etc/passwd",
        "cat  /etc/os-release",
        "cat /etc/os-release /etc/passwd",
        "uname",
        "uname -a",
        "id",
        "id -u root",
        "ls",
        "ls --version; id",
        "uname -m # x",
        "uname -m >&2",
        "/bin/uname -m",
        "getconf -a",
        ":",
        "exit 256",
        "echo",
        "echo  a",
        "echo -n",
        "echo x  >&2",
        "echo x >&1",
        "echo é",
        "echo x\ty",
        "echo x\\",
        "echo \"$HOME\"",
        "echo \"`id`\"",
        "echo \"a\\nb\"",
        "echo 'a\\nb'",
        "echo \"a",
        "echo 'a",
        "echo \"a'",
        "echo 'a\"",
        "echo \"a\"; id",
        "echo \"a\" #x",
        "echo \"a\">&2",
        "echo \"a\"b",
        "echo \"a\" \"b\"",
        "echo 'a' 'b'",
        "echo 'a'$HOME'b'",
        "echo a\"b\"",
        "echo \"\"",
        "echo ''",
        "echo  \"a\"",
        "echo \"-n\"",
        "echo '-e x'",
        "echo \"::error::x\"",
        "echo ' ::error::x'",
        "echo \"x ##[error]y\"",
        "echo 'x ##[error]y'",
        "echo '::error::x'",
        "echo \" ::error::x\"",
        "echo \"a\tb\"",
        "echo 'a\x7fb'",
        "echo \"a\rb\"",
        "echo 'é'",
        "echo \"a\nb\"",
        "echo 'a'\nls",
        "echo a\0b",
        "true\nfalse\nls",
        "# note",
        "# a\n\n \t\n# b\n",
        "# a\rb\ntrue",
        "# é\ntrue",
        "# a\x7fb\ntrue",
        "# note\nls",
        "true # x",
        "echo a # x",
    ] {
        assert!(!admitted_script(script), "{script:?}");
    }
}

#[test]
fn the_variable_scan_matches_names_the_guest_does_not_set() {
    for (script, name) in [
        ("echo \"$GITHUB_SHA\"", "GITHUB_"),
        ("echo ${GITHUB_ENV}", "GITHUB_"),
        ("RUNNER_OS", "RUNNER_"),
        ("true\nGITHUB_X", "GITHUB_"),
        ("echo \u{e9}GITHUB_X", "GITHUB_"),
        ("echo $CI", "CI"),
        ("[ \"$CI\" ]", "CI"),
        ("echo ${CI}", "CI"),
        ("echo ${CI:-x}", "CI"),
        ("echo ${#CI}", "CI"),
        ("echo \"$CI\"", "CI"),
        ("# uses $GITHUB_SHA", "GITHUB_"),
        ("echo $CI $GITHUB_SHA", "CI"),
        ("echo $GITHUB_SHA $CI", "GITHUB_"),
    ] {
        assert_eq!(guest_variable(script), Some(name), "{script:?}");
    }
    for script in [
        "echo MY_GITHUB_X",
        "echo xRUNNER_",
        "echo 1GITHUB_X _RUNNER_X",
        "echo $CIRCLE",
        "echo ${CI_X}",
        "echo ${#CI_X}",
        "echo $CI2",
        "echo $CIx",
        "echo CI",
        "echo ci $c ${C} {CI}",
        "echo github_sha runner_os GITHUB RUNNER",
        "",
    ] {
        assert_eq!(guest_variable(script), None, "{script:?}");
    }
}

// Job `b` names a variable but is never the selected job.
#[cfg(test)]
fn admitted_job_a(steps: &str) -> anyhow::Result<Vec<String>> {
    let workflow = format!(
        "on: push\ndefaults: {{run: {{shell: sh}}}}\njobs:\n  a:\n    runs-on: ubuntu-24.04-arm\n    steps: [{steps}]\n  b:\n    runs-on: ubuntu-24.04-arm\n    steps: [{{run: 'echo $GITHUB_SHA'}}]\n"
    );
    admitted_scripts(
        wsr_gha::literal_plan_arm64(workflow.as_bytes()).unwrap(),
        "a",
    )
}

#[test]
fn the_variable_scan_names_the_first_step_and_ignores_unselected_jobs() {
    let error = admitted_job_a("{run: echo ok}, {run: 'echo $RUNNER_OS'}, {run: 'echo $CI'}");
    assert_eq!(
        error.unwrap_err().to_string(),
        "wsr run: job 'a' step 2 names RUNNER_, which the guest does not set; comments and quoted text count too"
    );
    assert_eq!(
        admitted_job_a("{run: echo ok}, {run: echo ok}")
            .unwrap()
            .len(),
        2
    );
}

// D-036 step 6 deletes this test with the command list.
#[test]
fn the_variable_scan_names_the_first_step_before_the_command_list_applies() {
    let refused = |a: &str| admitted_job_a(a).unwrap_err().to_string();
    // Step 1 is unsupported, so only the scan can name step 2; the command is never echoed.
    assert_eq!(
        refused("{run: ls private}, {run: 'echo $RUNNER_OS'}, {run: 'echo $CI'}"),
        "wsr run: job 'a' step 2 names RUNNER_, which the guest does not set; comments and quoted text count too"
    );
    // Job `b` names a variable but is not selected.
    let error = refused("{run: echo ok}, {run: ls private}");
    assert!(
        error.contains("step 2 uses an unsupported guest command"),
        "{error}"
    );
}
