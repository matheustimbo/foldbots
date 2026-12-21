//! The owner's git config, read before the bot starts: what the owner's git runs in the
//! project, listed for the owner, and the work-tree files to make read-only to the bot.
//!
//! The launcher runs `git config -z --show-origin --list --includes` in the owner's project,
//! and each include file again, ten deep, and reads each setting `keys` names. The guarantee is
//! only this: every value the owner's git config sets for a key in the table, other than an
//! empty one or a boolean where the key takes a boolean, and every hook file git would run, is
//! listed, by key and origin, or by hook name and folder kind (`configured` or `default`), never
//! by value or path, which may hold a secret.
//!
//! Each entry carries a grade, `info` or `warn` with a reason from a closed set (`grade`). The
//! grade is a hint for the app's display, not a proof: `info` says the value is one of a short
//! list of forms for its key's class, nothing more.
//!
//! On top, as a best effort for every value, the paths it may name are protected (`shell` finds
//! them): each word that is not an option is a path from the project root, where git runs it,
//! whether or not it exists, so a bare word protects a file of that name at the root and a word
//! naming a folder protects the folder: `PATH=./bin:$PATH tool` protects `bin` and a root file
//! `tool`. This over-protects: an alias `!prettier --check src` keeps the bot from writing `src`.
//! A path that does not exist yet is protected at its first missing part, which the bot then
//! cannot make. A value may run project files that are not protected: what a program goes on to
//! run (a hook that runs `npm run lint` runs what `package.json` says) is not followed.
//!
//! A hooks folder inside the project, its hook files, walked like any path, and what they source
//! or run are protected (`hooks`). Every hook file in the folder git uses, configured or the
//! git directory's own, is listed `warn`.
//!
//! The filter takes UTF-8 paths. A path whose name is not UTF-8 is protected at the folder above
//! that name, and the value is graded `warn`.
//!
//! The list is a snapshot taken before the bot starts. The launcher reads the config again when
//! the run ends and lists as changed each path it names now and did not, and each entry that is
//! new, whose bytes changed, or whose grade is worse.

mod derive;
mod grade;
mod hooks;
mod keys;
mod shell;
mod walk;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::owner::{Error, Git, error};
pub use derive::{is_bool, pathname};
pub use grade::{Level, Reason, is_program_name};
pub use keys::Kind;

/// The version of `protected.json`'s shape. 2: no values, `changed`. 3: `changed_unresolved`.
/// 4: `reported` and `changed_reported`. 5: `listed` and `changed_listed` in their place: every
/// value of a key in the table and every hook git would run, each with a `level`, `info` or
/// `warn`, and for `warn` a reason.
pub const FORMAT: u32 = 5;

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

/// What one listed entry is about: a config value by key and origin, never the value, which
/// may hold a secret; or a hook by name and the kind of folder it is in, never the folder's
/// path. A hooks entry with no `hook` stands for a configured folder that runs no hook.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(untagged)]
pub enum What {
    Config {
        key: String,
        origin: String,
    },
    Hook {
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<String>,
        folder: Folder,
    },
}

/// Where a hook is: the folder `core.hooksPath` names, or the git directory's `hooks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Folder {
    Configured,
    Default,
}

/// One entry of the list, once per key and origin (or hook and folder), with the most specific
/// grade among its values.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub what: What,
    #[serde(flatten)]
    pub level: Level,
}

/// One value or hook read, in memory only: its bytes as a digest, and its grade.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Judged {
    what: What,
    digest: u64,
    level: Level,
}

/// One line of `git config -z --show-origin --list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As git prints it: `file:<path>`, `command line:` and so on.
    pub origin: String,
    pub key: String,
    pub value: Option<String>,
}

/// What the owner's config makes the launcher protect, and what it lists.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub protected: Vec<Protected>,
    pub listed: Vec<Listed>,
    judged: Vec<Judged>,
}

impl Report {
    /// The entries graded `warn`.
    pub fn warnings(&self) -> usize {
        self.listed
            .iter()
            .filter(|l| matches!(l.level, Level::Warn { .. }))
            .count()
    }

    /// `protected.json`: this report, and after a run, the paths and the listed entries found
    /// since. An entry counts as changed when it is new, when its bytes changed, or when its
    /// grade is worse than at the start.
    pub fn json(&self, after: Option<&Result<Report, Error>>) -> Result<String, Error> {
        let before: BTreeSet<&str> = self.protected.iter().map(|p| p.path.as_str()).collect();
        let was = |j: &Judged| {
            self.judged
                .iter()
                .any(|b| b.what == j.what && b.digest == j.digest && b.level >= j.level)
        };
        let (changed, changed_listed) = match after {
            Some(Ok(after)) => (
                Some(
                    after
                        .protected
                        .iter()
                        .filter(|p| !before.contains(p.path.as_str()))
                        .collect(),
                ),
                Some(listed(after.judged.iter().filter(|j| !was(j)))),
            ),
            _ => (None, None),
        };
        let json = Json {
            format: FORMAT,
            protected: &self.protected,
            listed: &self.listed,
            changed,
            changed_listed,
            changed_unknown: match after {
                Some(Err(e)) => Some(&e.0),
                _ => None,
            },
        };
        serde_json::to_string(&json).map_err(|e| error!("the report: {e}"))
    }
}

/// The entries among `judged`, once each, with the most specific grade.
fn listed<'a>(judged: impl Iterator<Item = &'a Judged>) -> Vec<Listed> {
    let mut by: BTreeMap<&What, Level> = BTreeMap::new();
    for j in judged {
        let level = by.entry(&j.what).or_insert(j.level);
        *level = (*level).max(j.level);
    }
    by.into_iter()
        .map(|(what, level)| Listed {
            what: what.clone(),
            level,
        })
        .collect()
}

#[derive(Serialize)]
struct Json<'a> {
    format: u32,
    protected: &'a [Protected],
    listed: &'a [Listed],
    /// Paths the config names after the run and did not before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<Vec<&'a Protected>>,
    /// Entries after the run that were not before it: new, other bytes, or a worse grade.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_listed: Option<Vec<Listed>>,
    /// Why the config could not be read after the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_unknown: Option<&'a String>,
}

/// How deep included files are read: git's own limit, 10 (measured, `exp/git-facts.out`).
const INCLUDE_DEPTH: usize = 10;

/// What a caller gives [`find`] besides the owner's git and project.
pub struct Ask<'a> {
    /// The engine's own project files, protected whatever the config says.
    pub engine: &'a [String],
    /// The owner's own pagers and editors, graded `info` by name.
    pub inert: &'a [String],
    /// The folders the bot writes, as they resolve: a path at or below one is `warn`.
    pub bot: &'a [PathBuf],
}

/// Everything to protect in `project`, the engine's files, then what the owner's config names,
/// and the list: every value of a key in the table, once per key and origin, and every hook git
/// would run, each graded.
pub fn find(git: &Git, project: &Path, ask: &Ask) -> Result<Report, Error> {
    let builtins = builtins(git, project)?;
    let mut deriver = derive::Deriver::new(project, &git.home, ask.inert, ask.bot, &builtins)?;
    for path in ask.engine {
        deriver.engine(path)?;
    }
    let mut pending = vec![(None, 0)];
    let mut read = BTreeSet::new();
    // The files entries came from, as they resolve: an include git read already, listed under
    // git's own spelling of its path, is not read again under another.
    let mut origins = BTreeSet::new();
    let mut hooks_paths = Vec::new();
    let mut active_hooks_path = None;
    while let Some((file, depth)) = pending.pop() {
        if let Some(file) = &file
            && origins.contains(file)
        {
            continue;
        }
        let entries = list(git, project, file.as_ref())?;
        for entry in &entries {
            if let Some(origin) = origin_file(project, &entry.origin) {
                origins.insert(origin);
            }
            if let (Some(found), Some(value)) = (keys::kind(&entry.key), &entry.value)
                && found.kind == Kind::Hooks
            {
                hooks_paths.push(value.clone());
                if file.is_none() {
                    active_hooks_path = Some(value.clone());
                }
            }
            deriver.entry(entry)?;
            for target in deriver.take_includes() {
                let target = target.canonicalize().unwrap_or(target);
                if depth < INCLUDE_DEPTH && target.is_file() && read.insert(target.clone()) {
                    pending.push((Some(target), depth + 1));
                }
            }
        }
    }
    deriver.hooks(
        &hooks_paths,
        active_hooks_path.as_deref(),
        default_hooks(git, project)?,
    );
    Ok(Report {
        protected: deriver.protected.into_iter().collect(),
        listed: listed(deriver.judged.iter()),
        judged: deriver.judged,
    })
}

/// The file an origin names, as it resolves: git prints it relative to the project.
fn origin_file(project: &Path, origin: &str) -> Option<PathBuf> {
    let file = origin.strip_prefix("file:")?;
    project.join(file).canonicalize().ok()
}

/// The installed git's builtins, `git --list-cmds=builtins`: an alias that runs one of them
/// with value-less flags is graded `info`.
fn builtins(git: &Git, project: &Path) -> Result<BTreeSet<String>, Error> {
    let text = git.text(project, &["--list-cmds=builtins"])?;
    Ok(text.lines().map(str::to_owned).collect())
}

/// The hooks folder git uses when `core.hooksPath` is not set: `hooks` in the common git
/// directory (a linked worktree runs the main one's, measured in `round7/exp/git-facts.out`).
/// None for a project without `.git`.
fn default_hooks(git: &Git, project: &Path) -> Result<Option<PathBuf>, Error> {
    if std::fs::symlink_metadata(project.join(".git")).is_err() {
        return Ok(None);
    }
    let common = git.text(
        project,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    Ok(Some(
        PathBuf::from(common.trim_end_matches('\n')).join("hooks"),
    ))
}

/// The distinct paths of `protected`, as the filter takes them.
pub fn paths(protected: &[Protected]) -> Vec<String> {
    let set: BTreeSet<&str> = protected.iter().map(|p| p.path.as_str()).collect();
    set.into_iter().map(str::to_owned).collect()
}

/// The owner's config as git reads it in `project`, or one included file of it.
fn list(git: &Git, project: &Path, file: Option<&PathBuf>) -> Result<Vec<Entry>, Error> {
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
pub(crate) mod tests;
