//! The first private literal-step plan: a strict typed decode that keeps GHA syntax here.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::Deserialize;
use serde::de::IgnoredAny;

/// A decoded scalar `on: push` or `on: workflow_dispatch` workflow of
/// one or more `ubuntu-24.04` jobs, each of one or more literal
/// run steps whose shell is `sh` by step or exact workflow or job `defaults: {run: {shell: sh}}`,
/// optional `needs` and optional positive integer `timeout-minutes`.
///
/// Private and unstable: not a public plan schema. Scripts are retained in source order by job ID
/// but never rendered, so the type has no `Debug`, `Clone` or serialization.
pub struct LiteralPlan {
    jobs: BTreeMap<String, Vec<String>>,
    timeouts: BTreeMap<String, Duration>,
}

impl LiteralPlan {
    /// The planned shell; the only one this plan accepts.
    pub fn shell(&self) -> &'static str {
        "sh"
    }

    /// Move a job's scripts out in step order, at most once.
    pub fn take_scripts(&mut self, job: &str) -> Option<Vec<String>> {
        self.jobs.remove(job)
    }

    /// A job's declared `timeout-minutes` as a duration; None when absent or for an unknown job.
    pub fn timeout(&self, job: &str) -> Option<Duration> {
        self.timeouts.get(job).copied()
    }

    /// Each of a job's decoded script lengths in bytes, in step order; None for an unknown job.
    pub fn script_lens(&self, job: &str) -> Option<Vec<usize>> {
        Some(self.jobs.get(job)?.iter().map(String::len).collect())
    }
}

// Fixed values are matched as exact strings after a typed decode; no generic YAML `Value`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workflow {
    on: String,
    // Absent means None; null, extra fields or any shell but sh fail the decode.
    #[serde(default, deserialize_with = "present")]
    defaults: Option<Defaults>,
    jobs: BTreeMap<String, Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Defaults {
    #[serde(rename = "run")]
    _run: RunDefaults,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDefaults {
    #[serde(rename = "shell")]
    _shell: Shell,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    #[serde(rename = "runs-on")]
    runner: String,
    // Inspection of the same bytes already validated the dependency graph.
    #[serde(rename = "needs")]
    _needs: Option<IgnoredAny>,
    // Absent means None; explicit null, text, fractions, zero and u32 overflow fail the decode.
    #[serde(rename = "timeout-minutes", default, deserialize_with = "present")]
    timeout: Option<NonZeroU32>,
    #[serde(default, deserialize_with = "present")]
    defaults: Option<Defaults>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    #[serde(default, deserialize_with = "present")]
    shell: Option<Shell>,
    run: String,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// A unit enum rejects any other shell without retaining its text.
#[derive(Deserialize)]
enum Shell {
    #[serde(rename = "sh")]
    Sh,
}

/// Decode `raw` into a [`LiteralPlan`], or None for any other shape in any job. Callers inspect the
/// same bytes first; the decode error is discarded so no source text can be echoed.
pub fn literal_plan(raw: &[u8]) -> Option<LiteralPlan> {
    let workflow: Workflow = serde_yaml::from_slice(raw).ok()?;
    let inherited = workflow.defaults.is_some();
    let timeouts = (workflow.jobs.iter())
        .filter_map(|(id, job)| Some((id.clone(), job.timeout?)))
        .map(|(id, minutes)| (id, Duration::from_secs(u64::from(minutes.get()) * 60)))
        .collect();
    let jobs: BTreeMap<_, _> = (workflow.jobs.into_iter())
        .map(|(id, job)| Some((id, scripts(job, inherited)?)))
        .collect::<Option<_>>()?;
    let trigger = matches!(workflow.on.as_str(), "push" | "workflow_dispatch");
    (trigger && !jobs.is_empty()).then_some(LiteralPlan { jobs, timeouts })
}

fn scripts(job: Job, inherited: bool) -> Option<Vec<String>> {
    // Every declared shell is already sh; each step still needs one by step or defaults.
    let inherited = inherited || job.defaults.is_some();
    let scripts: Vec<String> = (job.steps.into_iter())
        .map(|step| (inherited || step.shell.is_some()).then_some(step.run))
        .collect::<Option<_>>()?;
    let literal = |script: &String| {
        !script.trim().is_empty() && !script.contains("${{") && !script.contains('\0')
    };
    let valid = !scripts.is_empty() && scripts.iter().all(literal);
    (job.runner == "ubuntu-24.04" && valid).then_some(scripts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(run: &str) -> String {
        format!(
            "on: push\njobs:\n  a:\n    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: {run}\n"
        )
    }

    #[test]
    fn retains_the_decoded_script_distinguishing_equal_lengths() {
        let one = literal_plan(source("echo one").as_bytes()).unwrap();
        let two = literal_plan(source("echo two").as_bytes()).unwrap();
        assert_eq!(
            (one.shell(), one.script_lens("a"), two.script_lens("a")),
            ("sh", Some(vec![8]), Some(vec![8]))
        );
        assert_eq!(
            (&one.jobs["a"], &two.jobs["a"]),
            (&vec!["echo one".to_owned()], &vec!["echo two".to_owned()])
        );
        for run in ["\" \"", "\"a\\0\"", "echo ${{ x }}"] {
            assert!(literal_plan(source(run).as_bytes()).is_none(), "{run}");
        }
    }

    #[test]
    fn retains_every_step_script_in_source_order() {
        let raw = source("echo first") + "      - shell: sh\n        run: echo second-step\n";
        let plan = literal_plan(raw.as_bytes()).unwrap();
        assert_eq!(plan.script_lens("a"), Some(vec![10, 16]));
        assert_eq!(plan.jobs["a"], vec!["echo first", "echo second-step"]);
        let bad = source("echo first") + "      - shell: bash\n        run: echo second\n";
        assert!(literal_plan(bad.as_bytes()).is_none());
    }

    #[test]
    fn keys_scripts_by_job_with_optional_needs_and_fails_closed() {
        let job = |id: &str, needs: &str| {
            format!(
                "  {id}:\n    runs-on: ubuntu-24.04\n{needs}    steps:\n      - shell: sh\n        run: echo {id}\n"
            )
        };
        let raw = source("echo a") + &job("b", "    needs: a\n") + &job("c", "    needs: [a, b]\n");
        let mut plan = literal_plan(raw.as_bytes()).unwrap();
        assert_eq!(plan.jobs.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(plan.jobs["c"], vec!["echo c"]);
        assert_eq!(plan.script_lens("missing"), None);
        assert_eq!(plan.take_scripts("c"), Some(vec!["echo c".to_owned()]));
        assert_eq!(plan.take_scripts("c"), None);
        let bad = raw + &job("d", "    if: x\n");
        assert!(literal_plan(bad.as_bytes()).is_none());
    }

    #[test]
    fn retains_positive_integer_job_timeouts_only() {
        let timed = |minutes: &str| {
            let line = format!("    timeout-minutes: {minutes}\n    steps:\n");
            source("echo a").replace("    steps:\n", &line)
        };
        let two = timed("5")
            + "  b:\n    runs-on: ubuntu-24.04\n    timeout-minutes: 4294967295\n    steps:\n      - shell: sh\n        run: echo b\n  c:\n    runs-on: ubuntu-24.04\n    steps:\n      - shell: sh\n        run: echo c\n";
        let plan = literal_plan(two.as_bytes()).unwrap();
        let minutes = |m: u64| Some(Duration::from_secs(m * 60));
        let found = ["a", "b", "c", "x"].map(|job| plan.timeout(job));
        assert_eq!(found, [minutes(5), minutes(4_294_967_295), None, None]);
        let refused = [
            "null",
            "~",
            "\"5\"",
            "0",
            "-1",
            "1.5",
            "5.0",
            "4294967296",
            "${{ x }}",
        ];
        for minutes in refused {
            assert!(
                literal_plan(timed(minutes).as_bytes()).is_none(),
                "{minutes}"
            );
        }
        let step = timed("5").replace("        run:", "        timeout-minutes: 5\n        run:");
        assert!(literal_plan(step.as_bytes()).is_none());
    }

    #[test]
    fn inherits_only_exact_present_sh_defaults() {
        let bare = source("echo a").replace("      - shell: sh\n        run:", "      - run:");
        let workflow = |d: &str| bare.replace("on: push\n", &format!("on: push\ndefaults: {d}\n"));
        let job =
            |d: &str| bare.replace("    steps:\n", &format!("    defaults: {d}\n    steps:\n"));
        for raw in [workflow("{run: {shell: sh}}"), job("{run: {shell: sh}}")] {
            assert_eq!(
                literal_plan(raw.as_bytes()).unwrap().jobs["a"],
                vec!["echo a"]
            );
        }
        let mut refused = vec![
            bare.clone(),
            bare.replace("      - run:", "      - shell: null\n        run:"),
        ];
        for d in [
            "null",
            "{}",
            "{run: null}",
            "{run: {}}",
            "{run: {shell: null}}",
            "{run: {shell: bash}}",
        ] {
            refused.extend([workflow(d), job(d)]);
        }
        refused.push(workflow("{run: {shell: sh}, x: 1}"));
        for raw in refused {
            assert!(literal_plan(raw.as_bytes()).is_none(), "{raw}");
        }
    }
}
