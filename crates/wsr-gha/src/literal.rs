//! The first private literal-step plan: a strict typed decode that keeps GHA syntax here.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IgnoredAny;

/// A decoded `on: push` workflow of one or more `ubuntu-24.04` jobs, each of one or more literal
/// `shell: sh` run steps and optional `needs`.
///
/// Private and unstable: not a public plan schema. Scripts are retained in source order by job ID
/// but never rendered, so the type has no `Debug`, `Clone` or serialization.
pub struct LiteralPlan {
    jobs: BTreeMap<String, Vec<String>>,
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
    jobs: BTreeMap<String, Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    #[serde(rename = "runs-on")]
    runner: String,
    // Inspection of the same bytes already validated the dependency graph.
    #[serde(rename = "needs")]
    _needs: Option<IgnoredAny>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    shell: Shell,
    run: String,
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
    let jobs: BTreeMap<_, _> = (workflow.jobs.into_iter())
        .map(|(id, job)| Some((id, scripts(job)?)))
        .collect::<Option<_>>()?;
    (workflow.on == "push" && !jobs.is_empty()).then_some(LiteralPlan { jobs })
}

fn scripts(job: Job) -> Option<Vec<String>> {
    let scripts: Vec<String> = job
        .steps
        .into_iter()
        .map(
            |Step {
                 shell: Shell::Sh,
                 run,
             }| run,
        )
        .collect();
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
}
