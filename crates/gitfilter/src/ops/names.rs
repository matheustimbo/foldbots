//! Operations on names: lookup, the creates, unlink, rename and link.

use std::ffi::OsStr;
use std::path::Path;

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

use super::files::OpenRequest;
use super::{Filter, Reply, Res, is_dir, scan};
use crate::backing::{open_in, stat_in};
use crate::policy::{Kind, Op, Place, Side};
use crate::table::{GIT_ROOT, Handle, Moved, NodeId, ROOT};

impl Filter {
    pub fn lookup(&self, parent: NodeId, name: &OsStr) -> Res<Reply> {
        let mut st = self.state()?;
        let child = self.child(&st.table, parent, name)?;
        if child.git_root {
            // The mount's `.git` is the bot's git directory. The project's own is never looked at.
            // Its node is never forgotten, so the lookup count needs no record.
            let stat = self.root_stat(GIT_ROOT).ok_or(Errno::IO)??;
            return self.reply(GIT_ROOT, stat);
        }
        self.enter(&mut st, &child)
    }

    pub fn mkdir(&self, parent: NodeId, name: &OsStr, mode: u32) -> Res<Reply> {
        self.make(parent, name, Kind::Directory, |dir, name| {
            fs::mkdirat(dir, name, self.create_mode(mode))
        })
    }

    pub fn mknod(&self, parent: NodeId, name: &OsStr, mode: u32, rdev: u64) -> Res<Reply> {
        let (kind, raw) = match FileType::from_raw_mode(mode) {
            FileType::RegularFile => (Kind::File, FileType::RegularFile),
            FileType::Socket => (Kind::Socket, FileType::Socket),
            FileType::Fifo => (Kind::Fifo, FileType::Fifo),
            FileType::CharacterDevice => (Kind::Device, FileType::CharacterDevice),
            FileType::BlockDevice => (Kind::Device, FileType::BlockDevice),
            _ => return Err(Errno::INVAL),
        };
        self.make(parent, name, kind, |dir, name| {
            fs::mknodat(dir, name, raw, self.create_mode(mode), rdev)
        })
    }

    pub fn symlink(&self, parent: NodeId, name: &OsStr, target: &Path) -> Res<Reply> {
        self.make(parent, name, Kind::Symlink, |dir, name| {
            fs::symlinkat(target, dir, name)
        })
    }

    fn make(
        &self,
        parent: NodeId,
        name: &OsStr,
        kind: Kind,
        act: impl FnOnce(&std::os::fd::OwnedFd, &OsStr) -> Result<(), Errno>,
    ) -> Res<Reply> {
        let mut st = self.state()?;
        let child = self.child(&st.table, parent, name)?;
        self.names_change(&st.table, parent)?;
        self.judge(Op::Create {
            at: child.place(),
            found: self.found(child.place())?,
            kind,
        })?;
        st.table.room(parent, &child.name, None)?;
        let (dir, name) = child.target()?;
        act(dir, name.as_os_str())?;
        self.enter(&mut st, &child)
    }

    /// `O_CREAT`: a new file, or the existing one opened as `open` would.
    pub fn create(&self, parent: NodeId, name: &OsStr, mode: u32, flags: i32) -> Res<(Reply, u64)> {
        let request = OpenRequest::parse(flags)?;
        let exclusive = flags & OFlags::EXCL.bits() as i32 != 0;
        let mut st = self.state()?;
        let child = self.child(&st.table, parent, name)?;
        if child.git_root {
            return Err(Errno::ISDIR);
        }
        st.handles.file_room()?;
        let (dir, name) = child.target()?;
        let side = child.folder.side;
        let fd = match stat_in(dir, name) {
            Ok(stat) => {
                match FileType::from_raw_mode(stat.st_mode) {
                    FileType::Directory => return Err(Errno::ISDIR),
                    _ if exclusive => return Err(Errno::EXIST),
                    FileType::RegularFile => {}
                    FileType::Symlink => return Err(Errno::LOOP),
                    _ => return Err(Errno::INVAL),
                }
                if request.writes {
                    self.names_change(&st.table, parent)?;
                    let at = child.place();
                    self.judge(Op::Change {
                        at,
                        found: self.found(at)?,
                        mode: false,
                    })?;
                    let key = self.backing.root(side).key_of(&stat)?;
                    if let Some(node) = st.table.find(key) {
                        self.judge_change(&st.table, node, false)?;
                    }
                }
                // Every cap before the open: an `O_TRUNC` refused later would have emptied it.
                let key = self.backing.root(side).key_of(&stat)?;
                st.table.room(parent, &child.name, Some(key))?;
                let fd = open_in(dir, name, request.flags, Mode::empty())?;
                if self.backing.root(side).key_of(&fs::fstat(&fd)?)?
                    != self.backing.root(side).key_of(&stat)?
                {
                    return Err(Errno::STALE);
                }
                if request.truncate {
                    fs::ftruncate(&fd, 0)?;
                }
                fd
            }
            Err(Errno::NOENT) => {
                self.names_change(&st.table, parent)?;
                self.judge(Op::Create {
                    at: child.place(),
                    found: self.found(child.place())?,
                    kind: Kind::File,
                })?;
                st.table.room(parent, &child.name, None)?;
                open_in(
                    dir,
                    name,
                    request.flags | OFlags::CREATE | OFlags::EXCL,
                    self.create_mode(mode),
                )?
            }
            Err(err) => return Err(err),
        };
        let reply = self.enter(&mut st, &child)?;
        let fh = st.handles.add(Handle::File {
            node: reply.node,
            fd,
            writable: request.writable,
        })?;
        Ok((reply, fh))
    }

    pub fn unlink(&self, parent: NodeId, name: &OsStr, folder: bool) -> Res<()> {
        let mut st = self.state()?;
        let child = self.child(&st.table, parent, name)?;
        self.names_change(&st.table, parent)?;
        self.judge(Op::Remove {
            at: child.place(),
            found: self.found(child.place())?,
        })?;
        let (dir, name) = child.target()?;
        let victim = stat_in(dir, name)
            .ok()
            .and_then(|stat| self.backing.root(child.folder.side).key_of(&stat).ok())
            .and_then(|key| st.table.find(key));
        let flags = if folder {
            AtFlags::REMOVEDIR
        } else {
            AtFlags::empty()
        };
        fs::unlinkat(dir, name.as_os_str(), flags)?;
        if let Some(victim) = victim {
            st.table.unlinked(victim, parent, &child.name);
        }
        Ok(())
    }

    pub fn rename(
        &self,
        parent: NodeId,
        name: &OsStr,
        newparent: NodeId,
        newname: &OsStr,
        exchange: bool,
        noreplace: bool,
    ) -> Res<()> {
        let mut st = self.state()?;
        let from = self.child(&st.table, parent, name)?;
        let to = self.child(&st.table, newparent, newname)?;
        self.names_change(&st.table, parent)?;
        self.names_change(&st.table, newparent)?;
        let (from_found, to_found) = (self.found(from.place())?, self.found(to.place())?);
        let op = |holds_repository| Op::Rename {
            from: from.place(),
            from_found,
            to: to.place(),
            to_found,
            exchange,
            holds_repository,
        };
        self.judge(op(false))?;
        let (from_dir, from_name) = from.target()?;
        let (to_dir, to_name) = to.target()?;
        let source = stat_in(from_dir, from_name)?;
        let target = stat_in(to_dir, to_name).ok();
        let project = self.backing.root(Side::Project);
        let mut holds = false;
        if from.folder.side == Side::Project && is_dir(&source) {
            holds = scan::holds_repository(project, &from.path)?;
        }
        if exchange && to.folder.side == Side::Project && target.as_ref().is_some_and(is_dir) {
            holds = holds || scan::holds_repository(project, &to.path)?;
        }
        self.judge(op(holds))?;
        let source_key = self.backing.root(from.folder.side).key_of(&source)?;
        let target_key = target.and_then(|t| self.backing.root(to.folder.side).key_of(&t).ok());
        let (source, target) = (
            st.table.find(source_key),
            target_key.and_then(|k| st.table.find(k)),
        );
        let moved = if target_key == Some(source_key) {
            // Two names of one file: the rename changes nothing.
            Moved::Same
        } else if exchange {
            Moved::Exchange { source, target }
        } else {
            Moved::Replace {
                source,
                victim: target,
            }
        };
        let plan = st
            .table
            .rename((parent, &from.name), (newparent, &to.name), moved)?;
        let mut flags = RenameFlags::empty();
        if exchange {
            flags |= RenameFlags::EXCHANGE;
        }
        if noreplace {
            flags |= RenameFlags::NOREPLACE;
        }
        fs::renameat_with(
            from_dir,
            from_name.as_os_str(),
            to_dir,
            to_name.as_os_str(),
            flags,
        )?;
        st.table.renamed(plan);
        Ok(())
    }

    pub fn link(&self, node: NodeId, newparent: NodeId, newname: &OsStr) -> Res<Reply> {
        let mut st = self.state()?;
        let to = self.child(&st.table, newparent, newname)?;
        self.names_change(&st.table, newparent)?;
        if st.table.node(node)?.below_fold {
            return Err(Errno::ROFS);
        }
        let to_found = self.found(to.place())?;
        let side = st.table.side(node)?;
        for path in st.table.paths(node)? {
            let from = Place { side, path: &path };
            self.judge(Op::Link {
                from,
                from_found: self.found(from)?,
                to: to.place(),
                to_found,
            })?;
        }
        if node == ROOT || node == GIT_ROOT || st.table.node(node)?.dir {
            return Err(Errno::PERM);
        }
        let key = st.table.node(node)?.key;
        st.table.room(newparent, &to.name, Some(key))?;
        let located = self.locate(&st.table, node)?;
        let (to_dir, to_name) = to.target()?;
        fs::linkat(
            &located.dir,
            located.name.as_os_str(),
            to_dir,
            to_name.as_os_str(),
            AtFlags::empty(),
        )?;
        self.enter(&mut st, &to)
    }
}
