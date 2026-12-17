use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::num::NonZeroU32;
use std::time::Duration;

use serde::de::IgnoredAny;
use wsr_engine::ShellPlan;

/// Jobs without timeouts.
pub(super) const UNTIMED: &str = "wsr:plan/sh@0.1.0";
/// Jobs with a mandatory fourth value: null or a timeout in minutes.
const TIMED: &str = "wsr:plan/sh@0.2.0";
const MAX_BYTES: u64 = 1024 * 1024;

/// Job ID, prerequisites and `sh` scripts in step order.
type UntimedJob = (String, Vec<String>, Vec<String>);
type TimedJob = (String, Vec<String>, Vec<String>, Option<NonZeroU32>);

/// Validates untrusted compiler output into its schema and plan. Errors never echo the input or
/// parser details; input without a recognized schema is reported as an invalid [`UNTIMED`] plan.
pub(super) fn verify(reader: impl Read) -> anyhow::Result<(&'static str, ShellPlan)> {
    decode(&read(reader)?)
}

/// Reads at most [`MAX_BYTES`] of untrusted input, failing on a longer one.
pub(super) fn read(reader: impl Read) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // One byte past the limit distinguishes an exact fit from a longer input.
    let read = reader.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|error| anyhow::anyhow!("read: {error}"))?;
    let fits = bytes.len() as u64 <= MAX_BYTES;
    anyhow::ensure!(fits, "input exceeds {MAX_BYTES} bytes");
    Ok(bytes)
}

/// [`verify`] for bytes already read within the limit.
pub(super) fn decode(bytes: &[u8]) -> anyhow::Result<(&'static str, ShellPlan)> {
    let timed = serde_json::from_slice::<(String, IgnoredAny)>(bytes)
        .is_ok_and(|(schema, _)| schema == TIMED);
    let (schema, jobs) = if timed {
        let plan = serde_json::from_slice::<(String, Vec<TimedJob>)>(bytes);
        (TIMED, plan.ok().map(|(_, jobs)| jobs))
    } else {
        let plan = serde_json::from_slice::<(String, Vec<UntimedJob>)>(bytes).ok();
        let jobs = plan.and_then(|(schema, jobs)| (schema == UNTIMED).then_some(jobs));
        let untimed = |(id, needs, scripts)| (id, needs, scripts, None);
        (
            UNTIMED,
            jobs.map(|jobs| jobs.into_iter().map(untimed).collect()),
        )
    };
    let jobs: Vec<TimedJob> =
        jobs.ok_or_else(|| anyhow::anyhow!("input is not a valid {schema} plan"))?;
    // Prerequisites must equal an earlier job's ID, so checking job IDs covers them too.
    let safe = jobs.iter().all(|(id, ..)| is_safe_id(id));
    anyhow::ensure!(safe, "a job ID is not a safe ASCII identifier");
    let mut scripts = jobs.iter().flat_map(|(_, _, scripts, _)| scripts);
    let dynamic = scripts.any(|script| script.contains("${{"));
    anyhow::ensure!(!dynamic, "a script contains an expression");
    let rule = "jobs need unique IDs, earlier prerequisites and nonblank scripts without NUL";
    let plan = ShellPlan::with_timeouts(jobs.into_iter().map(|(id, needs, scripts, minutes)| {
        let timeout = minutes.map(|minutes| Duration::from_secs(u64::from(minutes.get()) * 60));
        (id, needs, scripts, timeout)
    }));
    Ok((schema, plan.ok_or_else(|| anyhow::anyhow!(rule))?))
}

/// `[A-Za-z_][A-Za-z0-9_-]*`
fn is_safe_id(id: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    id.chars().all(safe) && id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// Whether every job declares a timeout of at most `limit` minutes. Checks declarations only.
pub(super) fn within(plan: &ShellPlan, limit: NonZeroU32) -> bool {
    let max = Duration::from_secs(u64::from(limit.get()) * 60);
    plan.timeouts()
        .all(|(_, timeout)| timeout.is_some_and(|timeout| timeout <= max))
}

/// Jobs per dependency layer, from layer 1. A validated plan lists prerequisites before their
/// dependents, so one pass suffices: roots are layer 1, others follow their deepest prerequisite.
fn layer_counts(plan: &ShellPlan) -> Vec<usize> {
    let mut layers = HashMap::new();
    let mut counts = Vec::new();
    for (id, needs, _) in plan.jobs() {
        let layer = needs
            .iter()
            .map(|need| layers[need.as_str()])
            .max()
            .unwrap_or(0)
            + 1;
        layers.insert(id, layer);
        if counts.len() < layer {
            counts.push(0);
        }
        counts[layer - 1] += 1;
    }
    counts
}

/// With a limit, also requires every job of the valid plan to declare a timeout within it. This
/// checks declarations only; nothing enforces them. With `layers`, also counts jobs per layer.
pub fn run(max_job_minutes: Option<NonZeroU32>, layers: bool) -> anyhow::Result<()> {
    let fail = |error| anyhow::anyhow!("wsr verify-plan: {error}");
    let (_, plan) = verify(std::io::stdin().lock()).map_err(fail)?;
    let mut policy = String::new();
    if let Some(limit) = max_job_minutes {
        anyhow::ensure!(
            within(&plan, limit),
            "wsr verify-plan: every job must declare a timeout within --max-job-minutes"
        );
        policy =
            format!("timeout policy: every job declares at most {limit} minutes; not enforced\n");
    }
    let (jobs, steps) = plan.jobs().fold((0, 0), |(jobs, steps), (.., scripts)| {
        (jobs + 1, steps + scripts.len())
    });
    let mut counts = String::new();
    if layers {
        for (layer, jobs) in layer_counts(&plan).into_iter().enumerate() {
            counts += &format!("layer {} jobs: {jobs}\n", layer + 1);
        }
    }
    let report = format!(
        "plan: valid experimental sh plan\njobs: {jobs}\nsteps: {steps}\n{counts}{policy}\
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
