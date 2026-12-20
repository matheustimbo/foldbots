//! What the fixtures hold, read along the schema. A union member or an enum value is named with
//! its type (`SuspendReason.rateLimited`), so two types that share a tag are counted apart. An
//! integer is named with the field that holds it (`Reaction.count`).

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Seen {
    pub kinds: BTreeSet<String>,
    pub integers: BTreeMap<String, BTreeSet<i64>>,
    pub uint64s: BTreeSet<String>,
}

pub struct Schema<'a> {
    defs: &'a Map<String, Value>,
}

const INTEGER_FORMATS: [(&str, i64, i64); 6] = [
    ("int8", i8::MIN as i64, i8::MAX as i64),
    ("uint8", 0, u8::MAX as i64),
    ("int16", i16::MIN as i64, i16::MAX as i64),
    ("uint16", 0, u16::MAX as i64),
    ("int32", i32::MIN as i64, i32::MAX as i64),
    ("uint32", 0, u32::MAX as i64),
];

/// The tag values a union member or an enum member stands for. The open member stands for none.
fn tags(member: &Value) -> Vec<&str> {
    let tag = member["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, p)| p["const"].as_str());
    let value = member["const"].as_str().into_iter();
    let values = member["enum"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    tag.chain(value).chain(values).collect()
}

/// The property that holds the tag of a union member.
fn tag_property(member: &Value) -> Option<(&String, &str)> {
    member["properties"]
        .as_object()?
        .iter()
        .find_map(|(prop, p)| Some((prop, p["const"].as_str()?)))
}

/// A field's integer format, through arrays, maps, and nullability.
fn integer_format(field: &Value) -> Option<&str> {
    if !field.is_object() {
        return None;
    }
    if field["type"] == "integer"
        || field["type"]
            .as_array()
            .is_some_and(|t| t.contains(&"integer".into()))
    {
        return field["format"].as_str();
    }
    let inner = field["anyOf"].as_array().into_iter().flatten();
    inner
        .chain([&field["items"], &field["additionalProperties"]])
        .find_map(integer_format)
}

impl<'a> Schema<'a> {
    pub fn new(schema: &'a Value) -> Self {
        Self {
            defs: schema["$defs"].as_object().expect("the schema has $defs"),
        }
    }

    /// Every union member and every enum value.
    pub fn kinds(&self) -> BTreeSet<String> {
        self.defs
            .iter()
            .flat_map(|(name, def)| {
                def["anyOf"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(tags)
                    .map(move |tag| format!("{name}.{tag}"))
            })
            .collect()
    }

    /// The lowest and the highest value of every integer field.
    pub fn integer_bounds(&self) -> BTreeMap<String, [i64; 2]> {
        let mut bounds = BTreeMap::new();
        for (name, def) in self.defs {
            let members = def["anyOf"].as_array().into_iter().flatten();
            let owners = members
                .filter(|m| m["$ref"].is_null())
                .filter_map(|m| Some((format!("{name}.{}", tag_property(m)?.1), m)));
            for (owner, schema) in owners.chain([(name.clone(), def)]) {
                for (field, p) in schema["properties"].as_object().into_iter().flatten() {
                    let range = integer_format(p)
                        .and_then(|f| INTEGER_FORMATS.iter().find(|(name, ..)| *name == f));
                    if let Some((_, min, max)) = range {
                        bounds.insert(format!("{owner}.{field}"), [*min, *max]);
                    }
                }
            }
        }
        bounds
    }

    /// Records what `value`, a value of the type `def`, holds.
    pub fn walk(&self, def: &str, value: &Value, seen: &mut Seen) {
        let schema = &self.defs[def];
        if let Some(members) = schema["anyOf"].as_array() {
            for member in members {
                if let Value::String(s) = value
                    && tags(member).contains(&s.as_str())
                {
                    seen.kinds.insert(format!("{def}.{s}"));
                }
                let Some((prop, tag)) = tag_property(member) else {
                    continue;
                };
                if value[prop] != tag {
                    continue;
                }
                seen.kinds.insert(format!("{def}.{tag}"));
                match member["$ref"].as_str() {
                    Some(target) => self.walk(target.trim_start_matches("#/$defs/"), value, seen),
                    None => self.fields(&format!("{def}.{tag}"), member, value, seen),
                }
            }
        } else if schema["pattern"].is_string() {
            seen.uint64s.extend(value.as_str().map(String::from));
        } else {
            self.fields(def, schema, value, seen);
        }
    }

    fn fields(&self, owner: &str, schema: &Value, value: &Value, seen: &mut Seen) {
        for (name, p) in schema["properties"].as_object().into_iter().flatten() {
            self.field(&format!("{owner}.{name}"), p, &value[name], seen);
        }
    }

    fn field(&self, at: &str, schema: &Value, value: &Value, seen: &mut Seen) {
        if let Some(target) = schema["$ref"].as_str() {
            return self.walk(target.trim_start_matches("#/$defs/"), value, seen);
        }
        for inner in schema["anyOf"].as_array().into_iter().flatten() {
            if !value.is_null() && inner["type"] != "null" {
                self.field(at, inner, value, seen);
            }
        }
        match value {
            Value::Number(n) => {
                let entry = seen.integers.entry(at.into()).or_default();
                entry.extend(n.as_i64());
            }
            Value::Array(items) => items
                .iter()
                .for_each(|x| self.field(at, &schema["items"], x, seen)),
            Value::Object(entries) if schema["additionalProperties"].is_object() => entries
                .values()
                .for_each(|x| self.field(at, &schema["additionalProperties"], x, seen)),
            _ => {}
        }
    }
}
