//! Step `env` and `with` mappings, retained as source values and never bound or passed.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{
    DeserializeSeed, Deserializer, EnumAccess, Error as _, IgnoredAny, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};
use serde_yaml::Value;
use wsr_types::inspection::{SourceText, StepValue};

use crate::NON_STRING;
use crate::diagnostic::Error;

const AMPLIFIED: &str = "env, with and secrets values expand beyond twice the workflow source size plus 64 KiB through YAML aliases; not inspected yet";
const EXPRESSION: &str = "expression is unevaluated; dynamic inspection is not supported yet";

/// Read an `env`, `with` or `secrets` mapping. Its keys and values must be scalars, so the contents of
/// a list, mapping or tagged value in their place are skipped, and no decoder error can name them.
/// [`decode`] then rejects the empty list kept instead.
pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    d.deserialize_any(Input { entry: false }).map(Some)
}

/// The mapping itself, or a key or value in it.
struct Input {
    entry: bool,
}

impl<'de> DeserializeSeed<'de> for Input {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Input {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("any YAML value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        while items.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Value::Sequence(Vec::new()))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        if !self.entry {
            return serde_yaml::Mapping::deserialize(MapAccessDeserializer::new(Entries(map)))
                .map(Value::Mapping);
        }
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Value::Sequence(Vec::new()))
    }

    fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<Value, A::Error> {
        let (_, contents) = tagged.variant::<IgnoredAny>()?;
        contents.newtype_variant::<IgnoredAny>()?;
        Ok(Value::Sequence(Vec::new()))
    }
}

/// Reads each key and value as an [`Input`] entry, leaving repeated keys to `serde_yaml::Mapping`.
struct Entries<A>(A);

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Entries<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        let key = self.0.next_key_seed(Input { entry: true })?;
        key.map(|key| seed.deserialize(key).map_err(A::Error::custom))
            .transpose()
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        let value = self.0.next_value_seed(Input { entry: true })?;
        seed.deserialize(value).map_err(A::Error::custom)
    }
}

// The pinned schema's `step-env`/`step-with`: nonempty string keys, unique ignoring case, and loose
// string values, so YAML numbers and booleans are valid and keep their type here.
pub(crate) fn decode(
    route: &str,
    value: serde_yaml::Value,
) -> Result<BTreeMap<String, StepValue>, Error> {
    // A mapping is charged whole before it is consumed, like a matrix, so aliases cannot amplify it.
    if matches!(value, serde_yaml::Value::Mapping(_)) {
        let mut budget = crate::INPUTS.get();
        if !crate::strategy::within(&value, &mut budget) {
            return Err(Error::unsupported(route, AMPLIFIED));
        }
        crate::INPUTS.set(budget);
    }
    let entries = match value {
        serde_yaml::Value::Mapping(entries) => entries,
        serde_yaml::Value::String(text) if text.contains("${{") => {
            return Err(Error::unsupported(route, EXPRESSION));
        }
        _ => return Err(Error::invalid(route, "expected a mapping")),
    };
    let mut values = BTreeMap::new();
    let mut spellings = BTreeMap::new();
    for (key, value) in entries {
        let key = match key {
            serde_yaml::Value::String(key) if !key.is_empty() => key,
            // The pinned parser converts other scalar keys to strings.
            serde_yaml::Value::Bool(_) | serde_yaml::Value::Number(_) => {
                return Err(Error::unsupported(
                    route,
                    "non-string key is not inspected yet",
                ));
            }
            _ => return Err(Error::invalid(route, "expected a nonempty string key")),
        };
        let field = format!("{route}.{key}");
        if key.contains("${{") {
            return Err(Error::unsupported(field, EXPRESSION));
        }
        if let Some(first) = spellings.insert(key.to_uppercase(), key.clone()) {
            return Err(Error::invalid(
                field,
                format_args!(
                    "duplicate key '{}'; already defined as '{}'",
                    key.escape_debug(),
                    first.escape_debug()
                ),
            ));
        }
        let value = match value {
            serde_yaml::Value::String(text) if text.contains("${{") => {
                StepValue::Text(SourceText::Unevaluated(text))
            }
            serde_yaml::Value::String(text) => StepValue::Text(SourceText::Literal(text)),
            serde_yaml::Value::Bool(value) => StepValue::Boolean(value),
            serde_yaml::Value::Number(value) => StepValue::Number(value.to_string()),
            // The pinned reader converts a null value to an empty string.
            serde_yaml::Value::Null => return Err(Error::unsupported(field, NON_STRING)),
            _ => {
                return Err(Error::invalid(
                    field,
                    "expected a string, number or boolean",
                ));
            }
        };
        values.insert(key, value);
    }
    Ok(values)
}
