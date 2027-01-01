//! The first private literal-step plan: a strict typed decode that keeps GHA syntax here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use libyaml_safer::{Encoding, EventData, Parser, ScalarStyle};
use serde::Deserialize;
use serde::de::{Error, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// A decoded workflow with only unconfigured `push` and `workflow_dispatch` triggers, which are
/// validated and dropped. All jobs use `ubuntu-24.04` or all use `ubuntu-24.04-arm`, depending on
/// the decoder entry point. Each of the one or more jobs has one or more literal
/// run steps whose shell is `sh` by step or exact workflow or job `defaults: {run: {shell: sh}}`
/// ([`try_literal_plan_arm64`] also accepts `bash` in each place, or no shell, and literal `env`),
/// optional `needs`, optional positive integer `timeout-minutes`, optional literal display
/// `name`s and optional empty workflow and job `permissions: {}`, which are validated and dropped
/// without granting or enforcing anything.
///
/// Private and unstable: not a public plan schema. Scripts are retained in source order by job ID
/// but never rendered, so the type has no `Debug`, `Clone` or serialization.
pub struct LiteralPlan {
    jobs: BTreeMap<String, Vec<String>>,
    shells: BTreeMap<String, Vec<RunShell>>,
    workflow_env: StepEnv,
    env: BTreeMap<String, (StepEnv, Vec<StepEnv>)>,
    timeouts: BTreeMap<String, Duration>,
}

/// A step's literal `env` names and values; empty without any.
pub type StepEnv = BTreeMap<String, String>;

impl LiteralPlan {
    /// The shell of every step in an sh-only plan; [`try_literal_plan_arm64`] needs [`Self::shells`].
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

    /// Each of a job's step shells in step order; None for an unknown job.
    pub fn shells(&self, job: &str) -> Option<Vec<RunShell>> {
        self.shells.get(job).cloned()
    }

    /// Each of a job's steps' `env` in step order, at most once. As on GitHub, the step's own value
    /// for a name wins, then the job's, then the workflow's. This copies the shared values per step, so
    /// limit the number of steps first.
    pub fn take_env(&mut self, job: &str) -> Option<Vec<StepEnv>> {
        let (job, steps) = self.env.remove(job)?;
        let mut shared = self.workflow_env.clone();
        shared.extend(job);
        let merge = |step| shared.clone().into_iter().chain(step).collect();
        Some(steps.into_iter().map(merge).collect())
    }

    /// Each of a job's decoded script lengths in bytes, in step order; None for an unknown job.
    pub fn script_lens(&self, job: &str) -> Option<Vec<usize>> {
        Some(self.jobs.get(job)?.iter().map(String::len).collect())
    }
}

/// How GitHub runs a Linux run step, from the nearest shell declared by step, job or workflow:
/// `sh -e`; `bash -e` when none is declared; or `bash --noprofile --norc -e -o pipefail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunShell {
    Sh,
    BashDefault,
    Bash,
}

// Fixed values are matched as exact strings after a typed decode; no generic YAML `Value`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workflow {
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<Name>,
    #[serde(rename = "on")]
    _on: Triggers,
    // Absent means None; null, extra fields or any shell but sh and bash fail the decode.
    #[serde(default, deserialize_with = "present")]
    defaults: Option<Defaults>,
    // Absent or exactly `{}`; it grants nothing and is dropped.
    #[serde(rename = "permissions", default, deserialize_with = "present")]
    _permissions: Option<NoPermissions>,
    #[serde(default, deserialize_with = "present")]
    env: Option<Env>,
    jobs: BTreeMap<String, Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Defaults {
    run: RunDefaults,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunDefaults {
    shell: Shell,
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
    #[serde(default, deserialize_with = "present")]
    env: Option<Env>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<Name>,
    #[serde(default, deserialize_with = "present")]
    shell: Option<Shell>,
    #[serde(default, deserialize_with = "present")]
    env: Option<Env>,
    run: String,
}

/// An `env` whose names the guest can set and whose values are literal scalars, as written.
struct Env(StepEnv);

impl<'de> Deserialize<'de> for Env {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(EnvVisitor)
    }
}

struct EnvVisitor;

impl<'de> Visitor<'de> for EnvVisitor {
    type Value = Env;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a mapping of literal variables")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Env, A::Error> {
        let (mut env, mut seen) = (StepEnv::new(), BTreeSet::new());
        // An `Option` tells an unquoted null from text.
        while let Some((name, value)) = entries.next_entry::<String, Option<String>>()? {
            // GitHub keeps its own `GITHUB_*` and `RUNNER_*` values, and the guest has none.
            let supported = !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !name.starts_with("GITHUB_")
                && !name.starts_with("RUNNER_")
                // GitHub rejects names that differ only by case.
                && seen.insert(name.to_ascii_lowercase());
            let value = value.filter(|text| supported && construct(text).is_none());
            // Inspection charges a number 1, however long its text, so charge the text kept here.
            let size = name.len() + value.as_ref().map_or(0, String::len);
            let rest = crate::INPUTS.get().checked_sub(size);
            crate::INPUTS.set(rest.ok_or_else(|| A::Error::custom("env text repeated"))?);
            env.insert(
                name,
                value.ok_or_else(|| A::Error::custom("unsupported env"))?,
            );
        }
        Ok(Env(env))
    }
}

/// Whether GitHub reads this unquoted text as a boolean, null or number that it writes differently or
/// rejects, by the rules of `YamlObjectReader` in `actions/runner`. Also true for every other number that
/// is not whole, such as `1.5`, which those rules keep.
fn github_rewrites(text: &str) -> bool {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let number = digits.starts_with(|c: char| c == '.' || c.is_ascii_digit())
        && digits.parse::<f64>().is_ok();
    // GitHub formats numbers with 15 significant digits.
    let whole = text.strip_prefix('-').unwrap_or(text);
    let whole =
        (whole.parse::<u64>()).is_ok_and(|n| n < 1_000_000_000_000_000 && n.to_string() == whole);
    let based = |digits: &str, base| !digits.is_empty() && digits.chars().all(|c| c.is_digit(base));
    match text {
        "True" | "TRUE" | "False" | "FALSE" | "null" | "Null" | "NULL" => true,
        ".nan" | ".NaN" | ".NAN" => true,
        // Hosted GitHub writes `0`, as a January 1, 2027 run showed.
        "-0" => true,
        _ if matches!(digits, ".inf" | ".Inf" | ".INF") => true,
        _ if text.starts_with("0x") => based(&text[2..], 16),
        _ if text.starts_with("0o") => based(&text[2..], 8),
        _ => number && !whole,
    }
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// Any other shell is rejected without retaining its text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shell {
    Sh,
    Bash,
}

// Not a derived enum: serde_yaml would also read the tag in `!bash` as a variant.
impl<'de> Deserialize<'de> for Shell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ShellVisitor)
    }
}

struct ShellVisitor;

impl Visitor<'_> for ShellVisitor {
    type Value = Shell;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("sh or bash")
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Shell, E> {
        match text {
            "sh" => Ok(Shell::Sh),
            "bash" => Ok(Shell::Bash),
            _ => Err(E::custom("unsupported shell")),
        }
    }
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
    decode(raw, "ubuntu-24.04", false).ok()
}

/// [`literal_plan`] with exact scalar `runs-on: ubuntu-24.04-arm` in place of `ubuntu-24.04` on
/// every job. The caller must have declared the arm64 target; nothing detects or emulates it.
pub fn literal_plan_arm64(raw: &[u8]) -> Option<LiteralPlan> {
    decode(raw, "ubuntu-24.04-arm", false).ok()
}

/// [`literal_plan_arm64`] that also accepts `bash`, steps with no shell (see [`RunShell`]) and
/// literal `env`, and reports which step stopped an otherwise supported file.
pub fn try_literal_plan_arm64(raw: &[u8]) -> Result<LiteralPlan, Refusal> {
    decode(raw, "ubuntu-24.04-arm", true)
}

// Only the two fixed labels above reach `runner`; no caller-supplied label is accepted. `bash` also
// accepts declared `bash`, steps with no shell and `env`.
fn decode(raw: &[u8], runner: &'static str, bash: bool) -> Result<LiteralPlan, Refusal> {
    crate::INPUTS.set(crate::alias_budget(raw));
    let workflow: Workflow = serde_yaml::from_slice(raw).map_err(|_| Refusal::Shape)?;
    let rewritten = plain_yaml(raw).ok_or(Refusal::Shape)?;
    let inherited = workflow.defaults.map(|defaults| defaults.run.shell);
    let timeouts = (workflow.jobs.iter())
        .filter_map(|(id, job)| Some((id.clone(), job.timeout?)))
        .map(|(id, minutes)| (id, Duration::from_secs(u64::from(minutes.get()) * 60)))
        .collect();
    let (mut jobs, mut shells, mut first) = (BTreeMap::new(), BTreeMap::new(), None);
    // The sh-only entry points refuse any `env`, even an empty one.
    let literal = |env: Option<Env>| match env {
        None => Ok(StepEnv::new()),
        Some(Env(env))
            if bash
                && !(env
                    .iter()
                    .any(|(k, v)| rewritten.contains(k) || rewritten.contains(v))) =>
        {
            Ok(env)
        }
        Some(_) => Err(Refusal::Shape),
    };
    let (workflow_env, mut envs) = (literal(workflow.env)?, BTreeMap::new());
    for (id, mut job) in workflow.jobs {
        let shared = literal(job.env.take())?;
        let steps = job.steps.iter_mut().map(|step| literal(step.env.take()));
        envs.insert(id.clone(), (shared, steps.collect::<Result<_, _>>()?));
        match scripts(&id, job, inherited, runner, bash) {
            Ok(steps) => {
                let (resolved, scripts) = steps.into_iter().unzip();
                shells.insert(id.clone(), resolved);
                jobs.insert(id, scripts);
            }
            Err(Refusal::Shape) => return Err(Refusal::Shape),
            // Jobs come in ID order, so the first is kept; any shape problem still outranks it.
            Err(script) => drop(first.get_or_insert(script)),
        }
    }
    match first {
        Some(script) => Err(script),
        None if jobs.is_empty() => Err(Refusal::Shape),
        None => Ok(LiteralPlan {
            jobs,
            shells,
            workflow_env,
            env: envs,
            timeouts,
        }),
    }
}

/// The unquoted scalars of `raw` that GitHub rewrites, or None if it has a YAML tag, an anchor name
/// defined twice or a `\/` escape. `serde_yaml` hides all four: it ignores tags that GitHub rejects, such
/// as `!!map bash`, can resolve a repeated anchor to the wrong value, does not say what was quoted, and
/// reads `\/`, which GitHub's YAML parser (YamlDotNet 5.3.0) rejects.
fn plain_yaml(raw: &[u8]) -> Option<BTreeSet<String>> {
    let text = std::str::from_utf8(raw).ok()?;
    // libyaml-safer 0.3.0 panics on a comma right after a tag, and on a block scalar that ends the
    // file without a newline. Neither addition can hide a tag or an anchor.
    let text = text.replace(',', " ,") + "\n";
    let mut parser = Parser::new();
    parser.set_encoding(Encoding::Utf8);
    parser.set_input(text.as_bytes());
    let (mut names, mut rewritten, mut depth) = (BTreeSet::new(), BTreeSet::new(), 0);
    for event in parser {
        let event = event.ok()?;
        let (anchor, tag) = match event.data {
            EventData::Scalar {
                anchor,
                tag,
                value,
                style,
                ..
            } => {
                if style == ScalarStyle::Plain && github_rewrites(&value) {
                    rewritten.insert(value);
                }
                // Marks are byte offsets into `text`. They include an anchor, and a comment after it.
                let marks = event.start_mark.index as usize..event.end_mark.index as usize;
                if style == ScalarStyle::DoubleQuoted && escapes_slash(text.get(marks)?) {
                    return None;
                }
                (anchor, tag)
            }
            EventData::SequenceStart { anchor, tag, .. }
            | EventData::MappingStart { anchor, tag, .. } => {
                depth += 1;
                (anchor, tag)
            }
            EventData::SequenceEnd | EventData::MappingEnd => {
                depth -= 1;
                continue;
            }
            _ => continue,
        };
        // No accepted shape is nearly this deep, and libyaml-safer is slow on very deep nesting.
        if depth > 128 || tag.is_some() || anchor.is_some_and(|name| !names.insert(name)) {
            return None;
        }
    }
    Some(rewritten)
}

/// Whether double-quoted source text has a `\/` escape; in `\\/` the slash is not escaped.
fn escapes_slash(quoted: &str) -> bool {
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.next() == Some('/') {
            return true;
        }
    }
    false
}

fn scripts(
    id: &str,
    job: Job,
    workflow: Option<Shell>,
    runner: &str,
    bash: bool,
) -> Result<Vec<(RunShell, String)>, Refusal> {
    // Every declared shell is already sh or bash; the nearest one wins, as on GitHub.
    let inherited = job.defaults.map(|defaults| defaults.run.shell).or(workflow);
    let declared = [workflow, inherited].into_iter().flatten();
    let mut declared = declared.chain(job.steps.iter().filter_map(|step| step.shell));
    // The sh-only entry points refuse a bash anywhere, even one a nearer sh overrides.
    if !bash && declared.any(|shell| shell == Shell::Bash) {
        return Err(Refusal::Shape);
    }
    let steps: Vec<(RunShell, String)> = (job.steps.into_iter())
        .map(|step| match step.shell.or(inherited) {
            Some(Shell::Sh) => Some((RunShell::Sh, step.run)),
            Some(Shell::Bash) => Some((RunShell::Bash, step.run)),
            None => bash.then_some((RunShell::BashDefault, step.run)),
        })
        .collect::<Option<_>>()
        .ok_or(Refusal::Shape)?;
    if job.runner != runner || steps.is_empty() {
        return Err(Refusal::Shape);
    }
    // A blank script is another shape problem, so it outranks a refused construct.
    if steps.iter().any(|(_, script)| script.trim().is_empty()) {
        return Err(Refusal::Shape);
    }
    let refused = steps.iter().enumerate().find_map(|(index, (_, script))| {
        let (job, step) = (id.to_owned(), index + 1);
        Some(Refusal::Script {
            job,
            step,
            construct: construct(script)?,
        })
    });
    refused.map_or(Ok(steps), Err)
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
    fn only_the_run_entry_accepts_step_env_and_keeps_each_steps_own() {
        let raw = flow(
            "",
            "",
            "      - {shell: sh, env: {A: \"\", B: true, C: -7}, run: x}\n      - {shell: sh, run: x}\n",
        );
        let mut plan = try_literal_plan_arm64(raw.as_bytes()).ok().unwrap();
        let own = [("A", ""), ("B", "true"), ("C", "-7")].map(|(k, v)| (k.into(), v.into()));
        assert_eq!(plan.take_env("a"), Some(vec![own.into(), StepEnv::new()]));
        assert!(literal_plan_arm64(raw.as_bytes()).is_none());
    }

    #[test]
    fn env_merges_workflow_then_job_then_step_and_the_nearest_wins() {
        let env = |pairs: &[(&str, &str)]| -> StepEnv {
            (pairs.iter().map(|&(k, v)| (k.into(), v.into()))).collect()
        };
        let steps =
            "      - {shell: sh, env: {C: step, D: step}, run: x}\n      - {shell: sh, run: x}\n";
        let (wf, job) = (
            "env: {A: wf, B: wf, C: wf}\n",
            "    env: {B: job, C: job, a: job}\n",
        );
        let raw =
            flow(wf, job, steps) + "  b:\n    runs-on: ubuntu-24.04-arm\n    steps: [{run: x}]\n";
        let mut plan = try_literal_plan_arm64(raw.as_bytes()).ok().unwrap();
        // Linux names are case-sensitive, so GitHub keeps both `A` and `a` from different levels.
        let first = env(&[
            ("A", "wf"),
            ("B", "job"),
            ("C", "step"),
            ("D", "step"),
            ("a", "job"),
        ]);
        let second = env(&[("A", "wf"), ("B", "job"), ("C", "job"), ("a", "job")]);
        assert_eq!(plan.take_env("a"), Some(vec![first, second]));
        let other = env(&[("A", "wf"), ("B", "wf"), ("C", "wf")]);
        assert_eq!(plan.take_env("b"), Some(vec![other]));
        for (wf, job) in [(wf, ""), ("", job)] {
            assert!(
                literal_plan_arm64(flow(wf, job, "      - {shell: sh, run: x}\n").as_bytes())
                    .is_none()
            );
        }
    }

    #[test]
    fn env_text_repeated_through_aliases_has_a_limit() {
        // Inspection charges this text as one short number, but GitHub and the plan keep all of it.
        let zeros = format!("0b{}", "0".repeat(40 * 1024));
        let accepted = |aliases: usize| {
            let job = format!("    env: &e {{A: {zeros}}}\n");
            let steps = "      - {env: *e, run: x}\n".repeat(aliases);
            try_literal_plan_arm64(flow("", &job, &steps).as_bytes()).is_ok()
        };
        // At most twice the file plus 64 KiB: three copies fit and four do not.
        assert!(accepted(2));
        assert!(!accepted(3));
    }

    #[test]
    fn env_refuses_what_github_would_change_or_the_guest_cannot_give() {
        let refusal = |env: &str| {
            let step = "      - run: x\n";
            let [wf, job, step] = [
                flow(&format!("env: {env}\n"), "", step),
                flow("", &format!("    env: {env}\n"), step),
                flow("", "", &format!("      - {{env: {env}, run: x}}\n")),
            ]
            .map(|raw| try_literal_plan_arm64(raw.as_bytes()).err());
            assert!(wf == job && job == step, "{env}");
            step
        };
        #[rustfmt::skip]
        let accepted = [
            "{}", "{_a1: 0}", "{A: 0.0.1}", "{A: 1_000}", "{A: 0b11}", "{A: 999999999999999}", "{A: 'null'}",
            "{A: '3.10'}", "{A: '010'}", "{A: '-0'}", "{A: '1e400'}", "{A: 'True'}", "{A: &v b, B: *v}",
            // GitHub reads these unquoted texts as strings.
            "{A: TrUe}", "{A: nUlL}", "{A: .Nan}", "{A: 0xdeadbeef-build}", "{A: 0o8}", "{A: 0X1F}", "{A: 0x}",
        ];
        for env in accepted {
            assert_eq!(refusal(env), None, "{env}");
        }
        #[rustfmt::skip]
        let refused = [
            "~", "[]", "x", "'${{ x }}'", "{A: ~}", "{A: }", "{A: null}", "{A: []}", "{A: {}}",
            // GitHub turns each of these into other text, such as `Infinity` for `1e400`, or an error.
            "{A: 1.50}", "{A: 1.}", "{A: .5}", "{A: 1e400}", "{A: -1E+400}", "{A: .inf}", "{A: -.INF}", "{A: .nan}",
            "{A: 010}", "{A: -01.5}", "{A: -0}", "{A: -00}", "{A: +5}", "{A: 1000000000000000}", "{A: 0x1F}", "{A: 0xFFFFFFFF}",
            "{A: 0x123456789012345678901234567890123}", "{A: 0o17}", "{A: True}", "{A: FALSE}", "{A: &v 1e400, B: *v}",
            "{A: '${{ x }}'}", "{A: \"a\\0\"}", "{A: b, A: c}", "{A: b, a: c}",
            "{1A: b}", "{A-B: b}", "{'': b}", "{'A=B': c}", "{True: b}", "{GITHUB_SHA: b}", "{RUNNER_OS: b}",
        ];
        for env in refused {
            assert_eq!(refusal(env), Some(Refusal::Shape), "{env}");
        }
        // The check covers the whole file, so a quoted value is refused if its text is unquoted elsewhere.
        let elsewhere = flow("", "", "      - {env: {A: '-0'}, run: -0}\n");
        let refused = try_literal_plan_arm64(elsewhere.as_bytes()).err();
        assert_eq!(refused, Some(Refusal::Shape));
    }

    #[test]
    fn refuses_an_escaped_slash_only_in_double_quoted_text() {
        let base = source("echo a");
        let run = |text: &str| base.replace("echo a", text);
        let refused = [
            run(r#""echo a\/b""#),
            run(r#""echo é, \\\/b""#),
            run("\"echo a \\\n          \\/b\""),
            run(r#"&x "echo a\/b""#),
            format!("name: \"a\\/b\"\n{base}"),
            base.replace("  a:\n", "  \"\\/\":\n"),
        ];
        for raw in refused {
            assert!(literal_plan(raw.as_bytes()).is_none(), "{raw}");
        }
        for (text, script) in [
            (r#""echo é, a\\/b""#, r"echo é, a\/b"),
            (r#""echo \"a/b\"""#, r#"echo "a/b""#),
            (r"'echo a\/b'", r"echo a\/b"),
            (r#"echo "a\/b""#, r#"echo "a\/b""#),
            ("|-\n          echo \"a\\/b\"", r#"echo "a\/b""#),
            (r#""echo a" # "\/""#, "echo a"),
        ] {
            let plan = literal_plan(run(text).as_bytes()).expect(text);
            assert_eq!(plan.jobs["a"], vec![script], "{text}");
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

    // Declares `wf` and `job` defaults (whole lines) around `steps`, on an arm64 job `a`.
    fn flow(wf: &str, job: &str, steps: &str) -> String {
        format!(
            "on: push\n{wf}jobs:\n  a:\n    runs-on: ubuntu-24.04-arm\n{job}    steps:\n{steps}"
        )
    }

    #[test]
    fn resolves_each_steps_shell_by_step_then_job_then_workflow() {
        use RunShell::{Bash, BashDefault, Sh};
        let default = |shell: &str| format!("defaults: {{run: {{shell: {shell}}}}}\n");
        let job = |shell: &str| format!("    {}", default(shell));
        let steps = "      - run: echo a\n      - shell: sh\n        run: echo b\n      - shell: bash\n        run: echo c\n";
        let none = String::new();
        for (wf, job, want) in [
            (&none, &none, [BashDefault, Sh, Bash]),
            (&default("sh"), &none, [Sh, Sh, Bash]),
            (&default("bash"), &none, [Bash, Sh, Bash]),
            (&none, &job("bash"), [Bash, Sh, Bash]),
            (&none, &job("sh"), [Sh, Sh, Bash]),
            (&default("bash"), &job("sh"), [Sh, Sh, Bash]),
            (&default("sh"), &job("bash"), [Bash, Sh, Bash]),
        ] {
            let mut plan = try_literal_plan_arm64(flow(wf, job, steps).as_bytes())
                .unwrap_or_else(|_| panic!("{wf}{job}"));
            assert_eq!(plan.shells("a"), Some(want.to_vec()), "{wf}{job}");
            let scripts = ["echo a", "echo b", "echo c"].map(String::from);
            assert_eq!(plan.take_scripts("a"), Some(scripts.to_vec()));
        }
        let plan = try_literal_plan_arm64(flow("", "", steps).as_bytes()).unwrap();
        assert_eq!(plan.shells("missing"), None);
    }

    #[test]
    fn refuses_any_other_shell_declared_anywhere_even_when_overridden() {
        let step = |shell: &str| format!("      - shell: {shell}\n        run: echo a\n");
        for bad in [
            "BASH",
            "pwsh",
            "python",
            "cmd",
            "null",
            "'bash {0}'",
            "'${{ x }}'",
            "!sh ",
            "!bash ",
            "!x bash",
        ] {
            let default = format!("defaults: {{run: {{shell: {bad}}}}}\n");
            for raw in [
                flow(&default, "", &step("sh")),
                flow("", &format!("    {default}"), &step("bash")),
                flow("", "", &step(bad)),
                flow("", "", &(step("sh") + &step(bad))),
            ] {
                let refusal = try_literal_plan_arm64(raw.as_bytes()).err();
                assert_eq!(refusal, Some(Refusal::Shape), "{raw}");
            }
        }
    }

    #[test]
    fn only_the_run_entry_point_accepts_bash_and_missing_shells() {
        let sh = "      - shell: sh\n        run: echo a\n";
        let default = |shell: &str| format!("defaults: {{run: {{shell: {shell}}}}}\n");
        let overridden = |wf: &str, job: &str| flow(wf, job, sh);
        let bash_job = format!("    {}", default("bash"));
        let sh_job = format!("    {}", default("sh"));
        let refused = [
            flow("", "", "      - shell: bash\n        run: echo a\n"),
            flow("", "", "      - run: echo a\n"),
            overridden(&default("bash"), ""),
            overridden("", &bash_job),
            overridden(&default("bash"), &sh_job),
            flow(&default("bash"), "", "      - run: echo a\n"),
        ];
        let control = [overridden("", ""), overridden(&default("sh"), &sh_job)];
        for raw in refused.iter().chain(&control) {
            let x64 = raw.replace("ubuntu-24.04-arm", "ubuntu-24.04");
            let accepted = control.contains(raw);
            assert_eq!(
                literal_plan_arm64(raw.as_bytes()).is_some(),
                accepted,
                "{raw}"
            );
            assert_eq!(literal_plan(x64.as_bytes()).is_some(), accepted, "{raw}");
            assert!(try_literal_plan_arm64(raw.as_bytes()).is_ok(), "{raw}");
        }
        // A bash default in another job is also refused, even though this job is all sh.
        let other = overridden("", "")
            + "  b:\n    runs-on: ubuntu-24.04-arm\n    defaults: {run: {shell: bash}}\n    steps:\n"
            + sh;
        assert!(literal_plan_arm64(other.as_bytes()).is_none());
        assert!(try_literal_plan_arm64(other.as_bytes()).is_ok());
        // With bash accepted, only the refused script in the first job is left.
        let mixed = other.replacen("echo a", "echo ${{ x }}", 1);
        assert!(literal_plan_arm64(mixed.as_bytes()).is_none());
        let script = Refusal::Script {
            job: "a".to_owned(),
            step: 1,
            construct: Construct::Expression,
        };
        assert_eq!(try_literal_plan_arm64(mixed.as_bytes()).err(), Some(script));
    }

    #[test]
    fn refuses_yaml_tags_and_repeated_anchors_that_the_typed_decode_hides() {
        let steps = |shell: &str, run: &str| {
            flow(
                "",
                "",
                &format!("      - shell: {shell}\n        run: {run}\n"),
            )
        };
        let sh = |runs: &[&str]| {
            let step = |run: &&str| format!("      - {{shell: sh, run: {run}}}\n");
            flow("", "", &runs.iter().map(step).collect::<String>())
        };
        let mut refused = vec![
            steps("!!map bash", "echo a"),
            steps("sh", "!!str echo a"),
            steps("sh", "!<tag:yaml.org,2002:str> echo a"),
            "%TAG !e! tag:yaml.org,2002:\n---\n".to_owned() + &steps("!e!str sh", "echo a"),
            steps("sh", "echo a").replace("steps:", "steps: !!seq"),
            steps("sh", "echo a").replace("jobs:", "!!str jobs:"),
            // serde_yaml resolves this `*s` to `echo c`, but GitHub to `echo b`.
            sh(&["&s echo a", "&s echo b", "&t echo c", "*s"]),
            // serde_yaml sees `*r` and a second `&s` or a tag here, not an alias named `r:&s`.
            sh(&["&s echo a"]).replace("run:", "&r run:") + "      - {shell: sh, *r:&s echo b}\n",
            sh(&["echo a"]).replace("run:", "&r run:") + "      - {shell: sh, *r:!!str echo b}\n",
            sh(&["echo a"]).replace("shell", "?!!str shell"),
            sh(&["echo a", "echo b"]).replace("shell", "?&s shell"),
            // Without the added spaces, libyaml-safer panics at this tag.
            flow(
                "",
                "    needs: [!x,]\n",
                "      - {shell: sh, run: echo a}\n",
            ),
        ];
        // serde_yaml ends a comment at these, so it sees the tagged step.
        for end in ['\u{85}', '\u{2028}', '\u{2029}'] {
            let hidden = format!("      # x{end}      - {{shell: !!map sh, run: echo b}}\n");
            refused.push(sh(&["echo a"]) + &hidden);
        }
        for raw in refused {
            let refusal = try_literal_plan_arm64(raw.as_bytes()).err();
            assert_eq!(refusal, Some(Refusal::Shape), "{raw}");
            assert!(literal_plan_arm64(raw.as_bytes()).is_none(), "{raw}");
        }
        let accepted = [
            // Tag and anchor characters inside text are not YAML tags or anchors.
            steps("sh", "|\n          !!str &a *a\n          true && ! false"),
            steps("sh", "'!!str &a &a'"),
            sh(&["&s echo a", "&t echo b", "*s"]),
            steps("\tsh", "echo a, b\u{85}"),
            // Without the added newline, libyaml-safer panics at the end of this file.
            steps("sh", "|\n          echo a").trim_end().to_owned(),
            flow(
                "",
                "",
                "      - &a {shell: &s sh, run: echo a}\n      - *a\n      - {shell: *s, run: x}\n",
            ),
        ];
        for raw in accepted {
            assert!(literal_plan_arm64(raw.as_bytes()).is_some(), "{raw}");
        }
    }
}
