//! Operations on what nodes hold: attributes, contents, links and listings.

use std::os::fd::{AsRawFd, OwnedFd};

use rustix::fs::{
    self, Access, AtFlags, FallocateFlags, FileType, Gid, Mode, OFlags, StatVfs, Timespec,
    Timestamps, Uid,
};
use rustix::io::Errno;

use super::{Filter, Reply, Res, casefold_in, is_dir};
use crate::backing::{Key, open_in};
use crate::listing::{Entry, Listing};
use crate::policy::{Place, Side};
use crate::table::{GIT_ROOT, Handle, NodeId, ROOT};

/// A setattr's changes. Times are `UTIME_OMIT` where unchanged.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub mode: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub size: Option<u64>,
    pub times: Option<Timestamps>,
}

impl Changes {
    /// The mode changes, and nothing else.
    pub fn mode_alone(&self) -> bool {
        self.mode.is_some()
            && self.uid.is_none()
            && self.gid.is_none()
            && self.size.is_none()
            && self.times.is_none()
    }
}

/// The open flags the daemon passes to the real file, from those the kernel sent.
#[derive(Debug)]
pub struct OpenRequest {
    pub flags: OFlags,
    pub truncate: bool,
    /// The open may change the file: it writes or truncates.
    pub writes: bool,
    /// The descriptor can write.
    pub writable: bool,
}

impl OpenRequest {
    pub fn parse(flags: i32) -> Res<OpenRequest> {
        let raw = flags as u32;
        let mode = raw & 0o3;
        let mut out = match mode {
            0 => OFlags::RDONLY,
            1 => OFlags::WRONLY,
            2 => OFlags::RDWR,
            _ => return Err(Errno::INVAL),
        };
        // Only these pass. O_CREAT, O_EXCL, O_TMPFILE, O_PATH, O_DIRECTORY and O_NOFOLLOW are the
        // daemon's own to set; O_TRUNC is applied after the file is checked. O_DIRECT does not
        // pass: the kernel serves the mount through its page cache, and the real filesystem may
        // refuse the unaligned buffers that then reach it.
        for keep in [OFlags::APPEND, OFlags::SYNC, OFlags::DSYNC, OFlags::NOATIME] {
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
            writable: mode != 0,
        })
    }
}

/// The inode number a listing shows for an entry the kernel holds no node for.
pub const UNKNOWN_INO: u64 = 0xFFFF_FFFF;

impl Filter {
    pub fn getattr(&self, node: NodeId, fh: Option<u64>) -> Res<Reply> {
        let st = self.state()?;
        st.table.node(node)?;
        if let Some(fh) = fh {
            let (fd, _) = st.handles.file(fh, Some(node))?;
            return self.reply(node, fs::fstat(fd)?);
        }
        if let Some(stat) = self.root_stat(node) {
            return self.reply(node, stat?);
        }
        let stat = match self.locate(&st.table, node) {
            Ok(located) => located.stat,
            Err(err) => fs::fstat(st.handles.of_node(node).ok_or(err)?)?,
        };
        self.reply(node, stat)
    }

    /// A change to a node, judged against every path it has, or where it last was. Through
    /// `fh`, or at its path, or, when it has none left, through any handle still open on it.
    pub fn setattr(&self, node: NodeId, changes: &Changes, fh: Option<u64>) -> Res<Reply> {
        let mut st = self.state()?;
        let side = st.table.side(node)?;
        self.judge_change(&st.table, node, Some(changes))?;
        if let Some(fh) = fh {
            let (fd, _) = st.handles.file(fh, Some(node))?;
            self.apply(fd, changes)?;
            return self.reply(node, fs::fstat(fd)?);
        }
        if node == ROOT || node == GIT_ROOT {
            if changes.size.is_some() {
                return Err(Errno::ISDIR);
            }
            let fd = self.backing.root(side).open_readable()?;
            self.apply(&fd, changes)?;
            return self.reply(node, fs::fstat(&fd)?);
        }
        let located = match self.locate(&st.table, node) {
            Ok(located) => located,
            Err(err) => {
                let fd = st.handles.of_node(node).ok_or(err)?;
                self.apply(fd, changes)?;
                return self.reply(node, fs::fstat(fd)?);
            }
        };
        let (dir, name, stat) = (&located.dir, &located.name, &located.stat);
        if changes.mode.is_some() || changes.size.is_some() {
            let resize = changes.size.is_some();
            let flags = match FileType::from_raw_mode(stat.st_mode) {
                FileType::Directory if !resize => OFlags::RDONLY | OFlags::DIRECTORY,
                FileType::RegularFile if resize => OFlags::WRONLY | OFlags::NONBLOCK,
                FileType::RegularFile => OFlags::RDONLY | OFlags::NONBLOCK,
                FileType::Directory => return Err(Errno::ISDIR),
                FileType::Symlink => return Err(Errno::OPNOTSUPP),
                _ => return Err(Errno::PERM),
            };
            let fd = match open_in(dir, name, flags, Mode::empty()) {
                // A file the owner may write but not read still takes a mode change.
                Err(Errno::ACCESS) if !resize && !is_dir(stat) => {
                    open_in(dir, name, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty())?
                }
                // So does a folder it may not read, through a handle that needs no permission.
                Err(Errno::ACCESS) if !resize => {
                    open_in(dir, name, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?
                }
                other => other?,
            };
            let root = self.backing.root(side);
            if root.key_of(&fs::fstat(&fd)?)? != root.key_of(stat)? {
                return Err(Errno::STALE);
            }
            let applied = self.apply(&fd, changes);
            // The mode may have changed even when a later part failed.
            if is_dir(stat) && changes.mode.is_some() {
                st.table.set_folds(node, casefold_in(dir, name));
            }
            applied?;
            return self.reply(node, fs::fstat(&fd)?);
        }
        if changes.uid.is_some() || changes.gid.is_some() {
            fs::chownat(
                dir,
                name.as_os_str(),
                changes.uid.map(Uid::from_raw),
                changes.gid.map(Gid::from_raw),
                AtFlags::SYMLINK_NOFOLLOW,
            )?;
        }
        if let Some(times) = &changes.times {
            fs::utimensat(dir, name.as_os_str(), times, AtFlags::SYMLINK_NOFOLLOW)?;
        }
        self.reply(node, crate::backing::stat_in(dir, name)?)
    }

    /// Applies a setattr's changes to an open file. Modes lose the owner's umask, and never gain
    /// set-user-ID, or set-group-ID on anything but a folder.
    fn apply(&self, fd: &OwnedFd, changes: &Changes) -> Res<()> {
        if let Some(mode) = changes.mode {
            let folder = is_dir(&fs::fstat(fd)?);
            if mode & 0o4000 != 0 || (mode & 0o2000 != 0 && !folder) {
                return Err(Errno::PERM);
            }
            let mode = Mode::from_raw_mode(mode & 0o7777 & !self.umask);
            match fs::fchmod(fd, mode) {
                // An `O_PATH` handle: the change goes through its own link in `/proc`, which
                // names this file and no other.
                Err(Errno::BADF) => fs::chmod(format!("/proc/self/fd/{}", fd.as_raw_fd()), mode)?,
                other => other?,
            }
        }
        // `AT_EMPTY_PATH` acts on the handle itself, an `O_PATH` one included.
        if changes.uid.is_some() || changes.gid.is_some() {
            fs::chownat(
                fd,
                "",
                changes.uid.map(Uid::from_raw),
                changes.gid.map(Gid::from_raw),
                AtFlags::EMPTY_PATH,
            )?;
        }
        if let Some(size) = changes.size {
            fs::ftruncate(fd, size)?;
        }
        if let Some(times) = &changes.times {
            fs::utimensat(fd, "", times, AtFlags::EMPTY_PATH)?;
        }
        Ok(())
    }

    pub fn readlink(&self, node: NodeId) -> Res<Vec<u8>> {
        let st = self.state()?;
        let located = self.locate(&st.table, node)?;
        Ok(fs::readlinkat(&located.dir, located.name.as_os_str(), Vec::new())?.into_bytes())
    }

    pub fn open(&self, node: NodeId, flags: i32) -> Res<u64> {
        let request = OpenRequest::parse(flags)?;
        let mut st = self.state()?;
        if st.table.node(node)?.dir {
            return Err(Errno::ISDIR);
        }
        if request.writes {
            self.judge_change(&st.table, node, None)?;
        }
        st.handles.file_room()?;
        let located = self.locate(&st.table, node)?;
        // A device node or FIFO is refused before it is opened: opening one can act (a waiting
        // writer goes on, a tape rewinds).
        if FileType::from_raw_mode(located.stat.st_mode) != FileType::RegularFile {
            return Err(Errno::INVAL);
        }
        let fd = open_in(&located.dir, &located.name, request.flags, Mode::empty())?;
        let stat = fs::fstat(&fd)?;
        let root = self.backing.root(st.table.side(node)?);
        if root.key_of(&stat)? != root.key_of(&located.stat)? {
            return Err(Errno::STALE);
        }
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(Errno::INVAL);
        }
        if request.truncate {
            fs::ftruncate(&fd, 0)?;
        }
        st.handles.add(Handle::File {
            node,
            fd,
            writable: request.writable,
        })
    }

    pub fn read(&self, fh: u64, offset: u64, size: u32) -> Res<Vec<u8>> {
        let st = self.state()?;
        let (fd, _) = st.handles.file(fh, None)?;
        let mut buf = vec![0u8; usize::try_from(size).map_err(|_| Errno::INVAL)?];
        let read = rustix::io::pread(fd, &mut buf, offset)?;
        buf.truncate(read);
        Ok(buf)
    }

    /// Only a handle the policy allowed to write can change a file. One opened to read refuses
    /// the write itself (`EBADF`).
    pub fn write(&self, fh: u64, offset: u64, data: &[u8]) -> Res<usize> {
        let st = self.state()?;
        rustix::io::pwrite(st.handles.file(fh, None)?.0, data, offset)
    }

    pub fn fallocate(&self, fh: u64, mode: u32, offset: u64, length: u64) -> Res<()> {
        let st = self.state()?;
        let flags = FallocateFlags::from_bits_retain(mode);
        fs::fallocate(st.handles.file(fh, None)?.0, flags, offset, length)
    }

    pub fn fsync(&self, fh: u64, datasync: bool) -> Res<()> {
        let st = self.state()?;
        let (fd, _) = st.handles.file(fh, None)?;
        if datasync {
            fs::fdatasync(fd)
        } else {
            fs::fsync(fd)
        }
    }

    pub fn release(&self, fh: u64) {
        if let Ok(mut st) = self.state() {
            st.handles.remove(fh);
        }
    }

    pub fn opendir(&self, node: NodeId) -> Res<u64> {
        let mut st = self.state()?;
        st.handles.dir_room()?;
        let found = st.table.node(node)?;
        if !found.dir {
            return Err(Errno::NOTDIR);
        }
        let key = found.key;
        let path = st.table.dir_path(node)?;
        let root = self.backing.root(key.side);
        let fd = root.open(
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        if root.key_of(&fs::fstat(&fd)?)? != key {
            return Err(Errno::STALE);
        }
        let listing = Listing::new(fd, key.side, node == ROOT)?;
        st.handles.add(Handle::Dir(listing))
    }

    /// `add` gets each entry, the inode number the mount shows for it, and the offset of the
    /// next. An entry the kernel holds no node for shows [`UNKNOWN_INO`], as libfuse's do.
    pub fn readdir(
        &self,
        fh: u64,
        offset: u64,
        mut add: impl FnMut(&Entry, u64, u64) -> bool,
    ) -> Res<()> {
        let mut st = self.state()?;
        let super::State { table, handles } = &mut *st;
        let listing = handles.dir(fh)?;
        let side = listing.side();
        let dev = self.backing.root(side).dev();
        listing.fill(offset, |entry, next| {
            let ino = if entry.git_root {
                GIT_ROOT
            } else {
                table
                    .find(Key {
                        side,
                        dev,
                        ino: entry.ino,
                    })
                    .unwrap_or(UNKNOWN_INO)
            };
            add(entry, ino, next)
        })
    }

    pub fn fsyncdir(&self, fh: u64, datasync: bool) -> Res<()> {
        let mut st = self.state()?;
        let fd = st.handles.dir(fh)?.fd()?;
        if datasync {
            fs::fdatasync(fd)
        } else {
            fs::fsync(fd)
        }
    }

    pub fn statfs(&self, node: NodeId) -> Res<StatVfs> {
        let side = self.state()?.table.side(node).unwrap_or(Side::Project);
        fs::fstatvfs(self.backing.root(side).fd())
    }

    /// `W_OK` answers as the policy would for every path of the node; the rest as the real file
    /// does.
    pub fn access(&self, node: NodeId, mask: u32) -> Res<()> {
        let st = self.state()?;
        let access = Access::from_bits_truncate(mask);
        if access.contains(Access::WRITE_OK) {
            if st.table.node(node)?.below_fold {
                return Err(Errno::ROFS);
            }
            let side = st.table.side(node)?;
            for path in st.table.paths(node)? {
                let at = Place { side, path: &path };
                if !self.policy.writable(at, self.found(at)?) {
                    return Err(Errno::ACCESS);
                }
            }
        }
        if node == ROOT || node == GIT_ROOT {
            let side = st.table.side(node)?;
            return fs::accessat(self.backing.root(side).fd(), ".", access, AtFlags::empty());
        }
        let located = self.locate(&st.table, node)?;
        fs::accessat(
            &located.dir,
            located.name.as_os_str(),
            access,
            AtFlags::SYMLINK_NOFOLLOW,
        )
    }
}

/// `UTIME_OMIT` or `UTIME_NOW`, for times a setattr leaves or sets to now.
pub fn special_time(now: bool) -> Timespec {
    Timespec {
        tv_sec: 0,
        tv_nsec: if now { fs::UTIME_NOW } else { fs::UTIME_OMIT },
    }
}
