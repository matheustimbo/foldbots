//! One config value at a time: it is protected, outside the project, or unresolved.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use gitfilter::policy::ProjectPath;

use super::hooks;
use super::keys::{self, Kind};
use super::shell::{self, Context, Named, Role};
use super::walk::{End, walk};
use super::{Entry, Protected, Unresolved, Why};
use crate::owner::{Error, error};

/// What the owner's config makes the launcher protect, as it is read.
pub struct Deriver<'a> {
    /// The project root as the settings name it.
    root: &'a Path,
    /// The same root with every link resolved.
    real: PathBuf,
    home: &'a Path,
    pub protected: BTreeSet<Protected>,
    pub unresolved: BTreeSet<Unresolved>,
    /// Included files met since the last [`Deriver::take_includes`].
    includes: Vec<PathBuf>,
    /// Hook and sourced files already read.
    read: BTreeSet<PathBuf>,
}

impl<'a> Deriver<'a> {
    pub fn new(root: &'a Path, home: &'a Path) -> Result<Deriver<'a>, Error> {
        let real = root
            .canonicalize()
            .map_err(|e| error!("cannot resolve {}: {e}", root.display()))?;
        Ok(Deriver {
            root,
            real,
            home,
            protected: BTreeSet::new(),
            unresolved: BTreeSet::new(),
            includes: Vec::new(),
            read: BTreeSet::new(),
        })
    }

    pub fn engine(&mut self, path: &str) -> Result<(), Error> {
        self.protected.insert(Protected {
            path: checked(path)?,
            why: Why::Engine,
        });
        Ok(())
    }

    /// The included files met since the last call.
    pub fn take_includes(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.includes)
    }

    pub fn entry(&mut self, entry: &Entry) -> Result<(), Error> {
        self.value(entry, &entry.key, entry.value.as_deref(), 0)
    }

    /// One value of `key`, reported as `entry`'s: the entry itself, or a `git -c key=value` in a
    /// command it holds, `depth` lines down.
    fn value(
        &mut self,
        entry: &Entry,
        key: &str,
        value: Option<&str>,
        depth: usize,
    ) -> Result<(), Error> {
        let Some(found) = keys::kind(key) else {
            return Ok(());
        };
        let Some(value) = value else {
            return Ok(());
        };
        match found.kind {
            Kind::Path | Kind::Hooks | Kind::Include => {
                let base = match found.kind {
                    Kind::Include => including_folder(self.root, &entry.origin),
                    _ => self.root.to_path_buf(),
                };
                match pathname(value, self.home) {
                    Ok(Some(path)) => {
                        let path = base.join(path);
                        if found.kind == Kind::Include {
                            self.includes.push(path.clone());
                        }
                        self.path(entry, &path, found.kind == Kind::Hooks)?;
                    }
                    Ok(None) => {}
                    Err(reason) => self.unresolve(entry, reason.into()),
                }
            }
            Kind::Program => self.path(entry, &self.root.join(value), false)?,
            Kind::SmtpServer if value.starts_with('/') => {
                self.path(entry, Path::new(value), false)?;
            }
            Kind::SmtpServer | Kind::Tool => {}
            Kind::Command => self.command(entry, value, found.data, true, depth)?,
            Kind::CommandOrBool if !is_bool(value) => {
                self.command(entry, value, &[], true, depth)?;
            }
            Kind::CommandOrBool => {}
            Kind::BangCommand => {
                if let Some(line) = value.strip_prefix('!') {
                    self.command(entry, line, &[], true, depth)?;
                }
            }
            Kind::Credential => match value.strip_prefix('!') {
                Some(line) => self.command(entry, line, &[], true, depth)?,
                None => self.command(entry, value, &[], value.starts_with('/'), depth)?,
            },
            Kind::Url if is_ext(value) => {
                self.unresolve(entry, "an ext:: URL runs a command of its own".into());
            }
            Kind::UrlBase
                if keys::parts(key)
                    .and_then(|p| p.subsection)
                    .is_some_and(is_ext) =>
            {
                self.unresolve(
                    entry,
                    "a URL rewritten to ext:: runs a command of its own".into(),
                );
            }
            Kind::Url | Kind::UrlBase => {}
        }
        Ok(())
    }

    /// One path: protected where it ends inside the project, with every link met. A setting
    /// that names the project folder itself stops the start: the bot cannot be kept from it.
    fn path(&mut self, entry: &Entry, path: &Path, hooks: bool) -> Result<(), Error> {
        let walked = walk(&self.real, path);
        for link in &walked.links {
            self.protect(entry, link)?;
        }
        match walked.end {
            End::Inside(rel) => {
                self.protect(entry, &rel)?;
                if hooks && self.real.join(&rel).is_dir() {
                    self.hook_folder(entry, &rel)?;
                }
                Ok(())
            }
            End::Outside => Ok(()),
            End::Root => Err(error!(
                "the owner's git config ({}, from {}) names the project folder itself, which the bot cannot be kept from writing",
                entry.key, entry.origin
            )),
        }
    }

    /// A command line: the paths it names, and each `git -c` setting it passes, read as a value
    /// of that key.
    fn command(
        &mut self,
        entry: &Entry,
        line: &str,
        data: &[&str],
        program_is_named: bool,
        depth: usize,
    ) -> Result<(), Error> {
        let cx = Context {
            root: self.root,
            home: self.home,
            data,
            script_dir: None,
            program_is_named,
            depth,
        };
        let found = shell::named(line, &cx);
        if let Some(reason) = found.unresolved {
            self.unresolve(entry, reason);
        }
        for named in found.named {
            if let Err(reason) = self.named(entry, &named) {
                self.unresolve(entry, reason);
            }
        }
        for nested in found.nested {
            if depth >= shell::MAX_DEPTH {
                self.unresolve(entry, "a git -c nested too deep".into());
                break;
            }
            self.value(entry, &nested.key, nested.value.as_deref(), depth + 1)?;
        }
        Ok(())
    }

    /// A path a shell line names: its links and its end are protected. Returns the file a `.`
    /// reads, or why the line is unresolved.
    fn named(&mut self, entry: &Entry, named: &Named) -> Result<Option<PathBuf>, String> {
        let walked = walk(&self.real, &named.path);
        for link in &walked.links {
            self.protect(entry, link).map_err(|e| e.0)?;
        }
        match (walked.end, named.role) {
            (End::Root, _) => Err("a word that names the project folder itself".into()),
            (End::Outside, _) => Ok(None),
            (End::Inside(rel), role) => {
                self.protect(entry, &rel).map_err(|e| e.0)?;
                Ok((role == Role::Sourced).then_some(walked.resolved))
            }
        }
    }

    /// The hook files of a protected hooks folder, and for husky's `_`, its parent's.
    fn hook_folder(&mut self, entry: &Entry, rel: &Path) -> Result<(), Error> {
        let mut folders = vec![self.real.join(rel)];
        let husky = rel.file_name() == Some(OsStr::new("_"));
        match rel
            .parent()
            .filter(|parent| husky && !parent.as_os_str().is_empty())
        {
            Some(parent) => {
                self.protect(entry, parent)?;
                folders.push(self.real.join(parent));
            }
            None if husky => self.unresolve(
                entry,
                "a husky folder whose parent is the project root".into(),
            ),
            None => {}
        }
        for folder in folders {
            for file in hooks::files(&folder) {
                self.hook_file(entry, &folder, &file, true);
            }
        }
        Ok(())
    }

    /// One hook file, or once, a file a hook sources: walked like any path, so a hook that is
    /// a link protects where it leads, then read for what it runs.
    fn hook_file(&mut self, entry: &Entry, folder: &Path, file: &Path, hook: bool) {
        let name = file
            .strip_prefix(&self.real)
            .unwrap_or(file)
            .display()
            .to_string();
        let walked = walk(&self.real, file);
        let ends = match &walked.end {
            End::Inside(rel) => Some(rel.as_path()),
            _ => None,
        };
        for rel in walked.links.iter().map(PathBuf::as_path).chain(ends) {
            if let Err(e) = self.protect(entry, rel) {
                self.unresolve(entry, format!("{name}: {e}"));
            }
        }
        if !self.read.insert(walked.resolved.clone()) {
            return;
        }
        let text = match hooks::shell_text(&walked.resolved) {
            Ok(text) => text,
            Err(reason) => return self.unresolve(entry, format!("{name}: {reason}")),
        };
        let cx = Context {
            root: self.root,
            home: self.home,
            data: &[],
            script_dir: Some(folder),
            program_is_named: true,
            depth: 0,
        };
        let found = shell::named(&text, &cx);
        if let Some(reason) = found.unresolved {
            self.unresolve(entry, format!("{name}: {reason}"));
        }
        for nested in found.nested {
            if let Err(e) = self.value(entry, &nested.key, nested.value.as_deref(), 1) {
                self.unresolve(entry, format!("{name}: {e}"));
            }
        }
        for named in found.named {
            match self.named(entry, &named) {
                Ok(Some(sourced)) if hook => self.hook_file(entry, folder, &sourced, false),
                Ok(Some(_)) => self.unresolve(
                    entry,
                    format!("{name}: a file it sources, which is not read in turn"),
                ),
                Ok(None) => {}
                Err(reason) => self.unresolve(entry, format!("{name}: {reason}")),
            }
        }
    }

    /// Protects `rel`. The filter takes UTF-8 paths, so a path with a name that is not UTF-8 is
    /// protected at the folder above that name, and the value is unresolved; a name right at
    /// the project root leaves nothing to protect.
    fn protect(&mut self, entry: &Entry, rel: &Path) -> Result<(), Error> {
        let mut kept = PathBuf::new();
        for part in rel.components() {
            if part.as_os_str().to_str().is_none() {
                self.unresolve(entry, "a path with a name that is not UTF-8".into());
                break;
            }
            kept.push(part);
        }
        let Some(text) = kept.to_str().filter(|text| !text.is_empty()) else {
            return Ok(());
        };
        self.protected.insert(Protected {
            path: checked(text)?,
            why: Why::Config {
                key: entry.key.clone(),
                origin: entry.origin.clone(),
            },
        });
        Ok(())
    }

    fn unresolve(&mut self, entry: &Entry, reason: String) {
        self.unresolved.insert(Unresolved {
            key: entry.key.clone(),
            origin: entry.origin.clone(),
            reason,
        });
    }
}

pub fn checked(path: &str) -> Result<String, Error> {
    ProjectPath::parse(OsStr::new(path))
        .map(|_| path.to_owned())
        .ok_or_else(|| error!("{path:?} is not a plain path relative to the project"))
}

/// The folder of the file an entry comes from, where git resolves an include relative to it.
fn including_folder(root: &Path, origin: &str) -> PathBuf {
    origin
        .strip_prefix("file:")
        .map(|file| root.join(file))
        .and_then(|file| file.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| root.to_path_buf())
}

/// A pathname value as git-config(1) "Values" interpolates it (measured in
/// `exp/a-facts.out`): `:(optional)` is dropped, `~` and `~/` are the home, `~user/` that
/// user's home. `%(prefix)/` is git's install prefix, which is not followed.
pub fn pathname(value: &str, home: &Path) -> Result<Option<PathBuf>, &'static str> {
    let value = value.strip_prefix(":(optional)").unwrap_or(value);
    if value.is_empty() {
        return Ok(None);
    }
    if value.starts_with("%(prefix)/") {
        return Err("a path below git's install prefix");
    }
    let Some(rest) = value.strip_prefix('~') else {
        return Ok(Some(PathBuf::from(value)));
    };
    let (user, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let base = if user.is_empty() {
        home.to_path_buf()
    } else {
        shell::user_home(user).ok_or("a ~user this system does not name")?
    };
    Ok(Some(base.join(tail)))
}

/// Git's booleans, as git-config(1) "Values" lists them.
pub fn is_bool(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    ["true", "false", "yes", "no", "on", "off", "1", "0", ""].contains(&value.as_str())
}

fn is_ext(url: &str) -> bool {
    url.trim_start()
        .get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case("ext::"))
}
