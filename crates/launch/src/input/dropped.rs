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
//! - In `args`: the value of an option with a secret's name, attached or next; the value of a
//!   `NAME=value` with one, also as one of several with `;` between them; the value of a
//!   `Name: value` header.
//! - In `url`, and in any address in `args` or below the three keys, whatever the field's name:
//!   the user, the password and the whole address when it has one, and each parameter with a
//!   secret's name or one of [`PARAMETER_WORDS`] in it. All before the first `/` may hold a user,
//!   `?` and `#` too, as some readers of an address have it.
//!
//! Each is cut at white space and `;`, then at `=`, at `,`, and at `&`, `:` and `@`, and taken out
//! of the quotes or brackets around it. Every part of [`SHORTEST`] bytes or more is kept. Where
//! shorter parts stand side by side, the shortest end of them that is that long is kept, so a
//! value that long always leaves something. A text holds a kept part whatever the case of its
//! ASCII letters.
//!
//! A name is a secret's when one of its words ends as [`SECRET_WORDS`] say and is not one of
//! [`OTHER_WORDS`]. Words end at a byte that is no letter or digit and where capitals start, and
//! a number, an `s` or an `id` at the end of one is no part of it. The test
//! `a_secret_is_told_by_its_name` lists names that are and names that are not: it is the
//! specification.
//!
//! # What is not, because a session says it without any credential in it
//!
//! - The value of a header in [`ORDINARY_HEADERS`], or of a variable in [`ORDINARY_VARIABLES`] or
//!   with one of [`ORDINARY_ENDINGS`]. An array below such a name is judged item by item.
//! - A media type, of the registered top-level types.
//! - An address, `scheme://` and what follows.
//! - In `env`, a value that starts with `/`, `~/` or `./`, whatever follows, and a path of two
//!   names or more inside another value.
//! - The names of the options in a variable with one of [`OPTION_ENDINGS`]. Their values are
//!   judged as any other.
//! - What follows `--no-` and one word, as in `--no-auth`: it turns something off.
//! - Under the name of a key alone, such as `--ssh-key` or `API_KEY_ENV`, the path of the file that
//!   holds it, or the name of the variable that does, which itself is a secret's name in capitals.
//!   Under any secret's name that ends by saying a variable follows, such as `--token-env` or
//!   `--password-env-var`, the name of that variable. Under `--token` alone it is remembered: a
//!   weak token may be written so. None of it in a header, which is sent as it is.
//!
//! The credentials of an address in one of these, named above, are remembered all the same. And
//! none of these holds below `oauth`. For the value of a secret's name only the last does, and a
//! value of [`FILE_VARIABLES`] that starts as a path.
//!
//! # What it does not catch
//!
//! - A value under 16 bytes.
//! - A value that comes back encoded, or cut in two.
//! - A password with a `/` in an address, which readers of one do not take either.
//! - A user with a `;` or a space in an address and no password, but in `url`: it looks like an
//!   address and text after it.
//! - A value that starts with `--` after an option with a secret's name, when up to its first `=`
//!   it is words of small letters with a dash between: it is the next option.
//! - A secret inside one of the forms above under a name with no secret word: the path of a
//!   webhook's address, a fragment, a path. A secret's word with another written after it as one,
//!   such as `tokenvalue`, is no secret word.
//! - A secret under an ordinary name, such as `Host`, `Origin`, `PATH`, `HOME`, `TMPDIR`,
//!   `NODE_ENV`, `OPENAI_MODEL` or `AWS_PROFILE`.
//! - `command`, and an argument in no form named above, such as `-u name:password`.
//! - A key that reads as the path of its file: base64 that starts with `/`, has another and no `+`
//!   or `=`, and mostly by chance has no digit. Of random ones that start with `/`, 4 in 10,000 of
//!   40 letters and 1 in 100 of 20 do.
//! - A key that reads as the name of a variable: capitals and digits with a `_` between, one run of
//!   which ends as a word of [`SECRET_WORDS`] does, such as `KEY`. After an option that says a
//!   variable follows, any secret written so: `--password-env CORRECT_HORSE_PASS`, by someone who
//!   gave the password where its variable's name goes.
//!
//! # What it takes for a credential and is none
//!
//! - Any other value of 16 bytes or more, once a session says it.
//! - Under the name of a key, the path of a file below a folder with a random name, which reads as
//!   base64 with slashes: a volume's id, as in `/media/me/1A2B-3C4D/ssh/id_key`, or a container's,
//!   as in `/Users/me/Library/Containers/0F9A7C42-5B1E-4D83-9C6F-2E8B7A1D3C50/Data/tls/key`. A
//!   session that says such a path ends.
//! - The host of an address with no `/` after it and an `@` further on, such as
//!   `https://api.a-company.example:443?by=a@b.example`: what is before the `@` may be a user.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use serde_json::Value;

use super::{Origin, Rule};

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

/// What a string is cut at to find the addresses in it: a list of them before the `=` in one.
const AROUND_ADDRESSES: [&[char]; 3] = [CUTS[0], CUTS[2], CUTS[1]];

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

/// Variables with a secret's name that hold the path of a file or a socket. A session may well say
/// the path, which opens nothing by itself. A value that does not start as one is remembered.
const FILE_VARIABLES: &[&str] = &["GOOGLE_APPLICATION_CREDENTIALS", "SSH_AUTH_SOCK"];

/// How the name of a variable ends whose value is a program's options.
const OPTION_ENDINGS: &[&str] = &["_OPTIONS", "_OPTS"];

/// How the name of a variable ends whose value a session may well say.
const ORDINARY_ENDINGS: &[&str] = &[
    "_DIR",
    "_ENV",
    "_HOME",
    "_MODEL",
    "_PATH",
    "_PROFILE",
    "_PROJECT",
    "_PROJECT_ID",
    "_REGION",
    "_REPOSITORY",
    "_ROOT",
];

/// How a word of a secret's name ends, in lower case, but for an `s` or an `id` after it: `apikey`,
/// `githubtokens` and `accesskeyid` are such words too.
const SECRET_WORDS: &[&str] = &[
    "auth",
    "authentication",
    "authorization",
    "cookie",
    "credential",
    "cred",
    "dsn",
    "key",
    "pass",
    "passphrase",
    "passwd",
    "password",
    "secret",
    "token",
    "webhook",
    "webhookurl",
];

/// Words that end so and name no secret. One that is not here costs a session that says its value.
const OTHER_WORDS: &[&str] = &["bypass", "compass", "hotkey", "monkey", "noauth"];

/// The words, besides those, of the name of a secret among the parameters of an address or the
/// fields of a connection string: `sig` signs an Azure address, `Signature` one of AWS or of
/// Google Cloud, `code` is what OAuth trades for a token (RFC 6749, 4.1.2), and `Pwd` is a password
/// to ADO.NET. Elsewhere they name other things, such as a folder.
const PARAMETER_WORDS: &[&str] = &["code", "pwd", "sig", "signature"];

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

/// The credentials of every server list dropped in a session.
#[derive(Default)]
pub struct Dropped {
    /// Every string read, in lower case, of any length and whether ordinary or not: no new name
    /// may show one or a part of one. So an ordinary value takes its share of the bounds too.
    strings: Kept,
    /// The parts of them that no text may hold.
    parts: Kept,
    /// Where each of `parts` was first read, by its number.
    origins: Vec<Origin>,
    /// Finds any of `parts` in one step for each byte of a text. Built by the first search after
    /// they changed, and dropped before they change again, so there are never two.
    finder: OnceLock<Option<AhoCorasick>>,
    /// How many finders were built and dropped.
    outgrown: usize,
}

/// Texts, each with its number in the order they came.
#[derive(Default)]
struct Kept {
    values: HashMap<String, usize>,
    bytes: usize,
}

impl Kept {
    /// Returns whether `text` is new.
    fn add(&mut self, text: &str) -> Result<bool, Rule> {
        if text.is_empty() || self.values.contains_key(text) {
            return Ok(false);
        }
        self.bytes += text.len();
        if self.values.len() == MOST_VALUES || self.bytes > MOST_BYTES {
            return Err(Rule::TooManyDropped);
        }
        self.values.insert(text.to_owned(), self.values.len());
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
    fn named(key: &str) -> Option<(&'static str, List)> {
        [
            ("headers", List::Headers),
            ("env", List::Env),
            ("oauth", List::OAuth),
        ]
        .into_iter()
        .find(|(name, _)| key.eq_ignore_ascii_case(name))
    }

    fn has_ordinary(self, name: &str) -> bool {
        match self {
            List::Headers => ORDINARY_HEADERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known)),
            List::Env => ORDINARY_VARIABLES.contains(&name) || ends(name, ORDINARY_ENDINGS),
            List::OAuth => false,
        }
    }
}

/// Where a string is.
#[derive(Clone, Copy)]
struct Place<'a> {
    /// Whose ordinary names and forms count.
    list: List,
    /// The key of the server the string is below, as a refusal says it.
    source: &'static str,
    server: &'a str,
    /// The outermost key below `source`, or the option. Empty when there is none.
    field: &'a str,
    /// A key from the list's own down has a secret's name.
    secret: bool,
    /// The nearest key is a header or a variable whose value is no secret.
    ordinary: bool,
    /// The nearest key is a variable whose value is a program's options.
    options: bool,
}

impl<'a> Place<'a> {
    /// In no list, where only the forms of a header count.
    fn of(server: &'a str, source: &'static str) -> Place<'a> {
        Place {
            list: List::Headers,
            source,
            server,
            field: "",
            secret: false,
            ordinary: false,
            options: false,
        }
    }

    /// Where `value` is, below `key`, when that is the key of a list or `outer` is in one.
    fn below(
        outer: Option<Place<'a>>,
        server: &'a str,
        key: &'a str,
        value: &Value,
    ) -> Option<Place<'a>> {
        if let Some(outer) = outer {
            let field = if outer.field.is_empty() {
                key
            } else {
                outer.field
            };
            let value = value.as_str().unwrap_or_default();
            return Some(Place {
                field,
                ..outer.under(key, value)
            });
        }
        let (source, list) = List::named(key)?;
        Some(Place {
            list,
            secret: list == List::OAuth,
            ..Place::of(server, source)
        })
    }

    /// Where `value` is, under `name`. Which name that is, a refusal does not say: it may be the
    /// start of a value.
    fn under(self, name: &str, value: &str) -> Place<'a> {
        Place {
            secret: self.secret || (names_a_secret(name) && !self.points(name, value)),
            ordinary: self.list.has_ordinary(name) || self.points(name, value),
            options: self.list == List::Env && ends(name, OPTION_ENDINGS),
            ..self
        }
    }

    /// Where the value of `option` is. One dash and more than one letter may be an option with its
    /// value, so a refusal does not say it.
    fn option(self, option: &'a str) -> Place<'a> {
        let plain = option.starts_with("--") || option.len() == 2;
        Place {
            field: if plain { option } else { self.field },
            ..self
        }
    }

    fn secret(self) -> Place<'a> {
        Place {
            secret: true,
            ..self
        }
    }

    /// Whether `value`, under `name`, only says where a secret is.
    fn points(self, name: &str, value: &str) -> bool {
        let is_said = || {
            (names_a_key(name) && (is_key_path(value) || is_secret_variable(value)))
                || (names_a_variable(name) && is_secret_variable(value))
        };
        is_file(name, value) || (self.source != "headers" && is_said())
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
            Value::Object(servers) => servers
                .iter()
                .try_for_each(|(name, v)| self.walk(v, name, None)),
            _ => self.walk(servers, "", None),
        }
    }

    /// Remembers the credentials of a whole server configuration, which holds the servers' map
    /// in its field `mcpServers`.
    pub fn remember_config(&mut self, config: &Value) -> Result<(), Rule> {
        match config {
            Value::Object(config) => config.iter().try_for_each(|(key, v)| match v {
                Value::Object(_) if key == "mcpServers" => self.remember(v),
                _ => self.walk_field(key, v, "", None),
            }),
            _ => self.walk(config, "", None),
        }
    }

    fn walk(&mut self, value: &Value, server: &str, place: Option<Place>) -> Result<(), Rule> {
        match (value, place) {
            (Value::String(text), Some(place)) => self.keep(text, place),
            (Value::Array(items), Some(place)) => items
                .iter()
                .try_for_each(|item| self.walk_item(item, place)),
            (Value::Array(items), None) => {
                items.iter().try_for_each(|v| self.walk(v, server, None))
            }
            (Value::Object(map), _) => map
                .iter()
                .try_for_each(|(key, v)| self.walk_field(key, v, server, place)),
            _ => Ok(()),
        }
    }

    fn walk_field(
        &mut self,
        key: &str,
        value: &Value,
        server: &str,
        outer: Option<Place>,
    ) -> Result<(), Rule> {
        match (Place::below(outer, server, key, value), value) {
            (None, Value::Array(args)) if key.eq_ignore_ascii_case("args") => {
                self.walk_args(args, Place::of(server, "args"))
            }
            (None, Value::String(url)) if key.eq_ignore_ascii_case("url") => {
                self.keep_url(url, Place::of(server, "url"))
            }
            (place, _) => self.walk(value, server, place),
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
                    let field = place.under(name, value);
                    let ordinary = field.ordinary || field.has_path(value.trim_start());
                    self.keep(text, Place { ordinary, ..field })
                }
                None => self.keep(text, place),
            },
            Value::Object(map) => map.iter().try_for_each(|(key, v)| {
                let name = map.get("name").and_then(Value::as_str);
                let key = name.filter(|_| key == "value").unwrap_or(key);
                self.walk_field(key, v, place.server, Some(place))
            }),
            _ => self.walk(item, place.server, Some(place)),
        }
    }

    fn walk_args(&mut self, args: &[Value], place: Place) -> Result<(), Rule> {
        let mut option = "";
        for arg in args {
            option = match arg {
                Value::String(arg) => self.next_arg(option, arg, place)?,
                _ => {
                    self.walk(arg, place.server, None)?;
                    ""
                }
            };
        }
        Ok(())
    }

    /// Keeps what is a credential of `arg`, which follows the option `before`, empty when that is
    /// none or had its value attached. Returns what the next one follows.
    fn next_arg<'a>(&mut self, before: &str, arg: &'a str, place: Place) -> Result<&'a str, Rule> {
        if arg.starts_with("--") && names_a_secret(before) && !is_plain_option(arg) {
            self.keep(arg, place.option(before).secret())?;
        }
        // A credential may start with one dash.
        if arg.starts_with("--") || (arg.starts_with('-') && !names_a_secret(before)) {
            match arg.split_once('=') {
                Some((name, value)) if is_name(name) => {
                    self.keep_arg(name, value, place)?;
                    return Ok("");
                }
                None if is_name(arg) => return Ok(if turns_off(arg) { "" } else { arg }),
                _ => {}
            }
        }
        self.keep_arg(before, arg, place)?;
        Ok("")
    }

    /// Keeps what is a credential of `text`, the value of `option` or, when that is empty, an
    /// argument alone.
    fn keep_arg(&mut self, option: &str, text: &str, place: Place) -> Result<(), Rule> {
        let place = place.option(option);
        if names_a_secret(option) && !place.points(option, text) {
            return self.keep(text, place.secret());
        }
        if let Some((name, cut, value)) = named(text) {
            let of_headers = option == "-H" || option.to_ascii_lowercase().contains("header");
            let place = place.under(name, value);
            if place.secret || (cut == ':' && (of_headers || value.starts_with(' '))) {
                return self.keep(value, place);
            }
        }
        self.keep_cut_addresses(text, place)?;
        self.keep_addresses(text, &AROUND_ADDRESSES, place)?;
        // The fields of a connection string, which a variable's name may stand before.
        let several = text.contains(';');
        for mut part in text.split(';') {
            while let Some((name, '=', value)) = named(part) {
                let place = place.under(name, value);
                if place.secret || (several && names_a_parameter(name)) {
                    self.keep(value, place.secret())?;
                    break;
                }
                part = value;
            }
        }
        Ok(())
    }

    fn keep_url(&mut self, url: &str, place: Place) -> Result<(), Rule> {
        let url = url.trim();
        self.strings.add(&url.to_ascii_lowercase())?;
        self.keep_credentials(url, after_scheme(url).unwrap_or(url), place)
    }

    fn keep(&mut self, text: &str, place: Place) -> Result<(), Rule> {
        let text = text.trim();
        self.strings.add(&text.to_ascii_lowercase())?;
        self.keep_cut_addresses(text, place)?;
        if place.options && !place.secret {
            return self.keep_options(text, place);
        }
        let secret = place.secret
            || text.split_once('=').is_some_and(|(name, value)| {
                !name.contains("://") && names_a_secret(name) && !place.points(name, value)
            });
        if place.has_path(text) || (place.ordinary && !secret) {
            return self.keep_addresses(text, &AROUND_ADDRESSES, place);
        }
        self.keep_parts(text, &CUTS, Place { secret, ..place })?;
        Ok(())
    }

    /// Keeps what is a credential of `text`, a program's options: all of it as of any other value,
    /// but for the names of the options, and what follows one with a secret's name as a secret.
    fn keep_options(&mut self, text: &str, place: Place) -> Result<(), Rule> {
        // In an array the variable's own name comes first.
        let text = match named(text) {
            Some((name, '=', value)) if ends(name, OPTION_ENDINGS) => value,
            _ => text,
        };
        let (mut here, mut from, mut at) = (place, 0, 0);
        // The option whose value is the next word, a secret, which may start with a dash.
        let mut awaits = "";
        for word in text.split(|c: char| c.is_ascii_whitespace()) {
            let option = option(word).filter(|_| awaits.is_empty() || is_plain_option(word));
            if let Some((name, attached)) = option {
                self.keep_parts(&text[from..at], &CUTS, here)?;
                let value = word[name.len()..].trim_start_matches(['=', ':']);
                let points = place.points(name, unquoted(value));
                from = at + word.len() - if points { 0 } else { value.len() };
                let secret = names_a_secret(name) && !points && (attached || !turns_off(name));
                here = Place { secret, ..place };
                awaits = if secret && !attached { name } else { "" };
            } else if !word.is_empty() {
                if place.points(awaits, unquoted(word)) {
                    from = at + word.len();
                    here = place;
                }
                awaits = "";
            }
            // One dash and a letter, with their value attached: the value may come back alone.
            if let Some(value) = after_one_letter(word) {
                self.keep_parts(value, &CUTS, here)?;
            }
            at += word.len() + 1;
        }
        self.keep_parts(&text[from..], &CUTS, here)?;
        Ok(())
    }

    /// Keeps the credentials of each address in `text` whose password has a mark that a text is
    /// first cut at. All up to the next `/` may be the user, the password and the host.
    fn keep_cut_addresses(&mut self, text: &str, place: Place) -> Result<(), Rule> {
        let place = place.secret();
        let mut rest = 0;
        while let Some(found) = text[rest..].find("://") {
            let scheme = text[rest..rest + found]
                .rfind(|c: char| !is_scheme(c))
                .map_or(rest, |at| {
                    let past = text[rest + at..].chars().next().map_or(1, char::len_utf8);
                    rest + at + past
                });
            rest += found + 3;
            let host = text[rest..].split('/').next().unwrap_or_default();
            #[cfg(test)]
            READ.with(|read| read.set(read.get() + 2 * host.len()));
            let Some((credentials, after)) = host.rsplit_once('@') else {
                continue;
            };
            let Some((user, password)) = credentials.split_once(':') else {
                continue;
            };
            if !password.contains(CUTS[0]) {
                continue;
            }
            for text in [user, password] {
                self.keep_parts(text, &CUTS, place)?;
            }
            // The rest of the address, with its path, up to the text after it.
            let end = rest + host.len() - after.len();
            let end = text[end..].find(CUTS[0]).map_or(text.len(), |at| end + at);
            let whole = out_of_quotes(&text[scheme..end]);
            self.strings.add(&whole.to_ascii_lowercase())?;
            self.keep_part(whole, place)?;
        }
        Ok(())
    }

    /// Keeps the credentials of each address in `text`, and nothing else of it.
    fn keep_addresses(&mut self, text: &str, cuts: &[&[char]], place: Place) -> Result<(), Rule> {
        let mut text = out_of_quotes(text);
        // Before the search for an address, which reads all that is left.
        while let Some((.., value)) = named(text) {
            text = out_of_quotes(value);
        }
        if let Some(rest) = address(text) {
            self.strings.add(&text.to_ascii_lowercase())?;
            return self.keep_credentials(text, rest, place);
        }
        let Some((cut, finer)) = cuts.split_first() else {
            return Ok(());
        };
        text.split(*cut)
            .try_for_each(|part| self.keep_addresses(part, finer, place))
    }

    /// Keeps the parts of `text` that `cuts` leave. Returns whether any was kept, or needs not be.
    fn keep_parts(&mut self, text: &str, cuts: &[&[char]], place: Place) -> Result<bool, Rule> {
        let text = out_of_quotes(text);
        let Some((cut, finer)) = cuts.split_first() else {
            return self.keep_part(text, place);
        };
        if let Some(rest) = address(text) {
            self.keep_credentials(text, rest, place)?;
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
                self.keep_end(&text[..end], &short, place)?;
                short.clear();
            } else {
                short.push(start);
                end = start + part.len();
            }
            start += part.len() + 1;
        }
        Ok(self.keep_end(&text[..end], &short, place)? || settled)
    }

    /// Keeps the shortest end of `text` that starts at one of `starts` and is long enough.
    fn keep_end(&mut self, text: &str, starts: &[usize], place: Place) -> Result<bool, Rule> {
        for start in starts.iter().rev() {
            if self.keep_part(out_of_quotes(&text[*start..]), place)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Keeps `part` when it is long enough. Returns whether it is.
    fn keep_part(&mut self, part: &str, place: Place) -> Result<bool, Rule> {
        if part.len() < SHORTEST {
            return Ok(false);
        }
        if self.parts.add(part)? {
            self.origins
                .push(Origin::new(place.source, place.server, place.field));
            if self.finder.take().is_some() {
                self.outgrown += 1;
                if self.outgrown == MOST_BUILDS {
                    return Err(Rule::TooManyDropped);
                }
            }
        }
        Ok(true)
    }

    /// Keeps the credentials of an address, given whole and without its scheme, and all of it
    /// when it has a user.
    fn keep_credentials(&mut self, whole: &str, rest: &str, place: Place) -> Result<(), Rule> {
        let place = place.secret();
        // Not cut at `?` or `#`: either may be in a password.
        let host = rest.split('/').next().unwrap_or_default();
        if let Some((user, _)) = host.rsplit_once('@') {
            let (user, password) = user.split_once(':').unwrap_or((user, ""));
            for text in [user, password] {
                self.keep_parts(text, &CUTS, place)?;
            }
            // Both may be too short to be kept alone.
            self.keep_part(whole, place)?;
        }
        for parameter in rest.split(['?', '&', '#']).skip(1) {
            if let Some((name, value)) = parameter.split_once('=')
                && names_a_parameter(name)
            {
                self.keep_parts(value, &CUTS, place)?;
            }
        }
        Ok(())
    }

    /// Refuses `text` when it holds a remembered credential.
    pub fn check(&self, text: &str) -> Result<(), Rule> {
        if self.parts.values.is_empty() {
            return Ok(());
        }
        let finder = self.finder.get_or_init(|| {
            let mut parts: Vec<_> = self.parts.values.iter().collect();
            parts.sort_unstable_by_key(|(_, number)| **number);
            // Of the kinds there are, this one takes one step for each byte in the worst case,
            // and memory in proportion to the parts.
            AhoCorasick::builder()
                .kind(Some(AhoCorasickKind::ContiguousNFA))
                .ascii_case_insensitive(true)
                .build(parts.into_iter().map(|(part, _)| part))
                .ok()
        });
        // Without a finder nothing is known of the text, so nothing passes. The bounds keep the
        // parts far below what cannot be built.
        let finder = finder.as_ref().ok_or(Rule::TooManyDropped)?;
        match finder.find(text) {
            Some(found) => {
                let origin = self.origins.get(found.pattern().as_usize());
                let origin = origin.ok_or(Rule::TooManyDropped)?.clone();
                Err(Rule::DroppedCameBack(origin.without_dropped(self)))
            }
            None => Ok(()),
        }
    }

    /// Refuses `value` when a string or a key of it, at any depth, holds a remembered credential.
    pub fn check_value(&self, value: &Value) -> Result<(), Rule> {
        match value {
            Value::String(text) => self.check(text),
            Value::Array(items) => items.iter().try_for_each(|v| self.check_value(v)),
            Value::Object(map) => map.iter().try_for_each(|(key, v)| {
                self.check(key)?;
                self.check_value(v)
            }),
            _ => Ok(()),
        }
    }

    /// Whether `name` shows a dropped string of any length, a word of one or a part of one, these
    /// two of [`SHORTEST_PART`] bytes or more, or shares [`SHORTEST_RUN`] bytes with one.
    pub fn shown_by(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        let runs = || (SHORTEST_RUN..=name.len()).filter_map(|to| name.get(to - SHORTEST_RUN..to));
        self.strings.values.keys().any(|dropped| {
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

#[cfg(test)]
thread_local! {
    /// The bytes given to [`after_scheme`], [`out_of_quotes`] and [`named`], which are where a
    /// text may be read again and again.
    pub static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `text` without what stands around it, unless only with that it is long enough.
fn out_of_quotes(text: &str) -> &str {
    let inner = text.trim_matches(AROUND);
    #[cfg(test)]
    READ.with(|read| read.set(read.get() + text.len() - inner.len()));
    if inner.len() < SHORTEST { text } else { inner }
}

/// `word` without the quotes around it, when it has both.
fn unquoted(word: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| word.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(word)
}

/// The name, the cut and the value of `NAME=value` or `Name: value`, which an address is not.
fn named(text: &str) -> Option<(&str, char, &str)> {
    let at = text.find(['=', ':']);
    #[cfg(test)]
    READ.with(|read| read.set(read.get() + at.unwrap_or(text.len())));
    let at = at?;
    let cut = if text[at..].starts_with('=') {
        '='
    } else {
        ':'
    };
    let (name, value) = (text[..at].trim(), &text[at + 1..]);
    let address = cut == ':' && value.starts_with("//");
    (is_name(name) && !address).then_some((name, cut, value))
}

/// What follows one dash and one letter or digit in `word`, unless it is a property or a flag of
/// Java's.
fn after_one_letter(word: &str) -> Option<&str> {
    let mut rest = word.strip_prefix('-')?.chars();
    let letter = rest.next()?.is_ascii_alphanumeric();
    let of_java = word.starts_with("-D") || word.starts_with("-XX:");
    (letter && !of_java).then_some(rest.as_str())
}

/// Whether `word` is an option by its form alone: up to its first `=`, words of small letters with
/// a dash between.
fn is_plain_option(word: &str) -> bool {
    word.strip_prefix("--").is_some_and(|word| {
        let name = word.split('=').next().unwrap_or_default();
        name.split('-')
            .all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase()))
    })
}

/// The name of the option that `word` starts with, and whether a value is attached to it. One dash
/// and a word may be an option with its value, so that is one only when it is a property of Java's
/// or has a secret's name, and a value of its own.
fn option(word: &str) -> Option<(&str, bool)> {
    // A flag of Java's is named after this.
    let flag = word
        .strip_prefix("-XX:")
        .map(|flag| flag.trim_start_matches(['+', '-']));
    let start = word.len() - flag.unwrap_or(word).len();
    let end = word[start..].find(['=', ':']).map(|at| start + at);
    let name = &word[..end.unwrap_or(word.len())];
    let value = end.is_some_and(|end| word[end..].contains(|c| c != '='));
    let long = word.starts_with("--") || flag.is_some();
    let one_dash = value
        && word[name.len()..].starts_with('=')
        && (name.starts_with("-D") || names_a_secret(name));
    (word.starts_with('-') && is_name(&name[start..]) && (long || one_dash))
        .then_some((name, end.is_some()))
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn ends(name: &str, endings: &[&str]) -> bool {
    endings.iter().any(|end| name.ends_with(end))
}

/// The start of `word`, in lower case, that ends as a secret's name does.
fn secret_word(word: &str) -> Option<&str> {
    let plural = word.strip_suffix('s');
    let number = |word: &'_ str| word.strip_suffix("id").map(str::len);
    let stems = [
        Some(word.len()),
        plural.map(str::len),
        number(word),
        plural.and_then(number),
    ];
    stems
        .into_iter()
        .flatten()
        .map(|end| &word[..end])
        .find(|stem| ends(stem, SECRET_WORDS) && !OTHER_WORDS.contains(stem))
}

fn names_a_secret(name: &str) -> bool {
    has_word(name, |word| secret_word(word).is_some())
}

/// Whether `name` is a secret's for the word `key` alone.
fn names_a_key(name: &str) -> bool {
    let other = |word: &str| secret_word(word).is_some_and(|stem| !stem.ends_with("key"));
    names_a_secret(name) && !has_word(name, other)
}

/// Whether `name` says that its value is the name of a variable: `--token-env`, `API_KEY_ENV_VAR`.
fn names_a_variable(name: &str) -> bool {
    let words = apart(name);
    let mut words = words.split_ascii_whitespace().rev();
    match words.next() {
        Some("env" | "envvar") => true,
        Some("var") => words.next() == Some("env"),
        _ => false,
    }
}

/// Whether `value` is the path of a file in a folder. Base64 may start with `/` too, and it has a
/// `+` or a `=`, or a long run of letters of both cases and digits, or, with its slashes close
/// together, many a change between the three.
fn is_key_path(value: &str) -> bool {
    let has_all = |text: &str| {
        let has = |is: fn(&u8) -> bool| text.as_bytes().iter().any(is);
        has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit)
    };
    let random = |name: &str| name.len() >= SHORTEST && has_all(name);
    after_root(value).is_some_and(|rest| {
        rest.contains('/')
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
            && !rest.split('/').any(random)
            && !(has_all(rest) && changes_often(rest))
    })
}

/// Whether one in five or more of the pairs of letters or digits side by side in `text` are of two
/// kinds: capitals, small letters and digits. A small letter after a capital is how a word starts
/// and does not count. In random text it is over two in five.
fn changes_often(text: &str) -> bool {
    let kind = |b: u8| match b {
        b'A'..=b'Z' => Some(0),
        b'a'..=b'z' => Some(1),
        b'0'..=b'9' => Some(2),
        _ => None,
    };
    let (mut pairs, mut changes) = (0, 0);
    for (this, next) in text.bytes().zip(text.bytes().skip(1)) {
        if let (Some(this), Some(next)) = (kind(this), kind(next)) {
            pairs += 1;
            changes += usize::from(this != next && (this, next) != (0, 1));
        }
    }
    changes * 5 >= pairs
}

/// Whether `value` is the name of a variable that holds a secret, in capitals: `ANTHROPIC_API_KEY`.
fn is_secret_variable(value: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    };
    value.contains('_') && value.split('_').all(word) && names_a_secret(value)
}

fn names_a_parameter(name: &str) -> bool {
    names_a_secret(name) || has_word(name, |word| PARAMETER_WORDS.contains(&word))
}

/// Whether `value` is the path that a variable `name` of [`FILE_VARIABLES`] holds.
fn is_file(name: &str, value: &str) -> bool {
    FILE_VARIABLES.contains(&name) && after_root(value.trim_start()).is_some()
}

/// Whether `option`, with no value attached, turns something off, and so takes none: `--no-auth`,
/// but not `--no-auth-token`, which is no word alone.
fn turns_off(option: &str) -> bool {
    let words = apart(option);
    let mut words = words.split_ascii_whitespace();
    words.next() == Some("no") && words.nth(1).is_none()
}

fn has_word(name: &str, is: impl Fn(&str) -> bool) -> bool {
    apart(name)
        .split(' ')
        .any(|word| is(word.trim_end_matches(|c: char| c.is_ascii_digit())))
}

/// `name` in lower case with its words set apart by spaces: `API_KEY`, `apiKey` and `APIKey` have
/// the same two.
fn apart(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 8);
    let mut before = ' ';
    let mut rest = name.chars();
    while let Some(this) = rest.next() {
        // The last of some capitals starts a word when small letters follow it, but not when that
        // is the `s` of `KEYs`.
        let small = |c: char| c.is_ascii_lowercase();
        let mut next = rest.clone();
        let last = before.is_ascii_uppercase()
            && match next.next() {
                Some('s') => next.next().is_some_and(small),
                c => c.is_some_and(small),
            };
        if this.is_ascii_uppercase() && (!before.is_ascii_uppercase() || last) {
            words.push(' ');
        }
        words.push(if this.is_ascii_alphanumeric() {
            this.to_ascii_lowercase()
        } else {
            ' '
        });
        before = this;
    }
    words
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
    #[cfg(test)]
    READ.with(|read| read.set(read.get() + text.len()));
    let inner = text
        .split_at_checked(5)
        .filter(|(start, _)| start.eq_ignore_ascii_case("jdbc:"));
    let (scheme, rest) = inner.map_or(text, |(_, inner)| inner).split_once("://")?;
    let named = !scheme.is_empty() && scheme.chars().all(is_scheme);
    named.then_some(rest)
}

fn is_scheme(c: char) -> bool {
    c.is_ascii_alphanumeric() || "+-.".contains(c)
}

/// What follows the start of a path.
fn after_root(text: &str) -> Option<&str> {
    ["/", "~/", "./"]
        .iter()
        .find_map(|root| text.strip_prefix(root))
}

/// Whether `text` is a media type or, in `env`, a path, which a session may well say.
fn is_harmless(text: &str, list: List) -> bool {
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    let media = text == "*/*"
        || text.split_once('/').is_some_and(|(top, sub)| {
            MEDIA.iter().any(|known| top.eq_ignore_ascii_case(known))
                && !sub.is_empty()
                && sub.bytes().all(token)
        });
    let path = list == List::Env && after_root(text).is_some_and(|rest| rest.contains('/'));
    media || path
}
