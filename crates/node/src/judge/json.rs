//! Strict JSON for model-call bodies: one reading, and the bytes of that reading.
//!
//! [`parse`] reads with serde_json, which takes UTF-8 only, no byte-order mark, no comment, no
//! trailing comma, no `NaN`, no lone surrogate, and nothing but whitespace after the value. On
//! top of that it refuses a key that appears twice in one object, nesting deeper than
//! [`MAX_JSON_DEPTH`] and more than [`MAX_JSON_VALUES`] values. [`written`] gives the compact
//! bytes of what was read, keys in their order, so what goes upstream is the tree that was
//! judged.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

/// The deepest nesting of arrays and objects a model-call body may have: 64. Tool schemas and
/// tool inputs nest a few levels below the body's own five or six.
pub const MAX_JSON_DEPTH: usize = 64;

/// The most values a model-call body may hold, counting every array, object, string, number,
/// `true`, `false` and `null`: 262,144. A long conversation with a full tool list holds tens of
/// thousands; the bound keeps the tree the exit builds within a few dozen MiB whatever the body.
pub const MAX_JSON_VALUES: usize = 1 << 18;

/// The most memory the tree of one value takes, its share of the arrays and objects that hold
/// it included: a [`Json`] and an object key's place, twice over for the room a growing `Vec`
/// keeps, plus the set that finds a duplicate key. Measured against a body of nothing but
/// values in `tests/integration/memory.rs`.
pub(crate) const TREE_BYTES_PER_VALUE: usize = 160;

/// What judging a body of `len` bytes may hold at most besides the body: its tree, the strings
/// of the tree that are copies (at most the body), and the body written anew, at most `cap`.
pub(crate) fn cost(len: usize, cap: usize) -> usize {
    let values = len.min(MAX_JSON_VALUES);
    values * TREE_BYTES_PER_VALUE + len + cap.min(written_bound(len))
}

/// The most a number grows when written anew: a token is at least one byte, and the longest
/// number serde_json writes is 24, such as `-1.0000000000000001e-300`. `1e15` becomes
/// `1000000000000000.0`, and `10e24` becomes `9.999999999999999e+24`.
pub(crate) const NUMBER_GROWTH: usize = 23;

/// The longest a body of `len` bytes can be once written anew: strings, literals and structure
/// never grow, and each number by at most [`NUMBER_GROWTH`].
fn written_bound(len: usize) -> usize {
    len + NUMBER_GROWTH * len.min(MAX_JSON_VALUES)
}

/// A JSON value read from a body. Strings borrow from the body where they hold no escape.
#[derive(Debug, PartialEq)]
pub(crate) enum Json<'a> {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(Cow<'a, str>),
    Array(Vec<Json<'a>>),
    Object(Vec<(Cow<'a, str>, Json<'a>)>),
}

impl<'a> Json<'a> {
    /// The value of `key`, when this is an object that has it.
    pub(crate) fn get(&self, key: &str) -> Option<&Json<'a>> {
        match self {
            Json::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }
}

/// Why a body is not one strict JSON value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Broken {
    NotJson,
    DuplicateKey,
    TooDeep,
    TooManyValues,
}

/// Reads `bytes` as one strict JSON value.
pub(crate) fn parse(bytes: &[u8]) -> Result<Json<'_>, Broken> {
    let reader = Reader::default();
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let read = ValueSeed(&reader)
        .deserialize(&mut deserializer)
        .and_then(|value| deserializer.end().map(|()| value));
    read.map_err(|_| reader.broken.get().unwrap_or(Broken::NotJson))
}

/// The compact bytes of `value`, or `None` when they are `sent` already. A provider's SDK sends
/// compact JSON, so the body it sent is usually the body to forward, and is not copied. Bytes
/// longer than `cap` are [`TooLarge`]: a number can grow when written anew, by up to
/// [`NUMBER_GROWTH`] bytes.
pub(crate) fn written(
    value: &Json<'_>,
    sent: &[u8],
    cap: usize,
) -> Result<Option<Vec<u8>>, TooLarge> {
    let mut same = Same { sent, at: 0 };
    // Writing fails only where the bytes part from `sent`, or on a map key that is not a string,
    // and every key here is.
    if serde_json::to_writer(&mut same, value).is_ok() && same.at == sent.len() {
        return Ok(None);
    }
    let mut capped = Capped {
        bytes: Vec::new(),
        cap,
    };
    match serde_json::to_writer(&mut capped, value) {
        Ok(()) => Ok(Some(capped.bytes)),
        Err(_) => Err(TooLarge),
    }
}

/// The bytes a body is written anew into would pass the cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TooLarge;

/// A writer that fails rather than hold more than `cap` bytes.
struct Capped {
    bytes: Vec<u8>,
    cap: usize,
}

impl std::io::Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.cap - self.bytes.len() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A writer that only checks that what it is given is `sent`, in order.
struct Same<'s> {
    sent: &'s [u8],
    at: usize,
}

impl std::io::Write for Same<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let end = self.at + bytes.len();
        if self.sent.get(self.at..end) != Some(bytes) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.at = end;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Reader {
    depth: Cell<usize>,
    values: Cell<usize>,
    broken: Cell<Option<Broken>>,
}

impl Reader {
    fn fail<E: de::Error>(&self, broken: Broken) -> E {
        self.broken.set(Some(broken));
        E::custom(BrokenMessage(broken))
    }

    fn count<E: de::Error>(&self) -> Result<(), E> {
        let values = self.values.get() + 1;
        if values > MAX_JSON_VALUES {
            return Err(self.fail(Broken::TooManyValues));
        }
        self.values.set(values);
        Ok(())
    }

    fn enter<E: de::Error>(&self) -> Result<(), E> {
        self.count()?;
        let depth = self.depth.get() + 1;
        if depth > MAX_JSON_DEPTH {
            return Err(self.fail(Broken::TooDeep));
        }
        self.depth.set(depth);
        Ok(())
    }

    fn leave(&self) {
        self.depth.set(self.depth.get() - 1);
    }
}

struct BrokenMessage(Broken);

impl fmt::Display for BrokenMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

struct ValueSeed<'r>(&'r Reader);

impl<'de> DeserializeSeed<'de> for ValueSeed<'_> {
    type Value = Json<'de>;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Json<'de>, D::Error> {
        deserializer.deserialize_any(ValueVisitor(self.0))
    }
}

struct ValueVisitor<'r>(&'r Reader);

impl<'de> Visitor<'de> for ValueVisitor<'_> {
    type Value = Json<'de>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::Null)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::Bool(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::Number(value.into()))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::Number(value.into()))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Json<'de>, E> {
        self.0.count()?;
        // JSON text has no NaN or infinity, so this is always a number.
        serde_json::Number::from_f64(value)
            .map(Json::Number)
            .ok_or_else(|| self.0.fail(Broken::NotJson))
    }

    fn visit_borrowed_str<E: de::Error>(self, value: &'de str) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::String(Cow::Borrowed(value)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Json<'de>, E> {
        self.0.count()?;
        Ok(Json::String(Cow::Owned(value.to_owned())))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json<'de>, A::Error> {
        self.0.enter()?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(ValueSeed(self.0))? {
            items.push(item);
        }
        self.0.leave();
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json<'de>, A::Error> {
        self.0.enter()?;
        let mut entries: Vec<(Cow<'de, str>, Json<'de>)> = Vec::new();
        while let Some(key) = map.next_key_seed(KeySeed)? {
            let value = map.next_value_seed(ValueSeed(self.0))?;
            entries.push((key, value));
        }
        if has_duplicate(&entries) {
            return Err(self.0.fail(Broken::DuplicateKey));
        }
        self.0.leave();
        Ok(Json::Object(entries))
    }
}

fn has_duplicate(entries: &[(Cow<'_, str>, Json<'_>)]) -> bool {
    let mut seen = HashSet::with_capacity(entries.len());
    entries.iter().any(|(key, _)| !seen.insert(key.as_ref()))
}

struct KeySeed;

impl<'de> DeserializeSeed<'de> for KeySeed {
    type Value = Cow<'de, str>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Cow<'de, str>, D::Error> {
        deserializer.deserialize_str(KeyVisitor)
    }
}

struct KeyVisitor;

impl<'de> Visitor<'de> for KeyVisitor {
    type Value = Cow<'de, str>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object key")
    }

    fn visit_borrowed_str<E: de::Error>(self, value: &'de str) -> Result<Cow<'de, str>, E> {
        Ok(Cow::Borrowed(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Cow<'de, str>, E> {
        Ok(Cow::Owned(value.to_owned()))
    }
}

impl Serialize for Json<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Null => serializer.serialize_unit(),
            Json::Bool(value) => serializer.serialize_bool(*value),
            Json::Number(value) => value.serialize(serializer),
            Json::String(value) => serializer.serialize_str(value),
            Json::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Json::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key.as_ref(), value)?;
                }
                map.end()
            }
        }
    }
}
