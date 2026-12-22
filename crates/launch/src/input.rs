//! The closed filter on the provider's standard input.
//!
//! The engine writes JSON lines there, and one of them hands the provider the engine's own tool
//! servers and the owner's, with their credentials. A confined bot must receive neither, so no
//! line reaches the provider as it came: [`Filter::line`] takes one and gives back the line to
//! write in its place, or a [`Refusal`], after which the session is over.
//!
//! The launcher's inner half carries each line through it ([`crate::pump`]).
//!
//! - **Closed.** A type, subtype or field that is not in the table (`input/table.rs`) refuses.
//! - **Written again.** What goes out is written from the parsed value, never copied from the
//!   bytes received, so no difference between two JSON readers is left to use. An object with
//!   the same key twice refuses.
//! - **Tool servers never pass.** `mcp_set_servers` goes out with `servers: {}`, whatever it
//!   held. Nothing in the list decides anything, a server's name least of all.
//! - **Instructions never pass.** `appendSystemPrompt` and `additionalContext` are dropped.
//! - **What was dropped does not come back by accident.** The credentials below `headers`, `env`
//!   and `oauth` and in `args` and `url` of a dropped server list are remembered, and a line
//!   refuses when one is in any text of it, dropped text included, from the same line on.
//!   `input/dropped.rs` says what counts as one, what does not, and what this is not for. At 1024
//!   values, 256 KiB of them, or 16 lists that each bring a new one, the next new one refuses the
//!   line that brings it.
//! - **Bounded.** 34 MiB for a `user` line and 1 MiB for any other or for the first; 32 levels and
//!   200,000 values. All are judged over the bytes before anything is built. What goes out takes
//!   at most twice [`LONGEST_LINE`]: a line break of three bytes is written in six. The most
//!   memory a filter was measured to take, its line included, is 155 MiB, and
//!   `tests/input_memory.rs` holds it under 176 MiB. That is for each provider process: two at
//!   once may take twice that.
//! - **A refusal holds no value.** It has the line's number, the place in the table's own words,
//!   and the rule. A name the table lacks is given only when it is at most 40 letters or `_`,
//!   holds no string read from a dropped server list, shares no 8 bytes in a row with one, and
//!   is no part of one, unless it is a part of three letters or fewer. For a credential that came
//!   back it says which list it was dropped from, and the names of the server and the field, each
//!   held to the same rule but for its letters: see [`Origin`].
//!
//! A number in a tool's input keeps its value for a reader of doubles, which the provider is:
//! serde_json's `float_roundtrip` reads every number to the nearest double, and an integer of up
//! to 64 bits keeps its digits. `arbitrary_precision` would keep the text of all of them, but a
//! feature holds for the whole build, and that one changes how every crate's own visitors see
//! numbers. `-0` goes out as `-0.0`, the same double.
//!
//! # Not caught
//!
//! - Free text the table lets through: a prompt, a title, a reason, a tool's input. A credential
//!   pasted there reaches the bot, unless it was in a dropped server list first. The title in
//!   `initialize` goes out before any list has come, so a credential of one is not known there,
//!   unless the provider's arguments held it.
//! - A dropped credential that comes back encoded, or cut across two strings, and those that
//!   `input/dropped.rs` lists as not caught.

use std::fmt;

use serde_json::Value;

use dropped::Dropped;
use shape::Writer;

pub use dropped::{MOST_BYTES, MOST_VALUES};

pub(crate) mod dropped;
pub(crate) mod json;
pub(crate) mod shape;
pub(crate) mod table;

/// The longest line the filter takes, in bytes and without its newline. A reader need not hold
/// more: one byte past it, the line refuses whatever follows.
pub const LONGEST_LINE: usize = table::LINE;

/// The memory to reserve for each session's provider process: the most the filter of one was
/// measured to take is under it, the longest line included. `tests/input_memory.rs` holds the
/// filter to it, and `the_longest_line_takes_no_more_memory_than_is_reserved` the launcher's
/// process. A start that runs no turn holds lines of 1 MiB at most ([`Filter::longest`]).
pub const RESERVED: usize = 176 << 20;

/// One session's input. A provider process gets a filter of its own: the one that
/// [`crate::args::provider`] gives with its arguments, which knows the credentials dropped there.
#[derive(Debug, Default)]
pub struct Filter {
    state: State,
    lines: u64,
    dropped: Dropped,
    /// Set for a start that runs no turn.
    no_turn: bool,
}

#[derive(Debug, Default)]
enum State {
    /// Nothing has passed: only `initialize` may.
    #[default]
    New,
    /// `initialize` passed: anything else in the table may.
    Open,
    /// A line was refused: nothing may.
    Refused(Refusal),
}

impl Filter {
    /// A session that has not started, before which these were dropped.
    pub(crate) fn after(dropped: Dropped) -> Filter {
        Filter {
            dropped,
            ..Filter::default()
        }
    }

    /// For `--version`: the provider answers and ends, so no turn runs.
    pub(crate) fn version() -> Filter {
        Filter::default().elsewhere(true)
    }

    /// The same filter for a launcher started `elsewhere` than in the bot's project: no `user`
    /// line passes, so no turn runs. An engine asks a provider what it can do from any folder,
    /// but a turn asked for in another folder is another project's.
    pub fn elsewhere(self, elsewhere: bool) -> Filter {
        let no_turn = self.no_turn || elsewhere;
        Filter { no_turn, ..self }
    }

    /// Whether a turn may run: the one judgment of it, which also decides whether the start is a
    /// session of the bot's, one at a time, or one that only asks ([`crate::run`]).
    pub fn takes_turns(&self) -> bool {
        !self.no_turn
    }

    /// The longest line it takes, [`LONGEST_LINE`] at most: only a turn's is longer than 1 MiB.
    pub fn longest(&self) -> usize {
        if self.no_turn {
            table::CONTROL
        } else {
            table::LINE
        }
    }

    /// How many times what finds the credentials was built.
    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.dropped.builds()
    }

    /// Judges the next line, given without its newline. Returns the line to write to the
    /// provider, also without one, which holds no line break. After a refusal every line gets
    /// that same refusal.
    pub fn line(&mut self, line: &[u8]) -> Result<Vec<u8>, Refusal> {
        if let State::Refused(refusal) = &self.state {
            return Err(refusal.clone());
        }
        self.lines += 1;
        match self.judge(line) {
            Ok(out) => {
                self.state = State::Open;
                Ok(out)
            }
            Err((path, rule)) => {
                let refusal = Refusal {
                    line: self.lines,
                    path,
                    rule,
                };
                self.state = State::Refused(refusal.clone());
                Err(refusal)
            }
        }
    }

    fn judge(&mut self, line: &[u8]) -> Result<Vec<u8>, (Vec<&'static str>, Rule)> {
        let whole = |rule| (Vec::new(), rule);
        if line.len() > self.longest() {
            return Err(whole(Rule::TooLarge));
        }
        let written = json::measure(line).map_err(whole)?;
        let long = line.len() > table::CONTROL;
        if long {
            let started = matches!(self.state, State::Open);
            if !started || json::type_of(line).is_some_and(|kind| kind != "user") {
                return Err(whole(Rule::TooLarge));
            }
        }
        let message = json::build(line, written).map_err(whole)?;
        if long && message.get("type").and_then(Value::as_str) != Some("user") {
            return Err(whole(Rule::TooLarge));
        }
        let subtype = message.pointer("/request/subtype").and_then(Value::as_str);
        match (&self.state, subtype == Some("initialize")) {
            (State::New, false) => return Err(whole(Rule::BeforeInitialize)),
            (State::Open, true) => return Err(whole(Rule::InitializedTwice)),
            _ => {}
        }
        if self.no_turn && message.get("type").and_then(Value::as_str) == Some("user") {
            return Err(whole(Rule::NoTurn));
        }
        // Before the line is judged: its own credentials may be in the rest of it too.
        if let Some(servers) = message.pointer("/request/servers") {
            self.dropped.remember(servers).map_err(whole)?;
        }
        let mut writer = Writer::new(&self.dropped);
        if let Err(rule) = writer.write(&table::MESSAGE, &message) {
            return Err((writer.path, rule));
        }
        Ok(writer.out)
    }
}

/// Why a line was refused. It holds nothing the engine wrote but a [`Name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The line's number, from 1.
    pub line: u64,
    /// Where in the message, in the table's own words from the outside in: field names, the
    /// words that name a type or subtype, and `[]` for an item. Empty for the whole line.
    pub path: Vec<&'static str>,
    pub rule: Rule,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}", self.line)?;
        if !self.path.is_empty() {
            write!(f, ", {}", self.path.join("."))?;
        }
        write!(f, ": {}", self.rule)
    }
}

impl std::error::Error for Refusal {}

/// The rule a line broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Not one JSON value in UTF-8: bad syntax, half a surrogate pair, or a number no double
    /// holds.
    NotJson,
    SameKeyTwice,
    /// More than 32 lists and objects open at once.
    TooDeep,
    /// More than 200,000 values.
    TooManyValues,
    /// The line, a text, a list or a tool's input is over its bound.
    TooLarge,
    /// A `field` the table lacks, or a word it lacks in the field named, such as a `subtype`.
    Unknown(&'static str, Name),
    /// A field the place needs.
    Missing(&'static str),
    /// Not a value the place takes: another JSON kind, or a word outside its set.
    WrongValue,
    BeforeInitialize,
    InitializedTwice,
    /// A turn asked for in a start that runs none.
    NoTurn,
    /// A text holds a value that was dropped from a server list, and where it was there.
    DroppedCameBack(Origin),
    /// More dropped values, or more lists with new ones, than the filter remembers.
    TooManyDropped,
    /// The filter could not write what passed. No input is known to cause it.
    NotWritten,
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rule::NotJson => f.write_str("not valid JSON"),
            Rule::SameKeyTwice => f.write_str("an object has the same key twice"),
            Rule::TooDeep => write!(f, "nested deeper than {} levels", json::DEPTH),
            Rule::TooManyValues => write!(f, "more than {} values", json::VALUES),
            Rule::TooLarge => f.write_str("larger than its bound"),
            Rule::Unknown(what, name) => write!(f, "unknown {what} {name}"),
            Rule::Missing(name) => write!(f, "the field `{name}` is missing"),
            Rule::WrongValue => f.write_str("not a value this place takes"),
            Rule::BeforeInitialize => f.write_str("it came before `initialize`"),
            Rule::InitializedTwice => f.write_str("a second `initialize`"),
            Rule::NoTurn => {
                f.write_str("a turn, in a launcher that was started in another folder than the bot's project or for `--version`")
            }
            Rule::DroppedCameBack(origin) => {
                write!(f, "it holds a credential dropped from a tool server list: {origin}")
            }
            Rule::TooManyDropped => {
                f.write_str("the tool server lists bring more credentials, or bring new ones more often, than can be remembered")
            }
            Rule::NotWritten => f.write_str("the filter could not write it"),
        }
    }
}

/// Where in a server list a credential was dropped, for the owner to find it. The two names are
/// the owner's, but nothing holds the engine to that: each is given only when it is 1 to 40 bytes
/// of printable ASCII with no `` ` ``, and shows nothing of a dropped value as a [`Name`] would.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// `env`, `headers`, `oauth`, `args` or `url`.
    pub list: &'static str,
    server: Option<String>,
    field: Option<String>,
}

impl Origin {
    pub(crate) fn new(list: &'static str, server: &str, field: &str) -> Origin {
        let plain = |name: &str| {
            let plain = (1..=40).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| (b' '..=b'~').contains(&b) && b != b'`');
            plain.then(|| name.to_owned())
        };
        Origin {
            list,
            server: plain(server),
            field: plain(field),
        }
    }

    /// Without the names that show some of what was dropped, up to now.
    pub(crate) fn without_dropped(self, dropped: &Dropped) -> Origin {
        let shows_none = |name: &String| !dropped.shown_by(name);
        Origin {
            server: self.server.filter(shows_none),
            field: self.field.filter(shows_none),
            ..self
        }
    }

    /// The server's name, or nothing when it was withheld.
    pub fn server(&self) -> Option<&str> {
        self.server.as_deref()
    }

    /// The name of the header, the variable, the key or the option, or nothing when it was
    /// withheld or there is none.
    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "list `{}`", self.list)?;
        for (what, name) in [("server", self.server()), ("field", self.field())] {
            if let Some(name) = name {
                write!(f, ", {what} `{name}`")?;
            }
        }
        Ok(())
    }
}

/// A name the engine wrote and the table lacks, kept only when it does not look like a
/// credential: 1 to 40 ASCII letters or `_` that show nothing of a dropped one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(Option<String>);

impl Name {
    pub(crate) fn new(text: &str, dropped: &Dropped) -> Name {
        let plain = (1..=40).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
            && !dropped.shown_by(text);
        Name(plain.then(|| text.to_owned()))
    }

    /// An option's name without its leading dashes, kept when it is 1 to 40 lowercase letters
    /// and dashes that show nothing of a dropped credential.
    pub(crate) fn of_option(option: &str, dropped: &Dropped) -> Name {
        let text = option.trim_start_matches('-');
        let plain = (1..=40).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            && !dropped.shown_by(text);
        Name(plain.then(|| text.to_owned()))
    }

    /// A name of our own, which the engine did not choose.
    pub(crate) fn known(name: &'static str) -> Name {
        Name(Some(name.to_owned()))
    }

    /// The name, or nothing when it was withheld.
    pub fn get(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.get() {
            Some(name) => write!(f, "`{name}`"),
            None => f.write_str("(its name is withheld)"),
        }
    }
}

#[cfg(test)]
mod tests;
