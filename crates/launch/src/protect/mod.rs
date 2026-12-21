//! The work-tree files the owner's git config makes git run or read as config, found before the
//! bot starts, so the filter makes them read-only to the bot.
//!
//! The launcher runs `git config -z --show-origin --list --includes` in the owner's project and
//! keeps each setting `keys` names. A path setting counts when it resolves into the project; a
//! command counts by each word of it that names a file in the project. An included file is read
//! the same way even when its condition does not hold now. What a command goes on to run is not
//! followed: a hook that runs `npm run lint` runs what `package.json` says, and `package.json`
//! stays writable.

mod keys;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use gitfilter::policy::ProjectPath;
use serde::Serialize;

use crate::owner::{Error, Git, error};
pub use keys::Kind;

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
    /// The owner's git config names it.
    Config {
        key: String,
        value: String,
        origin: String,
    },
}

/// One line of `git config -z --show-origin --list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As git prints it: `file:<path>`, `command line:` and so on.
    pub origin: String,
    pub key: String,
    pub value: Option<String>,
}

/// How deep included files are read.
const INCLUDE_DEPTH: usize = 10;

/// Everything to protect in `project`: the engine's files, then what the owner's config names.
pub fn find(git: &Git, project: &Path, engine: &[String]) -> Result<Vec<Protected>, Error> {
    let mut found = BTreeSet::new();
    for path in engine {
        found.insert(Protected {
            path: checked(path)?,
            why: Why::Engine,
        });
    }
    let home = Some(git.home.clone());
    let mut pending = vec![(None, 0)];
    let mut read = BTreeSet::new();
    while let Some((file, depth)) = pending.pop() {
        let entries = list(git, project, file.as_deref())?;
        for entry in entries {
            let kind = keys::kind(&entry.key);
            let targets = targets(&entry, project, home.as_deref());
            if kind == Some(Kind::Include) && depth < INCLUDE_DEPTH {
                for target in &targets {
                    if target.is_file() && read.insert(target.clone()) {
                        pending.push((Some(target.clone()), depth + 1));
                    }
                }
            }
            for target in targets {
                for path in inside(project, &target) {
                    if path.is_empty() {
                        return Err(error!(
                            "the owner's git config ({} = {}, from {}) names the project folder itself, which the bot cannot be kept from writing",
                            entry.key,
                            entry.value.as_deref().unwrap_or_default(),
                            entry.origin
                        ));
                    }
                    found.insert(Protected {
                        path: checked(&path)?,
                        why: Why::Config {
                            key: entry.key.clone(),
                            value: entry.value.clone().unwrap_or_default(),
                            origin: entry.origin.clone(),
                        },
                    });
                }
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// The distinct paths of `protected`, as the filter takes them.
pub fn paths(protected: &[Protected]) -> Vec<String> {
    let set: BTreeSet<&str> = protected.iter().map(|p| p.path.as_str()).collect();
    set.into_iter().map(str::to_owned).collect()
}

fn checked(path: &str) -> Result<String, Error> {
    ProjectPath::parse(OsStr::new(path))
        .map(|_| path.to_owned())
        .ok_or_else(|| error!("{path:?} is not a plain path relative to the project"))
}

/// The owner's config as git reads it in `project`, or one included file of it.
fn list(git: &Git, project: &Path, file: Option<&Path>) -> Result<Vec<Entry>, Error> {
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

/// The absolute paths an entry's value leads to.
pub fn targets(entry: &Entry, project: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let Some(kind) = keys::kind(&entry.key) else {
        return Vec::new();
    };
    let value = entry.value.as_deref().unwrap_or("true");
    let at = |base: &Path, word: &str| -> Option<PathBuf> {
        let path = match word.strip_prefix("~/") {
            Some(rest) => home?.join(rest),
            None => base.join(word),
        };
        Some(path)
    };
    match kind {
        Kind::Path => at(project, value).into_iter().collect(),
        Kind::Include => {
            let base = entry
                .origin
                .strip_prefix("file:")
                .map(|file| project.join(file))
                .and_then(|file| file.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| project.to_path_buf());
            at(&base, value).into_iter().collect()
        }
        Kind::BangCommand => match value.strip_prefix('!') {
            Some(command) => words(command, project, home),
            None => Vec::new(),
        },
        Kind::CommandOrBool if is_bool(value) => Vec::new(),
        Kind::Command | Kind::CommandOrBool => words(value, project, home),
    }
}

fn is_bool(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    ["true", "false", "yes", "no", "on", "off", "1", "0", ""].contains(&value.as_str())
}

/// The words of a command line that name a file: an absolute or home path, a relative path with
/// a `/`, or a word that names a file at the project root. A word's text after its last `=`
/// counts too (`--config=tools/x`). A word that names an existing folder does not count: a
/// command runs a file, and what a program goes on to read from a folder is not followed.
fn words(command: &str, project: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let split = |c: char| c.is_whitespace() || ";&|()<>`$\"'".contains(c);
    let mut found = Vec::new();
    for word in command.split(split).filter(|w| !w.is_empty()) {
        let mut candidates = vec![word];
        if let Some((_, after)) = word.rsplit_once('=') {
            candidates.push(after);
        }
        for candidate in candidates {
            if candidate.is_empty() || candidate.starts_with('-') {
                continue;
            }
            let path = if let Some(rest) = candidate.strip_prefix("~/") {
                match home {
                    Some(home) => home.join(rest),
                    None => continue,
                }
            } else if candidate.contains('/')
                || std::fs::symlink_metadata(project.join(candidate)).is_ok()
            {
                project.join(candidate)
            } else {
                continue;
            };
            if !path.is_dir() {
                found.push(path);
            }
        }
    }
    found
}

/// The paths of `target` relative to `project`, as written and with symlinks resolved, when they
/// lie in the project and outside its `.git`. An empty path is the project folder itself.
pub fn inside(project: &Path, target: &Path) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut forms = vec![(project.to_path_buf(), normal(target))];
    if let (Ok(root), Some(real)) = (project.canonicalize(), resolved(target)) {
        forms.push((root, real));
    }
    for (root, path) in forms {
        let Ok(relative) = path.strip_prefix(&root) else {
            continue;
        };
        let first = relative.components().next();
        let in_git = first.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(".git"));
        if !in_git && let Some(text) = relative.to_str() {
            found.insert(text.to_owned());
        }
    }
    found.into_iter().collect()
}

/// `path` with `.` and `..` taken out by their names alone.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// `path` with every symlink resolved in its longest part that exists.
fn resolved(path: &Path) -> Option<PathBuf> {
    let path = normal(path);
    let mut rest = Vec::new();
    let mut at = path.as_path();
    loop {
        if let Ok(real) = at.canonicalize() {
            return Some(rest.iter().rev().fold(real, |p, name| p.join(name)));
        }
        rest.push(at.file_name()?.to_owned());
        at = at.parent()?;
    }
}

#[cfg(test)]
mod tests;
