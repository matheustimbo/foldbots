//! The owner's git config, read before the bot starts: which values the owner is told about,
//! and the work-tree files to make read-only to the bot.
//!
//! The launcher runs `git config -z --show-origin --list --includes` in the owner's project and
//! reads each setting `keys` names. Each value ends one of two ways (`inert`):
//! - quiet: the launcher proves it runs nothing from the project. Only a short list of strict
//!   forms counts as proof: an inert program from a short list, alone or with the option words
//!   it takes, or a path that ends outside the project through no link in it;
//! - reported: everything else. The report lists it by key and origin, never by value, which
//!   may hold a secret, with a reason from a closed set: `runs a project file`, `runs a shell
//!   line`, `program not on the inert list`, `could not be read`.
//!
//! On top, as a best effort for every value, the paths it may name are protected (`shell` finds
//! them): each word that is not an option is a path from the project root, where git runs it,
//! whether or not it exists, so a bare word protects a file of that name at the root and a word
//! naming a folder protects the folder: `PATH=./bin:$PATH tool` protects `bin` and a root file
//! `tool`. This over-protects: an alias `!prettier --check src` keeps the bot from writing `src`.
//! A path that does not exist yet is protected at its first missing part, which the bot then
//! cannot make. A reported value may run project files that are not protected: what a program
//! goes on to run (a hook that runs `npm run lint` runs what `package.json` says) is not followed.
//!
//! A hooks folder inside the project is reported, whatever it holds; its folder, its hook files,
//! walked like any path, and what they source or run are protected (`hooks`).
//!
//! The filter takes UTF-8 paths. A path whose name is not UTF-8 is protected at the folder above
//! that name, and the value is reported.
//!
//! The list is a snapshot taken before the bot starts. The launcher reads the config again when
//! the run ends and reports as changed each path it names now and did not, and each value it
//! reports now and did not report with the same bytes.

mod derive;
mod hooks;
mod inert;
mod keys;
mod shell;
mod walk;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;

use serde::Serialize;

use crate::owner::{Error, Git, error};
pub use derive::{is_bool, pathname};
pub use inert::{Reason, is_program_name};
pub use keys::Kind;

/// The version of `protected.json`'s shape. 2: no values, `changed`. 3: `changed_unresolved`.
/// 4: `reported` and `changed_reported` in place of `unresolved` and `changed_unresolved`:
/// every value the launcher cannot prove inert, with a reason from a closed set.
pub const FORMAT: u32 = 4;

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

/// A value the owner should be told about, by key and origin only: never the value, which may
/// hold a secret.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Reported {
    pub key: String,
    pub origin: String,
    pub reason: Reason,
}

/// One value read, in memory only: its bytes as a digest, and why it is reported, if it is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Judged {
    key: String,
    origin: String,
    digest: u64,
    reason: Option<Reason>,
}

/// One line of `git config -z --show-origin --list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As git prints it: `file:<path>`, `command line:` and so on.
    pub origin: String,
    pub key: String,
    pub value: Option<String>,
}

/// What the owner's config makes the launcher protect, and what it reports.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub protected: Vec<Protected>,
    pub reported: Vec<Reported>,
    judged: Vec<Judged>,
}

impl Report {
    /// `protected.json`: this report, and after a run, the paths and the reported values found
    /// since. A value counts as changed when its key and origin are new, when it was quiet
    /// before, or when its bytes changed.
    pub fn json(&self, after: Option<&Result<Report, Error>>) -> Result<String, Error> {
        let before: BTreeSet<&str> = self.protected.iter().map(|p| p.path.as_str()).collect();
        let was_reported = |j: &Judged| {
            self.judged.iter().any(|b| {
                b.reason.is_some() && (&b.key, &b.origin, b.digest) == (&j.key, &j.origin, j.digest)
            })
        };
        let (changed, changed_reported) = match after {
            Some(Ok(after)) => (
                Some(
                    after
                        .protected
                        .iter()
                        .filter(|p| !before.contains(p.path.as_str()))
                        .collect(),
                ),
                Some(reported(after.judged.iter().filter(|j| !was_reported(j)))),
            ),
            _ => (None, None),
        };
        let json = Json {
            format: FORMAT,
            protected: &self.protected,
            reported: &self.reported,
            changed,
            changed_reported,
            changed_unknown: match after {
                Some(Err(e)) => Some(&e.0),
                _ => None,
            },
        };
        serde_json::to_string(&json).map_err(|e| error!("the report: {e}"))
    }
}

/// The reported values among `judged`, once each by key, origin and reason.
fn reported<'a>(judged: impl Iterator<Item = &'a Judged>) -> Vec<Reported> {
    let set: BTreeSet<Reported> = judged
        .filter_map(|j| {
            j.reason.map(|reason| Reported {
                key: j.key.clone(),
                origin: j.origin.clone(),
                reason,
            })
        })
        .collect();
    set.into_iter().collect()
}

#[derive(Serialize)]
struct Json<'a> {
    format: u32,
    protected: &'a [Protected],
    reported: &'a [Reported],
    /// Paths the config names after the run and did not before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<Vec<&'a Protected>>,
    /// Values reported after the run that were not before it: new, quiet before, or changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_reported: Option<Vec<Reported>>,
    /// Why the config could not be read after the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_unknown: Option<&'a String>,
}

/// How deep included files are read: git's own limit, 10 (measured, `exp/git-facts.out`).
const INCLUDE_DEPTH: usize = 10;

/// Everything to protect in `project`: the engine's files, then what the owner's config names;
/// and every value of it the launcher reports. `inert`: the owner's own inert programs.
pub fn find(
    git: &Git,
    project: &Path,
    engine: &[String],
    inert: &[String],
) -> Result<Report, Error> {
    let mut deriver = derive::Deriver::new(project, &git.home, inert)?;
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
        reported: reported(deriver.judged.iter()),
        judged: deriver.judged,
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
