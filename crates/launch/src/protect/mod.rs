//! The work-tree files the owner's git config makes git run or read as code, found before the
//! bot starts, so the filter makes them read-only to the bot.
//!
//! This is best effort. The launcher runs `git config -z --show-origin --list --includes` in
//! the owner's project and reads each setting `keys` names, and each value ends one of three
//! ways:
//! - protected: every path it names inside the project, with every symlink met on the way;
//! - outside: it names nothing inside the project;
//! - unresolved: what it names is not known before it runs (a variable, a glob, a nested
//!   shell). The report lists it by key and origin, never by value, which may hold a secret.
//!
//! A command line resolves only when every part of it is a form `shell` and `shell::classify` list,
//! and is unresolved otherwise: the reader refuses what it does not model. In a line that resolves,
//! each word that is not an option, a placeholder or a URL is a path relative to the project root,
//! where git runs it, whether or not the path exists. So a bare word protects a file of that name
//! at the root, and a word naming a folder protects the folder: `PATH=./bin:$PATH tool` protects
//! `bin` and a root file `tool`. This over-protects: an alias `!prettier --check src` keeps the bot from
//! writing `src` and a root file `prettier`, and the report names each. A path that does not exist
//! yet is protected at its first missing part, which the bot then cannot make.
//!
//! The hooks folder's hook files are walked like any path and read for what they source or run
//! (`hooks`). What a command goes on to run is not followed further: a hook that runs `npm run
//! lint` runs what `package.json` says, and `package.json` stays writable; `npm` itself, like
//! every build tool and interpreter that takes code, leaves the value unresolved.
//!
//! The filter takes UTF-8 paths. A path whose name is not UTF-8 is protected at the folder
//! above that name, and the value is unresolved.
//!
//! The list is a snapshot taken before the bot starts. The bot can write files the snapshot
//! did not name, and a later read of the config may name more; the launcher reads it again
//! when the run ends and reports what is new as changed while the bot could write it.

mod derive;
mod hooks;
mod keys;
mod shell;
mod walk;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;

use serde::Serialize;

use crate::owner::{Error, Git, error};
pub use derive::{is_bool, pathname};
pub use keys::Kind;

/// The version of `protected.json`'s shape. 2: unresolved values, no values, `changed`. 3:
/// `changed_unresolved`.
pub const FORMAT: u32 = 3;

/// One protected path, relative to the project root, and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Protected {
    pub path: String,
    #[serde(flatten)]
    pub why: Why,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Why {
    /// The caller named it: an engine's own project file.
    Engine,
    /// The owner's git config names it, by this key, in this file.
    Config { key: String, origin: String },
}

/// A value whose paths are not known before it runs, by key and origin only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Unresolved {
    pub key: String,
    pub origin: String,
    pub reason: String,
}

/// One line of `git config -z --show-origin --list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As git prints it: `file:<path>`, `command line:` and so on.
    pub origin: String,
    pub key: String,
    pub value: Option<String>,
}

/// What the owner's config makes the launcher protect.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub protected: Vec<Protected>,
    pub unresolved: Vec<Unresolved>,
}

impl Report {
    /// `protected.json`: this report, and after a run, the paths and the unresolved values
    /// found since.
    pub fn json(&self, after: Option<&Result<Report, Error>>) -> Result<String, Error> {
        let before: BTreeSet<&str> = self.protected.iter().map(|p| p.path.as_str()).collect();
        let (changed, changed_unresolved) = match after {
            Some(Ok(after)) => (
                Some(
                    after
                        .protected
                        .iter()
                        .filter(|p| !before.contains(p.path.as_str()))
                        .collect(),
                ),
                Some(
                    after
                        .unresolved
                        .iter()
                        .filter(|u| !self.unresolved.contains(u))
                        .collect(),
                ),
            ),
            _ => (None, None),
        };
        let json = Json {
            format: FORMAT,
            protected: &self.protected,
            unresolved: &self.unresolved,
            changed,
            changed_unresolved,
            changed_unknown: match after {
                Some(Err(e)) => Some(&e.0),
                _ => None,
            },
        };
        serde_json::to_string(&json).map_err(|e| error!("the report: {e}"))
    }
}

#[derive(Serialize)]
struct Json<'a> {
    format: u32,
    protected: &'a [Protected],
    unresolved: &'a [Unresolved],
    /// Paths the config names after the run and did not before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<Vec<&'a Protected>>,
    /// Values unresolved after the run that were not before it: new, or changed so the
    /// launcher no longer follows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_unresolved: Option<Vec<&'a Unresolved>>,
    /// Why the config could not be read after the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_unknown: Option<&'a String>,
}

/// How deep included files are read: git's own limit, 10 (measured, `exp/git-facts.out`).
const INCLUDE_DEPTH: usize = 10;

/// Everything to protect in `project`: the engine's files, then what the owner's config names.
pub fn find(git: &Git, project: &Path, engine: &[String]) -> Result<Report, Error> {
    let mut deriver = derive::Deriver::new(project, &git.home)?;
    for path in engine {
        deriver.engine(path)?;
    }
    let mut pending = vec![(None, 0)];
    let mut read = BTreeSet::new();
    while let Some((file, depth)) = pending.pop() {
        for entry in list(git, project, file.as_ref())? {
            deriver.entry(&entry)?;
            for target in deriver.take_includes() {
                if depth < INCLUDE_DEPTH && target.is_file() && read.insert(target.clone()) {
                    pending.push((Some(target), depth + 1));
                }
            }
        }
    }
    Ok(Report {
        protected: deriver.protected.into_iter().collect(),
        unresolved: deriver.unresolved.into_iter().collect(),
    })
}

/// The distinct paths of `protected`, as the filter takes them.
pub fn paths(protected: &[Protected]) -> Vec<String> {
    let set: BTreeSet<&str> = protected.iter().map(|p| p.path.as_str()).collect();
    set.into_iter().map(str::to_owned).collect()
}

/// The owner's config as git reads it in `project`, or one included file of it.
fn list(git: &Git, project: &Path, file: Option<&std::path::PathBuf>) -> Result<Vec<Entry>, Error> {
    let mut args = vec![OsStr::new("config"), OsStr::new("-z")];
    if let Some(file) = file {
        args.extend([OsStr::new("--file"), file.as_os_str()]);
    }
    args.extend(["--show-origin", "--includes", "--list"].map(OsStr::new));
    let out = git.run(project, &args)?;
    // git-config(1) gives 1 as the status of "nothing found", and git 2.56.1 lists an empty
    // config with 0. Any other end, or a 1 with anything printed, is a config git could not
    // read, whose settings would go unread.
    let nothing = out.status.code() == Some(1) && out.stdout.is_empty() && out.stderr.is_empty();
    if nothing {
        return Ok(Vec::new());
    }
    if !out.status.success() {
        return Err(error!(
            "git config in {} failed ({}): {}",
            project.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut entries = parse(&out.stdout)?;
    // The launcher's own settings, from `owner::NOTHING_RUNS`.
    entries.retain(|entry| entry.origin != "command line:");
    Ok(entries)
}

/// Reads `git config -z --show-origin --list`: an origin, a NUL, the key, a newline, the value,
/// a NUL; a key with no value has no newline.
pub fn parse(output: &[u8]) -> Result<Vec<Entry>, Error> {
    let text = std::str::from_utf8(output)
        .map_err(|_| error!("the owner's git config holds text that is not UTF-8"))?;
    let mut fields = text.split('\0');
    let mut entries = Vec::new();
    while let Some(origin) = fields.next() {
        if origin.is_empty() {
            break;
        }
        let item = fields
            .next()
            .filter(|item| !item.is_empty())
            .ok_or_else(|| error!("git config printed an origin without a key"))?;
        let (key, value) = match item.split_once('\n') {
            Some((key, value)) => (key, Some(value.to_owned())),
            None => (item, None),
        };
        entries.push(Entry {
            origin: origin.to_owned(),
            key: key.to_owned(),
            value,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests;
