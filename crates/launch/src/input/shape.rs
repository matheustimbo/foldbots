//! What a place of a message may hold, and the writing of a value through it.

use serde_json::{Map, Value};

use super::dropped::Dropped;
use super::{Name, Rule, json};

/// The closed set of what one place takes. Anything else is refused.
#[derive(Debug)]
pub enum Shape {
    /// A string of at most this many bytes: free text.
    Text(usize),
    /// One of these strings.
    Word(&'static [&'static str]),
    Bool,
    Null,
    /// A name of 1 to this many bytes: letters and digits of any script, spaces, and what the
    /// names of models and skills are written with.
    Plain(usize),
    /// A whole number, from the first to the second.
    Whole(u64, u64),
    /// The same, as a string of its digits alone.
    Digits(u64, u64),
    /// Any object, of at most this many bytes once written: a tool's own input.
    Free(usize),
    /// Any value, never written. Only a field can be dropped.
    Dropped,
    /// An object, written as `{}` whatever it holds.
    Emptied,
    /// A list of at most this many of one shape.
    List(&'static Shape, usize),
    /// A list of exactly one of this shape.
    One(&'static Shape),
    /// An object with these fields and no other.
    Object(Fields),
    /// An object of at most this many fields, each named as [`Shape::Plain`] of 128 bytes, and
    /// all of one shape.
    Map(&'static Shape, usize),
    /// An object whose field of this name is one of these words, and which has that word's
    /// fields and no other.
    Tagged(&'static str, &'static [(&'static str, Fields)]),
    /// The first of these that [claims](Shape::claims) the value, judged by that one alone, so
    /// a refusal says what is wrong with it. An object is claimed by its first field, so each
    /// starts with one the others lack, and `{}`, which claims any object, comes last.
    OneOf(&'static [Shape]),
}

pub type Fields = &'static [(&'static str, Need, Shape)];

#[derive(Debug, PartialEq, Eq)]
pub enum Need {
    Must,
    May,
}

impl Shape {
    fn claims(&self, value: &Value) -> bool {
        match self {
            Shape::Text(_) => value.is_string(),
            Shape::Bool => value.is_boolean(),
            Shape::Null => value.is_null(),
            Shape::List(..) => value.is_array(),
            Shape::Tagged(tag, _) => value.get(tag).is_some(),
            Shape::Object([]) => value.is_object(),
            Shape::Object([(first, ..), ..]) => value.get(first).is_some(),
            _ => false,
        }
    }
}

/// Writes values through shapes. After a refusal, [`Writer::path`] is where it happened.
pub struct Writer<'d> {
    dropped: &'d Dropped,
    /// Field names and tag words of the table, from the outside in, and `[]` for a list's item.
    pub path: Vec<&'static str>,
    pub out: Vec<u8>,
}

impl<'d> Writer<'d> {
    pub fn new(dropped: &'d Dropped) -> Self {
        Writer {
            dropped,
            path: Vec::new(),
            out: Vec::new(),
        }
    }

    /// Appends to `out` what `shape` passes of `value`.
    pub fn write(&mut self, shape: &'static Shape, value: &Value) -> Result<(), Rule> {
        match (shape, value) {
            (Shape::Text(most), Value::String(text)) => {
                if text.len() > *most {
                    return Err(Rule::TooLarge);
                }
                if self.dropped.in_text(text) {
                    return Err(Rule::DroppedCameBack);
                }
                json::write(&mut self.out, text)
            }
            (Shape::Word(words), Value::String(text)) if words.contains(&text.as_str()) => {
                json::write(&mut self.out, text)
            }
            (Shape::Bool, Value::Bool(_)) | (Shape::Null, Value::Null) => {
                json::write(&mut self.out, value)
            }
            (Shape::Plain(most), Value::String(text)) if is_plain(text, *most) => {
                if self.dropped.in_text(text) {
                    return Err(Rule::DroppedCameBack);
                }
                json::write(&mut self.out, text)
            }
            (Shape::Whole(least, most), Value::Number(number))
                if number
                    .as_u64()
                    .is_some_and(|n| (*least..=*most).contains(&n)) =>
            {
                json::write(&mut self.out, number)
            }
            (Shape::Digits(least, most), Value::String(text))
                if text
                    .parse()
                    .is_ok_and(|n| (*least..=*most).contains(&n) && n.to_string() == *text) =>
            {
                json::write(&mut self.out, text)
            }
            (Shape::Free(most), Value::Object(_)) => {
                if self.dropped.in_value(value) {
                    return Err(Rule::DroppedCameBack);
                }
                let before = self.out.len();
                json::write(&mut self.out, value)?;
                if self.out.len() - before > *most {
                    return Err(Rule::TooLarge);
                }
                Ok(())
            }
            (Shape::Emptied, Value::Object(_)) => {
                self.out.extend_from_slice(b"{}");
                Ok(())
            }
            (Shape::List(item, most), Value::Array(items)) => {
                if items.len() > *most {
                    return Err(Rule::TooLarge);
                }
                self.items(item, items)
            }
            (Shape::One(item), Value::Array(items)) if items.len() == 1 => self.items(item, items),
            (Shape::Object(fields), Value::Object(object)) => self.object(None, fields, object),
            (Shape::Map(shape, most), Value::Object(object)) => self.map(shape, *most, object),
            (Shape::Tagged(tag, kinds), Value::Object(object)) => {
                let word = object.get(*tag).ok_or(Rule::Missing(tag))?;
                let Some(text) = word.as_str() else {
                    self.path.push(tag);
                    return Err(Rule::WrongValue);
                };
                let Some((kind, fields)) = kinds.iter().find(|(kind, _)| *kind == text) else {
                    return Err(Rule::Unknown(tag, Name::new(text, self.dropped)));
                };
                self.path.push(kind);
                self.object(Some((tag, kind)), fields, object)?;
                self.path.pop();
                Ok(())
            }
            (Shape::OneOf(shapes), _) => match shapes.iter().find(|shape| shape.claims(value)) {
                Some(shape) => self.write(shape, value),
                None => Err(Rule::WrongValue),
            },
            _ => Err(Rule::WrongValue),
        }
    }

    fn items(&mut self, shape: &'static Shape, items: &[Value]) -> Result<(), Rule> {
        self.path.push("[]");
        self.out.push(b'[');
        for (at, item) in items.iter().enumerate() {
            if at > 0 {
                self.out.push(b',');
            }
            self.write(shape, item)?;
        }
        self.out.push(b']');
        self.path.pop();
        Ok(())
    }

    fn map(
        &mut self,
        shape: &'static Shape,
        most: usize,
        object: &Map<String, Value>,
    ) -> Result<(), Rule> {
        if object.len() > most {
            return Err(Rule::TooLarge);
        }
        self.path.push("[]");
        self.out.push(b'{');
        let mut empty = true;
        for (name, value) in object {
            if !is_plain(name, 128) {
                return Err(Rule::WrongValue);
            }
            if self.dropped.in_text(name) {
                return Err(Rule::DroppedCameBack);
            }
            self.key(&mut empty, name)?;
            self.write(shape, value)?;
        }
        self.out.push(b'}');
        self.path.pop();
        Ok(())
    }

    /// Writes an object's fields in the table's order, after its tag when it has one.
    fn object(
        &mut self,
        tag: Option<(&'static str, &'static str)>,
        fields: Fields,
        object: &Map<String, Value>,
    ) -> Result<(), Rule> {
        let known = |key: &str| {
            tag.is_some_and(|(tag, _)| tag == key) || fields.iter().any(|(name, ..)| *name == key)
        };
        if let Some(key) = object.keys().find(|key| !known(key)) {
            return Err(Rule::Unknown("field", Name::new(key, self.dropped)));
        }
        self.out.push(b'{');
        let mut empty = true;
        if let Some((tag, word)) = tag {
            self.key(&mut empty, tag)?;
            json::write(&mut self.out, word)?;
        }
        for (name, need, shape) in fields {
            let Some(value) = object.get(*name) else {
                if *need == Need::Must {
                    return Err(Rule::Missing(name));
                }
                continue;
            };
            self.path.push(name);
            if let Shape::Dropped = shape {
                // It goes nowhere, but a credential in it says this engine writes it into text.
                if self.dropped.in_value(value) {
                    return Err(Rule::DroppedCameBack);
                }
            } else {
                self.key(&mut empty, name)?;
                self.write(shape, value)?;
            }
            self.path.pop();
        }
        self.out.push(b'}');
        Ok(())
    }

    fn key(&mut self, empty: &mut bool, name: &str) -> Result<(), Rule> {
        if !std::mem::take(empty) {
            self.out.push(b',');
        }
        json::write(&mut self.out, name)?;
        self.out.push(b':');
        Ok(())
    }
}

fn is_plain(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len())
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.:/@+[]".contains(c))
}
