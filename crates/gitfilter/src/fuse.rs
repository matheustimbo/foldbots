//! The glue between FUSE and the operations: request types in, replies out, and the stop gate.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fuser::{
    AccessFlags, Errno, FallocateFlags, FileAttr, FileHandle, FileType, Filesystem, FopenFlags,
    Generation, INodeNo, LockOwner, Mode, OpenFlags, Owner, RenameFlags, ReplyAttr, ReplyCreate,
    ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs, ReplyWrite, Request,
    SecurityContext, SetAttr, TimeOrNow, WriteFlags,
};
use rustix::fs::{self as rfs, Stat, Timespec, Timestamps};

use crate::ops::{Changes, Filter, Reply};

type Res<T> = Result<T, Errno>;

fn os<T>(result: Result<T, rustix::io::Errno>) -> Res<T> {
    result.map_err(|err| Errno::from_i32(err.raw_os_error()))
}

/// The FUSE filesystem. [`crate::mount`] builds it.
pub struct Fuse {
    filter: Filter,
    entry_ttl: Duration,
    attr_ttl: Duration,
    /// Set once a stop signal arrived: every request from then on fails with `ENOTCONN`, as it
    /// will once the daemon is gone.
    stopping: Arc<AtomicBool>,
}

impl Fuse {
    pub(crate) fn new(
        filter: Filter,
        entry_ttl: Duration,
        attr_ttl: Duration,
        stopping: Arc<AtomicBool>,
    ) -> Fuse {
        Fuse {
            filter,
            entry_ttl,
            attr_ttl,
            stopping,
        }
    }

    fn live(&self) -> Res<()> {
        if self.stopping.load(Ordering::SeqCst) {
            return Err(Errno::ENOTCONN);
        }
        Ok(())
    }

    fn entry(&self, reply: ReplyEntry, result: Result<Reply, rustix::io::Errno>) {
        match self.live().and(os(result)) {
            Ok(found) => reply.entry_with_ttls(
                &self.attr_ttl,
                &self.entry_ttl,
                &attr(&found),
                Generation(0),
            ),
            Err(err) => reply.error(err),
        }
    }

    fn attr(&self, reply: ReplyAttr, result: Result<Reply, rustix::io::Errno>) {
        match os(result) {
            Ok(found) => reply.attr(&self.attr_ttl, &attr(&found)),
            Err(err) => reply.error(err),
        }
    }
}

fn empty(reply: ReplyEmpty, result: Res<()>) {
    match result {
        Ok(()) => reply.ok(),
        Err(err) => reply.error(err),
    }
}

fn attr(found: &Reply) -> FileAttr {
    let stat: &Stat = &found.stat;
    FileAttr {
        ino: INodeNo(found.node),
        size: u64::try_from(stat.st_size).unwrap_or(0),
        blocks: u64::try_from(stat.st_blocks).unwrap_or(0),
        atime: time(stat.st_atime, stat.st_atime_nsec),
        mtime: time(stat.st_mtime, stat.st_mtime_nsec),
        ctime: time(stat.st_ctime, stat.st_ctime_nsec),
        crtime: UNIX_EPOCH,
        kind: kind_of(rfs::FileType::from_raw_mode(stat.st_mode)),
        perm: u16::try_from(stat.st_mode & 0o7777).unwrap_or(0),
        nlink: u32::try_from(stat.st_nlink).unwrap_or(u32::MAX),
        uid: stat.st_uid,
        gid: stat.st_gid,
        rdev: u32::try_from(stat.st_rdev).unwrap_or(0),
        blksize: u32::try_from(stat.st_blksize).unwrap_or(4096),
        flags: 0,
    }
}

fn kind_of(kind: rfs::FileType) -> FileType {
    match kind {
        rfs::FileType::Directory => FileType::Directory,
        rfs::FileType::Symlink => FileType::Symlink,
        rfs::FileType::Fifo => FileType::NamedPipe,
        rfs::FileType::Socket => FileType::Socket,
        rfs::FileType::CharacterDevice => FileType::CharDevice,
        rfs::FileType::BlockDevice => FileType::BlockDevice,
        _ => FileType::RegularFile,
    }
}

fn raw_kind(kind: FileType) -> u32 {
    let kind = match kind {
        FileType::RegularFile => rfs::FileType::RegularFile,
        FileType::Directory => rfs::FileType::Directory,
        FileType::Symlink => rfs::FileType::Symlink,
        FileType::NamedPipe => rfs::FileType::Fifo,
        FileType::Socket => rfs::FileType::Socket,
        FileType::CharDevice => rfs::FileType::CharacterDevice,
        FileType::BlockDevice => rfs::FileType::BlockDevice,
    };
    kind.as_raw_mode()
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

fn timespec(time: Option<TimeOrNow>) -> Timespec {
    match time {
        None => crate::ops::special_time(false),
        Some(TimeOrNow::Now) => crate::ops::special_time(true),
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

fn changes(set: &SetAttr) -> Res<Changes> {
    if set.crtime.is_some()
        || set.chgtime.is_some()
        || set.bkuptime.is_some()
        || set.flags.is_some()
    {
        return Err(Errno::EINVAL);
    }
    let times = (set.atime.is_some() || set.mtime.is_some()).then(|| Timestamps {
        last_access: timespec(set.atime),
        last_modification: timespec(set.mtime),
    });
    Ok(Changes {
        mode: set.mode.map(|mode| u32::from(mode.bits())),
        uid: set.uid,
        gid: set.gid,
        size: set.size,
        times,
    })
}

/// Every operation the kernel can send. Those this filter does not implement keep fuser's
/// default answer, `ENOSYS`, which the kernel turns into a failure for the caller: `setxattr`,
/// `removexattr`, `getxattr`, `listxattr`, `ioctl`, `copy_file_range`, `tmpfile` (`O_TMPFILE`),
/// `lseek`, `getlk`, `setlk`, `flock`, `poll`, `bmap`, `statx`, `syncfs`. None of them can change
/// a backing folder.
impl Filesystem for Fuse {
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        self.entry(reply, self.filter.lookup(parent.0, name));
    }

    fn forget(&self, _req: &Request, ino: INodeNo, nlookup: u64) {
        self.filter.forget(ino.0, nlookup);
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, fh: Option<FileHandle>, reply: ReplyAttr) {
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        self.attr(reply, self.filter.getattr(ino.0, fh.map(|fh| fh.0)));
    }

    fn setattr(
        &self,
        _req: &Request,
        ino: INodeNo,
        set: SetAttr,
        fh: Option<FileHandle>,
        _kill_suid_gid: bool,
        reply: ReplyAttr,
    ) {
        let result = self.live().and_then(|()| changes(&set));
        match result {
            Ok(changes) => self.attr(
                reply,
                self.filter.setattr(ino.0, &changes, fh.map(|fh| fh.0)),
            ),
            Err(err) => reply.error(err),
        }
    }

    fn readlink(&self, _req: &Request, ino: INodeNo, reply: ReplyData) {
        match self.live().and_then(|()| os(self.filter.readlink(ino.0))) {
            Ok(target) => reply.data(&target),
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
        rdev: u32,
        _owner: Owner,
        _security_contexts: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        let mode = raw_kind(kind) | u32::from(mode.bits()) & 0o7777;
        self.entry(
            reply,
            self.filter.mknod(parent.0, name, mode, u64::from(rdev)),
        );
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
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        self.entry(
            reply,
            self.filter.mkdir(parent.0, name, u32::from(mode.bits())),
        );
    }

    fn unlink(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.unlink(parent.0, name, false))),
        );
    }

    fn rmdir(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.unlink(parent.0, name, true))),
        );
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
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        self.entry(reply, self.filter.symlink(parent.0, link_name, target));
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
        let known = RenameFlags::RENAME_EXCHANGE | RenameFlags::RENAME_NOREPLACE;
        let result = self.live().and_then(|()| {
            if !(flags - known).is_empty() {
                // RENAME_WHITEOUT, and anything newer.
                return Err(Errno::EINVAL);
            }
            os(self.filter.rename(
                parent.0,
                name,
                newparent.0,
                newname,
                flags.contains(RenameFlags::RENAME_EXCHANGE),
                flags.contains(RenameFlags::RENAME_NOREPLACE),
            ))
        });
        empty(reply, result);
    }

    fn link(
        &self,
        _req: &Request,
        ino: INodeNo,
        newparent: INodeNo,
        newname: &OsStr,
        reply: ReplyEntry,
    ) {
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        self.entry(reply, self.filter.link(ino.0, newparent.0, newname));
    }

    fn open(
        &self,
        _req: &Request,
        ino: INodeNo,
        flags: OpenFlags,
        _kill_suid_gid: bool,
        reply: ReplyOpen,
    ) {
        match self
            .live()
            .and_then(|()| os(self.filter.open(ino.0, flags.0)))
        {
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
        match self
            .live()
            .and_then(|()| os(self.filter.read(fh.0, offset, size)))
        {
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
        let result = self.live().and_then(|()| {
            let written = os(self.filter.write(fh.0, offset, data))?;
            u32::try_from(written).map_err(|_| Errno::EIO)
        });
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
        empty(reply, self.live());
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
        self.filter.release(fh.0);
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
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.fsync(fh.0, datasync))),
        );
    }

    fn opendir(&self, _req: &Request, ino: INodeNo, _flags: OpenFlags, reply: ReplyOpen) {
        match self.live().and_then(|()| os(self.filter.opendir(ino.0))) {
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
        if let Err(err) = self.live() {
            return reply.error(err);
        }
        let result = self.filter.readdir(fh.0, offset, |entry, ino, next| {
            reply.add(
                INodeNo(ino),
                next,
                kind_of(entry.kind),
                OsStr::from_bytes(entry.name.as_bytes()),
            )
        });
        match os(result) {
            Ok(()) => reply.ok(),
            Err(err) => reply.error(err),
        }
    }

    fn releasedir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _flags: OpenFlags,
        reply: ReplyEmpty,
    ) {
        self.filter.release(fh.0);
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
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.fsyncdir(fh.0, datasync))),
        );
    }

    fn statfs(&self, _req: &Request, ino: INodeNo, reply: ReplyStatfs) {
        match self.live().and_then(|()| os(self.filter.statfs(ino.0))) {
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
            Err(err) => reply.error(err),
        }
    }

    fn access(&self, _req: &Request, ino: INodeNo, mask: AccessFlags, reply: ReplyEmpty) {
        let mask = u32::try_from(mask.bits()).unwrap_or(u32::MAX);
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.access(ino.0, mask))),
        );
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
        let result = self.live().and_then(|()| {
            os(self
                .filter
                .create(parent.0, name, u32::from(mode.bits()), flags.0))
        });
        match result {
            Ok((found, fh)) => reply.created_with_ttls(
                &self.attr_ttl,
                &self.entry_ttl,
                &attr(&found),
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
        let flags = u32::try_from(mode.bits()).unwrap_or(u32::MAX);
        empty(
            reply,
            self.live()
                .and_then(|()| os(self.filter.fallocate(fh.0, flags, offset, length))),
        );
    }
}
