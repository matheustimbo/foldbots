//! Strings, lists, and maps with a bound, as every input of the contract has.
//!
//! The bound is part of the type, so the schema carries it (`maxLength`, `maxItems`,
//! `maxProperties`) and the generated TypeScript and Dart enforce the same one. A string is
//! counted in Unicode code points, as JSON Schema counts `maxLength`. Decoding refuses a value
//! over its bound. A writer builds one through [`Text::new`] or [`List::new`], which refuse too.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;

/// A value over its bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverBound {
    pub bound: usize,
    pub found: usize,
    pub what: &'static str,
}

impl fmt::Display for OverBound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "expected at most {} {}, got {}",
            self.bound, self.what, self.found
        )
    }
}

impl std::error::Error for OverBound {}

/// Whether `s` holds at most `max` code points. A string has at least as many UTF-8 bytes as
/// code points, so a short one is not counted.
pub(crate) fn fits(s: &str, max: usize) -> Result<(), OverBound> {
    if s.len() <= max {
        return Ok(());
    }
    let found = s.chars().count();
    if found <= max {
        Ok(())
    } else {
        Err(OverBound {
            bound: max,
            found,
            what: "characters",
        })
    }
}

/// Text of at most `MAX` Unicode code points.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Text<const MAX: usize>(String);

impl<const MAX: usize> Text<MAX> {
    pub fn new(text: impl Into<String>) -> Result<Self, OverBound> {
        let text = text.into();
        fits(&text, MAX)?;
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl<const MAX: usize> Deref for Text<MAX> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> Serialize for Text<MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(d)?).map_err(de::Error::custom)
    }
}

impl<const MAX: usize> JsonSchema for Text<MAX> {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        format!("Text{MAX}").into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "maxLength": MAX })
    }
}

/// A list of at most `MAX` items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List<T, const MAX: usize>(Vec<T>);

impl<T, const MAX: usize> List<T, MAX> {
    pub fn new(items: Vec<T>) -> Result<Self, OverBound> {
        if items.len() <= MAX {
            Ok(Self(items))
        } else {
            Err(OverBound {
                bound: MAX,
                found: items.len(),
                what: "items",
            })
        }
    }

    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<T, const MAX: usize> Default for List<T, MAX> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const MAX: usize> Deref for List<T, MAX> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T: Serialize, const MAX: usize> Serialize for List<T, MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for List<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(Vec::deserialize(d)?).map_err(de::Error::custom)
    }
}

impl<T: JsonSchema, const MAX: usize> JsonSchema for List<T, MAX> {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        format!("List{MAX}_{}", T::schema_name()).into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let items = generator.subschema_for::<T>();
        json_schema!({ "type": "array", "items": items, "maxItems": MAX })
    }
}

/// A map from text keys of at most `KEY_MAX` code points to values, with at most `MAX` entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMap<V, const MAX: usize, const KEY_MAX: usize>(BTreeMap<String, V>);

impl<V, const MAX: usize, const KEY_MAX: usize> TextMap<V, MAX, KEY_MAX> {
    pub fn new(entries: BTreeMap<String, V>) -> Result<Self, OverBound> {
        if entries.len() > MAX {
            return Err(OverBound {
                bound: MAX,
                found: entries.len(),
                what: "entries",
            });
        }
        entries.keys().try_for_each(|key| fits(key, KEY_MAX))?;
        Ok(Self(entries))
    }
}

impl<V, const MAX: usize, const KEY_MAX: usize> Default for TextMap<V, MAX, KEY_MAX> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<V, const MAX: usize, const KEY_MAX: usize> Deref for TextMap<V, MAX, KEY_MAX> {
    type Target = BTreeMap<String, V>;
    fn deref(&self) -> &BTreeMap<String, V> {
        &self.0
    }
}

impl<V: Serialize, const MAX: usize, const KEY_MAX: usize> Serialize for TextMap<V, MAX, KEY_MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, V: Deserialize<'de>, const MAX: usize, const KEY_MAX: usize> Deserialize<'de>
    for TextMap<V, MAX, KEY_MAX>
{
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(BTreeMap::deserialize(d)?).map_err(de::Error::custom)
    }
}

impl<V: JsonSchema, const MAX: usize, const KEY_MAX: usize> JsonSchema
    for TextMap<V, MAX, KEY_MAX>
{
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        format!("TextMap{MAX}_{KEY_MAX}_{}", V::schema_name()).into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let values = generator.subschema_for::<V>();
        json_schema!({
            "type": "object",
            "additionalProperties": values,
            "maxProperties": MAX,
            "propertyNames": { "maxLength": KEY_MAX },
        })
    }
}
