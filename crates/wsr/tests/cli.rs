use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const LEAVES: &[(&[&str], &str)] = &[
    (&["init"], "init"),
    (&["daemon"], "daemon"),
    (&["cache", "list"], "cache list"),
    (&["cache", "verify"], "cache verify"),
    (&["cache", "purge"], "cache purge"),
    (&["hook", "install", "pre-push"], "hook install"),
    (&["hook", "remove", "pre-push"], "hook remove"),
];

fn invoke(args: &[&str], directory: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wsr"))
        .args(args)
        .current_dir(directory)
        .output()
        .expect("run wsr")
}

fn assert_placeholder(output: &Output, command: &str) {
    assert_eq!(output.status.code(), Some(1), "{command}: {output:?}");
    assert!(output.stdout.is_empty(), "{command}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error: wsr {command}: not implemented yet\n")
    );
}

#[test]
fn smoke_remaining_operational_subcommands_have_the_same_placeholder_contract() {
    let directory = tempfile::tempdir().unwrap();
    for (args, command) in LEAVES {
        assert_placeholder(&invoke(args, directory.path()), command);
    }
}

#[test]
fn closed_stderr_keeps_the_failure_exit() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .stderr(writer)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
}

#[test]
fn valid_options_still_reach_placeholders() {
    let directory = tempfile::tempdir().unwrap();
    assert_placeholder(
        &invoke(&["daemon", "--install"], directory.path()),
        "daemon",
    );
}

#[test]
fn run_without_exactly_one_job_names_the_rule() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("flow.yml"), "on: push\njobs: {}\n").unwrap();
    for args in [
        &["run"][..],
        &["run", "missing.yml"],
        &["run", "flow.yml"],
        &[
            "run",
            "workflow.yml",
            "--event",
            "push",
            "--verbose",
            "--format",
            "human",
        ],
        &["run", "flow.yml", "--job", "a", "--job", "b"],
    ] {
        let output = invoke(args, directory.path());
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "error: wsr run: select exactly one job: wsr run FILE --job ID; list a file's jobs with wsr inspect FILE\n",
            "{args:?}"
        );
    }
}

#[test]
fn help_and_version_succeed_without_operational_output() {
    let directory = tempfile::tempdir().unwrap();
    let root = invoke(&["--help"], directory.path());
    assert_eq!(root.status.code(), Some(0));
    assert!(root.stderr.is_empty());
    let help = String::from_utf8(root.stdout).unwrap();
    assert!(help.contains("A pre-alpha local CI CLI scaffold"));
    for name in [
        "init", "run", "daemon", "list", "inspect", "cache", "hook", "status",
    ] {
        assert!(help.contains(name), "missing {name} in root help");
    }
    assert!(help.contains("verify-provider"));
    assert!(help.contains("verify-plan"));
    assert!(help.contains("verify-guest-result"));

    let mut paths: Vec<Vec<&str>> = LEAVES
        .iter()
        .map(|(_, path)| path.split(' ').collect())
        .collect();
    paths.extend([
        vec!["run"],
        vec!["cache"],
        vec!["hook"],
        vec!["inspect"],
        vec!["list"],
        vec!["status"],
    ]);
    for mut args in paths {
        args.push("--help");
        let output = invoke(&args, directory.path());
        assert_eq!(output.status.code(), Some(0), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("Usage:"), "{args:?}");
        if args == ["inspect", "--help"] {
            assert!(help.contains("static workflow"), "{args:?}");
        } else if args == ["list", "--help"] || args == ["status", "--help"] {
            assert!(help.contains(".github/workflows"), "{args:?}");
        } else {
            assert!(help.contains("not implemented yet"), "{args:?}");
        }
        if args == ["run", "--help"] {
            for flag in [
                "--event",
                "--dry-run",
                "--job",
                "--verbose",
                "--yes",
                "--format",
            ] {
                assert!(help.contains(flag), "missing {flag} in run help");
            }
            assert!(help.contains("human") && help.contains("gha"));
        }
    }

    let version = invoke(&["--version"], directory.path());
    assert_eq!(version.status.code(), Some(0));
    assert!(version.stderr.is_empty());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!("wsr {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_arguments_and_incomplete_namespaces_exit_two() {
    let directory = tempfile::tempdir().unwrap();
    for args in [
        &[][..],
        &["cache"][..],
        &["hook"][..],
        &["unknown"][..],
        &["run", "--unknown"][..],
        &["inspect"][..],
        &["hook", "install"][..],
        &["hook", "remove"][..],
        &["cache", "unknown"][..],
        &["run", "--format", "json"][..],
        &["run", "--event"][..],
        &["run", "--format"][..],
        &["list", "--yes"][..],
        &["status", "--verbose"][..],
    ] {
        let output = invoke(args, directory.path());
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert!(!output.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).starts_with("error: wsr "));
    }
}

// Include directories as well as file bytes so additions, deletions, and content changes fail.
fn snapshot(root: &Path, directory: &Path, entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let relative = path.strip_prefix(root).unwrap().to_path_buf();
        if path.is_dir() {
            entries.insert(relative, None);
            snapshot(root, &path, entries);
        } else {
            entries.insert(relative, Some(fs::read(path).unwrap()));
        }
    }
}

#[test]
fn operational_commands_leave_repository_sentinels_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (file, contents) in [
        ("workflow.yml", "invalid workflow sentinel\n"),
        (".github/workflows/ci.yml", "workflow sentinel\n"),
        (".git/hooks/pre-push", "hook sentinel\n"),
        (".wsr/cache/entry", "cache sentinel\n"),
        ("wsr.json", "invalid configuration sentinel\n"),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let mut before = BTreeMap::new();
    snapshot(root, root, &mut before);
    let mut cases = LEAVES.to_vec();
    cases.push((&["daemon", "--install"][..], "daemon"));
    for flags in [
        &["--yes"][..],
        &["--format", "gha"],
        &["--event", "push"],
        &["--verbose"],
        &["--yes", "--format", "gha"],
    ] {
        let mut args = vec!["run", "workflow.yml", "--dry-run"];
        args.extend_from_slice(flags);
        let output = invoke(&args, root);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run does not support"));
        let mut after = BTreeMap::new();
        snapshot(root, root, &mut after);
        assert_eq!(before, after, "files changed by {args:?}");
    }
    let missing = invoke(&["run", "--dry-run", "--yes", "--format", "gha"], root);
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert_eq!(
        missing.stderr,
        b"error: wsr run: --dry-run requires a workflow file\n"
    );
    for args in [&["run"][..], &["run", "workflow.yml"]] {
        let output = invoke(args, root);
        assert!(String::from_utf8_lossy(&output.stderr).contains("select exactly one job"));
        let mut after = BTreeMap::new();
        snapshot(root, root, &mut after);
        assert_eq!(before, after, "files changed by {args:?}");
    }
    for (args, command) in cases {
        assert_placeholder(&invoke(args, root), command);
        let mut after = BTreeMap::new();
        snapshot(root, root, &mut after);
        assert_eq!(before, after, "files changed by {args:?}");
    }
    let output = invoke(&["inspect", "workflow.yml"], root);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("wsr inspect: workflow.yml:"));
    let mut after = BTreeMap::new();
    snapshot(root, root, &mut after);
    assert_eq!(before, after, "files changed by failed inspection");
}

#[test]
fn dry_run_previews_dependencies_without_running_or_loading_config() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("wsr.toml"), "invalid [").unwrap();
    fs::write(
        root.join("flow.yml"),
        r#"on: push
jobs:
  a:
    needs: [z, b, z]
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  z:
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  b:
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
"#,
    )
    .unwrap();
    let output = invoke(&["run", "flow.yml", "--dry-run"], root);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nb: needs []\nz: needs []\na: needs [z, b, z]\n"
    );
    assert!(!root.join("marker").exists());
}

// One anchored needs list reused across jobs is amplification under a shared bound, never echoed.
#[test]
fn dry_run_rejects_alias_amplified_needs_without_echo() {
    let target = format!("s3cret_{}", "x".repeat(92));
    let list = [target.as_str(); 358].join(", ");
    let jobs: String = (0..40)
        .map(|i| format!("  j{i}: {{needs: *n, runs-on: linux, steps: [{{run: echo}}]}}\n"))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        format!("on: push\njobs:\n  {target}: {{runs-on: linux, steps: [{{run: echo}}]}}\n  a: {{needs: &n [{list}], runs-on: linux, steps: [{{run: echo}}]}}\n{jobs}"),
    )
    .unwrap();
    let output = invoke(&["run", "flow.yml", "--dry-run"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("flow.yml: jobs.j3.needs[11]: needs expand beyond twice the workflow source size plus 64 KiB through YAML aliases; not inspected yet"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("s3cret") && stderr.len() < 1_000,
        "{stderr}"
    );
}

// Small aliased lists with repeated edges stay within the bound.
#[test]
fn dry_run_accepts_small_aliased_needs_with_repeated_edges() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  base: {runs-on: linux, steps: [{run: echo}]}\n  a: {needs: &n [base, base], runs-on: linux, steps: [{run: echo}]}\n  b: {needs: *n, runs-on: linux, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let output = invoke(&["run", "flow.yml", "--dry-run"], dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .ends_with("base: needs []\na: needs [base, base]\nb: needs [base, base]\n")
    );
}

#[test]
fn dry_run_rejects_invalid_graph_before_stdout() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("flow.yml"), "on: push\njobs:\n  build: {needs: missing, runs-on: ubuntu-latest, steps: [{run: echo}]}\n").unwrap();
    let output = invoke(&["run", "--dry-run", "flow.yml"], dir.path());
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("wsr run: flow.yml: jobs.build.needs: unknown job 'missing'")
    );
}

#[test]
fn dry_run_marks_unresolved_semantics_per_job() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  build:
    if: 'false'
    strategy: {matrix: {version: [one, two]}}
    runs-on: ubuntu-latest
    steps: [{run: echo}]
  call:
    needs: build
    uses: ./.github/workflows/missing.yml
"#,
    )
    .unwrap();
    let output = invoke(&["run", "--dry-run", "flow.yml"], dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(String::from_utf8(output.stdout).unwrap().ends_with("build: needs [] (unevaluated: condition, matrix)\ncall: needs [build] (unevaluated: call)\n"));
}

#[test]
fn dry_run_job_selects_exact_id_and_transitive_needs_in_preview_order() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  deploy:
    needs: [left, right, left]
    if: 'false'
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  unrelated:
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  left:
    needs: base
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  right:
    needs: [base]
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  base:
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  deployment:
    needs: unrelated
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
"#,
    )
    .unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--job", "deploy"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nbase: needs []\nleft: needs [base]\nright: needs [base]\ndeploy: needs [left, right, left] (unevaluated: condition)\n"
    );
    let leaf = invoke(
        &["run", "--dry-run", "--job", "base", "flow.yml"],
        dir.path(),
    );
    assert_eq!(leaf.status.code(), Some(0), "{leaf:?}");
    assert!(
        String::from_utf8(leaf.stdout)
            .unwrap()
            .ends_with("call resolution)\nbase: needs []\n")
    );
    assert!(!dir.path().join("marker").exists());
}

#[test]
fn dry_run_job_rejects_unknown_id_and_invalid_workflow_before_stdout() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  build: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n",
    )
    .unwrap();
    for id in ["Build", "missing\u{1b}[31m\u{202e}"] {
        let output = invoke(&["run", "flow.yml", "--dry-run", "--job", id], dir.path());
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            !stderr.contains('\u{1b}') && !stderr.contains('\u{202e}'),
            "{stderr:?}"
        );
        assert!(
            stderr.starts_with("error: wsr run: flow.yml: unknown job '"),
            "{stderr:?}"
        );
    }
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--job", "Build"],
        dir.path(),
    );
    assert_eq!(
        output.stderr,
        b"error: wsr run: flow.yml: unknown job 'Build'\n"
    );
    fs::write(
        dir.path().join("bad.yml"),
        "on: push\njobs:\n  build: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n  other: {needs: missing, runs-on: ubuntu-latest, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let output = invoke(
        &["run", "bad.yml", "--dry-run", "--job", "build"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("wsr run: bad.yml: jobs.other.needs: unknown job 'missing'")
    );
}

#[test]
fn job_selection_requires_an_id() {
    let dir = tempfile::tempdir().unwrap();
    for args in [&["run", "--job"][..], &["run", "flow.yml", "--job"][..]] {
        let output = invoke(args, dir.path());
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).starts_with("error: wsr "));
    }
}

/// A cache miss with the network denied: curl fails at once, before any file or VM exists.
#[test]
fn failed_download_on_a_cache_miss_names_the_asset_and_starts_no_vm() {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || wsr_sandbox::vm_helper().is_none()
    {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("flow.yml");
    fs::write(&file, "on: push\ndefaults:\n  run:\n    shell: sh\njobs:\n  one:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - run: echo ok\n").unwrap();
    let output = Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)(deny network*)"])
        .arg(env!("CARGO_BIN_EXE_wsr"))
        .arg("run")
        .arg(&file)
        .args(["--job", "one"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    // The status text after "download failed" is curl's exit code, which depends on the sandbox.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("error: wsr run: guest setup failed: could not prepare the Kata 4.4.0 kernel: download failed ("),
        "{output:?}"
    );
    assert_eq!(stderr.lines().count(), 1, "{output:?}");
    assert!(
        stderr.ends_with(") from https://github.com/kata-containers/kata-containers/releases/download/4.4.0/kata-static-substrate-4.4.0-arm64.tar.zst\n"),
        "{output:?}"
    );
    assert!(
        !home.path().join("Library").exists(),
        "the cache was created"
    );
}

#[test]
fn guest_setup_follows_validation_and_skips_previews() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flow.yml");
    let workflow = include_str!("../../../tools/guest-smoke/workflow.yml");
    fs::write(&file, workflow).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_wsr"))
            .arg("run")
            .arg(&file)
            .args(args)
            .env("HOME", "relative")
            .output()
            .unwrap()
    };
    let refusal = |args: &[&str], reason: &str| {
        let output = run(args);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(reason),
            "{output:?}"
        );
    };
    assert!(run(&["--job", "passing", "--dry-run"]).status.success());
    refusal(&["--job", "unknown"], "unknown job");
    refusal(&["--job", "passing", "--job", "smoke"], "exactly one");
    refusal(&["--job", "passing", "--yes"], "--yes");
    // Keep the richer, unselected smoke jobs in the same plan. Exactly eight steps pass the count,
    // so only the script or the host stops the job.
    let admitted = format!(
        "{workflow}\n  simple:\n    runs-on: ubuntu-24.04-arm\n    steps:\n{}      - run: echo \"Build done!\"\n      - run: echo last >&2\n",
        "      - run: echo ok\n".repeat(6)
    );
    let job = &["--job", "simple"];
    // A script the variable scan refuses: a valid preview still succeeds, the run is refused and
    // the script is not echoed.
    for script in [
        "echo $GITHUB_SHA private",
        "echo $RUNNER_OS private",
        "[ \"$CI\" ] private",
    ] {
        let yaml = admitted.replace("echo last >&2", &format!("{script:?}"));
        fs::write(&file, yaml).unwrap();
        assert!(
            run(&[
                "--job",
                "simple",
                "--dry-run",
                "--check-linux",
                "--literal-plan",
                "--linux-arch",
                "arm64"
            ])
            .status
            .success()
        );
        refusal(job, "which the guest does not set");
        assert!(!String::from_utf8_lossy(&run(job).stderr).contains("private"));
    }
    fs::write(&file, admitted).unwrap();
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        // Same build as the binary: without swiftc no helper is embedded and setup stops first.
        let setup = match wsr_sandbox::vm_helper() {
            Some(_) => ["absolute HOME", "guest setup failed"],
            None => ["no signed VM helper"; 2],
        };
        refusal(job, setup[0]);
        let cache = dir.path().join("Library/Application Support/wsr/guest");
        fs::create_dir_all(&cache).unwrap();
        let kernel = cache.join(format!("sha256-{}", wsr_sandbox::KERNEL_SHA256));
        fs::write(&kernel, "damaged").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .arg("run")
            .arg(&file)
            .args(job)
            .env("HOME", dir.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(setup[1]), "{output:?}");
        if wsr_sandbox::vm_helper().is_some() {
            // The experimental notice is written only once a VM is about to start, so an exact
            // stderr without it shows none started.
            assert!(output.stdout.is_empty(), "{output:?}");
            assert_eq!(
                stderr,
                "error: wsr run: guest setup failed: could not prepare the Kata 4.4.0 kernel: the file does not match its pin\n"
            );
            assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        }
        assert_eq!(fs::read(kernel).unwrap(), b"damaged");
    } else {
        refusal(job, "Apple silicon");
    }
    let job = &["--job", "passing"];
    for (change, reason) in [
        ("    needs: smoke", "needs"),
        ("    timeout-minutes: 6", "5 minutes"),
    ] {
        fs::write(
            &file,
            workflow.replace("  passing:", &format!("  passing:\n{change}")),
        )
        .unwrap();
        refusal(job, reason);
    }
    let too_many = "      - run: echo ok\n".repeat(9);
    fs::write(
        &file,
        workflow.replace("      - run: |", &format!("{too_many}      - run: |")),
    )
    .unwrap();
    refusal(job, "at most 8 steps");
    fs::write(&file, workflow.replace("ubuntu-24.04-arm", "ubuntu-24.04")).unwrap();
    refusal(job, "ubuntu-24.04-arm");
}

#[test]
fn guest_refusals_name_the_job_and_step_and_touch_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flow.yml");
    let workflow = |steps: &str, extra: &str| {
        format!(
            "on: push\n{extra}defaults: {{run: {{shell: sh}}}}\njobs:\n  a:\n    runs-on: ubuntu-24.04-arm\n    steps:\n{steps}"
        )
    };
    let refuse = |yaml: String, reason: &str, hidden: &str| {
        fs::write(&file, yaml).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .arg("run")
            .arg(&file)
            .args(["--job", "a"])
            .env("HOME", dir.path())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(stderr.contains(reason), "{output:?}");
        assert!(!stderr.contains(hidden), "{output:?}");
        // Refused before the host check, so no guest cache and no download.
        assert!(!dir.path().join("Library").exists(), "{output:?}");
    };
    let step = |run: &str| format!("      - run: {run}\n");
    // Every case below ends in this step, which the variable scan refuses. A lost earlier check
    // stops here instead, with a different message, and never reaches the guest.
    let tail = step("echo \"$CI\" private");
    let backstop = "wsr run: job 'a' step 2 names CI, which the guest does not set; comments and quoted text count too\n";
    // Control: the backstop alone, so its message means something.
    refuse(
        workflow(&(step("echo ok") + &tail), ""),
        backstop,
        "private",
    );
    // The decoder refuses these before the scan.
    let (expression, nul) = ("echo '${{ github.sha }}'", "\"echo a\\0b\"");
    // The count is checked first and the message ends the line. The ninth step is the backstop.
    refuse(
        workflow(&(step("echo private").repeat(8) + &tail), ""),
        "wsr run: job 'a' has 9 steps; at most 8 steps are allowed\n",
        "private",
    );
    // D-036 step 6 drops the selected job's `; expected ...` ending below.
    // The trailing newline pins the end: the selected job `a` suggests the supported commands, any
    // other job says only that no job accepts it, and neither message carries the other's ending.
    let unsupported = |job: &str, n: u32, what: &str| {
        let end = match job {
            "a" => {
                ", which is not supported; expected true, false, exit N, export -p, sleep N, echo TEXT, cat /etc/os-release, uname -m, id -u, id -un, ls --version or getconf GNU_LIBC_VERSION"
            }
            _ => ", which is not supported in any job of the file",
        };
        format!("wsr run: job '{job}' step {n} contains {what}{end}\n")
    };
    refuse(
        workflow(&(step("echo ok") + &step(nul) + &tail), ""),
        &unsupported("a", 2, "a NUL byte"),
        "echo a",
    );
    // The scan alone would accept the single-quoted expression.
    refuse(
        workflow(&(step("echo ok") + &step(expression) + &tail), ""),
        &unsupported("a", 2, "a ${{ }} expression"),
        "github.sha",
    );
    // A comment is not a command, but the expression scan still sees it.
    let comment = "|\n          # ${{ github.sha }}\n          true";
    refuse(
        workflow(&(step("echo ok") + &step(comment) + &tail), ""),
        &unsupported("a", 2, "a ${{ }} expression"),
        "github.sha",
    );
    // The backstop follows step 2, so a scan that missed step 2 would name step 3 instead.
    for (script, name, hidden) in [
        ("echo \"$GITHUB_SHA\"", "GITHUB_", "GITHUB_SHA"),
        ("echo $RUNNER_OS", "RUNNER_", "RUNNER_OS"),
        ("if [ \"$CI\" = true ]; then true; fi", "CI", "$CI"),
    ] {
        let reason = format!(
            "wsr run: job 'a' step 2 names {name}, which the guest does not set; comments and quoted text count too\n"
        );
        refuse(
            workflow(&(step("echo ok") + &step(script) + &tail), ""),
            &reason,
            hidden,
        );
    }
    let (arm, both) = (
        "ubuntu-24.04-arm",
        step("echo ok") + &step(expression) + &step(nul),
    );
    // Job `c` is written before `b`, so a refusal naming `b` proves ID order, not file order. In `b`,
    // steps 2 and 3 are both refused, and the lower one is named.
    let jobs = |c_runner: &str, c_steps: &str| {
        let job = |id: &str, runner: &str, steps: &str| {
            format!("  {id}:\n    runs-on: {runner}\n    steps:\n{steps}")
        };
        workflow(&(step("echo ok") + &tail), "")
            + &job("c", c_runner, c_steps)
            + &job("b", arm, &both)
    };
    refuse(
        jobs(arm, &step(nul)),
        &unsupported("b", 2, "a ${{ }} expression"),
        "github.sha",
    );
    // `c`'s wrong runner outranks both its own refused script and `b`'s, which is earlier in ID order.
    let shape = "wsr run: the whole workflow file, not only the selected job, must have only unconfigured push and workflow_dispatch triggers";
    refuse(jobs("ubuntu-latest", &step(nul)), shape, "github.sha");
    refuse(
        workflow(
            &(step("echo ok") + &tail),
            "permissions: {contents: read}\n",
        ),
        "; permissions other than {} are refused",
        "--literal-plan",
    );
}

// D-036 step 6 deletes this test with the command list. Its "another job's variable" case then
// becomes a run test: a clean `a` beside a dirty `b` reaches guest setup instead of the list.
#[test]
fn command_list_refusals_name_the_step_without_its_text_and_touch_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flow.yml");
    let refuse = |yaml: &str, job: &str, reason: &str, hidden: &str| {
        fs::write(&file, yaml).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .arg("run")
            .arg(&file)
            .args(["--job", job])
            .env("HOME", dir.path())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(stderr.contains(reason), "{output:?}");
        assert!(!stderr.contains(hidden), "{output:?}");
        assert!(!dir.path().join("Library").exists(), "{output:?}");
    };
    let workflow = |steps: &str| {
        format!(
            "on: push\ndefaults: {{run: {{shell: sh}}}}\njobs:\n  a:\n    runs-on: ubuntu-24.04-arm\n    steps:\n{steps}"
        )
    };
    let command = "wsr run: job 'a' step 2 uses an unsupported guest command; expected true, false, exit N, export -p, sleep N, echo TEXT, cat /etc/os-release, uname -m, id -u, id -un, ls --version or getconf GNU_LIBC_VERSION";
    let (ok, private) = ("      - run: echo ok\n", "      - run: ls private\n");
    refuse(
        &workflow(&format!("{ok}{private}")),
        "a",
        command,
        "private",
    );
    // Another job's variable does not veto the selection: `a` reaches the command list.
    let other = "  b:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - run: echo $GITHUB_SHA\n";
    refuse(
        &(workflow(&format!("{ok}{private}")) + other),
        "a",
        command,
        "GITHUB_",
    );
    // The scan names step 2 though step 1 is unsupported.
    let steps = format!("{private}      - run: echo $RUNNER_OS\n{private}");
    refuse(&workflow(&steps), "a", "step 2 names RUNNER_", "RUNNER_OS");
    let smoke = include_str!("../../../tools/guest-smoke/workflow.yml");
    refuse(smoke, "passing", "unsupported guest command", "kept");
    // Exactly eight steps pass the count, so only the script stops the job.
    for script in [
        "echo private; true",
        "true\nprivate",
        "echo $(private)",
        "echo \"$(private)\"",
        "exit 256",
    ] {
        let steps = format!(
            "{}      - run: echo \"Build done!\"\n      - run: {script:?}\n",
            ok.repeat(6)
        );
        refuse(
            &workflow(&steps),
            "a",
            "step 8 uses an unsupported guest command",
            "private",
        );
    }
}

#[test]
fn guest_refuses_decoded_scripts_over_one_mebibyte_and_admits_the_exact_limit() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flow.yml");
    // Plain one-line scalars: the decoded script is exactly the text after `run: `. The last step is
    // always refused by the variable scan, so a lost size check stops there and never reaches the guest.
    let last = "echo $CI";
    let run = |total: usize| {
        let yaml = format!(
            "on: push\ndefaults: {{run: {{shell: sh}}}}\njobs:\n  a:\n    runs-on: ubuntu-24.04-arm\n    steps:\n      - run: echo {}\n      - run: {last}\n",
            "a".repeat(total - last.len() - "echo ".len())
        );
        fs::write(&file, yaml).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .arg("run")
            .arg(&file)
            .args(["--job", "a"])
            .env("HOME", dir.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        // Refused before the host check, so no guest cache and no download.
        assert!(!dir.path().join("Library").exists(), "{output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let limit = wsr_sandbox::MAX_JOB_SCRIPT_BYTES;
    // The size message, not the scan's, proves the size check runs first.
    let stderr = run(limit + 1);
    assert!(
        stderr.contains(&format!(
            "wsr run: job 'a' decoded scripts total {} bytes; at most {limit} bytes are allowed",
            limit + 1
        )),
        "{stderr}"
    );
    let stderr = run(limit);
    assert!(
        stderr.contains("wsr run: job 'a' step 2 names CI, which the guest does not set"),
        "{stderr}"
    );
    assert!(!stderr.contains("bytes are allowed"), "{stderr}");
    assert!(!stderr.contains("$CI"), "{stderr}");
}

#[test]
fn dry_run_layers_group_jobs_by_longest_dependency_path() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  deploy:
    needs: [base, test, test]
    if: 'false'
    runs-on: ubuntu-latest
    steps: [{run: 'touch marker'}]
  base: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  lint: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  test: {needs: base, runs-on: ubuntu-latest, steps: [{run: echo}]}
"#,
    )
    .unwrap();
    for (filter, extra) in [
        (&[][..], "lint: needs []\n"),
        (&["--job", "deploy"][..], ""),
    ] {
        let mut args = vec!["run", "flow.yml", "--dry-run", "--layers"];
        args.extend_from_slice(filter);
        let output = invoke(&args, dir.path());
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLayer 1:\nbase: needs []\n{extra}Layer 2:\ntest: needs [base]\nLayer 3:\ndeploy: needs [base, test, test] (unevaluated: condition)\n"
            )
        );
    }
    assert!(!dir.path().join("marker").exists());
    let output = invoke(&["run", "flow.yml", "--layers"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn max_parallel_assigns_fifo_rounds_across_depths() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  a: {runs-on: ubuntu-latest, steps: [{run: 'touch marker'}]}
  b: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  c: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  d: {needs: a, runs-on: ubuntu-latest, steps: [{run: echo}]}
  e: {needs: d, runs-on: ubuntu-latest, steps: [{run: echo}]}
  f: {needs: [b, c], runs-on: ubuntu-latest, steps: [{run: echo}]}
"#,
    )
    .unwrap();
    let max = usize::MAX.to_string();
    for (n, extra, expected) in [
        (
            "2",
            &[][..],
            "Round 1:\na\nb\nRound 2:\nc\nd\nRound 3:\nf\ne\n",
        ),
        (
            "1",
            &[],
            "Round 1:\na\nRound 2:\nb\nRound 3:\nc\nRound 4:\nd\nRound 5:\nf\nRound 6:\ne\n",
        ),
        (
            &max,
            &[],
            "Round 1:\na\nb\nc\nRound 2:\nd\nf\nRound 3:\ne\n",
        ),
        (
            "1",
            &["--job", "e"],
            "Round 1:\na\nRound 2:\nd\nRound 3:\ne\n",
        ),
    ] {
        let mut args = vec![
            "run",
            "flow.yml",
            "--dry-run",
            "--layers",
            "--max-parallel",
            n,
        ];
        args.extend_from_slice(extra);
        args.push("--longest-chain");
        let output = invoke(&args, dir.path());
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty());
        let text = String::from_utf8(output.stdout).unwrap();
        let header = format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nBounded rounds: at most {n} jobs per round in FIFO release order, assuming equal job durations; not a timing, capacity or execution guarantee\n"
        );
        let rows: String = text
            .strip_prefix(&header)
            .unwrap_or_else(|| panic!("{text}"))
            .lines()
            .map(|line| line.split(':').next().unwrap())
            .filter(|row| !row.starts_with("Longest"))
            .map(|row| format!("{row}{}\n", if row.starts_with("Round") { ":" } else { "" }))
            .collect();
        assert_eq!(rows, expected, "{n} {extra:?}");
        assert!(
            text.ends_with("Longest chain by job count: a -> d -> e\n"),
            "{text}"
        );
    }
    assert!(!dir.path().join("marker").exists());
    for (args, message) in [
        (&["--dry-run", "--layers", "--max-parallel", "0"][..], "0"),
        (&["--dry-run", "--layers", "--max-parallel", "-1"], "-1"),
        (&["--dry-run", "--layers", "--max-parallel", "two"], "two"),
        (&["--dry-run", "--max-parallel", "2"], "--layers"),
        (&["--layers", "--max-parallel", "2"], "--dry-run"),
        (&["--max-parallel", "2"], "--layers"),
    ] {
        let output = invoke(&[&["run", "flow.yml"][..], args].concat(), dir.path());
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{output:?}"
        );
    }
}

const LINUX_CHECK_HEADER: &str = "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLinux runner check: static labels only (ubuntu-latest, ubuntu-24.04, ubuntu-22.04); no CPU, image, VM or execution guarantee\n";

#[test]
fn dry_run_check_linux_accepts_recognized_labels_for_selected_job_and_needs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  deploy: {needs: [base, test], runs-on: ubuntu-22.04, steps: [{run: 'touch marker'}]}
  base: {runs-on: ubuntu-latest, steps: [{run: 'touch marker'}]}
  test: {needs: base, runs-on: ubuntu-24.04, steps: [{run: 'touch marker'}]}
  mac: {runs-on: macos-latest, steps: [{run: 'touch marker'}]}
"#,
    )
    .unwrap();
    let output = invoke(
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--job",
            "deploy",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "{LINUX_CHECK_HEADER}base: needs []\ntest: needs [base]\ndeploy: needs [base, test]\n"
        )
    );
    // Without the flag, existing behavior is unchanged even for non-Linux jobs.
    let output = invoke(&["run", "flow.yml", "--dry-run"], dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!String::from_utf8(output.stdout).unwrap().contains("Linux"));
    assert!(!dir.path().join("marker").exists());
}

#[test]
fn dry_run_check_linux_rejects_unsupported_runners_per_job_before_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("runs-on: macos-latest", "requests macOS"),
        ("runs-on: windows-2022", "requests Windows"),
        ("runs-on: windowsill", "uses an unrecognized runner label"),
        ("runs-on: macosxcustom", "uses an unrecognized runner label"),
        (
            "runs-on: {labels: ubuntu-latest}",
            "uses a runner label mapping",
        ),
        ("runs-on: self-hosted", "uses an unrecognized runner label"),
        (
            "runs-on: Ubuntu-Latest",
            "uses an unrecognized runner label",
        ),
        ("runs-on: [ubuntu-latest]", "uses a runner label list"),
        ("runs-on: {group: linux}", "uses a runner group selector"),
        (
            "runs-on: '${{ matrix.os }}'",
            "uses a dynamic runner selector",
        ),
        (
            "runs-on: ['${{ inputs.os }}']",
            "uses a dynamic runner selector",
        ),
        (
            "uses: ./.github/workflows/other.yml",
            "is a reusable workflow call",
        ),
    ];
    for (runner, reason) in cases {
        let steps = if runner.starts_with("uses") {
            ""
        } else {
            "    steps: [{run: echo}]\n"
        };
        fs::write(
            dir.path().join("flow.yml"),
            format!(
                "on: push\njobs:\n  base:\n    {runner}\n{steps}  ok: {{needs: base, runs-on: ubuntu-latest, steps: [{{run: echo}}]}}\n"
            ),
        )
        .unwrap();
        let output = invoke(
            &[
                "run",
                "flow.yml",
                "--dry-run",
                "--check-linux",
                "--job",
                "ok",
            ],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{runner}: {output:?}");
        assert!(output.stdout.is_empty(), "{runner}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!(
                "error: wsr run: flow.yml: job 'base' {reason}; --check-linux recognizes only runs-on: ubuntu-latest, ubuntu-24.04 or ubuntu-22.04\n"
            ),
            "{runner}"
        );
        assert!(!stderr.contains("${{"), "{runner}");
    }
}

#[test]
fn dry_run_check_linux_ignores_unselected_jobs_but_validates_whole_workflow() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  ok: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n  mac: {runs-on: macos-latest, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let output = invoke(
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--job",
            "ok",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{LINUX_CHECK_HEADER}ok: needs []\n")
    );
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--check-linux"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    fs::write(
        dir.path().join("bad.yml"),
        "on: push\njobs:\n  ok: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n  other: {needs: missing, runs-on: ubuntu-latest, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let output = invoke(
        &[
            "run",
            "bad.yml",
            "--dry-run",
            "--check-linux",
            "--job",
            "ok",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("wsr run: bad.yml: jobs.other.needs: unknown job 'missing'")
    );
}

#[test]
fn check_linux_requires_dry_run() {
    let dir = tempfile::tempdir().unwrap();
    let output = invoke(&["run", "flow.yml", "--check-linux"], dir.path());
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn check_linux_with_explicit_guest_arch_matches_only_that_arch() {
    let dir = tempfile::tempdir().unwrap();
    let x64 = "error: wsr run: flow.yml: job 'base' {}; --check-linux --linux-arch x64 recognizes only runs-on: ubuntu-latest, ubuntu-24.04 or ubuntu-22.04\n";
    let arm = "error: wsr run: flow.yml: job 'base' {}; --check-linux --linux-arch arm64 recognizes only runs-on: ubuntu-24.04-arm or ubuntu-22.04-arm\n";
    let ok = |arch: &str| {
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLinux runner check: static {arch} labels only ({}); target architecture declared by --linux-arch, not detected; no CPU, image, VM, emulation or execution guarantee\nbase: needs []\nok: needs [base]\n",
            if arch == "x64" {
                "ubuntu-latest, ubuntu-24.04, ubuntu-22.04"
            } else {
                "ubuntu-24.04-arm, ubuntu-22.04-arm"
            }
        )
    };
    let cases = [
        ("x64", "ubuntu-latest", None),
        ("x64", "ubuntu-22.04", None),
        ("x64", "ubuntu-24.04-arm", Some("requests arm64 Linux")),
        ("x64", "ubuntu-22.04-arm", Some("requests arm64 Linux")),
        ("x64", "macos-latest", Some("requests macOS")),
        ("arm64", "ubuntu-24.04-arm", None),
        ("arm64", "ubuntu-22.04-arm", None),
        ("arm64", "ubuntu-latest", Some("requests x64 Linux")),
        ("arm64", "ubuntu-24.04", Some("requests x64 Linux")),
        ("arm64", "ubuntu-22.04", Some("requests x64 Linux")),
        (
            "arm64",
            "Ubuntu-24.04-Arm",
            Some("uses an unrecognized runner label"),
        ),
        (
            "arm64",
            "ubuntu-latest-arm",
            Some("uses an unrecognized runner label"),
        ),
        ("arm64", "windows-11-arm", Some("requests Windows")),
        (
            "arm64",
            "[ubuntu-24.04-arm]",
            Some("uses a runner label list"),
        ),
        (
            "arm64",
            "'${{ inputs.os }}'",
            Some("uses a dynamic runner selector"),
        ),
    ];
    for (arch, runner, reason) in cases {
        fs::write(
            dir.path().join("flow.yml"),
            format!("on: push\njobs:\n  base: {{runs-on: {runner}, steps: [{{run: 'touch marker'}}]}}\n  ok: {{needs: base, runs-on: {}, steps: [{{run: 'touch marker'}}]}}\n  other: {{runs-on: macos-latest, steps: [{{run: echo}}]}}\n", if arch == "x64" { "ubuntu-24.04" } else { "ubuntu-24.04-arm" }),
        )
        .unwrap();
        let args = [
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--linux-arch",
            arch,
            "--job",
            "ok",
        ];
        let output = invoke(&args, dir.path());
        let stderr = String::from_utf8(output.stderr).unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        match reason {
            None => {
                assert_eq!(output.status.code(), Some(0), "{runner}: {stderr}");
                assert_eq!(stdout, ok(arch), "{runner}");
                assert!(stderr.is_empty());
            }
            Some(reason) => {
                assert_eq!(output.status.code(), Some(1), "{arch} {runner}");
                assert!(stdout.is_empty(), "{runner}");
                let template = if arch == "x64" { x64 } else { arm };
                assert_eq!(stderr, template.replace("{}", reason), "{arch} {runner}");
                assert!(!stderr.contains("${{"));
            }
        }
        assert!(!dir.path().join("marker").exists());
    }
    // Without --linux-arch, arm labels keep the existing refusal and text.
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  ok: {runs-on: ubuntu-24.04-arm, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let output = invoke(
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--job",
            "ok",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: wsr run: flow.yml: job 'ok' uses an unrecognized runner label; --check-linux recognizes only runs-on: ubuntu-latest, ubuntu-24.04 or ubuntu-22.04\n"
    );
    // Usage errors: prerequisites and invalid values exit 2 before any file access.
    for args in [
        &["run", "flow.yml", "--dry-run", "--linux-arch", "x64"][..],
        &["run", "flow.yml", "--check-linux", "--linux-arch", "arm64"],
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--linux-arch",
            "aarch64",
        ],
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--linux-arch",
            "ARM64",
        ],
        &[
            "run",
            "flow.yml",
            "--dry-run",
            "--check-linux",
            "--linux-arch",
        ],
    ] {
        let output = invoke(args, dir.path());
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn repeated_job_selects_a_validated_union_before_linux_checks() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  base: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  build: {needs: base, runs-on: ubuntu-latest, steps: [{run: echo}]}
  lint: {needs: base, runs-on: ubuntu-latest, steps: [{run: echo}]}
  mac: {runs-on: macos-latest, steps: [{run: echo}]}
"#,
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--layers",
        "--check-linux",
        "--job",
        "lint",
        "--job",
        "build",
        "--job",
    ];
    let check = |id| {
        let mut command = args.to_vec();
        command.push(id);
        invoke(&command, dir.path())
    };
    let output = check("lint");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "{LINUX_CHECK_HEADER}Layer 1:\nbase: needs []\nLayer 2:\nbuild: needs [base]\nlint: needs [base]\n"
        )
    );
    for (id, reason) in [
        ("missing", "unknown job 'missing'"),
        ("mac", "job 'mac' requests macOS"),
    ] {
        let output = check(id);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
    }
}

const PIN_LINE: &str = "Action pin check: direct remote step and call refs use 40-hex commit SHAs; local ./ and docker:// refs skipped; nothing fetched, resolved or trusted\n";
const SHA: &str = "0123456789abcdef0123456789ABCDEF01234567";

#[test]
fn dry_run_check_action_pins_accepts_shas_for_selected_job_and_needs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        format!(
            "on: push\njobs:\n  base:\n    runs-on: ubuntu-latest\n    steps: [{{uses: actions/checkout@{SHA}}}, {{uses: ./local}}, {{uses: docker://alpine:3}}, {{run: echo}}]\n  call: {{needs: base, uses: o/r/.github/workflows/w.yml@{SHA}}}\n  local: {{needs: call, uses: ./.github/workflows/w.yml}}\n  loose: {{runs-on: ubuntu-latest, steps: [{{uses: actions/checkout@v4}}]}}\n"
        ),
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--check-action-pins",
        "--job",
        "local",
    ];
    let output = invoke(&args, dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout,
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n{PIN_LINE}base: needs []\ncall: needs [base] (unevaluated: call)\nlocal: needs [call] (unevaluated: call)\n"
        )
    );
    // Unselected jobs are not checked; without --job the loose job fails.
    let output = invoke(&args[..4], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    // Without the flag, the default preview is unchanged.
    let output = invoke(&args[..3], dir.path());
    assert_eq!(output.status.code(), Some(0));
    assert!(!String::from_utf8(output.stdout).unwrap().contains("pin"));
}

#[test]
fn dry_run_check_action_pins_rejects_unpinned_refs_without_echoing_them() {
    let dir = tempfile::tempdir().unwrap();
    let short = &SHA[..39];
    let cases = [
        format!("steps: [{{run: echo}}, {{uses: 'o/r@{short}'}}]"),
        format!("steps: [{{uses: 'o/r@{short}g'}}]"),
        "steps: [{uses: 'o/r@v4-secret'}]".to_owned(),
        format!("uses: 'o/r/w.yml@{SHA}@x'"),
        "uses: 'o/r/w.yml@main-secret'".to_owned(),
    ];
    let places = ["step 2", "step 1", "step 1", "call", "call"];
    for (body, place) in cases.iter().zip(places) {
        let runner = if body.starts_with("steps") {
            "runs-on: ubuntu-latest, "
        } else {
            ""
        };
        fs::write(
            dir.path().join("flow.yml"),
            format!("on: push\njobs:\n  build: {{{runner}{body}}}\n"),
        )
        .unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--check-action-pins"],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{body}: {output:?}");
        assert!(output.stdout.is_empty(), "{body}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!(
                "error: wsr run: flow.yml: job 'build' {place} uses a remote ref that is not a 40-character hexadecimal commit SHA; --check-action-pins does not resolve tags or branches\n"
            ),
            "{body}"
        );
        assert!(
            !stderr.contains("secret") && !stderr.contains("o/r"),
            "{body}"
        );
    }
    let output = invoke(&["run", "flow.yml", "--check-action-pins"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

const DOCKER_LINE: &str = "Docker pin check: direct docker:// step refs use @sha256: plus 64 lowercase hex digits; image names, existence and trust not checked; nothing pulled\n";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn dry_run_check_docker_pins_accepts_digests_for_selected_job_and_needs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        format!(
            "on: push\njobs:\n  base: {{runs-on: ubuntu-latest, steps: [{{uses: 'docker://alpine@sha256:{DIGEST}'}}, {{uses: o/r@v4}}, {{uses: ./local}}, {{run: echo}}]}}\n  top: {{needs: base, runs-on: ubuntu-latest, steps: [{{run: echo}}]}}\n  tagged: {{runs-on: ubuntu-latest, steps: [{{uses: 'docker://alpine:3'}}]}}\n"
        ),
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--check-docker-pins",
        "--job",
        "top",
    ];
    let output = invoke(&args, dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n{DOCKER_LINE}base: needs []\ntop: needs [base]\n"
        )
    );
    // Unselected jobs are not checked; without --job the tagged image fails.
    let output = invoke(&args[..4], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    // Without the flag, the default preview is unchanged.
    let output = invoke(&args[..3], dir.path());
    assert_eq!(output.status.code(), Some(0));
    assert!(!String::from_utf8(output.stdout).unwrap().contains("Docker"));
}

#[test]
fn dry_run_check_docker_pins_rejects_unpinned_images_without_echoing_them() {
    let dir = tempfile::tempdir().unwrap();
    let upper = DIGEST.to_ascii_uppercase();
    let short = &DIGEST[..63];
    let cases = [
        "docker://secret:3".to_owned(),
        format!("docker://@sha256:{DIGEST}"),
        format!("docker://secret@sha256:{upper}"),
        format!("docker://secret@sha256:{short}"),
        format!("docker://secret@sha256:{DIGEST}0"),
        format!("docker://secret@x@sha256:{DIGEST}"),
        format!("docker://secret@sha512:{DIGEST}"),
    ];
    for reference in &cases {
        fs::write(
            dir.path().join("flow.yml"),
            format!(
                "on: push\njobs:\n  build: {{runs-on: ubuntu-latest, steps: [{{run: echo}}, {{uses: '{reference}'}}]}}\n"
            ),
        )
        .unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--check-docker-pins"],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{reference}: {output:?}");
        assert!(output.stdout.is_empty(), "{reference}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            "error: wsr run: flow.yml: job 'build' step 2 uses a docker:// image without a static @sha256: digest of 64 lowercase hexadecimal digits; --check-docker-pins does not resolve tags or verify images\n",
            "{reference}"
        );
        assert!(!stderr.contains("secret"), "{reference}");
    }
    // Inspection refuses dynamic references before the check, still without echoing them.
    fs::write(
        dir.path().join("flow.yml"),
        format!("on: push\njobs:\n  build: {{runs-on: ubuntu-latest, steps: [{{uses: 'docker://${{{{ env.secret }}}}@sha256:{DIGEST}'}}]}}\n"),
    )
    .unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--check-docker-pins"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: wsr run: flow.yml: jobs.build.steps[1].uses: cannot validate reference\n"
    );
    let output = invoke(&["run", "flow.yml", "--check-docker-pins"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

const SHELL_LINE: &str = "Shell check: run steps declare static sh or bash by step, job or workflow defaults; no platform default assumed; shell availability and behavior not checked; nothing runs\n";

#[test]
fn dry_run_check_shells_accepts_static_sh_or_bash_for_selected_job_and_needs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\ndefaults: {run: {shell: sh}}\njobs:\n  base: {runs-on: ubuntu-latest, steps: [{run: echo}, {run: echo, shell: BASH}]}\n  top: {needs: base, runs-on: ubuntu-latest, defaults: {run: {shell: bash}}, steps: [{run: echo}]}\n  other: {runs-on: ubuntu-latest, steps: [{uses: o/r@v4}]}\n",
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--check-shells",
        "--job",
        "top",
    ];
    let output = invoke(&args, dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n{SHELL_LINE}base: needs []\ntop: needs [base]\n"
        )
    );
    // Unselected jobs are not checked; without --job the uses step fails.
    let output = invoke(&args[..4], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    // Without the flag, the default preview is unchanged.
    let output = invoke(&args[..3], dir.path());
    assert_eq!(output.status.code(), Some(0));
    assert!(!String::from_utf8(output.stdout).unwrap().contains("Shell"));
    let output = invoke(&["run", "flow.yml", "--check-shells"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn dry_run_check_shells_rejects_other_steps_per_job_without_echoing_them() {
    let dir = tempfile::tempdir().unwrap();
    for (job, reason) in [
        ("steps: [{run: echo}]", "step 1 declares no shell"),
        (
            "steps: [{run: echo, shell: bash}, {run: echo, shell: 'private {0}'}]",
            "step 2 declares a custom shell",
        ),
        (
            "defaults: {run: {shell: '${{ matrix.private }}'}}, steps: [{run: echo}]",
            "step 1 declares an unevaluated shell",
        ),
        (
            "steps: [{run: echo, shell: pwsh}]",
            "step 1 declares a shell other than sh or bash",
        ),
        (
            "steps: [{run: echo, shell: sh}, {uses: private/action@v1}]",
            "step 2 is not a run step",
        ),
    ] {
        fs::write(
            dir.path().join("flow.yml"),
            format!("on: push\njobs:\n  build: {{runs-on: ubuntu-latest, {job}}}\n"),
        )
        .unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--check-shells"],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{job}: {output:?}");
        assert!(output.stdout.is_empty(), "{job}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!(
                "error: wsr run: flow.yml: job 'build' {reason}; --check-shells accepts only run steps with a static sh or bash shell\n"
            ),
            "{job}"
        );
        assert!(
            !stderr.contains("private") && !stderr.contains("{0}"),
            "{job}"
        );
    }
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  call: {uses: ./.github/workflows/private.yml}\n",
    )
    .unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--check-shells"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: wsr run: flow.yml: job 'call' is a reusable workflow call; --check-shells accepts only run steps with a static sh or bash shell\n"
    );
}

const GRAPH_LINE: &str = "Static graph check: previewed jobs declare no job or step conditions, matrices, dynamic strategies or reusable calls; graph shape only, not execution readiness; expressions and scripts not validated; nothing runs\n";
const GRAPH_RULE: &str = "--check-static-graph requires no job or step conditions, matrices, dynamic strategies or reusable workflow calls";

#[test]
fn dry_run_check_static_graph_accepts_plain_selected_job_and_needs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  base: {runs-on: ubuntu-latest, strategy: {fail-fast: false}, steps: [{run: echo}]}\n  top: {needs: base, runs-on: ubuntu-latest, steps: [{run: echo}]}\n  other: {if: 'false', runs-on: ubuntu-latest, steps: [{run: echo}]}\n",
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--check-static-graph",
        "--job",
        "top",
    ];
    let output = invoke(&args, dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n{GRAPH_LINE}base: needs []\ntop: needs [base]\n"
        )
    );
    // Unselected jobs are not checked; without --job the conditional job fails.
    let output = invoke(&args[..4], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    // Without the flag, the default preview is unchanged.
    let output = invoke(&args[..3], dir.path());
    assert_eq!(output.status.code(), Some(0));
    assert!(
        !String::from_utf8(output.stdout)
            .unwrap()
            .contains("graph check")
    );
    let output = invoke(&["run", "flow.yml", "--check-static-graph"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn dry_run_check_static_graph_rejects_unresolved_jobs_and_prerequisites_without_echoing_them() {
    let dir = tempfile::tempdir().unwrap();
    for (job, reason) in [
        ("if: '${{ private }}', steps: [{run: echo}]", "condition"),
        (
            "steps: [{run: echo}, {if: 'private', run: echo}]",
            "step condition",
        ),
        (
            "strategy: '${{ fromJSON(private) }}', steps: [{run: echo}]",
            "strategy",
        ),
        (
            "strategy: {matrix: {private: [one, two]}}, steps: [{run: echo}]",
            "matrix",
        ),
        (
            "if: 'private', strategy: {matrix: {private: [one]}}, steps: [{run: echo}]",
            "condition, matrix",
        ),
    ] {
        // The unresolved job is a prerequisite of the selected one.
        fs::write(
            dir.path().join("flow.yml"),
            format!(
                "on: push\njobs:\n  build: {{runs-on: ubuntu-latest, {job}}}\n  top: {{needs: build, runs-on: ubuntu-latest, steps: [{{run: echo}}]}}\n"
            ),
        )
        .unwrap();
        let output = invoke(
            &[
                "run",
                "flow.yml",
                "--dry-run",
                "--check-static-graph",
                "--job",
                "top",
            ],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{job}: {output:?}");
        assert!(output.stdout.is_empty(), "{job}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            format!(
                "error: wsr run: flow.yml: job 'build' has unevaluated {reason}; {GRAPH_RULE}\n"
            ),
            "{job}"
        );
        assert!(!stderr.contains("private"), "{job}");
    }
    fs::write(
        dir.path().join("flow.yml"),
        "on: push\njobs:\n  call: {uses: ./.github/workflows/private.yml}\n",
    )
    .unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--check-static-graph"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("error: wsr run: flow.yml: job 'call' has unevaluated call; {GRAPH_RULE}\n")
    );
}

#[test]
fn dry_run_hides_malformed_uses_references() {
    let dir = tempfile::tempdir().unwrap();
    for (body, route) in [
        (
            "runs-on: ubuntu-latest, steps: [{uses: o/r@private@bad}]",
            "jobs.a.steps[1].uses",
        ),
        ("uses: o/r/private.yml", "jobs.a.uses"),
    ] {
        fs::write(
            dir.path().join("flow.yml"),
            format!("on: push\njobs:\n  a: {{{body}}}\n"),
        )
        .unwrap();
        for flag in ["--check-action-pins", "--check-shells"] {
            let output = invoke(&["run", "flow.yml", "--dry-run", flag], dir.path());
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("error: wsr run: flow.yml: {route}: cannot validate reference\n")
            );
        }
    }
}

#[test]
fn longest_chain_follows_dependencies_in_the_selected_preview() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  a: {runs-on: ubuntu-latest, steps: [{run: echo}]}
  b: {needs: a, runs-on: ubuntu-latest, steps: [{run: echo}]}
  c: {needs: a, runs-on: ubuntu-latest, steps: [{run: echo}]}
  d: {needs: [a, c, b, b], runs-on: ubuntu-latest, steps: [{run: echo}]}
"#,
    )
    .unwrap();
    for (id, expected) in [("d", "a -> c -> d"), ("b", "a -> b"), ("a", "a")] {
        let output = invoke(
            &[
                "run",
                "flow.yml",
                "--dry-run",
                "--layers",
                "--longest-chain",
                "--job",
                id,
            ],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("Layer 1:\na: needs []"));
        assert!(
            text.ends_with(&format!("Longest chain by job count: {expected}\n")),
            "{text}"
        );
    }
    let output = invoke(&["run", "flow.yml", "--longest-chain"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn dry_run_steps_show_only_selected_kinds_in_declared_order() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: private-name
        run: echo private-script
      - uses: private-org/action@v1
        with: { key: private-input }
      - if: github.ref == 'private-condition'
        run: echo ${{ github.sha }}
  deploy:
    needs: build
    uses: ./.github/workflows/private-call.yml
  other:
    runs-on: ubuntu-latest
    steps:
      - run: echo other
"#,
    )
    .unwrap();
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--job",
        "deploy",
        "--layers",
        "--steps",
    ];
    let output = invoke(&args, dir.path());
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("  1. run\n  2. uses\n  3. run (expression unevaluated) (condition unevaluated)\nLayer 2:"), "{text}");
    assert!(text.ends_with("  workflow call (unresolved)\n"));
    assert!(!text.contains("private-") && !text.contains("github.") && !text.contains("other"));
    assert!(output.stderr.is_empty());
    let plain = invoke(&args[..6], dir.path());
    assert!(plain.status.success());
    assert!(
        !String::from_utf8(plain.stdout)
            .unwrap()
            .contains("  1. run")
    );
}

#[test]
fn steps_show_declared_shell_and_origin_without_echoing_custom_text() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
defaults: {run: {shell: sh}}
jobs:
  a:
    runs-on: ubuntu-latest
    defaults: {run: {working-directory: dir}}
    steps:
      - run: echo
      - {run: echo, shell: 'private-perl {0}'}
      - uses: ./local
  b:
    runs-on: ubuntu-latest
    defaults: {run: {shell: bash}}
    steps:
      - run: echo
      - {run: echo, shell: python}
      - {run: echo, shell: 'PwSh  '}
  c:
    runs-on: ubuntu-latest
    defaults: {run: {shell: '${{ matrix.private }}'}}
    steps:
      - run: echo
"#,
    )
    .unwrap();
    let output = invoke(&["run", "flow.yml", "--dry-run", "--steps"], dir.path());
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains(
            "a: needs []\n  1. run (shell sh from workflow defaults)\n  2. run (shell custom from step)\n  3. uses\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "b: needs []\n  1. run (shell bash from job defaults)\n  2. run (shell python from step)\n  3. run (shell pwsh from step)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("c: needs []\n  1. run (shell unevaluated from job defaults)\n"),
        "{text}"
    );
    assert!(!text.contains("private") && !text.contains("${{") && !text.contains("{0}"));
    assert!(output.stderr.is_empty());
}

#[test]
fn steps_requires_dry_run() {
    let dir = tempfile::tempdir().unwrap();
    let output = invoke(&["run", "flow.yml", "--steps"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

#[test]
fn timeouts_list_declared_values_for_selected_jobs_without_echoing_expressions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        r#"on: push
jobs:
  a:
    runs-on: ubuntu-latest
    timeout-minutes: 5
    cancel-timeout-minutes: ${{ inputs.private }}
    steps:
      - run: echo
      - {run: echo, timeout-minutes: 1.5}
      - {uses: ./local, timeout-minutes: '${{ matrix.private }}'}
  b:
    needs: a
    runs-on: ubuntu-latest
    steps:
      - run: echo
  omitted:
    runs-on: ubuntu-latest
    timeout-minutes: 99
    steps:
      - run: echo
"#,
    )
    .unwrap();
    let args = ["run", "flow.yml", "--dry-run", "--job", "b"];
    let plain = invoke(&args, dir.path());
    assert!(plain.status.success(), "{plain:?}");
    let header = "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n";
    assert_eq!(
        String::from_utf8(plain.stdout).unwrap(),
        format!("{header}a: needs []\nb: needs [a]\n")
    );

    let timeouts = "  job timeout-minutes: 5\n  job cancel-timeout-minutes: unevaluated\n  step 2 timeout-minutes: 1.5\n  step 3 timeout-minutes: unevaluated\n";
    let output = invoke(&[&args[..], &["--timeouts"]].concat(), dir.path());
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        text,
        format!(
            "{header}Timeouts: declared values only; no defaults inferred; nothing enforced\na: needs []\n{timeouts}b: needs [a]\n  no declared timeouts\n"
        )
    );

    let output = invoke(
        &[&args[..], &["--timeouts", "--steps"]].concat(),
        dir.path(),
    );
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains(&format!(
            "a: needs []\n  1. run\n  2. run\n  3. uses\n{timeouts}b: needs [a]\n  1. run\n  no declared timeouts\n"
        )),
        "{text}"
    );
    assert!(!text.contains("private") && !text.contains("${{") && !text.contains("99"));
    assert!(output.stderr.is_empty());
}

#[test]
fn timeouts_requires_dry_run() {
    let dir = tempfile::tempdir().unwrap();
    let output = invoke(&["run", "flow.yml", "--timeouts"], dir.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--dry-run"));
}

fn write_workflow(root: &Path, name: &str) {
    let workflows = root.join(".github/workflows");
    let path = workflows.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "not: [valid\n").unwrap();
}

#[test]
fn list_prints_sorted_direct_workflow_files_without_reading_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in [
        "b.yml",
        "a.yaml",
        "c.YML",
        "notes.txt",
        "yml",
        "nested/d.yml",
    ] {
        write_workflow(root, name);
    }
    fs::create_dir(root.join(".github/workflows/dir.yml")).unwrap();
    fs::write(root.join("root.yml"), "x").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.yaml", root.join(".github/workflows/link.yml")).unwrap();
    let mut before = BTreeMap::new();
    snapshot(root, root, &mut before);
    let output = invoke(&["list"], root);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        ".github/workflows/a.yaml\n.github/workflows/b.yml\n"
    );
    let mut after = BTreeMap::new();
    snapshot(root, root, &mut after);
    assert_eq!(before, after);
}

#[test]
fn list_succeeds_empty_for_missing_or_empty_workflow_directories() {
    let dir = tempfile::tempdir().unwrap();
    for setup in [None, Some(".github"), Some(".github/workflows")] {
        if let Some(path) = setup {
            fs::create_dir_all(dir.path().join(path)).unwrap();
        }
        let output = invoke(&["list"], dir.path());
        assert_eq!(output.status.code(), Some(0), "{setup:?}: {output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}

#[test]
fn list_escapes_terminal_control_characters_in_names() {
    let dir = tempfile::tempdir().unwrap();
    write_workflow(dir.path(), "a\u{1b}[31m\u{202e}.yml");
    let output = invoke(&["list"], dir.path());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        ".github/workflows/a\\u{1b}[31m\\u{202e}.yml\n"
    );
}

#[test]
fn list_reports_non_directories_before_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join(".github")).unwrap();
    fs::write(root.join(".github/workflows"), "").unwrap();
    let output = invoke(&["list"], root);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"error: wsr list: .github/workflows: not a directory\n"
    );
}

#[cfg(unix)]
#[test]
fn list_does_not_follow_symlinked_workflow_directories() {
    for (link, target) in [(".github", "real"), (".github/workflows", "../real")] {
        let dir = tempfile::tempdir().unwrap();
        write_workflow(&dir.path().join("real"), "ci.yml");
        fs::create_dir_all(dir.path().join(".github")).unwrap();
        if link == ".github" {
            fs::remove_dir(dir.path().join(".github")).unwrap();
        }
        std::os::unix::fs::symlink(target, dir.path().join(link)).unwrap();
        let output = invoke(&["list"], dir.path());
        assert_eq!(output.status.code(), Some(1), "{link}: {output:?}");
        assert!(output.stdout.is_empty());
        let message = format!("error: wsr list: {link}: symbolic link not followed\n");
        assert_eq!(String::from_utf8_lossy(&output.stderr), message);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn list_rejects_non_utf8_workflow_names() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    write_workflow(dir.path(), "ok.yml");
    let name = std::ffi::OsStr::from_bytes(b"bad\xff.yml");
    fs::write(dir.path().join(".github/workflows").join(name), "").unwrap();
    let output = invoke(&["list"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: wsr list: .github/workflows: file name is not valid UTF-8: \"bad\\xFF.yml\"\n"
    );
}

/// The lines after `wsr.toml`; the execution line depends on whether this build embeds the VM helper.
fn status_tail() -> String {
    let execution = if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && wsr_sandbox::vm_helper().is_some()
    {
        "experimental; wsr run FILE --job ID runs one job in a VM"
    } else {
        "unavailable; needs an Apple silicon macOS build with the VM helper"
    };
    format!(
        "validation: none; workflow and config contents are not read, nothing is bootstrapped\n\
         execution: {execution}\n"
    )
}

#[test]
fn status_counts_list_candidates_and_config_presence_without_reading_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let output = invoke(&["status"], root);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "workflow candidates: 0 in .github/workflows\nwsr.toml: missing\n{}",
            status_tail()
        )
    );
    for name in ["b.yml", "a.yaml", "notes.txt", "nested/c.yml"] {
        write_workflow(root, name);
    }
    fs::write(root.join("wsr.toml"), "not = [valid toml\n").unwrap();
    let mut before = BTreeMap::new();
    snapshot(root, root, &mut before);
    let output = invoke(&["status"], root);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "workflow candidates: 2 in .github/workflows\nwsr.toml: present\n{}",
            status_tail()
        )
    );
    let mut after = BTreeMap::new();
    snapshot(root, root, &mut after);
    assert_eq!(before, after);
}

#[test]
fn status_rejects_nonregular_config_and_discovery_errors_before_stdout() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("wsr.toml")).unwrap();
    let output = invoke(&["status"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"error: wsr status: wsr.toml: not a regular file\n"
    );

    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(".github")).unwrap();
    fs::write(dir.path().join(".github/workflows"), "").unwrap();
    let output = invoke(&["status"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"error: wsr status: .github/workflows: not a directory\n"
    );
}

#[cfg(unix)]
#[test]
fn status_does_not_follow_symlinked_config_or_workflow_directories() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("real.toml"), "").unwrap();
    std::os::unix::fs::symlink("real.toml", dir.path().join("wsr.toml")).unwrap();
    let output = invoke(&["status"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"error: wsr status: wsr.toml: symbolic link not followed\n"
    );

    let dir = tempfile::tempdir().unwrap();
    write_workflow(&dir.path().join("real"), "ci.yml");
    std::os::unix::fs::symlink("real/.github", dir.path().join(".github")).unwrap();
    let output = invoke(&["status"], dir.path());
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"error: wsr status: .github: symbolic link not followed\n"
    );
}

const SOURCE_LINE: &str = "Source pin: workflow file bytes match the SHA-256 pin before parsing; referenced actions, calls and images are not covered; not proof of authorship, review or trust\n";
const SOURCE_RULE: &str = "--source-sha256 must be 64 lowercase hexadecimal characters";

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn dry_run_source_sha256_match_adds_scope_line_and_keeps_selection() {
    let dir = tempfile::tempdir().unwrap();
    let source = "on: push\njobs:\n  base: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n  top: {needs: base, runs-on: ubuntu-latest, steps: [{run: echo}]}\n  other: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n";
    fs::write(dir.path().join("flow.yml"), source).unwrap();
    let pin = sha256_hex(source.as_bytes());
    let args = [
        "run",
        "flow.yml",
        "--dry-run",
        "--source-sha256",
        &pin,
        "--job",
        "top",
    ];
    let output = invoke(&args, dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n{SOURCE_LINE}base: needs []\ntop: needs [base]\n"
        )
    );
    // Without the flag, the default preview is unchanged.
    let output = invoke(&args[..3], dir.path());
    assert_eq!(output.status.code(), Some(0));
    assert!(
        !String::from_utf8(output.stdout)
            .unwrap()
            .contains("Source pin")
    );
}

#[test]
fn dry_run_source_sha256_refuses_changed_bytes_before_parsing_without_echo() {
    let dir = tempfile::tempdir().unwrap();
    let source = "on: push\njobs:\n  a: {runs-on: ubuntu-latest, steps: [{run: echo}]}\n";
    let pin = sha256_hex(source.as_bytes());
    // A line-ending change alters the bytes; malformed YAML is refused before parsing.
    for changed in [
        source.replace('\n', "\r\n"),
        "private: [unclosed\n".to_owned(),
    ] {
        fs::write(dir.path().join("flow.yml"), &changed).unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--source-sha256", &pin],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr,
            "error: wsr run: flow.yml: SHA-256 of the workflow file does not match --source-sha256\n"
        );
        assert!(!stderr.contains(&pin) && !stderr.contains(&sha256_hex(changed.as_bytes())));
        assert!(!stderr.contains("private"));
    }
}

#[test]
fn source_sha256_rejects_invalid_pins_and_requires_dry_run_without_echo() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("flow.yml"), "on: push\njobs: {}\n").unwrap();
    for pin in [
        "A".repeat(64),
        "a".repeat(63),
        "a".repeat(65),
        format!("{}g", "a".repeat(63)),
        String::new(),
    ] {
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--source-sha256", &pin],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{pin}: {output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: {SOURCE_RULE}\n")
        );
    }
    let pin = "c0ffee".repeat(10) + "abcd";
    let output = invoke(&["run", "flow.yml", "--source-sha256", &pin], dir.path());
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("--dry-run") && !stderr.contains(&pin));
}

const LITERAL_RULE: &str = "--literal-plan accepts only unconfigured push and workflow_dispatch triggers (a scalar, a nonempty list without repeats or a nonempty mapping to null or {}) with ubuntu-24.04 jobs of one or more literal run steps whose shell is sh by step or exact workflow or job defaults.run.shell, optional needs, optional positive integer job timeout-minutes, optional literal workflow, job and step names, optional empty workflow and job permissions ({}, which grants nothing) and no other fields";

fn literal_workflow(run: &str) -> String {
    format!(
        "on: push\njobs:\n  only:\n    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: {run}\n"
    )
}

#[test]
fn dry_run_literal_plan_reports_shell_and_script_bytes_without_running_or_echoing() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("flow.yml"),
        literal_workflow("touch ran-marker"),
    )
    .unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--literal-plan"],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, script 16 bytes; private plan only, script not shown; nothing runs\nonly: needs []\n"
    );
    assert!(!dir.path().join("ran-marker").exists());
    // Without the flag, the default preview is unchanged.
    let output = invoke(&["run", "flow.yml", "--dry-run"], dir.path());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nonly: needs []\n"
    );
}

#[test]
fn dry_run_literal_plan_refuses_other_shapes_with_a_fixed_error() {
    let dir = tempfile::tempdir().unwrap();
    let base = literal_workflow("echo private-marker");
    let step = "      - shell: sh\n        run: echo private-marker\n";
    let refused = [
        base.replace("on: push", "on: [push, pull_request]"),
        base.replace("on: push", "on: pull_request"),
        base.replace("on: push\n", "on: push\nenv: {PRIVATE: private-marker}\n"),
        base.replace("on: push\n", "on: push\nrun-name: private-marker\n"),
        base.replace("  only:\n", "  only:\n    name: ${{ private-marker }}\n"),
        base.replace("    steps:\n", "    env: {A: private-marker}\n    steps:\n"),
        base.replace("ubuntu-24.04", "ubuntu-latest"),
        base.replace("shell: sh", "shell: bash"),
        base.replace(
            "      - shell: sh\n",
            "      - name: ${{ private-marker }}\n        shell: sh\n",
        ),
        base.replace(step, "      - run: echo private-marker\n"),
        base.clone() + "      - shell: bash\n        run: echo private-marker\n",
        base.clone()
            + "      - name: ${{ private-marker }}\n        shell: sh\n        run: echo x\n",
        base.clone()
            + "  other:\n    name: ${{ private-marker }}\n    runs-on: ubuntu-24.04\n    steps:\n"
            + step,
        base.clone() + "      - shell: sh\n        run: echo ${{ github.sha }} private-marker\n",
        base.clone() + "      - uses: ./private-marker\n",
        base.clone()
            + "  other:\n    runs-on: ubuntu-24.04\n    if: private-marker\n    steps:\n"
            + step,
        literal_workflow("echo ${{ github.sha }} private-marker"),
        literal_workflow("\"private-marker\\0\""),
    ];
    for source in refused {
        fs::write(dir.path().join("flow.yml"), &source).unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--literal-plan"],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        assert!(output.stdout.is_empty(), "{source}");
        // A fixed message: never the decode error or source text.
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: flow.yml: {LITERAL_RULE}\n"),
            "{source}"
        );
    }
    // Existing inspection runs first and keeps its own diagnostics.
    fs::write(dir.path().join("flow.yml"), literal_workflow("\"  \"")).unwrap();
    let output = invoke(
        &["run", "flow.yml", "--dry-run", "--literal-plan"],
        dir.path(),
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: wsr run: flow.yml: jobs.only.steps[1].run: expected a nonempty string\n"
    );
    let output = invoke(&["run", "flow.yml", "--literal-plan"], dir.path());
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
}

#[test]
fn dry_run_literal_plan_accepts_only_unconfigured_push_and_dispatch_triggers() {
    let dir = tempfile::tempdir().unwrap();
    let base = literal_workflow("touch ran-marker");
    let run = |on: &str| {
        let source = base.replace("on: push\n", &format!("{on}\n"));
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--literal-plan"],
            dir.path(),
        );
        assert!(!dir.path().join("ran-marker").exists());
        output
    };
    let scalar = run("on: push");
    assert_eq!(scalar.status.code(), Some(0), "{scalar:?}");
    assert!(
        std::str::from_utf8(&scalar.stdout)
            .unwrap()
            .contains("Literal plan: shell sh, script 16 bytes;")
    );
    let accepted = [
        "on: workflow_dispatch",
        "on: [push]",
        "on: [workflow_dispatch]",
        "on: [push, workflow_dispatch]",
        "on:\n  - workflow_dispatch\n  - push",
        "on: {push: }",
        "on: {push: {}}",
        "on: {workflow_dispatch: }",
        "on: {workflow_dispatch: {}}",
        "on: {push: , workflow_dispatch: }",
        "on:\n  workflow_dispatch: {}\n  push: null",
    ];
    for on in accepted {
        let output = run(on);
        assert_eq!(output.status.code(), Some(0), "{on}: {output:?}");
        assert!(output.stderr.is_empty(), "{on}");
        // The preview never names the triggers, so it matches the scalar output exactly.
        assert_eq!(output.stdout, scalar.stdout, "{on}");
    }
    let refused = [
        "on: {workflow_dispatch: {inputs: {private-marker: {type: string}}}}",
        "on: {push: {branches: [private-marker]}}",
        "on: {push: {branches: [private-marker]}, workflow_dispatch: }",
        "on: [push, workflow_dispatch, pull_request]",
        "on: {push: , pull_request: }",
        "on: workflow_call",
        "on: repository_dispatch",
    ];
    for on in refused {
        let output = run(on);
        assert_eq!(output.status.code(), Some(1), "{on}: {output:?}");
        assert!(output.stdout.is_empty(), "{on}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: flow.yml: {LITERAL_RULE}\n"),
            "{on}"
        );
    }
    // Ordinary inspection still runs first and keeps its own diagnostics.
    for on in ["on: []", "on: {}", "on: [push, push]", "on: {push: []}"] {
        let output = run(on);
        assert_eq!(output.status.code(), Some(1), "{on}: {output:?}");
        assert!(output.stdout.is_empty(), "{on}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stderr.contains(LITERAL_RULE), "{on}: {stderr}");
    }
}

#[test]
fn dry_run_literal_plan_accepts_only_empty_workflow_and_job_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let base = literal_workflow("touch ran-marker");
    let workflow = |value: &str| base.replace("jobs:", &format!("permissions: {value}\njobs:"));
    let job = |source: &str, value: &str| {
        source.replace(
            "    steps:",
            &format!("    permissions: {value}\n    steps:"),
        )
    };
    let other = "  other:\n    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: echo two\n";
    let run = |source: &str, extra: &[&str]| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        let mut args = vec!["run", "flow.yml", "--dry-run", "--literal-plan"];
        args.extend_from_slice(extra);
        let output = invoke(&args, dir.path());
        assert!(!dir.path().join("ran-marker").exists());
        output
    };
    let plain = run(&base, &[]);
    assert_eq!(plain.status.code(), Some(0), "{plain:?}");
    for source in [workflow("{}"), job(&base, "{}"), job(&workflow("{}"), "{}")] {
        let output = run(&source, &[]);
        assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(output.stderr.is_empty(), "{source}");
        // Nothing is granted or shown: the preview equals the undeclared one exactly.
        assert_eq!(output.stdout, plain.stdout, "{source}");
    }
    let refused = [
        workflow("read-all"),
        workflow("{contents: read}"),
        job(&base, "write-all"),
        job(&base, "{contents: none}"),
        base.clone() + &job(other, "{actions: read}"),
    ];
    for source in refused {
        // The whole file is decoded, so an unselected job's declaration also refuses.
        let output = run(&source, &["--job", "only"]);
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        assert!(output.stdout.is_empty(), "{source}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: flow.yml: {LITERAL_RULE}\n"),
            "{source}"
        );
    }
    // Ordinary inspection still runs first and keeps its own diagnostics.
    for value in ["", "null", "[]", "5"] {
        for source in [workflow(value), job(&base, value)] {
            let output = run(&source, &[]);
            assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains("permissions"), "{source}: {stderr}");
            assert!(!stderr.contains(LITERAL_RULE), "{source}: {stderr}");
        }
    }
    let step = base.replacen("        run:", "        permissions: {}\n        run:", 1);
    let output = run(&step, &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with(
            "error: wsr run: flow.yml: jobs.only.steps[1]: unknown field `permissions`"
        ),
        "{stderr}"
    );
}

#[test]
fn dry_run_literal_plan_reports_numbered_step_bytes_for_multiple_steps() {
    let dir = tempfile::tempdir().unwrap();
    let step = "      - shell: sh\n        run: echo private-marker\n";
    let sources = [
        // Two identical steps are a valid two-step plan.
        (
            literal_workflow("echo private-marker") + step,
            "1: 19, 2: 19",
        ),
        (
            literal_workflow("touch ran-marker") + "      - shell: sh\n        run: echo two\n",
            "1: 16, 2: 8",
        ),
    ];
    for (source, sizes) in sources {
        fs::write(dir.path().join("flow.yml"), &source).unwrap();
        let output = invoke(
            &["run", "flow.yml", "--dry-run", "--literal-plan"],
            dir.path(),
        );
        assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, 2 steps, script bytes {sizes}; private plan only, scripts not shown; nothing runs\nonly: needs []\n"
            )
        );
        assert!(!dir.path().join("ran-marker").exists());
    }
}

#[test]
fn dry_run_literal_plan_reports_each_selected_job_in_dependency_order() {
    let dir = tempfile::tempdir().unwrap();
    let step = "      - shell: sh\n        run: echo private-marker\n";
    let job = |id: &str, needs: &str| {
        format!("  {id}:\n    runs-on: ubuntu-24.04\n{needs}    steps:\n{step}")
    };
    let head = "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, script bytes by job in dependency order; private plan only, scripts not shown; nothing runs\n";
    // Two valid independent jobs, formerly refused, are accepted.
    let two = literal_workflow("echo private-marker") + &job("other", "");
    let graph = literal_workflow("touch ran-marker")
        + &job("build", "    needs: only\n")
        + "  check:\n    runs-on: ubuntu-24.04\n    needs: [build, only]\n    steps:\n      - shell: sh\n        run: echo two\n      - shell: sh\n        run: echo three\n";
    let run = |source: &str, job: &str| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        let args = [
            "run",
            "flow.yml",
            "--dry-run",
            "--literal-plan",
            "--job",
            job,
        ];
        invoke(&args[..if job.is_empty() { 4 } else { 6 }], dir.path())
    };
    let cases = [
        (
            &two,
            "",
            "  only: 1: 19\n  other: 1: 19\nonly: needs []\nother: needs []\n",
        ),
        (
            &graph,
            "",
            "  only: 1: 16\n  build: 1: 19\n  check: 1: 8, 2: 10\nonly: needs []\nbuild: needs [only]\ncheck: needs [build, only]\n",
        ),
        (
            &graph,
            "build",
            "  only: 1: 16\n  build: 1: 19\nonly: needs []\nbuild: needs [only]\n",
        ),
        (&graph, "only", "  only: 1: 16\nonly: needs []\n"),
    ];
    for (source, job, expected) in cases {
        let output = run(source, job);
        assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout, format!("{head}{expected}"));
        assert!(!dir.path().join("ran-marker").exists());
    }
    // The whole file is validated before selection: an unsupported unselected job refuses.
    let output = run(
        &(graph + &job("other", "").replace(": sh", ": bash")),
        "only",
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("error: wsr run: flow.yml: {LITERAL_RULE}\n")
    );
}

#[test]
fn dry_run_literal_plan_accepts_positive_integer_job_timeouts_only() {
    let dir = tempfile::tempdir().unwrap();
    let timed = |minutes: &str| {
        literal_workflow("touch ran-marker").replace(
            "    steps:\n",
            &format!("    timeout-minutes: {minutes}\n    steps:\n"),
        )
    };
    let other = "  other:\n    runs-on: ubuntu-24.04\n    needs: only\n    timeout-minutes: 4294967295\n    steps:\n      - shell: sh\n        run: echo two\n";
    let run = |source: &str, extra: &[&str]| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        let mut args = vec!["run", "flow.yml", "--dry-run", "--literal-plan"];
        args.extend_from_slice(extra);
        invoke(&args, dir.path())
    };
    let output = run(&(timed("5") + other), &["--timeouts"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, script bytes by job in dependency order; private plan only, scripts not shown; nothing runs\n  only: 1: 16\n  other: 1: 8\nTimeouts: declared values only; no defaults inferred; nothing enforced\nonly: needs []\n  job timeout-minutes: 5\nother: needs [only]\n  job timeout-minutes: 4294967295\n"
    );
    assert!(!dir.path().join("ran-marker").exists());
    // Fractional, overflowing and expression values pass inspection but not the plan, even when
    // the job is not selected; step timeouts stay refused.
    let step = "        timeout-minutes: 5\n        run:";
    let refused = [
        timed("1.5"),
        timed("4294967296"),
        timed("${{ inputs.private-marker }}"),
        literal_workflow("echo x") + &other.replace("4294967295", "4294967296"),
        timed("5").replacen("        run:", step, 1),
    ];
    for source in refused {
        let output = run(&source, &["--job", "only"]);
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        assert!(output.stdout.is_empty(), "{source}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: flow.yml: {LITERAL_RULE}\n"),
            "{source}"
        );
    }
    // Inspection already refuses explicit null, quoted, zero and negative values first.
    for minutes in ["null", "\"5\"", "0", "-1"] {
        let output = run(&timed(minutes), &[]);
        assert_eq!(output.status.code(), Some(1), "{minutes}: {output:?}");
        assert!(output.stdout.is_empty(), "{minutes}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("jobs.only.timeout-minutes"), "{stderr}");
    }
}

#[test]
fn dry_run_literal_plan_inherits_only_exact_sh_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let base = literal_workflow("touch ran-marker");
    let bare = base.replace("      - shell: sh\n        run:", "      - run:");
    let workflow = |source: &str, defaults: &str| {
        source.replace("on: push\n", &format!("on: push\ndefaults: {defaults}\n"))
    };
    let job = |source: &str, defaults: &str| {
        source.replace(
            "    steps:\n",
            &format!("    defaults: {defaults}\n    steps:\n"),
        )
    };
    let run = |source: &str| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        invoke(
            &["run", "flow.yml", "--dry-run", "--literal-plan"],
            dir.path(),
        )
    };
    let sh = "{run: {shell: sh}}";
    let bash = "{run: {shell: bash}}";
    let accepted = [
        workflow(&bare, sh),
        workflow(&base, sh),
        job(&bare, sh),
        workflow(&job(&base, sh), sh),
    ];
    for source in accepted {
        let output = run(&source);
        assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, script 16 bytes; private plan only, script not shown; nothing runs\nonly: needs []\n"
        );
        assert!(!dir.path().join("ran-marker").exists());
    }
    // No shell at all, any other declaration even when overridden, extra fields or a step that
    // inherits nothing all refuse with the fixed message.
    let other =
        "  other:\n    runs-on: ubuntu-24.04\n    steps:\n      - run: echo private-marker\n";
    let refused = [
        bare.clone(),
        workflow(&bare, bash),
        workflow(&base, bash),
        job(&base, bash),
        workflow(&job(&bare, sh), bash),
        job(&workflow(&bare, sh), bash),
        workflow(
            &bare,
            "{run: {shell: sh, working-directory: private-marker}}",
        ),
        job(
            &bare,
            "{run: {shell: sh, working-directory: private-marker}}",
        ),
        job(&bare, sh) + other,
    ];
    for source in refused {
        let output = run(&source);
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        assert!(output.stdout.is_empty(), "{source}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: wsr run: flow.yml: {LITERAL_RULE}\n"),
            "{source}"
        );
        assert!(!dir.path().join("ran-marker").exists());
    }
    // --check-shells stays explicit: ordinary inspection of a bare step is unchanged.
    fs::write(dir.path().join("flow.yml"), &bare).unwrap();
    let output = invoke(&["run", "flow.yml", "--dry-run"], dir.path());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// `names` fill the workflow, first job, first step, later step and other job, in that order.
fn named_literal_workflow(names: [&str; 5]) -> String {
    let [workflow, job, first, later, other] = names;
    format!(
        "{workflow}on: push\njobs:\n  only:\n{job}    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n{first}        run: touch ran-marker\n      - shell: sh\n{later}        run: echo two\n  other:\n{other}    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: echo x\n"
    )
}

const NAME_INDENTS: [&str; 5] = ["", "    ", "        ", "        ", "    "];

#[test]
fn dry_run_literal_plan_ignores_literal_display_names_without_rendering_them() {
    let dir = tempfile::tempdir().unwrap();
    let run = |source: &str, extra: &[&str]| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        // An exact plan without names: the comparison passes only if names are ignored.
        let plan = r#"["wsr:plan/sh@0.1.0",[["only",[],["touch ran-marker","echo two"]],["other",[],["echo x"]]]]"#;
        fs::write(dir.path().join("plan.json"), plan).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_wsr"))
            .args(["run", "flow.yml", "--dry-run", "--literal-plan"])
            .args(extra)
            .current_dir(dir.path())
            .stdin(fs::File::open(dir.path().join("plan.json")).unwrap())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
        assert!(output.stderr.is_empty());
        assert!(!dir.path().join("ran-marker").exists());
        String::from_utf8(output.stdout).unwrap()
    };
    let bare = named_literal_workflow([""; 5]);
    let preview = "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLiteral plan: shell sh, script bytes by job in dependency order; private plan only, scripts not shown; nothing runs\n  only: 1: 16, 2: 8\n  other: 1: 6\nonly: needs []\nother: needs []\n";
    assert_eq!(run(&bare, &[]), preview);
    let mut sources = Vec::new();
    for name in ["private-marker", "\"5\"", "\"private $x {{ y }} é\""] {
        let lines = NAME_INDENTS.map(|indent| format!("{indent}name: {name}\n"));
        let lines = lines.each_ref().map(String::as_str);
        sources.push(named_literal_workflow(lines));
        for level in 0..5 {
            let mut one = [""; 5];
            one[level] = lines[level];
            sources.push(named_literal_workflow(one));
        }
    }
    for source in sources {
        for extra in [&[][..], &["--check-plan"], &["--steps", "--timeouts"]] {
            assert_eq!(run(&source, extra), run(&bare, extra), "{source}");
        }
    }
}

#[test]
fn dry_run_literal_plan_refuses_null_blank_nul_and_dynamic_names_at_every_level() {
    let dir = tempfile::tempdir().unwrap();
    let run = |level: usize, value: &str| {
        let line = format!("{}name: {value}\n", NAME_INDENTS[level]);
        let mut names = [""; 5];
        names[level] = &line;
        let source = named_literal_workflow(names);
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        // `other` (level 4) is refused although it is never selected.
        let args = ["run", "flow.yml", "--dry-run", "--literal-plan"];
        let output = invoke(&[&args[..], &["--job", "only"]].concat(), dir.path());
        assert_eq!(output.status.code(), Some(1), "{level} {value}: {output:?}");
        assert!(output.stdout.is_empty(), "{level} {value}");
        String::from_utf8(output.stderr).unwrap()
    };
    let fixed = format!("error: wsr run: flow.yml: {LITERAL_RULE}\n");
    for level in 0..5 {
        for value in ["null", "~", "", "\"\"", "\" \\t\"", "\"private-marker\\0\""] {
            assert_eq!(run(level, value), fixed, "{level} {value}");
        }
        // Inspection refuses non-strings, and dynamic workflow names, with its own diagnostics.
        for value in ["5", "true", "[private-marker]", "{private-marker: x}"] {
            let stderr = run(level, value);
            assert!(stderr.contains("name: ") && !stderr.contains("private-marker"));
        }
        let stderr = run(level, "private-marker ${{ x }}");
        match level {
            0 => assert!(
                stderr.contains("name: expression is unevaluated"),
                "{stderr}"
            ),
            _ => assert_eq!(stderr, fixed, "{level}"),
        }
    }
}

#[test]
fn dry_run_literal_plan_accepts_exact_arm64_runners_only_with_explicit_linux_arch() {
    let dir = tempfile::tempdir().unwrap();
    let arm = (literal_workflow("touch ran-marker")
        + "  other:\n    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: echo private-marker\n")
        .replace("ubuntu-24.04", "ubuntu-24.04-arm");
    let run = |source: &str, extra: &[&str]| {
        fs::write(dir.path().join("flow.yml"), source).unwrap();
        let args = [&["run", "flow.yml", "--dry-run", "--literal-plan"], extra].concat();
        invoke(&args, dir.path())
    };
    let arm64 = ["--check-linux", "--linux-arch", "arm64"];
    let output = run(&arm, &[&arm64[..], &["--job", "only"]].concat());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\nLinux runner check: static arm64 labels only (ubuntu-24.04-arm, ubuntu-22.04-arm); target architecture declared by --linux-arch, not detected; no CPU, image, VM, emulation or execution guarantee\nLiteral plan: shell sh, script bytes by job in dependency order; private plan only, scripts not shown; nothing runs\n  only: 1: 16\nonly: needs []\n"
    );
    assert!(!dir.path().join("ran-marker").exists());
    // Defaults and x64 keep the strict ubuntu-24.04 subset.
    for extra in [&arm64[..1], &["--check-linux", "--linux-arch", "x64"]] {
        let x64 = run(&arm.replace("-arm", ""), extra);
        assert_eq!(x64.status.code(), Some(0), "{x64:?}");
    }
    let rule = format!("error: wsr run: flow.yml: {LITERAL_RULE}\n");
    for extra in [
        &[][..],
        &arm64[..1],
        &["--check-linux", "--linux-arch", "x64"],
    ] {
        assert_eq!(String::from_utf8(run(&arm, extra).stderr).unwrap(), rule);
    }
    // Arm64 needs the exact scalar on every job, including an unselected one.
    let arm_rule = rule.replace("ubuntu-24.04 jobs", "ubuntu-24.04-arm jobs");
    let refused = [
        arm.replacen("ubuntu-24.04-arm", "ubuntu-24.04", 1),
        arm.replacen("ubuntu-24.04-arm", "ubuntu-22.04-arm", 1),
        arm.replacen("ubuntu-24.04-arm", "[ubuntu-24.04-arm]", 1),
        arm.replacen("ubuntu-24.04-arm", "ubuntu-latest", 1),
        arm.replacen("ubuntu-24.04-arm", "${{ private-marker }}", 1),
    ];
    for source in refused {
        let output = run(&source, &[&arm64[..], &["--job", "other"]].concat());
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        assert!(output.stdout.is_empty(), "{source}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            arm_rule,
            "{source}"
        );
    }
}
