//! The credentials the filter dropped, remembered so none comes back in a later line.
//!
//! This is the second layer. The first, the closed table, is what keeps a tool server and its
//! credential from the provider. This one is for an engine that by accident writes a credential
//! it sent in a server list into a text the table lets through. It does not stop an engine that
//! means to pass one.
//!
//! # What is remembered, of each server in a list
//!
//! - Every string below a key `headers`, `env` or `oauth`, in either case and at any depth. The
//!   outermost of these keys says which list it is. In an array, `NAME=value`, `Name: value` and
//!   `{"name": ..., "value": ...}` are read as a field of that name.
//! - In `args`: the value of an option with one of [`SECRET_WORDS`] in its name, attached or
//!   next; the value of a `NAME=value` with one in its name; the value of a `Name: value` header.
//! - In `url`, in an address in `args`, and in any address below the three keys: the user and the
//!   password, and each parameter with one of [`SECRET_WORDS`] in its name.
//!
//! Each is cut at white space and `;`, then at `=`, at `,`, and at `&`, `:` and `@`, and taken out
//! of the quotes or brackets around it. Every part of [`SHORTEST`] bytes or more is kept. Where
//! shorter parts stand side by side, the shortest end of them that is that long is kept, so a
//! value that long always leaves something. A text holds a kept part whatever the case of its
//! ASCII letters.
//!
//! # What is not, because a session says it without any credential in it
//!
//! - The value of a header in [`ORDINARY_HEADERS`], or of a variable in [`ORDINARY_VARIABLES`] or
//!   with one of [`ORDINARY_ENDINGS`]. An array below such a name is judged item by item.
//! - A media type, of the registered top-level types.
//! - An address, `scheme://` and what follows, but for the credentials in it named above.
//! - In `env`, a value that starts with `/`, `~/` or `./`, whatever follows, and a path of two
//!   names or more inside another value.
//!
//! None of these holds below `oauth`, or below a key with one of [`SECRET_WORDS`] in its name.
//!
//! # What it does not catch
//!
//! - A value under 16 bytes.
//! - A value that comes back encoded, or cut in two.
//! - A secret inside one of the forms above under a name with no secret word: the path of a
//!   webhook's address, a fragment, a path.
//! - A secret under an ordinary name, such as `Host`, `Origin`, `PATH`, `HOME`, `TMPDIR`,
//!   `NODE_ENV` or `OPENAI_MODEL`.
//! - `command`, and an argument in no form named above, such as `-u name:password`.

use std::collections::HashSet;
use std::fmt;
use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use serde_json::Value;

use super::Rule;

/// The shortest part looked for in a text, in bytes. Shorter ones, such as `true` or a port,
/// turn up in ordinary text.
pub const SHORTEST: usize = 16;

/// The shortest part of a dropped value that a new name may not be, or hold as a whole word of
/// the value. Three letters tell next to nothing of a credential, and one or two are in most long
/// values by chance, so a name that short would hardly ever be given.
const SHORTEST_PART: usize = 4;

/// The shortest run of bytes a new name may not share with a dropped value, wherever it starts.
const SHORTEST_RUN: usize = 8;

/// The most values remembered in one session. One more ends the session: forgetting one would
/// let it through unseen.
pub const MOST_VALUES: usize = 1024;

/// The most bytes of values remembered in one session, bounded as [`MOST_VALUES`] is. What finds
/// them takes about 75 bytes of memory for each. The recorded lists hold under 1 KiB.
pub const MOST_BYTES: usize = 256 << 10;

/// The most times what finds the values is built in one session. A list with something new after
/// that ends the session. An engine sends its list once for each process.
pub const MOST_BUILDS: usize = 16;

/// What a string is cut at, from the outside in. The marks an address has of its own come last, so
/// that each address of a list is seen whole.
const CUTS: [&[char]; 4] = [
    &[' ', '\t', '\n', '\r', '\x0c', ';'],
    &['='],
    &[','],
    &['&', ':', '@'],
];

/// What may stand around a credential and is no part of it.
const AROUND: &[char] = &[
    '"', '\'', '`', '<', '>', '(', ')', '[', ']', '{', '}', ' ', ';', ',',
];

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
    "MODEL",
    "NO_COLOR",
    "PATH",
    "PWD",
    "RUST_LOG",
    "SHELL",
    "TERM",
    "TMPDIR",
    "TZ",
    "USER",
    "VISUAL",
];

/// How the name of a variable ends whose value a session may well say.
const ORDINARY_ENDINGS: &[&str] = &[
    "_DIR",
    "_ENV",
    "_HOME",
    "_MODEL",
    "_PATH",
    "_PROJECT",
    "_REGION",
    "_REPOSITORY",
    "_ROOT",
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
    "webhook",
    "dsn",
];

const MEDIA: &[&str] = &[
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
    /// Every string read, of any length and whether ordinary or not: no new name may show one or
    /// a part of one. So an ordinary value takes its share of the bounds too.
    strings: Kept,
    /// The parts of them that no text may hold.
    parts: Kept,
    /// Finds any of `parts` in one step for each byte of a text. Built by the first search after
    /// they changed, and dropped before they change again, so there are never two.
    finder: OnceLock<Option<AhoCorasick>>,
    /// How many finders were built and dropped.
    outgrown: usize,
}

#[derive(Default)]
struct Kept {
    values: HashSet<String>,
    bytes: usize,
}

impl Kept {
    /// Returns whether `text` is new.
    fn add(&mut self, text: &str) -> Result<bool, Rule> {
        if text.is_empty() || self.values.contains(text) {
            return Ok(false);
        }
        self.bytes += text.len();
        if self.values.len() == MOST_VALUES || self.bytes > MOST_BYTES {
            return Err(Rule::TooManyDropped);
        }
        self.values.insert(text.to_owned());
        Ok(true)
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
            List::Env => {
                ORDINARY_VARIABLES.contains(&name)
                    || ORDINARY_ENDINGS.iter().any(|end| name.ends_with(end))
            }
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
    /// The nearest key is a header or a variable whose value is no secret.
    ordinary: bool,
}

impl Place {
    /// Where a header is that no list holds.
    const HEADER: Place = Place::of(List::Headers);

    /// Where a credential is that nothing else tells.
    const SECRET: Place = Place {
        secret: true,
        ..Place::HEADER
    };

    const fn of(list: List) -> Place {
        Place {
            list,
            secret: false,
            ordinary: false,
        }
    }

    fn below(outer: Option<Place>, key: &str) -> Option<Place> {
        let outer = outer.or(List::named(key).map(Place::of))?;
        Some(outer.field(key))
    }

    fn field(self, name: &str) -> Place {
        Place {
            secret: self.secret || names_a_secret(name),
            ordinary: self.list.has_ordinary(name),
            ..self
        }
    }

    /// Whether `value`, a whole value of this place, is a path, whatever follows its start.
    fn has_path(self, value: &str) -> bool {
        self.list == List::Env && !self.secret && after_root(value).is_some()
    }
}

impl Dropped {
    /// Remembers the credentials of `servers`, a map of servers by name. A server's name is no
    /// field's, so one named `env` is a server like any other.
    pub fn remember(&mut self, servers: &Value) -> Result<(), Rule> {
        match servers {
            Value::Object(servers) => servers.values().try_for_each(|v| self.walk(v, None)),
            _ => self.walk(servers, None),
        }
    }

    /// Remembers the credentials of a whole server configuration, which holds the servers' map
    /// in its field `mcpServers`.
    pub fn remember_config(&mut self, config: &Value) -> Result<(), Rule> {
        match config {
            Value::Object(config) => config.iter().try_for_each(|(key, v)| match v {
                Value::Object(_) if key == "mcpServers" => self.remember(v),
                _ => self.walk_field(key, v, None),
            }),
            _ => self.walk(config, None),
        }
    }

    fn walk(&mut self, value: &Value, place: Option<Place>) -> Result<(), Rule> {
        match (value, place) {
            (Value::String(text), Some(place)) => self.keep(text, place),
            (Value::Array(items), Some(place)) => items
                .iter()
                .try_for_each(|item| self.walk_item(item, place)),
            (Value::Array(items), None) => items.iter().try_for_each(|v| self.walk(v, None)),
            (Value::Object(map), _) => map
                .iter()
                .try_for_each(|(key, v)| self.walk_field(key, v, place)),
            _ => Ok(()),
        }
    }

    fn walk_field(&mut self, key: &str, value: &Value, outer: Option<Place>) -> Result<(), Rule> {
        match (Place::below(outer, key), value) {
            (None, Value::Array(args)) if key.eq_ignore_ascii_case("args") => self.walk_args(args),
            (None, Value::String(url)) if key.eq_ignore_ascii_case("url") => self.keep_url(url),
            (place, _) => self.walk(value, place),
        }
    }

    /// An item of an array in a list. What the array's own name says of a value is not said of
    /// its items: they may be anything.
    fn walk_item(&mut self, item: &Value, place: Place) -> Result<(), Rule> {
        let place = Place {
            ordinary: false,
            ..place
        };
        match item {
            Value::String(text) => match named(text) {
                Some((name, _, value)) => {
                    let field = place.field(name);
                    let ordinary = field.ordinary || field.has_path(value.trim_start());
                    self.keep(text, Place { ordinary, ..field })
                }
                None => self.keep(text, place),
            },
            Value::Object(map) => map.iter().try_for_each(|(key, v)| {
                let name = map.get("name").and_then(Value::as_str);
                let key = name.filter(|_| key == "value").unwrap_or(key);
                self.walk_field(key, v, Some(place))
            }),
            _ => self.walk(item, Some(place)),
        }
    }

    fn walk_args(&mut self, args: &[Value]) -> Result<(), Rule> {
        // The option before, when it had no value attached.
        let mut option = "";
        for arg in args {
            let before = std::mem::take(&mut option);
            let Value::String(arg) = arg else {
                self.walk(arg, None)?;
                continue;
            };
            // A credential may start with one dash.
            if arg.starts_with("--") || (arg.starts_with('-') && !names_a_secret(before)) {
                match arg.split_once('=') {
                    Some((name, value)) if is_name(name) => {
                        self.keep_arg(name, value)?;
                        continue;
                    }
                    None if is_name(arg) => {
                        option = arg;
                        continue;
                    }
                    _ => {}
                }
            }
            self.keep_arg(before, arg)?;
        }
        Ok(())
    }

    /// Keeps what is a credential of `text`, the value of `option` or, when that is empty, an
    /// argument alone.
    fn keep_arg(&mut self, option: &str, text: &str) -> Result<(), Rule> {
        if names_a_secret(option) {
            return self.keep(text, Place::SECRET);
        }
        if address(text).is_some() {
            return self.keep(text, Place::HEADER);
        }
        let Some((name, cut, value)) = named(text) else {
            return Ok(());
        };
        let of_headers = option == "-H" || option.to_ascii_lowercase().contains("header");
        let header = cut == ':' && (of_headers || value.starts_with(' '));
        if header || names_a_secret(name) {
            self.keep(value, Place::HEADER.field(name))
        } else if address(value).is_some() {
            self.keep(value, Place::HEADER)
        } else {
            Ok(())
        }
    }

    fn keep_url(&mut self, url: &str) -> Result<(), Rule> {
        let url = url.trim().to_ascii_lowercase();
        self.strings.add(&url)?;
        self.keep_credentials(&url, after_scheme(&url).unwrap_or(&url))
    }

    fn keep(&mut self, text: &str, place: Place) -> Result<(), Rule> {
        let text = text.trim().to_ascii_lowercase();
        self.strings.add(&text)?;
        if place.has_path(&text) {
            return Ok(());
        }
        let secret = place.secret
            || text
                .split_once('=')
                .is_some_and(|(name, _)| !name.contains("://") && names_a_secret(name));
        if place.ordinary && !secret {
            return Ok(());
        }
        self.keep_parts(&text, &CUTS, Place { secret, ..place })?;
        Ok(())
    }

    /// Keeps the parts of `text` that `cuts` leave. Returns whether any was kept, or needs not be.
    fn keep_parts(&mut self, text: &str, cuts: &[&[char]], place: Place) -> Result<bool, Rule> {
        let text = out_of_quotes(text);
        let Some((cut, finer)) = cuts.split_first() else {
            return self.keep_part(text);
        };
        if let Some(rest) = address(text) {
            self.keep_credentials(text, rest)?;
            if !place.secret {
                return Ok(true);
            }
        }
        if !place.secret && is_harmless(text, place.list) {
            return Ok(true);
        }
        let mut settled = false;
        // Where each of the short parts side by side starts, and where the last ends.
        let (mut short, mut end) = (Vec::new(), 0);
        let mut start = 0;
        for part in text.split(*cut) {
            if self.keep_parts(part, finer, place)? {
                settled = true;
                self.keep_end(text, &short, end)?;
                short.clear();
            } else {
                short.push(start);
                end = start + part.len();
            }
            start += part.len() + 1;
        }
        Ok(self.keep_end(text, &short, end)? || settled)
    }

    /// Keeps the shortest end of `text[..end]` that starts at one of `starts` and is long enough.
    fn keep_end(&mut self, text: &str, starts: &[usize], end: usize) -> Result<bool, Rule> {
        for start in starts.iter().rev() {
            if self.keep_part(out_of_quotes(&text[*start..end]))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Keeps `part` when it is long enough. Returns whether it is.
    fn keep_part(&mut self, part: &str) -> Result<bool, Rule> {
        if part.len() < SHORTEST {
            return Ok(false);
        }
        if self.parts.add(part)? && self.finder.take().is_some() {
            self.outgrown += 1;
            if self.outgrown == MOST_BUILDS {
                return Err(Rule::TooManyDropped);
            }
        }
        Ok(true)
    }

    /// Keeps the credentials of an address, given whole and without its scheme: all of it when
    /// its user and password are too short to be kept alone.
    fn keep_credentials(&mut self, whole: &str, rest: &str) -> Result<(), Rule> {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if let Some((user, _)) = host.rsplit_once('@') {
            let (user, password) = user.split_once(':').unwrap_or((user, ""));
            let mut kept = false;
            for text in [user, password] {
                kept |= self.keep_parts(text, &CUTS, Place::SECRET)?;
            }
            if !kept {
                self.keep_part(whole)?;
            }
        }
        for parameter in rest.split(['?', '&', '#']).skip(1) {
            if let Some((name, value)) = parameter.split_once('=')
                && names_a_secret(name)
            {
                self.keep_parts(value, &CUTS, Place::SECRET)?;
            }
        }
        Ok(())
    }

    /// Whether `text` holds a remembered credential.
    pub fn in_text(&self, text: &str) -> bool {
        if self.parts.values.is_empty() {
            return false;
        }
        let finder = self.finder.get_or_init(|| {
            // Of the kinds there are, this one takes one step for each byte in the worst case,
            // and memory in proportion to the parts.
            AhoCorasick::builder()
                .kind(Some(AhoCorasickKind::ContiguousNFA))
                .ascii_case_insensitive(true)
                .build(&self.parts.values)
                .ok()
        });
        // Without a finder nothing is known of the text, so nothing passes. The bounds keep the
        // parts far below what cannot be built.
        finder.as_ref().is_none_or(|finder| finder.is_match(text))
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

    /// Whether `name` shows a dropped string of any length, a word of one or a part of one, these
    /// two of [`SHORTEST_PART`] bytes or more, or shares [`SHORTEST_RUN`] bytes with one.
    pub fn shown_by(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        let runs = || (SHORTEST_RUN..=name.len()).filter_map(|to| name.get(to - SHORTEST_RUN..to));
        self.strings.values.iter().any(|dropped| {
            name.contains(dropped)
                || (name.len() >= SHORTEST_PART && dropped.contains(&name))
                || dropped
                    .split(|c| CUTS.iter().any(|cut| cut.contains(&c)))
                    .map(|word| word.trim_matches(AROUND))
                    .any(|word| word.len() >= SHORTEST_PART && name.contains(word))
                || runs().any(|run| dropped.contains(run))
        })
    }

    /// How many times what finds the values was built.
    #[cfg(test)]
    pub fn builds(&self) -> usize {
        self.outgrown + usize::from(self.finder.get().is_some())
    }
}

/// `text` without what stands around it, unless only with that it is long enough.
fn out_of_quotes(text: &str) -> &str {
    let inner = text.trim_matches(AROUND);
    if inner.len() < SHORTEST { text } else { inner }
}

/// The name, the cut and the value of `NAME=value` or `Name: value`, which an address is not.
fn named(text: &str) -> Option<(&str, char, &str)> {
    let at = text.find(['=', ':'])?;
    let cut = if text[at..].starts_with('=') {
        '='
    } else {
        ':'
    };
    let (name, value) = (text[..at].trim(), &text[at + 1..]);
    let address = cut == ':' && value.starts_with("//");
    (is_name(name) && !address).then_some((name, cut, value))
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn names_a_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// What follows `scheme://` when `text` is one address: with no space or `;`, and no list of them.
fn address(text: &str) -> Option<&str> {
    let rest = after_scheme(text)?;
    let one = !text.contains(CUTS[0])
        && !rest
            .split(',')
            .skip(1)
            .any(|next| after_scheme(next).is_some());
    one.then_some(rest)
}

fn after_scheme(text: &str) -> Option<&str> {
    let (scheme, rest) = text
        .strip_prefix("jdbc:")
        .unwrap_or(text)
        .split_once("://")?;
    let named = !scheme.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    named.then_some(rest)
}

/// What follows the start of a path.
fn after_root(text: &str) -> Option<&str> {
    ["/", "~/", "./"]
        .iter()
        .find_map(|root| text.strip_prefix(root))
}

/// Whether `text`, in lower case, is a media type or, in `env`, a path, which a session may well
/// say.
fn is_harmless(text: &str, list: List) -> bool {
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    let media = text == "*/*"
        || text.split_once('/').is_some_and(|(top, sub)| {
            MEDIA.contains(&top) && !sub.is_empty() && sub.bytes().all(token)
        });
    let path = list == List::Env && after_root(text).is_some_and(|rest| rest.contains('/'));
    media || path
}
