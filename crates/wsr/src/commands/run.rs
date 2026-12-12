use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;

use wsr_cli::{OutputFormat, RunArgs};
use wsr_types::inspection::{Strategy, WorkflowSummary};

pub fn run(args: RunArgs) -> anyhow::Result<()> {
    if !args.dry_run {
        return super::not_implemented("run");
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
    super::inspect::report(file, "run", preview)
}

fn preview(summary: WorkflowSummary) -> anyhow::Result<String> {
    // Inspection has validated every edge and rejected cycles. Count repeated needs
    // on both sides so each job becomes ready exactly once.
    let mut dependents = BTreeMap::new();
    let mut remaining = Vec::new();
    let mut ready = VecDeque::new();
    for (index, job) in summary.jobs.iter().enumerate() {
        remaining.push(job.needs.len());
        if job.needs.is_empty() {
            ready.push_back(index);
        }
        for need in &job.needs {
            dependents.entry(need).or_insert_with(Vec::new).push(index);
        }
    }
    let mut out = String::from(
        "Static dependencies only (no execution, condition evaluation, matrix expansion or call resolution)\n",
    );
    while let Some(index) = ready.pop_front() {
        let job = &summary.jobs[index];
        write!(out, "{}: needs [{}]", job.id, job.needs.join(", "))?;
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
        if !unresolved.is_empty() {
            write!(out, " (unevaluated: {})", unresolved.join(", "))?;
        }
        out.push('\n');
        if let Some(children) = dependents.get(&job.id) {
            for &child in children {
                remaining[child] -= 1;
                if remaining[child] == 0 {
                    ready.push_back(child);
                }
            }
        }
    }
    Ok(out)
}
