//! The credentials the filter dropped, remembered so none comes back in a later line.

use std::collections::HashMap;
use std::fmt;

use serde_json::Value;

use super::Rule;

/// The shortest value remembered, in bytes. Shorter ones, such as `true` or a port, turn up in
/// ordinary text.
pub const SHORTEST: usize = 16;

/// The most values remembered in one session. One more ends the session: forgetting one would
/// let it through unseen.
pub const MOST_VALUES: usize = 1024;

/// The most bytes of values remembered in one session, bounded as [`MOST_VALUES`] is.
pub const MOST_BYTES: usize = 1 << 20;

/// The values of `headers` and `env` in every server list the filter emptied.
#[derive(Default)]
pub struct Dropped {
    /// By their first [`SHORTEST`] bytes, which every value has.
    by_start: HashMap<[u8; SHORTEST], Vec<String>>,
    /// Whether some value starts with these two bytes, by [`pair`]: a quick test for the places
    /// of a long text where none can start. Empty while nothing is remembered.
    can_start: Vec<bool>,
    values: usize,
    bytes: usize,
}

/// Counts only: the values are credentials.
impl fmt::Debug for Dropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dropped({} values)", self.values)
    }
}

impl Dropped {
    /// Remembers every string below a `headers` or `env` key of `servers`, at any depth.
    pub fn remember(&mut self, servers: &Value) -> Result<(), Rule> {
        self.walk(servers, false)
    }

    fn walk(&mut self, value: &Value, credential: bool) -> Result<(), Rule> {
        match value {
            Value::String(text) if credential => self.keep(text),
            Value::Array(items) => items.iter().try_for_each(|v| self.walk(v, credential)),
            Value::Object(map) => map.iter().try_for_each(|(key, v)| {
                self.walk(v, credential || key == "headers" || key == "env")
            }),
            _ => Ok(()),
        }
    }

    fn keep(&mut self, text: &str) -> Result<(), Rule> {
        // `Bearer X` comes back as `X` alone just as well, so what follows the scheme is kept,
        // and finds both.
        let text = match text.split_once(' ') {
            Some((_, rest)) if rest.len() >= SHORTEST && !rest.contains(' ') => rest,
            _ => text,
        };
        let Some(start) = text.as_bytes().first_chunk::<SHORTEST>() else {
            return Ok(());
        };
        let same_start = self.by_start.entry(*start).or_default();
        if same_start.iter().any(|kept| kept == text) {
            return Ok(());
        }
        self.values += 1;
        self.bytes += text.len();
        if self.values > MOST_VALUES || self.bytes > MOST_BYTES {
            return Err(Rule::TooManyDropped);
        }
        same_start.push(text.to_owned());
        self.can_start.resize(1 << 16, false);
        if let Some(slot) = self.can_start.get_mut(pair(start)) {
            *slot = true;
        }
        Ok(())
    }

    /// Whether `text` holds a remembered value.
    pub fn in_text(&self, text: &str) -> bool {
        if self.values == 0 {
            return false;
        }
        let bytes = text.as_bytes();
        bytes.windows(SHORTEST).enumerate().any(|(at, window)| {
            window.first_chunk().is_some_and(|start| {
                self.can_start.get(pair(start)) == Some(&true)
                    && self.by_start.get(start).is_some_and(|values| {
                        let rest = bytes.get(at..).unwrap_or_default();
                        values.iter().any(|v| rest.starts_with(v.as_bytes()))
                    })
            })
        })
    }

    /// Whether a string or a key of `value`, at any depth, holds a remembered value.
    pub fn in_value(&self, value: &Value) -> bool {
        match value {
            Value::String(text) => self.in_text(text),
            Value::Array(items) => items.iter().any(|v| self.in_value(v)),
            Value::Object(map) => map.iter().any(|(k, v)| self.in_text(k) || self.in_value(v)),
            _ => false,
        }
    }
}

fn pair([one, two, ..]: &[u8; SHORTEST]) -> usize {
    usize::from(u16::from_be_bytes([*one, *two]))
}
