use std::io::{ErrorKind, Read, Write};

use wsr_engine::ShellPlan;

const SCHEMA: &str = "wsr:plan/sh@0.1.0";
const MAX_BYTES: u64 = 1024 * 1024;

/// Job ID, prerequisites and `sh` scripts in step order.
type Job = (String, Vec<String>, Vec<String>);

/// Validates untrusted compiler output and returns its job and step counts. Errors never echo
/// the input or parser details.
fn verify(reader: impl Read) -> anyhow::Result<(usize, usize)> {
    let mut bytes = Vec::new();
    // One byte past the limit distinguishes an exact fit from a longer input.
    let read = reader.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|error| anyhow::anyhow!("read: {error}"))?;
    let fits = bytes.len() as u64 <= MAX_BYTES;
    anyhow::ensure!(fits, "input exceeds {MAX_BYTES} bytes");
    let jobs = serde_json::from_slice::<(String, Vec<Job>)>(&bytes)
        .ok()
        .and_then(|(schema, jobs)| (schema == SCHEMA).then_some(jobs))
        .ok_or_else(|| anyhow::anyhow!("input is not a valid {SCHEMA} plan"))?;
    // Prerequisites must equal an earlier job's ID, so checking job IDs covers them too.
    let safe = jobs.iter().all(|(id, ..)| is_safe_id(id));
    anyhow::ensure!(safe, "a job ID is not a safe ASCII identifier");
    let mut scripts = jobs.iter().flat_map(|(.., scripts)| scripts);
    let dynamic = scripts.any(|script| script.contains("${{"));
    anyhow::ensure!(!dynamic, "a script contains an expression");
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    let count = jobs.len();
    let plan = ShellPlan::new(jobs).ok_or_else(|| anyhow::anyhow!(rule))?;
    let steps = plan.jobs().map(|(.., scripts)| scripts.len()).sum();
    Ok((count, steps))
}

/// `[A-Za-z_][A-Za-z0-9_-]*`
fn is_safe_id(id: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    id.chars().all(safe) && id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

pub fn run() -> anyhow::Result<()> {
    let fail = |error| anyhow::anyhow!("wsr verify-plan: {error}");
    let (jobs, steps) = verify(std::io::stdin().lock()).map_err(fail)?;
    let report = format!(
        "plan: valid experimental sh plan\njobs: {jobs}\nsteps: {steps}\n\
         scope: structure only; nothing was executed or granted, no provider was loaded, \
         and the plan's origin, script syntax and safety are not checked\n"
    );
    let mut stdout = std::io::stdout().lock();
    let written = stdout.write_all(report.as_bytes());
    match written.and_then(|()| stdout.flush()) {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|error| anyhow::anyhow!("wsr verify-plan: stdout: {error}")),
    }
}
