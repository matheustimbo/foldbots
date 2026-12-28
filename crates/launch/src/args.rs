//! The closed rule on the provider's arguments.
//!
//! An argument can carry what the standard input can: a tool server with its credential, an
//! environment, a plugin's code. [`provider`] takes the engine's arguments and gives back a
//! [`Start`], or a [`Refusal`]. Pure: it starts and reads nothing.
//!
//! The launcher calls it twice with the same arguments: its host half, for the provider's command
//! line, before anything starts, and its inner half, for the filter, which knows what was dropped.
//!
//! - Two forms start: exactly `--version`, or JSON lines in and out. `-p`, which reads its
//!   standard input as plain text and so passes by [`crate::input`], is refused.
//! - An option that is not in the list here is refused, and so is any argument that is neither
//!   an option nor the value of one. The list holds what recorded sessions show, and what the
//!   engine's code sends when it resumes a session whose last turn was stopped.
//! - The engine's `--mcp-config` and `--allowedTools` are dropped. Our own tool servers go in
//!   their place, with `--strict-mcp-config`, so the provider takes servers from nowhere else,
//!   and leave to call their tools without asking. A bot with no wall ([`crate::open`]) has one of
//!   ours, without that option, and takes those its owner configured too.
//! - The credentials in a dropped `--mcp-config` are remembered as those of a server list are
//!   (`input/dropped.rs`): no other argument may hold one, before it or after it, and the
//!   [`Start`]'s filter knows them. That holds for JSON written in the argument itself. A value
//!   that is a file's path is dropped without reading the file, so what the file holds is
//!   **not** remembered. One that is no JSON and has a `{` or a `[` is no path, and refuses. So
//!   does one over 1 MiB.
//! - `--settings` may hold only the settings of the table of [`crate::input`], and ours go over
//!   them, each whole: an `env` of ours replaces all of the engine's.
//! - The options that pass keep the form and the order they came in. No value has a control
//!   character.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::input::dropped::Dropped;
use crate::input::shape::Writer;
use crate::input::{self, Filter, Name, json as reader, table};

/// What the launcher gives every bot's provider.
#[derive(Default, Serialize, Deserialize)]
pub struct Own {
    /// Our tool servers by name, as `mcpServers` holds them. They go on a command line, which
    /// the bot and any user of the host can read: no credential belongs in one.
    pub servers: Map<String, Value>,
    /// Our settings, each in place of the engine's of the same name.
    pub settings: Map<String, Value>,
    /// The provider also takes the servers its owner configured: only with no wall ([`crate::open`]).
    #[serde(default)]
    pub others: bool,
}

/// What the launcher starts the provider with.
#[derive(Debug)]
pub struct Start {
    pub args: Vec<String>,
    /// The filter for this process's standard input.
    pub input: Filter,
}

/// What follows an option.
enum Takes {
    Nothing,
    Word(&'static [&'static str]),
    /// Some of these, with commas between, or nothing for none.
    Words(&'static [&'static str]),
    /// `default` for all the provider's own tools, or some of [`READING`], with commas between.
    Tools,
    /// The UUID of a session or of a message.
    Id,
    /// A model's id: 1 to 256 ASCII letters, digits and `-._:/@[]`, a letter or a digit first,
    /// and no `//`, so it is no option, path or address. An owner's own model may be named with a
    /// `/` or an `@`, as some hosts do.
    Model,
    /// An absolute path.
    Folder,
    Settings,
    /// Nothing, and the launcher gives the option itself.
    Ours,
    /// One value attached, or one or more that follow. All are dropped: the launcher gives its
    /// own.
    Replaced,
}

use Takes::{Folder, Id, Model, Nothing, Ours, Replaced, Settings, Tools, Word, Words};

/// The provider's tools an engine names one by one: those of a session that only reads.
const READING: &[&str] = &["Read", "Glob", "Grep"];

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
    ("--tools", Tools, false),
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
    ("--session-id", Id, false),
    ("--resume", Id, false),
    // The last message kept of a session whose last turn was stopped.
    ("--resume-session-at", Id, false),
    ("--settings", Settings, false),
    ("--strict-mcp-config", Ours, true),
    (SERVERS, Replaced, true),
    ("--allowedTools", Replaced, true),
];

const SERVERS: &str = "--mcp-config";

/// Options of the provider that are refused on purpose. A refusal always names one of these: it
/// says our word, whatever else the engine sent.
const REFUSED: &[&str] = &[
    "--agent",
    "--agents",
    "--append-system-prompt",
    "--append-system-prompt-file",
    "--betas",
    "--channels",
    "--chrome",
    "--continue",
    "--dangerously-skip-permissions",
    "--debug",
    "--debug-file",
    "--debug-to-stderr",
    "--disallowedTools",
    "--fallback-model",
    "--fork-session",
    "--include-hook-events",
    "--json-schema",
    "--managed-settings",
    "--max-budget-usd",
    "--max-thinking-tokens",
    "--max-turns",
    "--no-chrome",
    "--permission-prompts",
    "--plugin-dir",
    "--plugin-dir-no-mcp",
    "--project-config-root",
    "--resume-drops-turn",
    "--session-mirror",
    "--system-prompt",
    "--system-prompt-file",
    "--task-budget",
];

/// Returns what the provider starts with in place of the engine's arguments.
pub fn provider(args: &[String], own: &Own) -> Result<Start, Refusal> {
    if matches!(args, [only] if only == "--version") {
        return Ok(Start {
            args: args.to_vec(),
            input: Filter::version(),
        });
    }
    // Before any argument is judged: a credential may come back in one that is before its list.
    let dropped = servers(args)?;
    let mut out = Vec::with_capacity(args.len() + 5);
    let mut settings = Map::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut rest = args.iter().enumerate().peekable();
    while let Some((at, arg)) = rest.next() {
        let refuse = |rule| Refusal { at, rule };
        // `-pfoo` is `-p` with what follows it.
        if arg.starts_with("-p") || arg == "--print" || arg.starts_with("--print=") {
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
            let known = REFUSED.iter().find(|known| **known == name);
            return Err(refuse(Rule::Unknown(match known {
                Some(known) => Name::known(known.trim_start_matches('-')),
                None => Name::of_option(name, &dropped),
            })));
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
                while attached.is_none() && bare().is_some() {}
                continue;
            }
            Settings => {
                settings = start_settings(value, &dropped)
                    .map_err(|(path, rule)| refuse(Rule::Inside(name, path, rule)))?;
                continue;
            }
            _ if takes.takes(value) && !value.bytes().any(|b| b.is_ascii_control()) => {}
            _ => return Err(refuse(Rule::WrongValue(name))),
        }
        dropped
            .check(value)
            .map_err(|rule| refuse(Rule::Inside(name, Vec::new(), rule)))?;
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
    add_own(&mut out, settings, own).map_err(|rule| Refusal {
        at: args.len(),
        rule,
    })?;
    Ok(Start {
        args: out,
        input: Filter::after(dropped),
    })
}

/// The credentials in every server list the arguments hold as JSON.
fn servers(args: &[String]) -> Result<Dropped, Refusal> {
    let mut dropped = Dropped::default();
    let mut follows = false;
    for (at, arg) in args.iter().enumerate() {
        let value = match arg.split_once('=') {
            Some((SERVERS, value)) => {
                follows = false;
                value
            }
            _ if arg.starts_with('-') => {
                follows = arg == SERVERS;
                continue;
            }
            _ if follows => arg,
            _ => continue,
        };
        let learned = if value.len() > table::CONTROL {
            Err(input::Rule::TooLarge)
        } else {
            match reader::read(value.as_bytes()) {
                Ok(config) => dropped.remember_config(&config),
                // No path: a credential in it could come back unseen.
                Err(rule) if value.contains(['{', '[']) => Err(rule),
                Err(_) => Ok(()),
            }
        };
        learned.map_err(|rule| Refusal {
            at,
            rule: Rule::Inside(SERVERS, Vec::new(), rule),
        })?;
    }
    Ok(dropped)
}

impl Takes {
    fn takes(&self, value: &str) -> bool {
        match self {
            Word(words) => words.contains(&value),
            Words(words) => value.is_empty() || value.split(',').all(|word| words.contains(&word)),
            Tools => value == "default" || value.split(',').all(|word| READING.contains(&word)),
            Id => {
                let groups: Vec<&str> = value.split('-').collect();
                groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
                    && value.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
            }
            Model => {
                (1..=256).contains(&value.len())
                    && value.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && !value.contains("//")
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._:/@[]".contains(&b))
            }
            Folder => value.starts_with('/') && value.len() <= 4096,
            Nothing | Settings | Ours | Replaced => false,
        }
    }
}

/// What the table passes of the engine's settings, or where in them which rule is broken.
fn start_settings(
    text: &str,
    dropped: &Dropped,
) -> Result<Map<String, Value>, (Vec<&'static str>, input::Rule)> {
    let whole = |rule| (Vec::new(), rule);
    if text.len() > table::CONTROL {
        return Err(whole(input::Rule::TooLarge));
    }
    let value = reader::read(text.as_bytes()).map_err(whole)?;
    let mut writer = Writer::new(dropped);
    if let Err(rule) = writer.write(&table::START_SETTINGS, &value) {
        return Err((writer.path, rule));
    }
    serde_json::from_slice(&writer.out).map_err(|_| whole(input::Rule::NotWritten))
}

/// Adds what the launcher gives. Each value is attached or starts with `{`, so none is read as
/// an option, and each option is followed by another or by the end, so none takes another's.
fn add_own(out: &mut Vec<String>, settings: Map<String, Value>, own: &Own) -> Result<(), Rule> {
    let servers = &own.servers;
    if !settings.is_empty() {
        out.push("--settings".to_owned());
        out.push(Value::Object(settings).to_string());
    }
    if !own.others {
        out.push("--strict-mcp-config".to_owned());
    }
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
    out.push(SERVERS.to_owned());
    out.push(json!({ "mcpServers": servers }).to_string());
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
    /// one we refuse on purpose, or at most 40 lowercase letters and dashes.
    Unknown(Name),
    Twice(&'static str),
    NoValue(&'static str),
    WrongValue(&'static str),
    /// The value of this option breaks a rule of the input's: where in it, and which.
    Inside(&'static str, Vec<&'static str>, input::Rule),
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
            Rule::Inside(name, path, rule) if path.is_empty() => write!(f, "argument {at}: {name}: {rule}"),
            Rule::Inside(name, path, rule) => write!(f, "argument {at}: {name}, {}: {rule}", path.join(".")),
            Rule::NotJsonLines(name) => write!(f, "the arguments lack {name} stream-json"),
            Rule::OwnServerName => f.write_str("the name of one of the launcher's own tool servers is not 1 to 64 letters, digits, `-` or `_`"),
        }
    }
}

impl std::error::Error for Refusal {}

#[cfg(test)]
mod tests;
