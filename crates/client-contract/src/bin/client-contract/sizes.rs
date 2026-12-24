//! The most bytes each kind of frame can take, read off the schema, so every bound in
//! `src/bounds.rs` is checked against [`FRAME_BYTES_MAX`](client_contract::bounds::FRAME_BYTES_MAX).
//!
//! The count is for the contract's own writers (serde_json, `JSON.stringify`, `jsonEncode`), at
//! their worst:
//!
//! - every string at its bound, each code point a control character written `\u00XX`: 6 bytes;
//!   a string held to a shape of ASCII (a timestamp, an approval token) holds only what JSON writes
//!   as is, one byte each. The shape of a folder's name leaves out only `/` and NUL, so it counts as
//!   any string does;
//! - every list and map full, every optional field present, every nullable field filled;
//! - every enum value an unknown one at its bound, every union member the largest one;
//! - an unknown union member at its weight, 22 bytes a unit: a unit is one value or one code
//!   point, and the costliest unit is a number, `-9007199254740991` and a comma, or an object's
//!   one empty key with its quotes and colon and such a number.

use serde_json::{Map, Value};

/// Bytes a code point takes at most, written as `\u00XX`.
const PER_CODE_POINT: u64 = 6;
/// Bytes a unit of an unknown member's weight takes at most.
const PER_UNIT: u64 = 22;

pub struct Sizes<'a> {
    defs: &'a Map<String, Value>,
}

/// One kind of frame and the most bytes it takes.
pub struct Row {
    pub root: &'static str,
    pub kind: String,
    pub bytes: u64,
}

/// The roots, the union each one carries, and the field that holds it.
const ROOTS: [(&str, &str, &str); 3] = [
    ("CommandEnvelope", "Command", "command"),
    ("EventEnvelope", "Event", "event"),
    ("ReplyEnvelope", "Reply", "reply"),
];

impl<'a> Sizes<'a> {
    pub fn new(schema: &'a Value) -> Self {
        Self {
            defs: schema["$defs"].as_object().expect("$defs"),
        }
    }

    /// Every kind of command, event, and reply, with its envelope, largest first.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        for (root, union, field) in ROOTS {
            let members = self.defs[union]["anyOf"].as_array().expect("a union");
            for (i, member) in members.iter().enumerate() {
                let kind = tag(member).unwrap_or_else(|| "(unknown)".into());
                let envelope = &self.defs[root];
                let bytes = self.object(envelope, Some((field, member, i)));
                rows.push(Row { root, kind, bytes });
            }
        }
        rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.kind.cmp(&b.kind)));
        rows
    }

    /// The most bytes a named type takes.
    #[cfg(test)]
    pub fn of(&self, name: &str) -> u64 {
        self.definition(self.def(name))
    }

    fn def(&self, name: &str) -> &'a Value {
        &self.defs[name]
    }

    /// A struct, with one field's union narrowed to one member when `pick` says so.
    fn object(&self, def: &Value, pick: Option<(&str, &Value, usize)>) -> u64 {
        let empty = Map::new();
        let properties = def["properties"].as_object().unwrap_or(&empty);
        let fields: u64 = properties
            .iter()
            .map(|(key, p)| {
                let value = match pick {
                    Some((field, member, _)) if field == key => self.member(member),
                    _ => self.field(p),
                };
                // "key": value
                3 + key.len() as u64 + value
            })
            .sum();
        2 + fields + (properties.len() as u64).saturating_sub(1)
    }

    /// A union member: a tagged struct, inline or by reference, or the unknown member.
    fn member(&self, m: &Value) -> u64 {
        if m["additionalProperties"] == Value::Bool(true) {
            return PER_UNIT * m["x-maxWeight"].as_u64().expect("x-maxWeight");
        }
        let inline = self.object(m, None);
        match m["$ref"].as_str() {
            // The tag, a comma, and the struct's own fields, in one object.
            Some(r) => inline + self.object(self.def(name(r)), None) - 1,
            None => inline,
        }
    }

    /// A field, a list item, or a map value.
    fn field(&self, p: &Value) -> u64 {
        if let Some(r) = p["$ref"].as_str() {
            return self.definition(self.def(name(r)));
        }
        if let Some(any) = p["anyOf"].as_array() {
            // A nullable field: its value, or `null`.
            return any.iter().map(|a| self.field(a)).max().unwrap_or(0).max(4);
        }
        if let Some(c) = p["const"].as_str() {
            return 2 + c.len() as u64;
        }
        let kind = match &p["type"] {
            Value::Array(types) => types
                .iter()
                .find(|t| *t != "null")
                .and_then(Value::as_str)
                .unwrap_or("null"),
            t => t.as_str().unwrap_or_default(),
        };
        match kind {
            "null" => 4,
            "boolean" => 5,
            "string" => string(p["maxLength"].as_u64().expect("maxLength")),
            "integer" => integer(p["format"].as_str().unwrap_or_default()),
            "array" => {
                let n = p["maxItems"].as_u64().expect("maxItems");
                2 + n * self.field(&p["items"]) + n.saturating_sub(1)
            }
            "object" => {
                let n = p["maxProperties"].as_u64().expect("maxProperties");
                let key = string(p["propertyNames"]["maxLength"].as_u64().expect("key bound"));
                2 + n * (key + 1 + self.field(&p["additionalProperties"])) + n.saturating_sub(1)
            }
            other => panic!("no size for a field of type {other}: {p}"),
        }
    }

    /// A named type.
    fn definition(&self, d: &Value) -> u64 {
        if let Some(members) = d["oneOf"].as_array() {
            return members.iter().map(|m| self.field(m)).max().unwrap_or(0);
        }
        if let Some(members) = d["anyOf"].as_array() {
            if members.iter().all(|m| m["type"] == "string") {
                // An enum: its longest value, or an unknown one at its bound.
                return members
                    .iter()
                    .map(|m| match &m["enum"] {
                        Value::Array(values) => values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(|v| 2 + v.len() as u64)
                            .max()
                            .unwrap_or(0),
                        _ => self.field(m),
                    })
                    .max()
                    .unwrap_or(0);
            }
            return members.iter().map(|m| self.member(m)).max().unwrap_or(0);
        }
        // A class that leaves characters out takes all the others, control characters too.
        let any_character = d["pattern"].as_str().is_some_and(|p| p.contains("[^"));
        if d["pattern"].is_string() && !any_character {
            return match d["maxLength"].as_u64() {
                // A shape holds only ASCII letters, digits, and `-_:.`, which JSON writes as is.
                Some(max) => 2 + max,
                None => 22, // a Uint64: 20 digits and quotes
            };
        }
        if d["type"] == "object" {
            return self.object(d, None);
        }
        self.field(d)
    }
}

fn name(reference: &str) -> &str {
    reference.trim_start_matches("#/$defs/")
}

fn tag(member: &Value) -> Option<String> {
    member["properties"]
        .as_object()?
        .values()
        .find_map(|p| p["const"].as_str().map(String::from))
}

fn string(max: u64) -> u64 {
    2 + PER_CODE_POINT * max
}

fn integer(format: &str) -> u64 {
    match format {
        "uint8" => 3,
        "int8" => 4,
        "uint16" => 5,
        "int16" => 6,
        "uint32" => 10,
        "int32" => 11,
        other => panic!("no size for an integer of format {other}"),
    }
}
