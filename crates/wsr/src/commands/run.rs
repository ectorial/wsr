use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
    let job = args.job;
    super::inspect::report(file, "run", |mut summary| {
        if let Some(id) = job {
            select(&mut summary, &id).map_err(|error| {
                anyhow::anyhow!(super::inspect::escape_unprintable(&format!(
                    "wsr run: {}: {error}",
                    file.display()
                )))
            })?;
        }
        preview(summary, args.layers)
    })
}

/// Keep only the exact (case-sensitive) job and its transitive needs, keeping summary order.
fn select(summary: &mut WorkflowSummary, id: &str) -> anyhow::Result<()> {
    let needs: BTreeMap<&str, &[String]> = summary
        .jobs
        .iter()
        .map(|job| (job.id.as_str(), job.needs.as_slice()))
        .collect();
    anyhow::ensure!(needs.contains_key(id), "unknown job '{id}'");
    let mut selected = BTreeSet::new();
    let mut pending = vec![id.to_owned()];
    while let Some(next) = pending.pop() {
        if selected.insert(next.clone()) {
            pending.extend(needs[next.as_str()].iter().cloned());
        }
    }
    summary.jobs.retain(|job| selected.contains(&job.id));
    Ok(())
}

fn preview(summary: WorkflowSummary, layers: bool) -> anyhow::Result<String> {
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
    let mut layer = 0;
    let mut layer_remaining = 0;
    while let Some(index) = ready.pop_front() {
        if layers {
            // Jobs unlocked while draining this batch belong to the next layer.
            if layer_remaining == 0 {
                layer += 1;
                writeln!(out, "Layer {layer}:")?;
                layer_remaining = ready.len() + 1;
            }
            layer_remaining -= 1;
        }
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
