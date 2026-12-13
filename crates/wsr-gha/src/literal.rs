//! The first private single-step plan: a strict typed decode that keeps GHA syntax here.

use std::collections::BTreeMap;

use serde::Deserialize;

/// A decoded `on: push` workflow with one `ubuntu-24.04` job of one literal `shell: sh` run step.
///
/// Private and unstable: not a public plan schema. The script is retained but never rendered, so
/// the type has no `Debug`, `Clone` or serialization.
pub struct LiteralPlan {
    script: String,
}

impl LiteralPlan {
    /// The planned shell; the only one this plan accepts.
    pub fn shell(&self) -> &'static str {
        "sh"
    }

    /// The decoded script's length in bytes.
    pub fn script_len(&self) -> usize {
        self.script.len()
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
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    shell: String,
    run: String,
}

/// Decode `raw` into a [`LiteralPlan`], or None for any other shape. Callers inspect the same
/// bytes first; the decode error is discarded so no source text can be echoed.
pub fn literal_plan(raw: &[u8]) -> Option<LiteralPlan> {
    let workflow: Workflow = serde_yaml::from_slice(raw).ok()?;
    let [(_, job)]: [_; 1] = workflow
        .jobs
        .into_iter()
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let [step]: [_; 1] = job.steps.try_into().ok()?;
    let script = step.run;
    let literal = !script.trim().is_empty() && !script.contains("${{") && !script.contains('\0');
    (workflow.on == "push" && job.runner == "ubuntu-24.04" && step.shell == "sh" && literal)
        .then_some(LiteralPlan { script })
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
            (one.shell(), one.script_len(), two.script_len()),
            ("sh", 8, 8)
        );
        assert_eq!(
            (one.script, two.script),
            ("echo one".into(), "echo two".into())
        );
        for run in ["\" \"", "\"a\\0\"", "echo ${{ x }}"] {
            assert!(literal_plan(source(run).as_bytes()).is_none(), "{run}");
        }
    }
}
