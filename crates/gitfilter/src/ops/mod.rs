//! The operations. Each one turns the nodes and names of a request into places in a backing
//! folder, asks the policy, proves that it acts on the file it judged, and acts, all under one
//! lock. They know nothing of FUSE: [`crate::fuse`] calls them.

mod files;
mod names;
mod scan;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::sync::{Mutex, MutexGuard};

use rustix::fs::{FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use crate::backing::{Backing, Key, casefold_flag, casefolded, on_disk, open_in, stat_in};
use crate::policy::{Found, Name, Op, Place, Policy, ProjectPath, Refusal, Side};
use crate::table::{GIT_ROOT, Handles, NodeId, ROOT, Table};

pub use files::{Changes, special_time};

type Res<T> = Result<T, Errno>;

/// What a reply hands the kernel: a node and the file's attributes. The node's id is also the
/// inode number the mount shows: `fuser` sends one as the other.
#[derive(Debug)]
pub struct Reply {
    pub node: NodeId,
    pub stat: Stat,
}

struct State {
    table: Table,
    handles: Handles,
}

/// The filter: both backing folders, the policy, and the daemon's records.
pub struct Filter {
    backing: Backing,
    policy: Policy,
    /// The owner's umask, read once at start, taken from every mode the bot sets.
    umask: u32,
    state: Mutex<State>,
}

/// A folder node, opened afresh at its path and proven to be that node.
struct Folder {
    side: Side,
    path: ProjectPath,
    fd: OwnedFd,
}

/// One name in a folder node.
struct Child {
    parent: NodeId,
    folder: Folder,
    /// The name as the mount shows it, which the node table records.
    name: Name,
    /// The name on disk: [`on_disk`].
    disk: Name,
    /// The path the policy judges: the folder's path joined with the name, or the bot's git
    /// directory's root for `.git` in the mount's root.
    path: ProjectPath,
    git_root: bool,
}

impl Child {
    fn place(&self) -> Place<'_> {
        Place {
            side: if self.git_root {
                Side::BotGit
            } else {
                self.folder.side
            },
            path: &self.path,
        }
    }

    /// The folder and name to act on. Never the project's own `.git` in the root: the policy
    /// refuses every change there, and this refuses again.
    fn target(&self) -> Res<(&OwnedFd, &Name)> {
        if self.git_root {
            return Err(Errno::PERM);
        }
        Ok((&self.folder.fd, &self.disk))
    }
}

/// A node found again at one of its paths: the folder holding it, its name, and its state now.
struct Located {
    dir: OwnedFd,
    name: Name,
    stat: Stat,
}

impl Filter {
    pub fn new(backing: Backing, policy: Policy, umask: u32) -> Res<Filter> {
        let project = backing.root(Side::Project);
        let casefold = casefolded(&project.open_readable()?);
        let table = Table::new(project.key(), casefold, backing.root(Side::BotGit).key());
        Ok(Filter {
            backing,
            policy,
            umask: umask & 0o777,
            state: Mutex::new(State {
                table,
                handles: Handles::default(),
            }),
        })
    }

    /// The whole of one request runs under this lock, from the policy's answer to the call it
    /// allows, so no other request can move a path in between.
    fn state(&self) -> Res<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| Errno::IO)
    }

    fn judge(&self, op: Op<'_>) -> Res<()> {
        self.policy.check(op).map_err(|refusal| match refusal {
            // `mv` and most tools answer this by copying, one judged entry at a time.
            Refusal::CrossesSides => Errno::XDEV,
            _ => Errno::PERM,
        })
    }

    fn found(&self, place: Place<'_>) -> Res<Found> {
        self.found_for(place, false)
    }

    /// [`Filter::found`]; `mode_alone` as [`scan::found`] takes it.
    fn found_for(&self, place: Place<'_>, mode_alone: bool) -> Res<Found> {
        match place.side {
            Side::BotGit => Ok(Found::default()),
            Side::Project => scan::found(self.backing.root(Side::Project), place.path, mode_alone),
        }
    }

    /// Names in a casefold folder of the project, or below one, never change: the node table
    /// compares names exactly, and only reads go there (`EROFS`).
    fn names_change(&self, table: &Table, folder: NodeId) -> Res<()> {
        if table.folded(folder)? {
            return Err(Errno::ROFS);
        }
        Ok(())
    }

    /// Every path of `node` must allow a change to it, and nothing below a casefold folder
    /// changes. `changes` is `None` for an open that writes.
    fn judge_change(&self, table: &Table, node: NodeId, changes: Option<&Changes>) -> Res<()> {
        if table.node(node)?.below_fold {
            return Err(Errno::ROFS);
        }
        let mode = changes.is_some_and(|c| c.mode.is_some());
        let mode_alone = changes.is_some_and(Changes::mode_alone);
        let side = table.side(node)?;
        for path in table.paths(node)? {
            let at = Place { side, path: &path };
            self.judge(Op::Change {
                at,
                found: self.found_for(at, mode_alone)?,
                mode,
            })?;
        }
        Ok(())
    }

    fn reply(&self, node: NodeId, stat: Stat) -> Res<Reply> {
        Ok(Reply { node, stat })
    }

    fn folder(&self, table: &Table, node: NodeId) -> Res<Folder> {
        let key = table.node(node)?.key;
        let path = table.dir_path(node)?;
        let root = self.backing.root(key.side);
        let fd = root.open(&path, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?;
        if root.key_of(&rustix::fs::fstat(&fd)?)? != key {
            return Err(Errno::STALE);
        }
        Ok(Folder {
            side: key.side,
            path,
            fd,
        })
    }

    fn child(&self, table: &Table, parent: NodeId, name: &OsStr) -> Res<Child> {
        let name = Name::new(name).ok_or(Errno::INVAL)?;
        let folder = self.folder(table, parent)?;
        let disk = on_disk(folder.side, &name).ok_or(Errno::NOENT)?;
        let git_root = parent == ROOT && name.as_os_str() == ".git";
        // Where the filesystem ignores letter case without the casefold flag, `.GIT` would reach
        // the project's own `.git`. In the root only the exact `.git` exists, and it is the bot's.
        if parent == ROOT && name.is_git() && !git_root {
            return Err(Errno::NOENT);
        }
        let path = if git_root {
            ProjectPath::root()
        } else {
            folder.path.join(&name)
        };
        if !path.fits() {
            return Err(Errno::NAMETOOLONG);
        }
        Ok(Child {
            parent,
            folder,
            name,
            disk,
            path,
            git_root,
        })
    }

    /// Finds `node` at one of its paths, proven by its device and inode.
    fn locate(&self, table: &Table, node: NodeId) -> Res<Located> {
        let key = table.node(node)?.key;
        let root = self.backing.root(key.side);
        for path in table.paths(node)? {
            let Some((parent, name)) = path.split_last() else {
                continue;
            };
            let Ok(dir) = root.open(&parent, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())
            else {
                continue;
            };
            let Some(name) = on_disk(key.side, name) else {
                continue;
            };
            let Ok(stat) = stat_in(&dir, &name) else {
                continue;
            };
            if root.key_of(&stat) == Ok(key) {
                return Ok(Located { dir, name, stat });
            }
        }
        Err(Errno::STALE)
    }

    /// Records that the kernel now holds the entry `child` names, and answers with it.
    fn enter(&self, st: &mut State, child: &Child) -> Res<Reply> {
        let (dir, disk) = child.target()?;
        let stat = stat_in(dir, disk)?;
        let key: Key = self.backing.root(child.folder.side).key_of(&stat)?;
        let folder = is_dir(&stat);
        let folds = if folder {
            casefold_in(dir, disk)
        } else {
            Some(false)
        };
        let node = st
            .table
            .entered(child.parent, &child.name, key, folder, folds)?;
        Ok(Reply { node, stat })
    }

    fn root_stat(&self, node: NodeId) -> Option<Res<Stat>> {
        let side = match node {
            ROOT => Side::Project,
            GIT_ROOT => Side::BotGit,
            _ => return None,
        };
        Some(rustix::fs::fstat(self.backing.root(side).fd()))
    }

    /// Mode bits as the owner's umask lets them be: never set-user-ID or set-group-ID.
    fn create_mode(&self, mode: u32) -> Mode {
        Mode::from_raw_mode(mode & 0o1777 & !self.umask)
    }

    pub fn forget(&self, node: NodeId, count: u64) {
        if let Ok(mut st) = self.state() {
            st.table.forget(node, count);
        }
    }
}

/// Whether lookups in the folder `name` ignore letter case, `None` when that cannot be read.
fn casefold_in(dir: &OwnedFd, name: &Name) -> Option<bool> {
    let fd = open_in(
        dir,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .ok()?;
    casefold_flag(&fd)
}

fn is_dir(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::Directory
}
