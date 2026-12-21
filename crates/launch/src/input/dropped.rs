//! The credentials the filter dropped, remembered so none comes back in a later line.
//!
//! This is the second layer. The first, the closed table, is what keeps a tool server and its
//! credential from the provider. This one is for an engine that by accident writes a credential
//! it sent in a server list into a text the table lets through. It does not stop an engine that
//! means to pass one: a value that is encoded, or cut in two, is not found.
//!
//! What is remembered, of each server in a list:
//!
//! - Every string below a key `headers`, `env` or `oauth`, in either case and at any depth, is
//!   cut at spaces, `;`, `,` and `=`, and each piece of [`SHORTEST`] bytes or more is kept, out
//!   of the quotes or brackets around it. A string with no piece that long is kept whole when it
//!   is that long itself.
//! - A text holds a kept piece whatever the case of its ASCII letters.
//!
//! What is not, because a session says it without any credential in it:
//!
//! - the value of a header in [`ORDINARY_HEADERS`] or a variable in [`ORDINARY_VARIABLES`];
//! - a media type, of the registered top-level types;
//! - an `http` or `https` address with no `@` and no `?`. One that is itself a secret, by its
//!   path, is so not remembered;
//! - in `env`, a path: it starts with `/` and has another `/`.
//!
//! None of these holds below `oauth`, or below a key with one of [`SECRET_WORDS`] in its name.

use std::collections::HashSet;
use std::fmt;

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use serde_json::Value;

use super::Rule;

/// The shortest piece looked for in a text, in bytes. Shorter ones, such as `true` or a port,
/// turn up in ordinary text.
pub const SHORTEST: usize = 16;

/// The shortest part of a dropped value that a new name may not show. Three letters tell next to
/// nothing of a credential, and one or two are in most long values by chance, so a name that
/// short would hardly ever be given.
const SHORTEST_PART: usize = 4;

/// The most values remembered in one session. One more ends the session: forgetting one would
/// let it through unseen.
pub const MOST_VALUES: usize = 1024;

/// The most bytes of values remembered in one session, bounded as [`MOST_VALUES`] is.
pub const MOST_BYTES: usize = 1 << 20;

const ORDINARY_HEADERS: &[&str] = &[
    "accept",
    "accept-encoding",
    "accept-language",
    "cache-control",
    "connection",
    "content-length",
    "content-type",
    "host",
    "mcp-protocol-version",
    "origin",
    "pragma",
    "referer",
    "user-agent",
];

const ORDINARY_VARIABLES: &[&str] = &[
    "COLORTERM",
    "EDITOR",
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOGNAME",
    "NO_COLOR",
    "NODE_ENV",
    "PATH",
    "PWD",
    "RUST_LOG",
    "SHELL",
    "TERM",
    "TMPDIR",
    "TZ",
    "USER",
    "VISUAL",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
];

/// In lower case.
const SECRET_WORDS: &[&str] = &[
    "key",
    "token",
    "secret",
    "pass",
    "auth",
    "cookie",
    "credential",
];

const MEDIA: &[&str] = &[
    "*",
    "application",
    "audio",
    "font",
    "haptics",
    "image",
    "message",
    "model",
    "multipart",
    "text",
    "video",
];

/// The credentials of every server list dropped in a session, in lower case.
#[derive(Default)]
pub struct Dropped {
    /// Every string dropped, of any length: no new name may show one or a part of one.
    strings: Kept,
    /// The pieces of them that no text may hold.
    pieces: Kept,
    /// Finds any of `pieces` in one step for each byte of a text. None while there are none.
    finder: Option<AhoCorasick>,
}

#[derive(Default)]
struct Kept {
    values: HashSet<String>,
    bytes: usize,
}

impl Kept {
    fn add(&mut self, text: &str) -> Result<(), Rule> {
        if self.values.contains(text) {
            return Ok(());
        }
        self.bytes += text.len();
        if self.values.len() == MOST_VALUES || self.bytes > MOST_BYTES {
            return Err(Rule::TooManyDropped);
        }
        self.values.insert(text.to_owned());
        Ok(())
    }
}

/// Counts only: the values are credentials.
impl fmt::Debug for Dropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Dropped({} values)", self.strings.values.len())
    }
}

/// Which list of credentials a string is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Headers,
    Env,
    OAuth,
}

impl List {
    fn named(key: &str) -> Option<List> {
        [
            ("headers", List::Headers),
            ("env", List::Env),
            ("oauth", List::OAuth),
        ]
        .into_iter()
        .find_map(|(name, list)| key.eq_ignore_ascii_case(name).then_some(list))
    }

    fn has_ordinary(self, name: &str) -> bool {
        match self {
            List::Headers => ORDINARY_HEADERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known)),
            List::Env => ORDINARY_VARIABLES.contains(&name),
            List::OAuth => false,
        }
    }
}

/// Where a string is, below the key of a list.
#[derive(Clone, Copy)]
struct Place {
    list: List,
    /// A key from the list's own down has a secret's name.
    secret: bool,
    /// The nearest key is a header or a variable every program has.
    ordinary: bool,
}

impl Place {
    fn below(outer: Option<Place>, key: &str) -> Option<Place> {
        let list = List::named(key).or(outer.map(|place| place.list))?;
        Some(Place {
            list,
            secret: outer.is_some_and(|place| place.secret) || names_a_secret(key),
            ordinary: list.has_ordinary(key),
        })
    }

    /// The place of one item of a list written as `NAME=value`.
    fn of_item(self, item: &Value) -> Place {
        let name = item.as_str().and_then(|text| text.split_once('='));
        Place {
            ordinary: self.ordinary
                || name.is_some_and(|(name, _)| self.list.has_ordinary(name.trim())),
            ..self
        }
    }
}

impl Dropped {
    /// Remembers the credentials of `servers`, a map of servers by name. A server's name is no
    /// field's, so one named `env` is a server like any other.
    pub fn remember(&mut self, servers: &Value) -> Result<(), Rule> {
        let before = self.pieces.values.len();
        self.walk_servers(servers)?;
        self.index(before)
    }

    /// Remembers the credentials of a whole server configuration, which holds the servers' map
    /// in its field `mcpServers`.
    pub fn remember_config(&mut self, config: &Value) -> Result<(), Rule> {
        let before = self.pieces.values.len();
        match config {
            Value::Object(config) => config.iter().try_for_each(|(key, v)| match v {
                Value::Object(_) if key == "mcpServers" => self.walk_servers(v),
                _ => self.walk(v, Place::below(None, key)),
            })?,
            _ => self.walk(config, None)?,
        }
        self.index(before)
    }

    /// Makes the finder anew when there are more pieces than `before`.
    fn index(&mut self, before: usize) -> Result<(), Rule> {
        if self.pieces.values.len() > before {
            // Of the kinds there are, this one takes one step for each byte in the worst case,
            // and memory in proportion to the pieces.
            let finder = AhoCorasick::builder()
                .kind(Some(AhoCorasickKind::ContiguousNFA))
                .ascii_case_insensitive(true)
                .build(&self.pieces.values)
                .map_err(|_| Rule::TooManyDropped)?;
            self.finder = Some(finder);
        }
        Ok(())
    }

    fn walk_servers(&mut self, servers: &Value) -> Result<(), Rule> {
        match servers {
            Value::Object(servers) => servers.values().try_for_each(|v| self.walk(v, None)),
            _ => self.walk(servers, None),
        }
    }

    fn walk(&mut self, value: &Value, place: Option<Place>) -> Result<(), Rule> {
        match (value, place) {
            (Value::String(text), Some(place)) => self.keep(text, place),
            (Value::Array(items), _) => items
                .iter()
                .try_for_each(|v| self.walk(v, place.map(|place| place.of_item(v)))),
            (Value::Object(map), _) => map
                .iter()
                .try_for_each(|(key, v)| self.walk(v, Place::below(place, key))),
            _ => Ok(()),
        }
    }

    fn keep(&mut self, text: &str, place: Place) -> Result<(), Rule> {
        let text = text.trim().to_ascii_lowercase();
        if text.is_empty() {
            return Ok(());
        }
        self.strings.add(&text)?;
        let secret = place.secret
            || text
                .split_once('=')
                .is_some_and(|(name, _)| names_a_secret(name));
        if place.ordinary && !secret {
            return Ok(());
        }
        let harmless = |piece: &str| !secret && is_harmless(piece, place.list);
        if pieces(&text).any(|piece| piece.len() >= SHORTEST) {
            return pieces(&text)
                .filter(|piece| piece.len() >= SHORTEST && !harmless(piece))
                .try_for_each(|piece| self.pieces.add(piece));
        }
        if text.len() >= SHORTEST && !pieces(&text).all(harmless) {
            return self.pieces.add(&text);
        }
        Ok(())
    }

    /// Whether `text` holds a remembered credential.
    pub fn in_text(&self, text: &str) -> bool {
        self.finder
            .as_ref()
            .is_some_and(|finder| finder.is_match(text))
    }

    /// Whether a string or a key of `value`, at any depth, holds a remembered credential.
    pub fn in_value(&self, value: &Value) -> bool {
        match value {
            Value::String(text) => self.in_text(text),
            Value::Array(items) => items.iter().any(|v| self.in_value(v)),
            Value::Object(map) => map.iter().any(|(k, v)| self.in_text(k) || self.in_value(v)),
            _ => false,
        }
    }

    /// Whether `name` shows a dropped string of any length, a piece of one, or a part of one,
    /// the last two of [`SHORTEST_PART`] bytes or more.
    pub fn shown_by(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        self.strings.values.iter().any(|dropped| {
            name.contains(dropped)
                || (name.len() >= SHORTEST_PART && dropped.contains(&name))
                || pieces(dropped).any(|piece| piece.len() >= SHORTEST_PART && name.contains(piece))
        })
    }
}

/// The parts of a dropped string that can come back alone: the credential of `Bearer X`, of
/// `sid=X; a=b` or of `<X>`.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_ascii_whitespace() || matches!(c, ';' | ',' | '='))
        .map(|piece| {
            let inner =
                piece.trim_matches(['"', '\'', '`', '<', '>', '(', ')', '[', ']', '{', '}']);
            // One that is long enough only with them is looked for with them.
            if inner.len() < SHORTEST && piece.len() >= SHORTEST {
                piece
            } else {
                inner
            }
        })
        .filter(|piece| !piece.is_empty())
}

fn names_a_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// Whether a piece, in lower case, is a media type, an address or a path, which a session may
/// well say.
fn is_harmless(piece: &str, list: List) -> bool {
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    let media = piece.split_once('/').is_some_and(|(top, sub)| {
        MEDIA.contains(&top) && !sub.is_empty() && sub.bytes().all(token)
    });
    let address = (piece.starts_with("http://") || piece.starts_with("https://"))
        && !piece.contains(['@', '?']);
    let path = list == List::Env
        && piece
            .strip_prefix('/')
            .is_some_and(|rest| rest.contains('/'));
    media || address || path
}
