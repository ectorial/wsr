use serde::{Deserialize, Deserializer, de};

use super::{Category, Error, diagnostic};

/// Preserve source shape so diagnostics can distinguish a scalar from a list entry.
#[derive(Default)]
pub(super) enum Needs {
    #[default]
    Missing,
    Scalar(String),
    List(Vec<String>),
}

impl Needs {
    fn location(&self, id: &str, index: usize) -> String {
        match self {
            Self::List(_) => format!("jobs.{id}.needs[{}]", index + 1),
            _ => format!("jobs.{id}.needs"),
        }
    }
    fn values(&self) -> &[String] {
        match self {
            Self::Missing => &[],
            Self::Scalar(value) => std::slice::from_ref(value),
            Self::List(values) => values,
        }
    }

    pub(super) fn into_values(self) -> Vec<String> {
        match self {
            Self::Missing => Vec::new(),
            Self::Scalar(value) => vec![value],
            Self::List(values) => values,
        }
    }
}

pub(super) fn validate(jobs: &std::collections::BTreeMap<String, super::Job>) -> Result<(), Error> {
    for (id, job) in jobs {
        for (index, target) in job.0.needs.values().iter().enumerate() {
            let location = job.0.needs.location(id, index);
            super::check_required(target, &location, Category::Invalid)?;
            if !jobs.contains_key(target) {
                return Err(Error::invalid(
                    location,
                    format_args!("unknown job '{}'", target.escape_debug()),
                ));
            }
        }
    }
    for (id, job) in jobs {
        for (index, target) in job.0.needs.values().iter().enumerate() {
            if target == id {
                return Err(Error::invalid(
                    job.0.needs.location(id, index),
                    format_args!("job '{}' depends on itself", id.escape_debug()),
                ));
            }
        }
    }
    // An explicit DFS stack bounds traversal memory by graph size rather than native stack depth.
    // Completed nodes make diamonds and repeated edges harmless; active nodes identify real cycles.
    enum Visit {
        Active(usize),
        Complete,
    }
    let mut visits = std::collections::BTreeMap::new();
    for root in jobs.keys().map(String::as_str) {
        if matches!(visits.get(root), Some(Visit::Complete)) {
            continue;
        }
        let mut stack = vec![(root, 0)];
        visits.insert(root, Visit::Active(0));
        while let Some((current, next)) = stack.last_mut() {
            let id = *current;
            let needs = &jobs[id].0.needs;
            let Some(target) = needs.values().get(*next) else {
                visits.insert(id, Visit::Complete);
                stack.pop();
                continue;
            };
            let index = *next;
            *next += 1;
            match visits.get(target.as_str()) {
                Some(Visit::Complete) => (),
                Some(Visit::Active(start)) => {
                    let cycle = stack[*start..]
                        .iter()
                        .map(|(id, _)| id.escape_debug().to_string())
                        .chain(std::iter::once(target.escape_debug().to_string()))
                        .collect::<Vec<_>>()
                        .join(" -> ");
                    return Err(Error::invalid(
                        needs.location(id, index),
                        format_args!("dependency cycle: {cycle}"),
                    ));
                }
                None => {
                    visits.insert(target.as_str(), Visit::Active(stack.len()));
                    stack.push((target.as_str(), 0));
                }
            }
        }
    }
    Ok(())
}

const AMPLIFIED: &str = "needs expand beyond twice the workflow source size plus 64 KiB through YAML aliases; not inspected yet";

/// Each dependency is charged its decoded length (empty 1) against the per-inspection budget, as
/// for run scripts, so aliases cannot amplify needs past twice the source plus the allowance; text
/// is not echoed.
fn charge<E: de::Error>(value: &str, route: impl FnOnce() -> String) -> Result<(), E> {
    let Some(rest) = super::NEEDS.get().checked_sub(value.len().max(1)) else {
        return Err(diagnostic::raise(Error::unsupported(route(), AMPLIFIED)));
    };
    super::NEEDS.set(rest);
    Ok(())
}

/// Streams `needs` without materializing a generic value. A wrong type is drained uncharged
/// through `deserialize_any` (keeping the reader's limits), then reported by
/// [`Needs::deserialize`] where the generic value was.
#[derive(Clone, Copy)]
enum Shape {
    Root,
    Entry(usize),
    Drain,
}

type Shaped = Result<Needs, Error>;

impl Shape {
    fn wrong<E>(self) -> Result<Shaped, E> {
        Ok(match self {
            Self::Root => Err(Error::invalid(
                "needs",
                "expected a string or a sequence of strings",
            )),
            Self::Entry(index) => Err(Error::invalid(
                format!("needs[{}]", index + 1),
                "expected a string",
            )),
            Self::Drain => Ok(Needs::Missing),
        })
    }
}

impl<'de> de::Visitor<'de> for Shape {
    type Value = Shaped;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a string or a sequence of strings")
    }
    fn visit_str<E: de::Error>(self, value: &str) -> Result<Shaped, E> {
        match self {
            Self::Drain => return self.wrong(),
            Self::Root => charge(value, || "needs".into())?,
            Self::Entry(index) => charge(value, || format!("needs[{}]", index + 1))?,
        }
        Ok(Ok(Needs::Scalar(value.to_owned())))
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Shaped, A::Error> {
        if !matches!(self, Self::Root) {
            while seq.next_element_seed(Self::Drain)?.is_some() {}
            return self.wrong();
        }
        let (mut values, mut first, mut index) = (Vec::new(), None, 0);
        while let Some(item) = seq.next_element_seed(Self::Entry(index))? {
            index += 1;
            match item {
                Ok(Needs::Scalar(value)) => values.push(value),
                Err(error) => first = first.or(Some(error)),
                Ok(_) => unreachable!("an entry is a scalar or an error"),
            }
        }
        Ok(first.map_or(Ok(Needs::List(values)), Err))
    }
    fn visit_bool<E>(self, _: bool) -> Result<Shaped, E> {
        self.wrong()
    }
    fn visit_i64<E>(self, _: i64) -> Result<Shaped, E> {
        self.wrong()
    }
    fn visit_u64<E>(self, _: u64) -> Result<Shaped, E> {
        self.wrong()
    }
    fn visit_f64<E>(self, _: f64) -> Result<Shaped, E> {
        self.wrong()
    }
    fn visit_unit<E>(self) -> Result<Shaped, E> {
        self.wrong()
    }
    // Draining goes through `deserialize_any`, so the reader's recursion limit still applies.
    fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Shaped, A::Error> {
        while map.next_entry_seed(Self::Drain, Self::Drain)?.is_some() {}
        self.wrong()
    }
    fn visit_enum<A: de::EnumAccess<'de>>(self, data: A) -> Result<Shaped, A::Error> {
        let _ = de::VariantAccess::newtype_variant_seed(
            data.variant_seed(Self::Drain)?.1,
            Self::Drain,
        )?;
        self.wrong()
    }
}

impl<'de> de::DeserializeSeed<'de> for Shape {
    type Value = Shaped;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Shaped, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Deserialize<'de> for Needs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        de::DeserializeSeed::deserialize(Shape::Root, deserializer)?.map_err(diagnostic::raise)
    }
}

#[cfg(test)]
mod tests {
    // An aliased list using more than half the budget (twice the source plus the allowance) passes
    // twice, so each inspection resets it.
    #[test]
    fn budget_resets_per_inspection() {
        let target = "t".repeat(90);
        let list = [target.as_str(); 10].join(", ");
        let jobs: String = (0..60)
            .map(|i| format!("  b{i}: {{needs: *n, runs-on: linux, steps: [{{run: echo}}]}}\n"))
            .collect();
        let raw = format!(
            "on: push\njobs:\n  {target}: {{runs-on: linux, steps: [{{run: echo}}]}}\n  a: {{needs: &n [{list}], runs-on: linux, steps: [{{run: echo}}]}}\n{jobs}"
        );
        for _ in 0..2 {
            super::super::inspect(raw.as_bytes()).unwrap();
        }
    }
}
