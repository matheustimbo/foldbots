//! Reading one line of JSON within its limits, and writing what passes.

use std::borrow::Cow;
use std::io;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::ser::{Formatter, Serializer};

use super::Rule;

/// The most lists and objects open at once in a line.
pub const DEPTH: usize = 32;

/// The most values in a line, counting every list, object, string, number, `true`, `false` and
/// `null`, and no key.
pub const VALUES: usize = 200_000;

/// Reads `bytes` as one JSON value.
///
/// Depth and values are measured over the bytes first, so a line past either bound is refused
/// before anything is built. An object with the same key twice is refused: whichever of the two
/// a reader keeps, the engine never writes such a line, and dropping one unseen would drop a
/// credential the filter must remember.
pub fn read(bytes: &[u8]) -> Result<Value, Rule> {
    build(bytes, measure(bytes)?)
}

/// The value of a line that [`measure`] passed, and found to write this many members.
pub fn build(bytes: &[u8], written: usize) -> Result<Value, Rule> {
    // The message of this error can quote the line, so it goes nowhere.
    let value = serde_json::from_slice(bytes).map_err(|_| Rule::NotJson)?;
    if members(&value) == written {
        Ok(value)
    } else {
        Err(Rule::SameKeyTwice)
    }
}

/// Checks [`DEPTH`] and [`VALUES`] in one pass that builds nothing, and returns how many members
/// the objects of the line write. The counts are exact for valid JSON; for anything else the
/// parser stops at the fault, having built no more than was counted before it.
pub fn measure(bytes: &[u8]) -> Result<usize, Rule> {
    let (mut depth, mut values, mut members) = (0_usize, 0_usize, 0_usize);
    let (mut in_string, mut escaped) = (false, false);
    // At the start of the line, or just after `[` or `{`: what comes next, unless it closes, is
    // a value (or the key of one) that no comma announces.
    let mut first = true;
    for byte in bytes {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let closes = matches!(byte, b']' | b'}');
        if (first && !closes) || *byte == b',' {
            values += 1;
        }
        first = matches!(byte, b'[' | b'{');
        if first {
            depth += 1;
        }
        if closes {
            depth = depth.saturating_sub(1);
        }
        if depth > DEPTH {
            return Err(Rule::TooDeep);
        }
        if values > VALUES {
            return Err(Rule::TooManyValues);
        }
        in_string = *byte == b'"';
        if *byte == b':' {
            members += 1;
        }
    }
    Ok(members)
}

/// The `type` of the object a line holds, read without building the value. None when only
/// [`build`] can say what the line is: it is no object, has no one `type`, or is not JSON.
pub fn type_of(bytes: &[u8]) -> Option<Cow<'_, str>> {
    #[derive(Deserialize)]
    struct Typed<'line> {
        // Borrowed when it can be: one written with an escape cannot.
        #[serde(rename = "type", borrow)]
        kind: Cow<'line, str>,
    }
    serde_json::from_slice::<Typed>(bytes)
        .ok()
        .map(|typed| typed.kind)
}

/// How many members the objects of `value` hold. A key written twice was kept once.
fn members(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter().map(members).sum(),
        Value::Object(map) => map.len() + map.values().map(members).sum::<usize>(),
        _ => 0,
    }
}

/// Appends `value` to `out` as compact JSON that holds no line break of any kind.
pub fn write<T: Serialize + ?Sized>(out: &mut Vec<u8>, value: &T) -> Result<(), Rule> {
    value
        .serialize(&mut Serializer::with_formatter(out, OneLine))
        .map_err(|_| Rule::NotWritten)
}

/// Compact JSON with U+2028 and U+2029 escaped. JSON allows both raw in a string, and some line
/// readers, Node's `readline` among them, end a line at them: a prompt holding one would then
/// reach the provider as two lines, the second written by whoever wrote the prompt.
struct OneLine;

impl Formatter for OneLine {
    fn write_string_fragment<W: io::Write + ?Sized>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        for piece in fragment.split_inclusive(['\u{2028}', '\u{2029}']) {
            if let Some(before) = piece.strip_suffix('\u{2028}') {
                writer.write_all(before.as_bytes())?;
                writer.write_all(b"\\u2028")?;
            } else if let Some(before) = piece.strip_suffix('\u{2029}') {
                writer.write_all(before.as_bytes())?;
                writer.write_all(b"\\u2029")?;
            } else {
                writer.write_all(piece.as_bytes())?;
            }
        }
        Ok(())
    }
}
