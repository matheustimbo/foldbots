//! The filesystem: the project, passed through, with the policy asked before every change.
//!
//! See the crate documentation for why the path the policy judges is the path the change lands on.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fuser::{
    AccessFlags, Errno, FallocateFlags, FileAttr, FileHandle, FileType, Filesystem, FopenFlags,
    Generation, INodeNo, LockOwner, Mode, OpenFlags, Owner, RenameFlags, ReplyAttr, ReplyCreate,
    ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs, ReplyWrite, Request,
    SecurityContext, SetAttr, TimeOrNow, WriteFlags,
};
use rustix::fs::{self as rfs, AtFlags, Dir, OFlags, Stat, Timespec, Timestamps};

use crate::backing::{Backing, ROOT_NODE, casefolded};
use crate::policy::{Kind, Name, Op, Policy, ProjectPath};

type Res<T> = Result<T, Errno>;

/// A system call's error, as FUSE answers it.
trait Os<T> {
    fn os(self) -> Res<T>;
}

impl<T> Os<T> for Result<T, rustix::io::Errno> {
    fn os(self) -> Res<T> {
        self.map_err(|err| Errno::from_i32(err.raw_os_error()))
    }
}

/// What the daemon knows of a node the kernel holds.
struct Node {
    dir: bool,
    /// Lookups in this folder ignore letter case.
    casefold: bool,
    /// Every path the kernel reached this node by, as the daemon answered it. A folder has one.
    paths: Vec<ProjectPath>,
    lookups: u64,
}

enum Handle {
    File(OwnedFd),
    Dir { fd: OwnedFd, entries: Vec<Entry> },
}

struct Entry {
    ino: u64,
    kind: FileType,
    name: OsString,
}

#[derive(Default)]
struct State {
    nodes: HashMap<u64, Node>,
    handles: HashMap<u64, Handle>,
    next_handle: u64,
}

impl State {
    fn node(&self, node: u64) -> Res<&Node> {
        self.nodes.get(&node).ok_or(Errno::ESTALE)
    }

    fn dir_path(&self, node: u64) -> Res<(ProjectPath, bool)> {
        let found = self.node(node)?;
        if !found.dir {
            return Err(Errno::ENOTDIR);
        }
        match found.paths.as_slice() {
            [path] => Ok((path.clone(), found.casefold)),
            _ => Err(Errno::ENOENT),
        }
    }

    fn paths(&self, node: u64) -> Res<Vec<ProjectPath>> {
        let paths = self.node(node)?.paths.clone();
        if paths.is_empty() {
            return Err(Errno::ENOENT);
        }
        Ok(paths)
    }

    /// Records a reply that hands the kernel `node` at `path`: one more lookup.
    fn remember(&mut self, node: u64, path: ProjectPath, dir: bool, casefold: bool) {
        let entry = self.nodes.entry(node).or_insert_with(|| Node {
            dir,
            casefold,
            paths: Vec::new(),
            lookups: 0,
        });
        entry.dir = dir;
        entry.casefold = casefold;
        if dir {
            entry.paths = vec![path];
        } else if !entry.paths.contains(&path) {
            entry.paths.push(path);
        }
        entry.lookups = entry.lookups.saturating_add(1);
    }

    fn forget(&mut self, node: u64, count: u64) {
        if node == ROOT_NODE {
            return;
        }
        if let Some(entry) = self.nodes.get_mut(&node) {
            entry.lookups = entry.lookups.saturating_sub(count);
            if entry.lookups == 0 {
                self.nodes.remove(&node);
            }
        }
    }

    /// `path` no longer leads to `node`.
    fn unlinked(&mut self, node: Option<u64>, path: &ProjectPath) {
        if let Some(entry) = node.and_then(|node| self.nodes.get_mut(&node)) {
            entry.paths.retain(|known| known != path);
        }
    }

    /// Everything at or below `from` is now at or below `to`.
    fn moved(&mut self, from: &ProjectPath, to: &ProjectPath) {
        for entry in self.nodes.values_mut() {
            for path in &mut entry.paths {
                if let Some(moved) = path.rebase(from, to) {
                    *path = moved;
                }
            }
        }
    }

    /// What was at or below `a` is at or below `b`, and the other way round.
    fn exchanged(&mut self, a: &ProjectPath, b: &ProjectPath) {
        for entry in self.nodes.values_mut() {
            for path in &mut entry.paths {
                if let Some(moved) = path.rebase(a, b).or_else(|| path.rebase(b, a)) {
                    *path = moved;
                }
            }
        }
    }

    fn add_handle(&mut self, handle: Handle) -> u64 {
        self.next_handle = self.next_handle.wrapping_add(1);
        while self.handles.contains_key(&self.next_handle) || self.next_handle == 0 {
            self.next_handle = self.next_handle.wrapping_add(1);
        }
        self.handles.insert(self.next_handle, handle);
        self.next_handle
    }

    fn file(&self, fh: FileHandle) -> Res<&OwnedFd> {
        match self.handles.get(&fh.0) {
            Some(Handle::File(fd)) => Ok(fd),
            _ => Err(Errno::EBADF),
        }
    }
}

/// The FUSE filesystem. Build it with [`GitFilter::new`] and mount it with [`crate::mount`].
pub struct GitFilter {
    backing: Backing,
    policy: Policy,
    entry_ttl: Duration,
    attr_ttl: Duration,
    state: Mutex<State>,
}

impl GitFilter {
    pub fn new(
        project: &Path,
        policy: Policy,
        entry_ttl: Duration,
        attr_ttl: Duration,
    ) -> Result<GitFilter, rustix::io::Errno> {
        let backing = Backing::open(project)?;
        let casefold = casefolded(&backing.open_root()?);
        let mut state = State::default();
        state.remember(ROOT_NODE, ProjectPath::root(), true, casefold);
        Ok(GitFilter {
            backing,
            policy,
            entry_ttl,
            attr_ttl,
            state: Mutex::new(state),
        })
    }

    /// The whole of one request runs under this lock, from the policy's answer to the system
    /// call it allows, so no other request can move a path in between.
    fn state(&self) -> Res<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| Errno::EIO)
    }

    fn judge(&self, op: Op<'_>) -> Res<()> {
        self.policy.check(op).map_err(|_| Errno::EPERM)
    }

    /// The path of the entry `name` in the folder `parent`, and that folder, opened and checked
    /// to be `parent`.
    fn child(
        &self,
        st: &State,
        parent: INodeNo,
        name: &OsStr,
    ) -> Res<(ProjectPath, OwnedFd, Name)> {
        let name = Name::new(name).ok_or(Errno::EINVAL)?;
        let (dir_path, casefold) = st.dir_path(parent.0)?;
        // In a case-insensitive folder the filesystem may also ignore some non-ASCII code points,
        // so such a name could reach an entry the policy did not judge (`.g\u{200d}it` reaches
        // `.git` on Linux 7.3). Only ASCII names, which the policy compares without case, pass.
        if casefold && !name.is_ascii() {
            return Err(Errno::EACCES);
        }
        let dir = self.backing.open_dir(&dir_path, parent.0).os()?;
        Ok((dir_path.join(&name), dir, name))
    }

    /// The node `node` found again at one of its paths: its folder, name, and current state.
    fn locate(&self, st: &State, node: u64) -> Res<(OwnedFd, Name, Stat)> {
        for path in st.paths(node)? {
            let Some((parent, name)) = path.split_last() else {
                continue;
            };
            let Ok(dir) = self.backing.open_path(
                &parent,
                OFlags::PATH | OFlags::DIRECTORY,
                rfs::Mode::empty(),
            ) else {
                continue;
            };
            let Ok(stat) = self.backing.stat_in(&dir, name) else {
                continue;
            };
            if self.backing.node_of(&stat) == Ok(node) {
                return Ok((dir, name.clone(), stat));
            }
        }
        Err(Errno::ESTALE)
    }

    /// Every known path of `node` must allow `Change`.
    fn judge_change(&self, st: &State, node: u64) -> Res<()> {
        for path in st.paths(node)? {
            self.judge(Op::Change { path: &path })?;
        }
        Ok(())
    }

    fn stat_node(&self, st: &State, node: u64) -> Res<Stat> {
        if node == ROOT_NODE {
            return self.backing.stat_root().os();
        }
        Ok(self.locate(st, node)?.2)
    }

    fn attr(&self, stat: &Stat) -> Res<FileAttr> {
        let node = self.backing.node_of(stat).os()?;
        Ok(FileAttr {
            ino: INodeNo(node),
            size: u64::try_from(stat.st_size).unwrap_or(0),
            blocks: u64::try_from(stat.st_blocks).unwrap_or(0),
            atime: time(stat.st_atime, stat.st_atime_nsec),
            mtime: time(stat.st_mtime, stat.st_mtime_nsec),
            ctime: time(stat.st_ctime, stat.st_ctime_nsec),
            crtime: UNIX_EPOCH,
            kind: kind_of(stat.st_mode),
            perm: u16::try_from(stat.st_mode & 0o7777).unwrap_or(0),
            nlink: u32::try_from(stat.st_nlink).unwrap_or(u32::MAX),
            uid: stat.st_uid,
            gid: stat.st_gid,
            rdev: u32::try_from(stat.st_rdev).unwrap_or(0),
            blksize: u32::try_from(stat.st_blksize).unwrap_or(4096),
            flags: 0,
        })
    }

    /// After a create, mkdir, mknod, symlink or link at `path` in `dir`: the reply's attributes,
    /// recorded as one more lookup.
    fn entered(
        &self,
        st: &mut State,
        dir: &OwnedFd,
        name: &Name,
        path: ProjectPath,
    ) -> Res<FileAttr> {
        let stat = self.backing.stat_in(dir, name).os()?;
        let attr = self.attr(&stat)?;
        let is_dir = attr.kind == FileType::Directory;
        let casefold = is_dir && self.casefold_in(dir, name);
        st.remember(attr.ino.0, path, is_dir, casefold);
        Ok(attr)
    }

    fn casefold_in(&self, dir: &OwnedFd, name: &Name) -> bool {
        match self.backing.open_in(
            dir,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
            rfs::Mode::empty(),
        ) {
            Ok(fd) => casefolded(&fd),
            Err(_) => true,
        }
    }

    fn reply_entry(&self, reply: ReplyEntry, result: Res<FileAttr>) {
        match result {
            Ok(attr) => {
                reply.entry_with_ttls(&self.attr_ttl, &self.entry_ttl, &attr, Generation(0))
            }
            Err(err) => reply.error(err),
        }
    }

    fn do_lookup(&self, parent: INodeNo, name: &OsStr) -> Res<FileAttr> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        self.entered(&mut st, &dir, &name, path)
    }

    fn do_mkdir(&self, parent: INodeNo, name: &OsStr, mode: Mode) -> Res<FileAttr> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        self.judge(Op::Create {
            path: &path,
            kind: Kind::Directory,
        })?;
        rfs::mkdirat(&dir, name.as_os_str(), clean_mode(mode)).os()?;
        self.entered(&mut st, &dir, &name, path)
    }

    fn do_mknod(&self, parent: INodeNo, name: &OsStr, kind: FileType, mode: Mode) -> Res<FileAttr> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        let (kind, raw) = match kind {
            FileType::RegularFile => (Kind::File, rfs::FileType::RegularFile),
            FileType::Socket => (Kind::Socket, rfs::FileType::Socket),
            FileType::NamedPipe => (Kind::Fifo, rfs::FileType::Fifo),
            FileType::CharDevice => (Kind::Device, rfs::FileType::CharacterDevice),
            FileType::BlockDevice => (Kind::Device, rfs::FileType::BlockDevice),
            FileType::Directory | FileType::Symlink => return Err(Errno::EINVAL),
        };
        self.judge(Op::Create { path: &path, kind })?;
        rfs::mknodat(&dir, name.as_os_str(), raw, clean_mode(mode), 0).os()?;
        self.entered(&mut st, &dir, &name, path)
    }

    fn do_symlink(&self, parent: INodeNo, name: &OsStr, target: &Path) -> Res<FileAttr> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        self.judge(Op::Create {
            path: &path,
            kind: Kind::Symlink,
        })?;
        rfs::symlinkat(target, &dir, name.as_os_str()).os()?;
        self.entered(&mut st, &dir, &name, path)
    }

    fn do_create(
        &self,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        flags: OpenFlags,
    ) -> Res<(FileAttr, u64)> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        self.judge(Op::Create {
            path: &path,
            kind: Kind::File,
        })?;
        let open = OpenRequest::parse(flags)?;
        let mut oflags = open.flags | OFlags::CREATE;
        if flags.0 & OFlags::EXCL.bits() as i32 != 0 {
            oflags |= OFlags::EXCL;
        }
        let fd = self
            .backing
            .open_in(&dir, &name, oflags, clean_mode(mode))
            .os()?;
        let stat = rfs::fstat(&fd).os()?;
        if kind_of(stat.st_mode) != FileType::RegularFile {
            return Err(Errno::EINVAL);
        }
        if open.truncate {
            rfs::ftruncate(&fd, 0).os()?;
        }
        let attr = self.entered(&mut st, &dir, &name, path)?;
        let fh = st.add_handle(Handle::File(fd));
        Ok((attr, fh))
    }

    fn do_open(&self, node: INodeNo, flags: OpenFlags) -> Res<u64> {
        let mut st = self.state()?;
        let open = OpenRequest::parse(flags)?;
        if open.writes {
            self.judge_change(&st, node.0)?;
        }
        for path in st.paths(node.0)? {
            let Ok(fd) = self
                .backing
                .open_path(&path, open.flags, rfs::Mode::empty())
            else {
                continue;
            };
            let stat = rfs::fstat(&fd).os()?;
            if self.backing.node_of(&stat) != Ok(node.0) {
                continue;
            }
            if kind_of(stat.st_mode) != FileType::RegularFile {
                return Err(Errno::EINVAL);
            }
            if open.truncate {
                rfs::ftruncate(&fd, 0).os()?;
            }
            return Ok(st.add_handle(Handle::File(fd)));
        }
        Err(Errno::ESTALE)
    }

    fn do_unlink(&self, parent: INodeNo, name: &OsStr, flags: AtFlags) -> Res<()> {
        let mut st = self.state()?;
        let (path, dir, name) = self.child(&st, parent, name)?;
        self.judge(Op::Remove { path: &path })?;
        let victim = self
            .backing
            .stat_in(&dir, &name)
            .ok()
            .and_then(|stat| self.backing.node_of(&stat).ok());
        rfs::unlinkat(&dir, name.as_os_str(), flags).os()?;
        st.unlinked(victim, &path);
        Ok(())
    }

    fn do_rename(
        &self,
        parent: INodeNo,
        name: &OsStr,
        newparent: INodeNo,
        newname: &OsStr,
        flags: RenameFlags,
    ) -> Res<()> {
        let mut st = self.state()?;
        let exchange = flags.contains(RenameFlags::RENAME_EXCHANGE);
        let mut raw = rfs::RenameFlags::empty();
        if exchange {
            raw |= rfs::RenameFlags::EXCHANGE;
        }
        if flags.contains(RenameFlags::RENAME_NOREPLACE) {
            raw |= rfs::RenameFlags::NOREPLACE;
        }
        if !(flags - RenameFlags::RENAME_EXCHANGE - RenameFlags::RENAME_NOREPLACE).is_empty() {
            return Err(Errno::EINVAL);
        }
        let (from, from_dir, from_name) = self.child(&st, parent, name)?;
        let (to, to_dir, to_name) = self.child(&st, newparent, newname)?;
        self.judge(Op::Rename {
            from: &from,
            to: &to,
            holds_git: false,
        })?;
        let source = self.backing.stat_in(&from_dir, &from_name).os()?;
        let target = self.backing.stat_in(&to_dir, &to_name).ok();
        let mut holds_git = is_dir(&source) && self.holds_git(&from)?;
        if exchange && target.as_ref().is_some_and(is_dir) {
            holds_git = holds_git || self.holds_git(&to)?;
        }
        self.judge(Op::Rename {
            from: &from,
            to: &to,
            holds_git,
        })?;
        rfs::renameat_with(
            &from_dir,
            from_name.as_os_str(),
            &to_dir,
            to_name.as_os_str(),
            raw,
        )
        .os()?;
        if exchange {
            st.exchanged(&from, &to);
        } else {
            let victim = target.and_then(|stat| self.backing.node_of(&stat).ok());
            st.unlinked(victim, &to);
            st.moved(&from, &to);
        }
        Ok(())
    }

    /// Whether the folder at `path` holds an entry named `.git` at any depth. Symlinks are not
    /// followed. A folder on another mount, or one that cannot be read, makes the move fail.
    fn holds_git(&self, path: &ProjectPath) -> Res<bool> {
        let mut pending = vec![path.clone()];
        while let Some(path) = pending.pop() {
            let dir = self
                .backing
                .open_path(
                    &path,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
                    rfs::Mode::empty(),
                )
                .os()?;
            let fold = casefolded(&dir);
            for entry in Dir::read_from(&dir).os()? {
                let entry = entry.os()?;
                let bytes = entry.file_name().to_bytes();
                if bytes == b"." || bytes == b".." {
                    continue;
                }
                let Some(name) = Name::new(OsStr::from_bytes(bytes)) else {
                    return Err(Errno::EIO);
                };
                if name.is_git() || (fold && !name.is_ascii()) {
                    return Ok(true);
                }
                let dir_entry = match entry.file_type() {
                    rfs::FileType::Directory => true,
                    rfs::FileType::Unknown => self
                        .backing
                        .stat_in(&dir, &name)
                        .is_ok_and(|stat| is_dir(&stat)),
                    _ => false,
                };
                if dir_entry {
                    pending.push(path.join(&name));
                }
            }
        }
        Ok(false)
    }

    fn do_link(&self, node: INodeNo, newparent: INodeNo, newname: &OsStr) -> Res<FileAttr> {
        let mut st = self.state()?;
        let (to, to_dir, to_name) = self.child(&st, newparent, newname)?;
        for from in st.paths(node.0)? {
            self.judge(Op::Link {
                from: &from,
                to: &to,
            })?;
        }
        let (from_dir, from_name, _) = self.locate(&st, node.0)?;
        rfs::linkat(
            &from_dir,
            from_name.as_os_str(),
            &to_dir,
            to_name.as_os_str(),
            AtFlags::empty(),
        )
        .os()?;
        self.entered(&mut st, &to_dir, &to_name, to)
    }

    fn do_setattr(
        &self,
        node: INodeNo,
        changes: &SetAttr,
        fh: Option<FileHandle>,
    ) -> Res<FileAttr> {
        let st = self.state()?;
        if changes.crtime.is_some()
            || changes.chgtime.is_some()
            || changes.bkuptime.is_some()
            || changes.flags.is_some()
        {
            return Err(Errno::EINVAL);
        }
        self.judge_change(&st, node.0)?;
        if let Some(fh) = fh {
            let fd = st.file(fh)?;
            self.backing
                .check_node(&rfs::fstat(fd).os()?, node.0)
                .os()?;
            apply(fd, changes)?;
            return self.attr(&rfs::fstat(fd).os()?);
        }
        if node.0 == ROOT_NODE {
            if changes.size.is_some() {
                return Err(Errno::EISDIR);
            }
            let root = self.backing.open_root().os()?;
            apply(&root, changes)?;
            return self.attr(&rfs::fstat(&root).os()?);
        }
        let (dir, name, stat) = self.locate(&st, node.0)?;
        if changes.mode.is_some() || changes.size.is_some() {
            let flags = match kind_of(stat.st_mode) {
                FileType::Directory if changes.size.is_none() => OFlags::RDONLY | OFlags::DIRECTORY,
                FileType::RegularFile if changes.size.is_some() => {
                    OFlags::WRONLY | OFlags::NONBLOCK
                }
                FileType::RegularFile => OFlags::RDONLY | OFlags::NONBLOCK,
                FileType::Directory => return Err(Errno::EISDIR),
                FileType::Symlink => return Err(Errno::EOPNOTSUPP),
                _ => return Err(Errno::EPERM),
            };
            let fd = match self.backing.open_in(&dir, &name, flags, rfs::Mode::empty()) {
                Err(rustix::io::Errno::ACCESS) if changes.size.is_none() && !is_dir(&stat) => self
                    .backing
                    .open_in(
                        &dir,
                        &name,
                        OFlags::WRONLY | OFlags::NONBLOCK,
                        rfs::Mode::empty(),
                    )
                    .os()?,
                other => other.os()?,
            };
            self.backing
                .check_node(&rfs::fstat(&fd).os()?, node.0)
                .os()?;
            apply(&fd, changes)?;
            return self.attr(&rfs::fstat(&fd).os()?);
        }
        if changes.uid.is_some() || changes.gid.is_some() {
            rfs::chownat(
                &dir,
                name.as_os_str(),
                changes.uid.map(rfs::Uid::from_raw),
                changes.gid.map(rfs::Gid::from_raw),
                AtFlags::SYMLINK_NOFOLLOW,
            )
            .os()?;
        }
        if let Some(times) = timestamps(changes) {
            rfs::utimensat(&dir, name.as_os_str(), &times, AtFlags::SYMLINK_NOFOLLOW).os()?;
        }
        self.attr(&self.backing.stat_in(&dir, &name).os()?)
    }

    fn do_opendir(&self, node: INodeNo) -> Res<u64> {
        let mut st = self.state()?;
        let (path, _) = st.dir_path(node.0)?;
        let fd = self
            .backing
            .open_path(
                &path,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
                rfs::Mode::empty(),
            )
            .os()?;
        self.backing
            .check_node(&rfs::fstat(&fd).os()?, node.0)
            .os()?;
        let mut entries = Vec::new();
        for entry in Dir::read_from(&fd).os()? {
            let entry = entry.os()?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes()).to_owned();
            let kind = match entry.file_type() {
                rfs::FileType::Unknown => match Name::new(&name) {
                    Some(plain) => self
                        .backing
                        .stat_in(&fd, &plain)
                        .map(|stat| kind_of(stat.st_mode))
                        .unwrap_or(FileType::RegularFile),
                    None => FileType::Directory,
                },
                other => kind_of(other.as_raw_mode()),
            };
            let ino = if entry.ino() == self.backing.root_ino() {
                ROOT_NODE
            } else {
                entry.ino()
            };
            entries.push(Entry { ino, kind, name });
        }
        Ok(st.add_handle(Handle::Dir { fd, entries }))
    }

    fn do_access(&self, node: INodeNo, mask: AccessFlags) -> Res<()> {
        let st = self.state()?;
        if mask.contains(AccessFlags::W_OK) {
            for path in st.paths(node.0)? {
                if !self.policy.writable(&path) {
                    return Err(Errno::EACCES);
                }
            }
        }
        let access = rfs::Access::from_bits_truncate(mask.bits() as u32);
        if node.0 == ROOT_NODE {
            return rfs::accessat(self.backing.root(), ".", access, AtFlags::empty()).os();
        }
        let (dir, name, _) = self.locate(&st, node.0)?;
        rfs::accessat(&dir, name.as_os_str(), access, AtFlags::SYMLINK_NOFOLLOW).os()
    }
}

/// The open flags the daemon passes to the real file, from those the kernel sent.
struct OpenRequest {
    flags: OFlags,
    truncate: bool,
    writes: bool,
}

impl OpenRequest {
    fn parse(flags: OpenFlags) -> Res<OpenRequest> {
        let raw = flags.0 as u32;
        let mode = raw & 0o3;
        let mut out = match mode {
            0 => OFlags::RDONLY,
            1 => OFlags::WRONLY,
            2 => OFlags::RDWR,
            _ => return Err(Errno::EINVAL),
        };
        // Only these pass. O_CREAT, O_EXCL, O_TMPFILE, O_PATH, O_DIRECTORY and O_NOFOLLOW are the
        // daemon's own to set; O_TRUNC is applied after the file is checked.
        for keep in [
            OFlags::APPEND,
            OFlags::SYNC,
            OFlags::DSYNC,
            OFlags::DIRECT,
            OFlags::NOATIME,
        ] {
            if raw & keep.bits() == keep.bits() {
                out |= keep;
            }
        }
        let truncate = raw & OFlags::TRUNC.bits() != 0;
        Ok(OpenRequest {
            // A FIFO or device found at the path must not block the daemon.
            flags: out | OFlags::NONBLOCK,
            truncate,
            writes: mode != 0 || truncate,
        })
    }
}

/// Applies a setattr's changes to an open file.
fn apply(fd: &OwnedFd, changes: &SetAttr) -> Res<()> {
    if let Some(mode) = changes.mode {
        if mode.intersects(Mode::S_ISUID | Mode::S_ISGID) && !is_dir(&rfs::fstat(fd).os()?) {
            return Err(Errno::EPERM);
        }
        if mode.contains(Mode::S_ISUID) {
            return Err(Errno::EPERM);
        }
        rfs::fchmod(fd, rfs::Mode::from_bits_truncate(u32::from(mode.bits()))).os()?;
    }
    if changes.uid.is_some() || changes.gid.is_some() {
        rfs::fchown(
            fd,
            changes.uid.map(rfs::Uid::from_raw),
            changes.gid.map(rfs::Gid::from_raw),
        )
        .os()?;
    }
    if let Some(size) = changes.size {
        rfs::ftruncate(fd, size).os()?;
    }
    if let Some(times) = timestamps(changes) {
        rfs::futimens(fd, &times).os()?;
    }
    Ok(())
}

fn timestamps(changes: &SetAttr) -> Option<Timestamps> {
    if changes.atime.is_none() && changes.mtime.is_none() {
        return None;
    }
    Some(Timestamps {
        last_access: timespec(changes.atime),
        last_modification: timespec(changes.mtime),
    })
}

fn timespec(time: Option<TimeOrNow>) -> Timespec {
    match time {
        None => Timespec {
            tv_sec: 0,
            tv_nsec: rfs::UTIME_OMIT,
        },
        Some(TimeOrNow::Now) => Timespec {
            tv_sec: 0,
            tv_nsec: rfs::UTIME_NOW,
        },
        Some(TimeOrNow::SpecificTime(at)) => match at.duration_since(UNIX_EPOCH) {
            Ok(since) => Timespec {
                tv_sec: i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
                tv_nsec: i64::from(since.subsec_nanos()),
            },
            Err(before) => {
                let before = before.duration();
                let secs = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
                match before.subsec_nanos() {
                    0 => Timespec {
                        tv_sec: -secs,
                        tv_nsec: 0,
                    },
                    nanos => Timespec {
                        tv_sec: (-secs).saturating_sub(1),
                        tv_nsec: 1_000_000_000 - i64::from(nanos),
                    },
                }
            }
        },
    }
}

/// Permission bits only, without set-user-ID and set-group-ID: a file the bot creates must never
/// run as the owner for someone else on the host.
fn clean_mode(mode: Mode) -> rfs::Mode {
    rfs::Mode::from_bits_truncate(u32::from(mode.bits()) & 0o1777)
}

fn is_dir(stat: &Stat) -> bool {
    kind_of(stat.st_mode) == FileType::Directory
}

fn kind_of(mode: u32) -> FileType {
    match rfs::FileType::from_raw_mode(mode) {
        rfs::FileType::Directory => FileType::Directory,
        rfs::FileType::Symlink => FileType::Symlink,
        rfs::FileType::Fifo => FileType::NamedPipe,
        rfs::FileType::Socket => FileType::Socket,
        rfs::FileType::CharacterDevice => FileType::CharDevice,
        rfs::FileType::BlockDevice => FileType::BlockDevice,
        _ => FileType::RegularFile,
    }
}

fn time(secs: i64, nanos: impl Into<u64>) -> SystemTime {
    let nanos = Duration::from_nanos(nanos.into());
    let at = if secs >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(secs.unsigned_abs()))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(secs.unsigned_abs()))
    };
    at.and_then(|at| at.checked_add(nanos))
        .unwrap_or(UNIX_EPOCH)
}

/// Every operation the kernel can send. Those this filter does not implement keep fuser's
/// default answer, `ENOSYS`, which the kernel turns into a failure for the caller: `setxattr`,
/// `removexattr`, `getxattr`, `listxattr`, `ioctl`, `copy_file_range`, `tmpfile` (`O_TMPFILE`),
/// `lseek`, `getlk`, `setlk`, `flock`, `poll`, `bmap`, `statx`, `syncfs`. None of them can change
/// the project.
impl Filesystem for GitFilter {
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        self.reply_entry(reply, self.do_lookup(parent, name));
    }

    fn forget(&self, _req: &Request, ino: INodeNo, nlookup: u64) {
        if let Ok(mut st) = self.state() {
            st.forget(ino.0, nlookup);
        }
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, fh: Option<FileHandle>, reply: ReplyAttr) {
        let result = (|| {
            let st = self.state()?;
            let stat = match fh {
                Some(fh) => rfs::fstat(st.file(fh)?).os()?,
                None => self.stat_node(&st, ino.0)?,
            };
            self.attr(&stat)
        })();
        match result {
            Ok(attr) => reply.attr(&self.attr_ttl, &attr),
            Err(err) => reply.error(err),
        }
    }

    fn setattr(
        &self,
        _req: &Request,
        ino: INodeNo,
        changes: SetAttr,
        fh: Option<FileHandle>,
        _kill_suid_gid: bool,
        reply: ReplyAttr,
    ) {
        match self.do_setattr(ino, &changes, fh) {
            Ok(attr) => reply.attr(&self.attr_ttl, &attr),
            Err(err) => reply.error(err),
        }
    }

    fn readlink(&self, _req: &Request, ino: INodeNo, reply: ReplyData) {
        let result = (|| {
            let st = self.state()?;
            let (dir, name, _) = self.locate(&st, ino.0)?;
            rfs::readlinkat(&dir, name.as_os_str(), Vec::new()).os()
        })();
        match result {
            Ok(target) => reply.data(target.as_bytes()),
            Err(err) => reply.error(err),
        }
    }

    fn mknod(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        kind: FileType,
        mode: Mode,
        _umask: Mode,
        _rdev: u32,
        _owner: Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        self.reply_entry(reply, self.do_mknod(parent, name, kind, mode));
    }

    fn mkdir(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        _umask: Mode,
        _owner: Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        self.reply_entry(reply, self.do_mkdir(parent, name, mode));
    }

    fn unlink(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        match self.do_unlink(parent, name, AtFlags::empty()) {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn rmdir(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        match self.do_unlink(parent, name, AtFlags::REMOVEDIR) {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn symlink(
        &self,
        _req: &Request,
        parent: INodeNo,
        link_name: &OsStr,
        target: &Path,
        _owner: Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        self.reply_entry(reply, self.do_symlink(parent, link_name, target));
    }

    fn rename(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        newparent: INodeNo,
        newname: &OsStr,
        flags: RenameFlags,
        _owner: Option<Owner>,
        reply: ReplyEmpty,
    ) {
        match self.do_rename(parent, name, newparent, newname, flags) {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn link(
        &self,
        _req: &Request,
        ino: INodeNo,
        newparent: INodeNo,
        newname: &OsStr,
        reply: ReplyEntry,
    ) {
        self.reply_entry(reply, self.do_link(ino, newparent, newname));
    }

    fn open(
        &self,
        _req: &Request,
        ino: INodeNo,
        flags: OpenFlags,
        _kill_suid_gid: bool,
        reply: ReplyOpen,
    ) {
        match self.do_open(ino, flags) {
            Ok(fh) => reply.opened(FileHandle(fh), FopenFlags::empty()),
            Err(err) => reply.error(err),
        }
    }

    fn read(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        size: u32,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        reply: ReplyData,
    ) {
        let result = (|| {
            let st = self.state()?;
            let fd = st.file(fh)?;
            let mut buf = vec![0u8; usize::try_from(size).map_err(|_| Errno::EINVAL)?];
            let read = rustix::io::pread(fd, &mut buf, offset).os()?;
            buf.truncate(read);
            Ok(buf)
        })();
        match result {
            Ok(data) => reply.data(&data),
            Err(err) => reply.error(err),
        }
    }

    fn write(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        data: &[u8],
        _write_flags: WriteFlags,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        // A handle only exists for an open the policy allowed when it asked to write. A handle
        // opened to read refuses the write itself (EBADF).
        let result = (|| {
            let st = self.state()?;
            let written = rustix::io::pwrite(st.file(fh)?, data, offset).os()?;
            u32::try_from(written).map_err(|_| Errno::EIO)
        })();
        match result {
            Ok(written) => reply.written(written),
            Err(err) => reply.error(err),
        }
    }

    fn flush(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: FileHandle,
        _lock_owner: LockOwner,
        reply: ReplyEmpty,
    ) {
        reply.ok();
    }

    fn release(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        _flush: bool,
        reply: ReplyEmpty,
    ) {
        if let Ok(mut st) = self.state() {
            st.handles.remove(&fh.0);
        }
        reply.ok();
    }

    fn fsync(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        datasync: bool,
        reply: ReplyEmpty,
    ) {
        let result = (|| {
            let st = self.state()?;
            let fd = st.file(fh)?;
            if datasync {
                rfs::fdatasync(fd)
            } else {
                rfs::fsync(fd)
            }
            .os()
        })();
        match result {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn opendir(&self, _req: &Request, ino: INodeNo, _flags: OpenFlags, reply: ReplyOpen) {
        match self.do_opendir(ino) {
            Ok(fh) => reply.opened(FileHandle(fh), FopenFlags::empty()),
            Err(err) => reply.error(err),
        }
    }

    fn readdir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        let Ok(st) = self.state() else {
            return reply.error(Errno::EIO);
        };
        let Some(Handle::Dir { entries, .. }) = st.handles.get(&fh.0) else {
            return reply.error(Errno::EBADF);
        };
        let skip = usize::try_from(offset).unwrap_or(usize::MAX);
        for (index, entry) in entries.iter().enumerate().skip(skip) {
            let next = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1);
            if reply.add(INodeNo(entry.ino), next, entry.kind, &entry.name) {
                break;
            }
        }
        reply.ok();
    }

    fn releasedir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _flags: OpenFlags,
        reply: ReplyEmpty,
    ) {
        if let Ok(mut st) = self.state() {
            st.handles.remove(&fh.0);
        }
        reply.ok();
    }

    fn fsyncdir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        datasync: bool,
        reply: ReplyEmpty,
    ) {
        let result = (|| {
            let st = self.state()?;
            let Some(Handle::Dir { fd, .. }) = st.handles.get(&fh.0) else {
                return Err(Errno::EBADF);
            };
            if datasync {
                rfs::fdatasync(fd)
            } else {
                rfs::fsync(fd)
            }
            .os()
        })();
        match result {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn statfs(&self, _req: &Request, _ino: INodeNo, reply: ReplyStatfs) {
        match rfs::fstatvfs(self.backing.root()) {
            Ok(vfs) => reply.statfs(
                vfs.f_blocks,
                vfs.f_bfree,
                vfs.f_bavail,
                vfs.f_files,
                vfs.f_ffree,
                u32::try_from(vfs.f_bsize).unwrap_or(4096),
                u32::try_from(vfs.f_namemax).unwrap_or(255),
                u32::try_from(vfs.f_frsize).unwrap_or(4096),
            ),
            Err(err) => reply.error(Errno::from_i32(err.raw_os_error())),
        }
    }

    fn access(&self, _req: &Request, ino: INodeNo, mask: AccessFlags, reply: ReplyEmpty) {
        match self.do_access(ino, mask) {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn create(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        _umask: Mode,
        flags: OpenFlags,
        _kill_suid_gid: bool,
        _owner: Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyCreate,
    ) {
        match self.do_create(parent, name, mode, flags) {
            Ok((attr, fh)) => reply.created_with_ttls(
                &self.attr_ttl,
                &self.entry_ttl,
                &attr,
                Generation(0),
                FileHandle(fh),
                FopenFlags::empty(),
            ),
            Err(err) => reply.error(err),
        }
    }

    fn fallocate(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        length: u64,
        mode: FallocateFlags,
        reply: ReplyEmpty,
    ) {
        // Like a write: only a handle the policy allowed to write can change the file.
        let result = (|| {
            let st = self.state()?;
            let flags = rfs::FallocateFlags::from_bits_retain(mode.bits() as u32);
            rfs::fallocate(st.file(fh)?, flags, offset, length).os()
        })();
        match result {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }
}
