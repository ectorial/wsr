use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;

use wsr_cli::{OutputFormat, RunArgs};
use wsr_types::inspection::{
    JobSummary, RunnerRequirement, SourceText, StepSummaryKind, Strategy, WorkflowSummary,
};

/// Hosted labels the initial D-020 preflight recognizes; matched exactly as a scalar.
const LINUX_LABELS: [&str; 3] = ["ubuntu-latest", "ubuntu-24.04", "ubuntu-22.04"];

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
    super::inspect::report(file, "run", args.check_action_pins, |mut summary| {
        let fail = |error: anyhow::Error| {
            anyhow::anyhow!(super::inspect::escape_unprintable(&format!(
                "wsr run: {}: {error}",
                file.display()
            )))
        };
        if !args.job.is_empty() {
            select(&mut summary, &args.job).map_err(fail)?;
        }
        if args.check_linux {
            for job in &summary.jobs {
                if let Some(reason) = linux_refusal(job) {
                    return Err(fail(anyhow::anyhow!(
                        "job '{}' {reason}; --check-linux recognizes only runs-on: ubuntu-latest, ubuntu-24.04 or ubuntu-22.04",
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
        preview(summary, &args)
    })
}

/// Why the job's runner is not a recognized static Linux label. Never echoes source text.
fn linux_refusal(job: &JobSummary) -> Option<&'static str> {
    let dynamic = |text: &SourceText| matches!(text, SourceText::Unevaluated(_));
    Some(match &job.runner {
        None => "is a reusable workflow call",
        Some(RunnerRequirement::Label(SourceText::Literal(label))) => {
            if LINUX_LABELS.contains(&label.as_str()) {
                return None;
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

fn preview(summary: WorkflowSummary, args: &RunArgs) -> anyhow::Result<String> {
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
    if args.check_linux {
        out.push_str("Linux runner check: static labels only (ubuntu-latest, ubuntu-24.04, ubuntu-22.04); no CPU, image, VM or execution guarantee\n");
    }
    if args.check_action_pins {
        out.push_str("Action pin check: direct remote step and call refs use 40-hex commit SHAs; local ./ and docker:// refs skipped; nothing fetched, resolved or trusted\n");
    }
    let mut layer = 0;
    let mut layer_remaining = 0;
    let mut parents = args.longest_chain.then(|| vec![None; summary.jobs.len()]);
    let mut last = None;
    let mut visited = 0;
    while let Some(index) = ready.pop_front() {
        visited += 1;
        last = Some(index);
        if args.layers {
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
                    // FIFO drains jobs by depth. The final prerequisite to release
                    // a job is always one of its deepest parents.
                    if let Some(parents) = &mut parents {
                        parents[child] = Some(index);
                    }
                    ready.push_back(child);
                }
            }
        }
    }
    anyhow::ensure!(
        visited == summary.jobs.len(),
        "wsr run: incomplete dependency graph"
    );
    if let (Some(parents), Some(end)) = (parents, last) {
        let mut chain = std::iter::successors(Some(end), |&i| parents[i])
            .map(|i| summary.jobs[i].id.as_str())
            .collect::<Vec<_>>();
        chain.reverse();
        writeln!(out, "Longest chain by job count: {}", chain.join(" -> "))?;
    }
    Ok(out)
}
