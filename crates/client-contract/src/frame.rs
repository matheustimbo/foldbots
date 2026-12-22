//! How every reader reads a frame, the same in Rust, TypeScript, and Dart: the scan, then the
//! types.
//!
//! JSON parsers disagree at the edges. One rounds `100.99999999999999` to 101 and another keeps
//! the fraction, one keeps the first of two equal keys and another the last, one refuses a lone
//! surrogate that another keeps. So no reader trusts its parser with a frame's text. It scans the
//! text first, once, by the rule below, which the crate's `README.md` states in the same words and
//! the generated TypeScript and Dart follow. After the scan no parser has a choice to make.
//!
//! The scan refuses a frame when:
//!
//! - its UTF-8 text is longer than [`FRAME_BYTES_MAX`] bytes;
//! - it is not exactly one JSON value (RFC 8259), with only space, tab, line feed, and carriage
//!   return around and between its parts;
//! - an object or an array opens past level [`FRAME_DEPTH_MAX`], the outermost value being level 1;
//! - an object holds a key twice, compared after its escapes are read;
//! - a number has a fraction or an exponent, is `-0`, or lies outside -(2^53 - 1) to 2^53 - 1;
//! - a string or a key holds a lone surrogate: an escaped high surrogate not followed at once by
//!   an escaped low one, or an escaped low surrogate not preceded at once by an escaped high one.
//!   A UTF-16 string in TypeScript or Dart can also hold a raw one, which is refused the same way.
//!
//! An unknown union member is kept as it arrived, within its union's [`UnknownBound`]: a depth
//! and a weight. The bound is a promise both ways: a newer contract never adds a member that an
//! older reader would refuse for its size.

use crate::bounds::{FRAME_BYTES_MAX, FRAME_DEPTH_MAX, SAFE_INTEGER_MAX, UnknownBound};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

/// A frame that a reader refuses: the scan's reason, or the field that does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameError(String);

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FrameError {}

/// Reads a whole frame from its text: the scan, then the types. The error goes to logs, and a
/// credential can stand in the wrong field, so it names the rule and shows no text it found.
pub(crate) fn from_text<T: DeserializeOwned>(text: &str) -> Result<T, FrameError> {
    scan(text).map_err(FrameError)?;
    serde_json::from_str(text).map_err(|e| FrameError(without_quoted(&e.to_string())))
}

/// `message` without what stands between double quotes. serde quotes a string it finds where it
/// expected something else, escaped as `Debug` writes it. No message of the contract's own holds
/// a double quote.
fn without_quoted(message: &str) -> String {
    let mut kept = String::with_capacity(message.len());
    let mut quoted = false;
    let mut chars = message.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                if quoted {
                    kept.push('…');
                }
            }
            '\\' if quoted => {
                chars.next();
            }
            _ if quoted => {}
            _ => kept.push(c),
        }
    }
    kept
}

/// Reads the body of an HTTP request or answer from its text, as [`from_text`] reads a frame. A
/// body is made of credentials, so its error says only which body it is, and not even the field.
pub(crate) fn body_from_text<T: DeserializeOwned>(name: &str, text: &str) -> Result<T, FrameError> {
    scan(text).map_err(FrameError)?;
    // Read as an object first: serde also fills a struct from a list, which no body is.
    serde_json::from_str::<Map<String, Value>>(text)
        .and_then(|fields| serde_json::from_value(Value::Object(fields)))
        .map_err(|_| FrameError(format!("not the body of a {name}")))
}

/// Checks a frame's text by the rule in this module's docs.
pub(crate) fn scan(text: &str) -> Result<(), String> {
    if text.len() > FRAME_BYTES_MAX {
        return Err(format!(
            "a frame takes at most {FRAME_BYTES_MAX} bytes, this one {}",
            text.len()
        ));
    }
    let mut s = Scanner { text, i: 0 };
    s.space();
    s.value(1)?;
    s.space();
    if s.i == text.len() {
        Ok(())
    } else {
        s.fail("expected the end of the frame")
    }
}

struct Scanner<'a> {
    text: &'a str,
    /// The byte the scan is at.
    i: usize,
}

impl Scanner<'_> {
    fn fail<T>(&self, why: &str) -> Result<T, String> {
        Err(format!("at byte {}: {why}", self.i))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.i).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            self.fail(&format!("expected `{}`", c as char))
        }
    }

    fn value(&mut self, depth: usize) -> Result<(), String> {
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string(None),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.word("true"),
            Some(b'f') => self.word("false"),
            Some(b'n') => self.word("null"),
            _ => self.fail("expected a value"),
        }
    }

    fn open(&mut self, depth: usize) -> Result<(), String> {
        if depth > FRAME_DEPTH_MAX {
            return self.fail(&format!(
                "a frame nests at most {FRAME_DEPTH_MAX} levels of objects and arrays"
            ));
        }
        self.i += 1;
        self.space();
        Ok(())
    }

    /// After an item: a comma and the next one, or the end. Returns whether the end came.
    fn next(&mut self, close: u8) -> Result<bool, String> {
        self.space();
        match self.peek() {
            Some(b',') => {
                self.i += 1;
                self.space();
                Ok(false)
            }
            Some(c) if c == close => {
                self.i += 1;
                Ok(true)
            }
            _ => self.fail(&format!("expected `,` or `{}`", close as char)),
        }
    }

    fn object(&mut self, depth: usize) -> Result<(), String> {
        self.open(depth)?;
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(());
        }
        let mut keys = HashSet::new();
        loop {
            if self.peek() != Some(b'"') {
                return self.fail("expected a key");
            }
            let at = self.i;
            let mut key = String::new();
            self.string(Some(&mut key))?;
            if !keys.insert(key) {
                self.i = at;
                return self.fail("a key appears twice in one object");
            }
            self.space();
            self.eat(b':')?;
            self.space();
            self.value(depth + 1)?;
            if self.next(b'}')? {
                return Ok(());
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<(), String> {
        self.open(depth)?;
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(());
        }
        loop {
            self.value(depth + 1)?;
            if self.next(b']')? {
                return Ok(());
            }
        }
    }

    fn word(&mut self, word: &str) -> Result<(), String> {
        if self.text[self.i..].starts_with(word) {
            self.i += word.len();
            Ok(())
        } else {
            self.fail("expected a value")
        }
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
    }

    fn number(&mut self) -> Result<(), String> {
        let minus = self.peek() == Some(b'-');
        if minus {
            self.i += 1;
        }
        let start = self.i;
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return self.fail("expected a digit"),
        }
        if matches!(self.peek(), Some(b'0'..=b'9')) {
            return self.fail("a number has no leading zero");
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            return self.fail("a number is an integer, written without a fraction or an exponent");
        }
        let digits = &self.text[start..self.i];
        if minus && digits == "0" {
            return self.fail("zero is written 0, not -0");
        }
        let max = SAFE_INTEGER_MAX.to_string();
        if digits.len() > max.len() || (digits.len() == max.len() && digits > max.as_str()) {
            return self.fail(&format!(
                "a number lies within -{SAFE_INTEGER_MAX} to {SAFE_INTEGER_MAX}"
            ));
        }
        Ok(())
    }

    /// Four hex digits after `\u`.
    fn hex(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.i..self.i + 4).unwrap_or_default();
        match u32::from_str_radix(digits, 16) {
            Ok(unit) if digits.bytes().all(|b| b.is_ascii_hexdigit()) => {
                self.i += 4;
                Ok(unit)
            }
            _ => self.fail("expected four hex digits after \\u"),
        }
    }

    /// A string, read into `out` when given: a key is compared after its escapes are read.
    fn string(&mut self, mut out: Option<&mut String>) -> Result<(), String> {
        self.i += 1;
        loop {
            let c = match self.peek() {
                None => return self.fail("a string is not closed"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(());
                }
                Some(b'\\') => {
                    self.i += 1;
                    let escaped = self.peek();
                    self.i += 1;
                    match escaped {
                        Some(b'"') => '"',
                        Some(b'\\') => '\\',
                        Some(b'/') => '/',
                        Some(b'b') => '\u{8}',
                        Some(b'f') => '\u{c}',
                        Some(b'n') => '\n',
                        Some(b'r') => '\r',
                        Some(b't') => '\t',
                        Some(b'u') => self.escaped_char()?,
                        _ => {
                            self.i -= 1;
                            return self.fail("an unknown escape");
                        }
                    }
                }
                Some(b) if b < 0x20 => {
                    return self.fail("a control character in a string is written as an escape");
                }
                Some(_) => {
                    let c = self.text[self.i..].chars().next().unwrap_or_default();
                    self.i += c.len_utf8();
                    c
                }
            };
            if let Some(out) = out.as_deref_mut() {
                out.push(c);
            }
        }
    }

    /// The character after `\u`: one escape, or an escaped high surrogate and the escaped low
    /// surrogate that must follow it at once.
    fn escaped_char(&mut self) -> Result<char, String> {
        let unit = self.hex()?;
        let code = match unit {
            0xDC00..=0xDFFF => return self.fail("a lone low surrogate"),
            0xD800..=0xDBFF => {
                if !self.text[self.i..].starts_with("\\u") {
                    return self.fail("a high surrogate is followed at once by an escaped low one");
                }
                self.i += 2;
                let low = self.hex()?;
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return self.fail("a high surrogate is followed at once by an escaped low one");
                }
                0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
            }
            _ => unit,
        };
        char::from_u32(code).map_or_else(|| self.fail("not a character"), Ok)
    }
}

/// Checks an unknown member against its union's bound. The member itself is at depth 1.
pub(crate) fn check_unknown(
    fields: &Map<String, Value>,
    bound: UnknownBound,
) -> Result<(), String> {
    let mut weight = 1;
    let mut add = |n: usize| {
        weight += n;
        if weight > bound.weight {
            Err(format!("an unknown member weighs at most {}", bound.weight))
        } else {
            Ok(())
        }
    };
    for (key, value) in fields {
        add(key.chars().count())?;
        visit_unknown(value, 2, bound, &mut add)?;
    }
    Ok(())
}

fn visit_unknown(
    value: &Value,
    depth: usize,
    bound: UnknownBound,
    add: &mut impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    add(1)?;
    match value {
        Value::String(s) => add(s.chars().count()),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i.unsigned_abs() <= SAFE_INTEGER_MAX => Ok(()),
            _ => Err(format!(
                "an unknown member holds only whole numbers from -{SAFE_INTEGER_MAX} to {SAFE_INTEGER_MAX}, got {n}"
            )),
        },
        Value::Array(items) => {
            nest(depth, bound.depth)?;
            items
                .iter()
                .try_for_each(|item| visit_unknown(item, depth + 1, bound, add))
        }
        Value::Object(fields) => {
            nest(depth, bound.depth)?;
            fields.iter().try_for_each(|(key, item)| {
                add(key.chars().count())?;
                visit_unknown(item, depth + 1, bound, add)
            })
        }
        Value::Null | Value::Bool(_) => Ok(()),
    }
}

fn nest(depth: usize, max: usize) -> Result<(), String> {
    if depth > max {
        Err(format!(
            "an unknown member nests at most {max} levels of objects and arrays"
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn the_scan_takes_a_frame_the_contract_writes() {
        for text in [
            r#"{"a":[1,-2,9007199254740991,-9007199254740991,0],"b":"😀\u0000\/","c":{},"d":[],"e":true,"f":null}"#,
            " \t\r\n{ \"a\" : [ 1 , 2 ] } \n",
            r#"{"a":1,"A":2,"b":{"a":3}}"#,
        ] {
            assert_eq!(scan(text), Ok(()), "{text}");
        }
    }

    #[test]
    fn the_scan_refuses_each_edge_where_parsers_differ() {
        for (text, why) in [
            (r#"{"a":1.0}"#, "fraction"),
            (r#"{"a":1e0}"#, "exponent"),
            (r#"{"a":-0}"#, "-0"),
            (r#"{"a":9007199254740992}"#, "within"),
            (r#"{"a":-9007199254740992}"#, "within"),
            (r#"{"a":01}"#, "leading zero"),
            (r#"{"a":1,"a":1}"#, "twice"),
            (r#"{"a":1,"a":1}"#, "twice"),
            (r#"{"a":"\ud800"}"#, "high surrogate"),
            (r#"{"a":"\udc00"}"#, "low surrogate"),
            (r#"{"a":"\ud800A"}"#, "high surrogate"),
            (r#"{"\ud800":1}"#, "high surrogate"),
            ("\u{feff}{}", "expected a value"),
            ("{} {}", "end of the frame"),
            ("{\"a\":\"\t\"}", "control character"),
            (r#"{"a":"\x"}"#, "unknown escape"),
            (r#"{"a":[1,]}"#, "expected a value"),
        ] {
            let err = scan(text).expect_err(text);
            assert!(err.contains(why), "{text}: {err}");
        }
    }

    #[test]
    fn the_scan_bounds_the_depth_and_the_size() {
        use crate::bounds::{FRAME_BYTES_MAX, FRAME_DEPTH_MAX};
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert_eq!(scan(&nested(FRAME_DEPTH_MAX)), Ok(()));
        let err = scan(&nested(FRAME_DEPTH_MAX + 1)).expect_err("past the depth");
        assert!(err.contains("levels"), "{err}");

        let padded = |n: usize| format!("{{}}{}", " ".repeat(n - 2));
        assert_eq!(scan(&padded(FRAME_BYTES_MAX)), Ok(()));
        let err = scan(&padded(FRAME_BYTES_MAX + 1)).expect_err("past the size");
        assert!(err.contains("bytes"), "{err}");
    }
}
