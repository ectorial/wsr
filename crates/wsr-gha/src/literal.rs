//! The first private literal-step plan: a strict typed decode that keeps GHA syntax here.

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::Deserialize;
use serde::de::{Error, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// A decoded workflow with only unconfigured `push` and `workflow_dispatch` triggers, which are
/// validated and dropped. All jobs use `ubuntu-24.04` or all use `ubuntu-24.04-arm`, depending on
/// the decoder entry point. Each of the one or more jobs has one or more literal
/// run steps whose shell is `sh` by step or exact workflow or job `defaults: {run: {shell: sh}}`,
/// optional `needs`, optional positive integer `timeout-minutes`, optional literal display
/// `name`s and optional empty workflow and job `permissions: {}`, which are validated and dropped
/// without granting or enforcing anything.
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
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<Name>,
    #[serde(rename = "on")]
    _on: Triggers,
    // Absent means None; null, extra fields or any shell but sh fail the decode.
    #[serde(default, deserialize_with = "present")]
    defaults: Option<Defaults>,
    // Absent or exactly `{}`; it grants nothing and is dropped.
    #[serde(rename = "permissions", default, deserialize_with = "present")]
    _permissions: Option<NoPermissions>,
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
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<Name>,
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
    #[serde(rename = "permissions", default, deserialize_with = "present")]
    _permissions: Option<NoPermissions>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<Name>,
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

// Proof of a literal display name; its text is checked in place and never retained.
struct Name;

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // `any` keeps the YAML type, so null, numbers and booleans are not read as text.
        d.deserialize_any(NameVisitor)
    }
}

struct NameVisitor;

impl serde::de::Visitor<'_> for NameVisitor {
    type Value = Name;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a literal nonblank string")
    }

    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Name, E> {
        is_literal(text)
            .then_some(Name)
            .ok_or_else(|| E::custom("expected a literal nonblank string"))
    }
}

// Proof of one or more distinct unconfigured events; nothing is retained or simulated.
struct Triggers;

impl<'de> Deserialize<'de> for Triggers {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(TriggersVisitor)
    }
}

struct TriggersVisitor;

impl<'de> Visitor<'de> for TriggersVisitor {
    type Value = Triggers;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unconfigured push and workflow_dispatch triggers")
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Triggers, E> {
        EventVisitor.visit_str(text).map(|_| Triggers)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut events: A) -> Result<Triggers, A::Error> {
        let mut seen = Vec::new();
        while let Some(event) = events.next_element()? {
            record(&mut seen, event)?;
        }
        nonempty(&seen)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut events: A) -> Result<Triggers, A::Error> {
        let mut seen = Vec::new();
        while let Some(event) = events.next_key()? {
            record(&mut seen, event)?;
            events.next_value::<Unconfigured>()?;
        }
        nonempty(&seen)
    }
}

// Refusing repeats also bounds `seen` by the number of supported events.
fn record<E: Error>(seen: &mut Vec<Event>, event: Event) -> Result<(), E> {
    if seen.contains(&event) {
        return Err(E::custom("repeated event"));
    }
    seen.push(event);
    Ok(())
}

fn nonempty<E: Error>(seen: &[Event]) -> Result<Triggers, E> {
    (!seen.is_empty())
        .then_some(Triggers)
        .ok_or_else(|| E::custom("expected at least one event"))
}

#[derive(PartialEq)]
enum Event {
    Push,
    Dispatch,
}

// Not a derived enum: serde_yaml would also read the tag in `!push` as a variant.
impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(EventVisitor)
    }
}

struct EventVisitor;

impl Visitor<'_> for EventVisitor {
    type Value = Event;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("push or workflow_dispatch")
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Event, E> {
        match text {
            "push" => Ok(Event::Push),
            "workflow_dispatch" => Ok(Event::Dispatch),
            _ => Err(E::custom("unsupported event")),
        }
    }
}

// Proof of a null or empty mapping event value.
struct Unconfigured;

impl<'de> Deserialize<'de> for Unconfigured {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(UnconfiguredVisitor)
    }
}

struct UnconfiguredVisitor;

impl<'de> Visitor<'de> for UnconfiguredVisitor {
    type Value = Unconfigured;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("null or an empty mapping")
    }

    fn visit_unit<E: Error>(self) -> Result<Unconfigured, E> {
        Ok(Unconfigured)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Unconfigured, A::Error> {
        match fields.next_key::<IgnoredAny>()? {
            None => Ok(Unconfigured),
            Some(_) => Err(A::Error::custom("event configuration is unsupported")),
        }
    }
}

// Proof of an explicit empty `permissions` mapping; null, scalars, lists and scopes fail.
struct NoPermissions;

impl<'de> Deserialize<'de> for NoPermissions {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(NoPermissionsVisitor)
    }
}

struct NoPermissionsVisitor;

impl<'de> Visitor<'de> for NoPermissionsVisitor {
    type Value = NoPermissions;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an empty mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut scopes: A) -> Result<NoPermissions, A::Error> {
        match scopes.next_key::<IgnoredAny>()? {
            None => Ok(NoPermissions),
            Some(_) => Err(A::Error::custom("permission scopes are unsupported")),
        }
    }
}

fn is_literal(text: &str) -> bool {
    !text.trim().is_empty() && construct(text).is_none()
}

/// What makes a run script unsupported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construct {
    Expression,
    Nul,
}

fn construct(text: &str) -> Option<Construct> {
    if text.contains("${{") {
        Some(Construct::Expression)
    } else {
        text.contains('\0').then_some(Construct::Nul)
    }
}

/// Why a decode refused. No source text: only a job ID, a step number and which construct. `job` is
/// a validated identifier only when the caller inspected the same bytes first.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Any other shape problem, in any job; the cause is not reported.
    Shape,
    /// All else fits, but this 1-based step's script has a construct: the lowest step of the first
    /// job in ID order.
    Script {
        job: String,
        step: usize,
        construct: Construct,
    },
}

/// Decode `raw` into a [`LiteralPlan`], or None for any other shape in any job. Callers inspect the
/// same bytes first; the decode error is discarded so no source text can be echoed.
pub fn literal_plan(raw: &[u8]) -> Option<LiteralPlan> {
    decode(raw, "ubuntu-24.04").ok()
}

/// [`literal_plan`] with exact scalar `runs-on: ubuntu-24.04-arm` in place of `ubuntu-24.04` on
/// every job. The caller must have declared the arm64 target; nothing detects or emulates it.
pub fn literal_plan_arm64(raw: &[u8]) -> Option<LiteralPlan> {
    decode(raw, "ubuntu-24.04-arm").ok()
}

/// [`literal_plan_arm64`] that reports which step stopped an otherwise supported file.
pub fn try_literal_plan_arm64(raw: &[u8]) -> Result<LiteralPlan, Refusal> {
    decode(raw, "ubuntu-24.04-arm")
}

// Only the two fixed labels above reach `runner`; no caller-supplied label is accepted.
fn decode(raw: &[u8], runner: &'static str) -> Result<LiteralPlan, Refusal> {
    let workflow: Workflow = serde_yaml::from_slice(raw).map_err(|_| Refusal::Shape)?;
    let inherited = workflow.defaults.is_some();
    let timeouts = (workflow.jobs.iter())
        .filter_map(|(id, job)| Some((id.clone(), job.timeout?)))
        .map(|(id, minutes)| (id, Duration::from_secs(u64::from(minutes.get()) * 60)))
        .collect();
    let (mut jobs, mut first) = (BTreeMap::new(), None);
    for (id, job) in workflow.jobs {
        match scripts(&id, job, inherited, runner) {
            Ok(scripts) => drop(jobs.insert(id, scripts)),
            Err(Refusal::Shape) => return Err(Refusal::Shape),
            // Jobs come in ID order, so the first is kept; any shape problem still outranks it.
            Err(script) => drop(first.get_or_insert(script)),
        }
    }
    match first {
        Some(script) => Err(script),
        None if jobs.is_empty() => Err(Refusal::Shape),
        None => Ok(LiteralPlan { jobs, timeouts }),
    }
}

fn scripts(id: &str, job: Job, inherited: bool, runner: &str) -> Result<Vec<String>, Refusal> {
    // Every declared shell is already sh; each step still needs one by step or defaults.
    let inherited = inherited || job.defaults.is_some();
    let scripts: Vec<String> = (job.steps.into_iter())
        .map(|step| (inherited || step.shell.is_some()).then_some(step.run))
        .collect::<Option<_>>()
        .ok_or(Refusal::Shape)?;
    if job.runner != runner || scripts.is_empty() {
        return Err(Refusal::Shape);
    }
    // A blank script is another shape problem, so it outranks a refused construct.
    if scripts.iter().any(|script| script.trim().is_empty()) {
        return Err(Refusal::Shape);
    }
    let refused = scripts.iter().enumerate().find_map(|(index, script)| {
        let (job, step) = (id.to_owned(), index + 1);
        Some(Refusal::Script {
            job,
            step,
            construct: construct(script)?,
        })
    });
    refused.map_or(Ok(scripts), Err)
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
    fn refusal_names_the_unsupported_script_or_any_other_shape_problem() {
        let refusal = |raw: &str| try_literal_plan_arm64(raw.as_bytes()).err();
        let arm = |run: &str| source(run).replace("ubuntu-24.04", "ubuntu-24.04-arm");
        let script = |step, construct| Refusal::Script {
            job: "a".to_owned(),
            step,
            construct,
        };
        let both = arm("\"${{ x }}\\0\"");
        assert_eq!(refusal(&both), Some(script(1, Construct::Expression)));
        assert_eq!(refusal(&arm("\"a\\0\"")), Some(script(1, Construct::Nul)));
        // A blank script is another shape problem, wherever it sits.
        let blank = both.clone() + "      - shell: sh\n        run: \" \"\n";
        assert_eq!(refusal(&blank), Some(Refusal::Shape));
        assert!(refusal(&arm("echo a")).is_none());
    }

    #[test]
    fn arm64_entry_accepts_only_exact_arm_runners_on_every_job() {
        let arm = source("echo a").replace("ubuntu-24.04", "ubuntu-24.04-arm");
        assert!(literal_plan(arm.as_bytes()).is_none());
        assert!(literal_plan_arm64(source("echo a").as_bytes()).is_none());
        let plan = literal_plan_arm64(arm.as_bytes()).unwrap();
        assert_eq!(plan.jobs["a"], vec!["echo a"]);
        let job = "  b:\n    runs-on: RUNNER\n    steps:\n      - shell: sh\n        run: echo b\n";
        for runner in [
            "ubuntu-24.04",
            "ubuntu-22.04-arm",
            "[ubuntu-24.04-arm]",
            "${{ x }}",
        ] {
            let mixed = arm.clone() + &job.replace("RUNNER", runner);
            assert!(literal_plan_arm64(mixed.as_bytes()).is_none(), "{runner}");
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
    fn validates_and_drops_literal_names_at_every_level() {
        let base = source("echo a");
        let named = |name: &str| {
            [
                format!("name: {name}\n{base}"),
                base.replace("  a:\n", &format!("  a:\n    name: {name}\n")),
                base.replace(
                    "        run:",
                    &format!("        name: {name}\n        run:"),
                ),
            ]
        };
        for raw in ["CI", "\"5\"", "a $x {{ y }}"].into_iter().flat_map(named) {
            let plan = literal_plan(raw.as_bytes()).expect(&raw);
            assert_eq!(plan.jobs["a"], vec!["echo a"], "{raw}");
        }
        let refused = [
            "",
            "null",
            "\" \"",
            "\"a\\0\"",
            "5",
            "1.5",
            "true",
            "[a]",
            "{a: b}",
            "!x a",
            "a ${{ x }}",
        ];
        for raw in refused.into_iter().flat_map(named) {
            assert!(literal_plan(raw.as_bytes()).is_none(), "{raw}");
        }
        let run_name = format!("run-name: a\n{base}");
        assert!(literal_plan(run_name.as_bytes()).is_none());
    }

    #[test]
    fn accepts_only_unconfigured_unique_push_and_dispatch_triggers() {
        let on = |on: &str| source("echo a").replace("on: push", &format!("on: {on}"));
        for trigger in [
            "workflow_dispatch",
            "[push]",
            "[workflow_dispatch, push]",
            "{push: ~}",
            "{push: {}, workflow_dispatch: null}",
        ] {
            let plan = literal_plan(on(trigger).as_bytes()).expect(trigger);
            assert_eq!(plan.jobs["a"], vec!["echo a"], "{trigger}");
        }
        // Called without inspection, so the decode alone must refuse every other shape.
        for trigger in [
            "",
            "5",
            "!push",
            "!x push",
            "[]",
            "[push, push]",
            "[push, workflow_dispatch, push]",
            "[push, schedule]",
            "[null]",
            "[[push]]",
            "[{push: }]",
            "{}",
            "{push: , push: }",
            "{push: , schedule: }",
            "{push: \"\"}",
            "{push: false}",
            "{push: []}",
            "{push: !x {}}",
            "{push: {branches: }}",
            "{workflow_dispatch: {inputs: {}}}",
        ] {
            assert!(literal_plan(on(trigger).as_bytes()).is_none(), "{trigger}");
        }
    }

    #[test]
    fn accepts_only_empty_workflow_and_job_permissions() {
        let at = |level: &str, value: &str| {
            let line = format!("{level}permissions: {value}\n{level}");
            let anchor = if level.is_empty() { "jobs:" } else { "steps:" };
            source("echo a").replacen(&format!("{level}{anchor}"), &(line + anchor), 1)
        };
        let both = at("", "{}").replace("    steps:", "    permissions: {}\n    steps:");
        for raw in [at("", "{}"), at("    ", "{}"), both] {
            let plan = literal_plan(raw.as_bytes()).expect(&raw);
            assert_eq!(plan.jobs["a"], vec!["echo a"]);
        }
        // Called without inspection, so the decode alone must refuse every other shape.
        for value in [
            "",
            "~",
            "[]",
            "5",
            "read-all",
            "\"{}\"",
            "!x {}",
            "{contents: read}",
        ] {
            assert!(literal_plan(at("", value).as_bytes()).is_none(), "{value}");
            assert!(
                literal_plan(at("    ", value).as_bytes()).is_none(),
                "{value}"
            );
        }
        let step =
            source("echo a").replace("        run:", "        permissions: {}\n        run:");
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
