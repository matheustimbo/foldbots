//! Which changes the filter allows. Pure: it reads no file and knows nothing of FUSE. The
//! filesystem asks it before every change, with the places the change acts on and what it found
//! on disk about them.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use crate::limits::{PATH_BYTES, PATH_DEPTH};

/// One component of a path. Never empty, `.` or `..`, and never holds `/` or NUL, so it names
/// exactly one entry of the folder it is looked up in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Name(OsString);

impl Name {
    /// `None` for anything that is not a single, plain component.
    pub fn new(name: &OsStr) -> Option<Name> {
        let bytes = name.as_bytes();
        let plain = !bytes.is_empty()
            && bytes != b"."
            && bytes != b".."
            && !bytes.contains(&b'/')
            && !bytes.contains(&0);
        plain.then(|| Name(name.to_owned()))
    }

    pub fn as_os_str(&self) -> &OsStr {
        &self.0
    }

    pub fn is_ascii(&self) -> bool {
        self.0.as_bytes().is_ascii()
    }

    /// `.git` in any ASCII letter case.
    pub fn is_git(&self) -> bool {
        self.0.as_bytes().eq_ignore_ascii_case(b".git")
    }

    fn eq_ignore_ascii_case(&self, other: &Name) -> bool {
        self.0.as_bytes().eq_ignore_ascii_case(other.0.as_bytes())
    }
}

/// A path inside one backing folder, relative to its root, as plain components. The root has
/// none.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ProjectPath(Vec<Name>);

impl ProjectPath {
    pub fn root() -> ProjectPath {
        ProjectPath(Vec::new())
    }

    /// A relative path such as `t3.json` or `config/app.json`. `None` when it is absolute,
    /// empty, or holds an empty, `.` or `..` component.
    pub fn parse(path: &OsStr) -> Option<ProjectPath> {
        let bytes = path.as_bytes();
        if bytes.is_empty() || bytes.starts_with(b"/") {
            return None;
        }
        bytes
            .split(|b| *b == b'/')
            .map(|part| Name::new(OsStr::from_bytes(part)))
            .collect::<Option<Vec<_>>>()
            .map(ProjectPath)
    }

    pub fn join(&self, name: &Name) -> ProjectPath {
        let mut components = self.0.clone();
        components.push(name.clone());
        ProjectPath(components)
    }

    pub fn components(&self) -> &[Name] {
        &self.0
    }

    /// Whether the daemon records and judges this path: within [`PATH_DEPTH`] folders and
    /// [`PATH_BYTES`] bytes.
    pub fn fits(&self) -> bool {
        let bytes = self
            .0
            .iter()
            .map(|name| name.as_os_str().len() + 1)
            .sum::<usize>();
        self.0.len() <= PATH_DEPTH && bytes <= PATH_BYTES
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// The parent folder and the last component. `None` for the root.
    pub fn split_last(&self) -> Option<(ProjectPath, &Name)> {
        let (last, parent) = self.0.split_last()?;
        Some((ProjectPath(parent.to_vec()), last))
    }

    /// The path as `openat2` takes it, relative to the root folder: `.` for the root.
    pub fn to_os_string(&self) -> OsString {
        if self.0.is_empty() {
            return OsString::from(".");
        }
        let mut bytes = Vec::new();
        for (i, name) in self.0.iter().enumerate() {
            if i > 0 {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(name.0.as_bytes());
        }
        OsString::from_vec(bytes)
    }
}

/// The two backing folders the mount shows as one tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The project folder: the mount's root and everything in it but `.git`.
    Project,
    /// The bot's own git directory: the mount's root `.git`.
    BotGit,
}

/// A place in the mount: which backing folder, and the path inside it.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub side: Side,
    pub path: &'a ProjectPath,
}

/// Which of the names git reads to tell a repository a folder holds. Git takes a folder as a
/// repository when it holds `HEAD` together with `commondir`, or with both `objects` and `refs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepoNames {
    pub head: bool,
    pub commondir: bool,
    pub objects: bool,
    pub refs: bool,
}

impl RepoNames {
    /// The names, as git spells them.
    pub const NAMES: [&'static str; 4] = ["HEAD", "commondir", "objects", "refs"];

    /// `self` with `name` added, when `name` is one of git's names in any ASCII letter case.
    pub fn with(mut self, name: &Name) -> RepoNames {
        let bytes = name.as_os_str().as_bytes();
        let [head, commondir, objects, refs] =
            RepoNames::NAMES.map(|known| bytes.eq_ignore_ascii_case(known.as_bytes()));
        self.head |= head;
        self.commondir |= commondir;
        self.objects |= objects;
        self.refs |= refs;
        self
    }

    pub fn is_repository(self) -> bool {
        self.head && (self.commondir || (self.objects && self.refs))
    }

    fn holds(self, name: &Name) -> bool {
        RepoNames::default().with(name) != RepoNames::default()
    }
}

/// What the filesystem found on disk about one place, for the rules that depend on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Found {
    /// A folder on the way to the place, the root included, or the place itself when it is an
    /// existing folder, is a repository to git.
    pub in_repository: bool,
    /// Which of git's repository names the folder that holds the place holds already.
    pub siblings: RepoNames,
}

/// What a change creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Socket,
    Fifo,
    Device,
}

/// A change to the mount, with every place it acts on.
#[derive(Clone, Copy, Debug)]
pub enum Op<'a> {
    /// A new entry: create, mknod, mkdir, symlink.
    Create {
        at: Place<'a>,
        found: Found,
        kind: Kind,
    },
    /// unlink or rmdir.
    Remove { at: Place<'a>, found: Found },
    /// Contents or attributes of an existing entry: a write open, truncate, chmod, chown, times.
    /// `mode` says whether the mode changes.
    Change {
        at: Place<'a>,
        found: Found,
        mode: bool,
    },
    /// rename. An exchange swaps two entries and changes no folder's names. `holds_repository`
    /// says whether a folder that moves holds a `.git` entry or a repository at any depth.
    Rename {
        from: Place<'a>,
        from_found: Found,
        to: Place<'a>,
        to_found: Found,
        exchange: bool,
        holds_repository: bool,
    },
    /// A hard link to `from`, made at `to`.
    Link {
        from: Place<'a>,
        from_found: Found,
        to: Place<'a>,
        to_found: Found,
    },
}

/// Why the policy refused a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the root of the project or of the bot's git directory")]
    Root,
    #[error("an entry named .git, or a path inside one, outside the bot's git directory")]
    GitEntry,
    #[error("a path inside a folder git takes as a repository")]
    InsideRepository,
    #[error("the entry that would make a folder a repository to git")]
    CompletesRepository,
    #[error("a path at or below one the caller protected")]
    Protected,
    #[error("a folder above a path the caller protected")]
    AboveProtected,
    #[error("a FIFO or a device node")]
    SpecialFile,
    #[error("a move of a folder that holds a .git entry or a repository")]
    MovesRepository,
    #[error("a move or a link between the project and the bot's git directory")]
    CrossesSides,
}

/// Where a project path lies, as the rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Root,
    Free,
    GitEntry,
    InsideRepository,
    Protected,
    AboveProtected,
}

/// The rules, with the caller's protected paths.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    protected: Vec<ProjectPath>,
}

impl Policy {
    /// `protected` are project paths. Each protects itself and everything below it.
    pub fn new(protected: Vec<ProjectPath>) -> Policy {
        Policy { protected }
    }

    /// Allows the change, or says why not.
    pub fn check(&self, op: Op<'_>) -> Result<(), Refusal> {
        match op {
            Op::Create { at, found, kind } => {
                if matches!(kind, Kind::Fifo | Kind::Device) {
                    return Err(Refusal::SpecialFile);
                }
                match self.class(at, found) {
                    Class::AboveProtected if kind != Kind::Directory => {
                        Err(Refusal::AboveProtected)
                    }
                    Class::Free | Class::AboveProtected => arrives(at, found),
                    class => refuse(class),
                }
            }
            Op::Remove { at, found } => self.movable(at, found),
            Op::Change { at, found, mode } => match self.class(at, found) {
                Class::Root if mode => Err(Refusal::Root),
                Class::Root | Class::Free | Class::AboveProtected => Ok(()),
                class => refuse(class),
            },
            Op::Rename {
                from,
                from_found,
                to,
                to_found,
                exchange,
                holds_repository,
            } => {
                self.movable(from, from_found)?;
                self.movable(to, to_found)?;
                same_side(from, to)?;
                if holds_repository {
                    return Err(Refusal::MovesRepository);
                }
                if exchange {
                    Ok(())
                } else {
                    arrives(to, to_found)
                }
            }
            Op::Link {
                from,
                from_found,
                to,
                to_found,
            } => {
                self.movable(from, from_found)?;
                self.movable(to, to_found)?;
                same_side(from, to)?;
                arrives(to, to_found)
            }
        }
    }

    /// Whether a write may reach this place at all: the answer for `access(W_OK)`.
    pub fn writable(&self, at: Place<'_>, found: Found) -> bool {
        self.check(Op::Change {
            at,
            found,
            mode: false,
        })
        .is_ok()
    }

    /// Whether an entry may go away from, or arrive at, this place.
    fn movable(&self, at: Place<'_>, found: Found) -> Result<(), Refusal> {
        match self.class(at, found) {
            Class::Free => Ok(()),
            class => refuse(class),
        }
    }

    fn class(&self, at: Place<'_>, found: Found) -> Class {
        if at.path.is_root() {
            return Class::Root;
        }
        if at.side == Side::BotGit {
            return Class::Free;
        }
        if at.path.components().iter().any(Name::is_git) {
            return Class::GitEntry;
        }
        if found.in_repository {
            return Class::InsideRepository;
        }
        let mut above = false;
        for protected in &self.protected {
            match compare_ignoring_ascii_case(at.path, protected) {
                Prefix::AtOrBelow => return Class::Protected,
                Prefix::Above => above = true,
                Prefix::Other => {}
            }
        }
        if above {
            Class::AboveProtected
        } else {
            Class::Free
        }
    }
}

fn refuse(class: Class) -> Result<(), Refusal> {
    Err(match class {
        Class::Root => Refusal::Root,
        Class::GitEntry => Refusal::GitEntry,
        Class::InsideRepository => Refusal::InsideRepository,
        Class::Protected => Refusal::Protected,
        Class::AboveProtected => Refusal::AboveProtected,
        Class::Free => return Ok(()),
    })
}

/// A new name arriving in a project folder must not complete a repository there.
fn arrives(at: Place<'_>, found: Found) -> Result<(), Refusal> {
    let Some((_, name)) = at.path.split_last() else {
        return Err(Refusal::Root);
    };
    if at.side == Side::Project
        && found.siblings.holds(name)
        && found.siblings.with(name).is_repository()
    {
        return Err(Refusal::CompletesRepository);
    }
    Ok(())
}

fn same_side(from: Place<'_>, to: Place<'_>) -> Result<(), Refusal> {
    if from.side == to.side {
        Ok(())
    } else {
        Err(Refusal::CrossesSides)
    }
}

enum Prefix {
    AtOrBelow,
    Above,
    Other,
}

fn compare_ignoring_ascii_case(path: &ProjectPath, protected: &ProjectPath) -> Prefix {
    let (path, protected) = (path.components(), protected.components());
    let shared = path.len().min(protected.len());
    let matches = path
        .iter()
        .zip(protected)
        .take(shared)
        .all(|(a, b)| a.eq_ignore_ascii_case(b));
    match (matches, path.len() >= protected.len()) {
        (false, _) => Prefix::Other,
        (true, true) => Prefix::AtOrBelow,
        (true, false) => Prefix::Above,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
