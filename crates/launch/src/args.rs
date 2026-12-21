//! The closed rule on the provider's arguments.
//!
//! An argument can carry what the standard input can: a tool server with its credential, an
//! environment, a plugin's code. [`provider`] takes the engine's arguments and gives back the
//! list the provider starts with, or a [`Refusal`]. Pure: it starts and reads nothing.
//!
//! The launcher does not call it yet: [`crate::mcp`] still judges the arguments.
//!
//! - Two forms start: exactly `--version`, or JSON lines in and out. `-p`, which reads its
//!   standard input as plain text and so passes by [`crate::input`], is refused.
//! - An option that is not in the list here is refused, and so is any argument that is neither
//!   an option nor the value of one. The list holds what recorded sessions show.
//! - The engine's `--mcp-config` and `--allowedTools` are dropped unread. Our own tool servers
//!   go in their place, with `--strict-mcp-config`, so the provider takes servers from nowhere
//!   else, and leave to call their tools without asking.
//! - `--settings` may hold only the settings of the table of [`crate::input`], and ours go over
//!   them.
//! - The options that pass keep the form and the order they came in.

use std::fmt;

use serde_json::{Map, Value, json};

use crate::input::dropped::Dropped;
use crate::input::shape::Writer;
use crate::input::{self, Name, json as reader, table};

/// What the launcher gives every bot's provider.
#[derive(Default)]
pub struct Own {
    /// Our tool servers by name, as `mcpServers` holds them. They go on a command line, which
    /// the bot and any user of the host can read: no credential belongs in one.
    pub servers: Map<String, Value>,
    /// Our settings, each in place of the engine's of the same name.
    pub settings: Map<String, Value>,
}

/// What follows an option.
enum Takes {
    Nothing,
    Word(&'static [&'static str]),
    /// Some of these, with commas between.
    Words(&'static [&'static str]),
    /// A session's UUID.
    Session,
    /// A model's name.
    Model,
    /// An absolute path.
    Folder,
    Settings,
    /// Nothing, and the launcher gives the option itself.
    Ours,
    /// One or more values, dropped unread: the launcher gives its own.
    Replaced,
}

use Takes::{Folder, Model, Nothing, Ours, Replaced, Session, Settings, Word, Words};

const JSON_LINES: Takes = Word(&["stream-json"]);

/// Every option that passes, and whether it may come more than once.
const OPTIONS: &[(&str, Takes, bool)] = &[
    ("--output-format", JSON_LINES, false),
    ("--input-format", JSON_LINES, false),
    ("--verbose", Nothing, false),
    ("--thinking", Word(&["adaptive"]), false),
    // The engine sends it twice, once in each form.
    ("--thinking-display", Word(&["summarized"]), true),
    ("--effort", Word(table::EFFORTS), false),
    ("--model", Model, false),
    ("--permission-prompt-tool", Word(&["stdio"]), false),
    ("--tools", Word(&["default"]), false),
    (
        "--setting-sources",
        Words(&["user", "project", "local"]),
        false,
    ),
    ("--permission-mode", Word(table::MODES), false),
    // The jail confines the bot, not the provider's own questions.
    ("--allow-dangerously-skip-permissions", Nothing, false),
    ("--include-partial-messages", Nothing, false),
    ("--no-session-persistence", Nothing, false),
    ("--add-dir", Folder, true),
    ("--session-id", Session, false),
    ("--resume", Session, false),
    ("--settings", Settings, false),
    ("--strict-mcp-config", Ours, true),
    ("--mcp-config", Replaced, true),
    ("--allowedTools", Replaced, true),
];

/// Returns the arguments the provider starts with in place of the engine's.
pub fn provider(args: &[String], own: &Own) -> Result<Vec<String>, Refusal> {
    if matches!(args, [only] if only == "--version") {
        return Ok(args.to_vec());
    }
    let mut out = Vec::with_capacity(args.len() + 5);
    let mut settings = Map::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut rest = args.iter().enumerate().peekable();
    while let Some((at, arg)) = rest.next() {
        let refuse = |rule| Refusal { at, rule };
        if arg == "-p" || arg == "--print" {
            return Err(refuse(Rule::PrintMode));
        }
        if !arg.starts_with('-') || arg == "--" {
            return Err(refuse(Rule::NoOption));
        }
        let (name, attached) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        let Some((name, takes, many)) = OPTIONS.iter().find(|(known, ..)| *known == name) else {
            return Err(refuse(Rule::Unknown(Name::of_option(name))));
        };
        if seen.contains(name) && !many {
            return Err(refuse(Rule::Twice(name)));
        }
        seen.push(name);
        if let Nothing | Ours = takes {
            if attached.is_some() {
                return Err(refuse(Rule::WrongValue(name)));
            }
            if let Nothing = takes {
                out.push(arg.clone());
            }
            continue;
        }
        // A value that starts with `-` counts only when attached: which of two options a bare
        // one belongs to is the provider's to say.
        let mut bare = || rest.next_if(|(_, next)| !next.starts_with('-'));
        let value = match attached {
            Some(value) => value,
            None => bare().ok_or(refuse(Rule::NoValue(name)))?.1,
        };
        match takes {
            Replaced => {
                while bare().is_some() {}
                continue;
            }
            Settings => {
                settings = start_settings(value).map_err(refuse)?;
                continue;
            }
            _ if takes.takes(value) => {}
            _ => return Err(refuse(Rule::WrongValue(name))),
        }
        out.push(arg.clone());
        if attached.is_none() {
            out.push(value.to_owned());
        }
    }
    for needed in ["--input-format", "--output-format"] {
        if !seen.contains(&needed) {
            return Err(Refusal {
                at: args.len(),
                rule: Rule::NotJsonLines(needed),
            });
        }
    }
    settings.extend(own.settings.clone());
    add_own(&mut out, settings, &own.servers).map_err(|rule| Refusal {
        at: args.len(),
        rule,
    })?;
    Ok(out)
}

impl Takes {
    fn takes(&self, value: &str) -> bool {
        match self {
            Word(words) => words.contains(&value),
            Words(words) => value.split(',').all(|word| words.contains(&word)),
            Session => {
                let groups: Vec<&str> = value.split('-').collect();
                groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
                    && value.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
            }
            Model => (1..=256).contains(&value.len()),
            Folder => value.starts_with('/') && value.len() <= 4096,
            Nothing | Settings | Ours | Replaced => false,
        }
    }
}

/// The engine's settings, when each is one the table names.
fn start_settings(text: &str) -> Result<Map<String, Value>, Rule> {
    let judged = |path, rule| Rule::Settings(path, rule);
    if text.len() > table::CONTROL {
        return Err(judged(Vec::new(), input::Rule::TooLarge));
    }
    let value = reader::read(text.as_bytes()).map_err(|rule| judged(Vec::new(), rule))?;
    let nothing_dropped = Dropped::default();
    let mut writer = Writer::new(&nothing_dropped);
    if let Err(rule) = writer.write(&table::START_SETTINGS, &value) {
        return Err(judged(writer.path, rule));
    }
    match value {
        Value::Object(settings) => Ok(settings),
        _ => Err(judged(Vec::new(), input::Rule::WrongValue)),
    }
}

/// Adds what the launcher gives. Each value is attached or starts with `{`, so none is read as
/// an option, and no variadic option takes another's.
fn add_own(
    out: &mut Vec<String>,
    settings: Map<String, Value>,
    servers: &Map<String, Value>,
) -> Result<(), Rule> {
    if !settings.is_empty() {
        out.push("--settings".to_owned());
        out.push(Value::Object(settings).to_string());
    }
    out.push("--strict-mcp-config".to_owned());
    if servers.is_empty() {
        return Ok(());
    }
    // The name goes into a list of tool patterns, where a comma or `*` would add another.
    let plain = |name: &String| {
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !servers.keys().all(plain) {
        return Err(Rule::OwnServerName);
    }
    let tools: Vec<String> = servers
        .keys()
        .map(|name| format!("mcp__{name}__*"))
        .collect();
    out.push(format!("--mcp-config={}", json!({ "mcpServers": servers })));
    out.push(format!("--allowedTools={}", tools.join(",")));
    Ok(())
}

/// Why the provider does not start. It holds no argument, only an option's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The argument's place in the engine's list, from 0; its length for what the list lacks.
    pub at: usize,
    pub rule: Rule,
}

/// The rule an argument broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// `-p`: the standard input would be plain text, which no filter judges.
    PrintMode,
    /// Neither an option nor the value of one.
    NoOption,
    /// An option the list lacks. Its name, without the leading dashes, is given only when it is
    /// at most 40 lowercase letters and dashes.
    Unknown(Name),
    Twice(&'static str),
    NoValue(&'static str),
    WrongValue(&'static str),
    /// `--settings`: where in them, and the rule broken there.
    Settings(Vec<&'static str>, input::Rule),
    /// The option that makes the standard input or output JSON lines is missing.
    NotJsonLines(&'static str),
    /// One of our own servers has a name that is not 1 to 64 letters, digits, `-` or `_`.
    OwnServerName,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.at;
        match &self.rule {
            Rule::PrintMode => write!(f, "argument {at}: the provider's print mode takes plain text, which cannot be filtered"),
            Rule::NoOption => write!(f, "argument {at} is neither an option nor an option's value"),
            Rule::Unknown(name) => write!(f, "argument {at}: unknown option {name}"),
            Rule::Twice(name) => write!(f, "argument {at}: a second {name}"),
            Rule::NoValue(name) => write!(f, "argument {at}: {name} has no value"),
            Rule::WrongValue(name) => write!(f, "argument {at}: not a value {name} takes"),
            Rule::Settings(path, rule) if path.is_empty() => write!(f, "argument {at}: --settings: {rule}"),
            Rule::Settings(path, rule) => write!(f, "argument {at}: --settings, {}: {rule}", path.join(".")),
            Rule::NotJsonLines(name) => write!(f, "the arguments lack {name} stream-json"),
            Rule::OwnServerName => f.write_str("the name of one of the launcher's own tool servers is not 1 to 64 letters, digits, `-` or `_`"),
        }
    }
}

impl std::error::Error for Refusal {}

#[cfg(test)]
mod tests;
