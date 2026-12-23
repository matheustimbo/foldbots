//! The place a private Unix socket lives: a directory of its owner's alone, and in it one owner-only
//! socket. The exits of `crates/node` and the control socket of `crates/central` are such sockets.
//!
//! The directory's parent is resolved to its canonical path first, and every directory from the
//! root down to that parent must belong to this process's user or to root and be closed to
//! writes from group and others, unless its sticky bit is set. So, by owner and mode bits, no
//! other user can rename or replace any component of the path, and binding and the probe for a live
//! socket, which have no handle form, can go by that path. The steps on the directory itself run on an open handle of
//! it where `rustix` has a form that also works on macOS: `fstat`, `fchmod`, `statat`,
//! `unlinkat` and `chmodat`.

use std::ffi::OsStr;
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;
#[cfg(not(target_vendor = "apple"))]
use rustix::net::SocketFlags;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketType};
use tokio::net::UnixListener;

/// The longest socket path [`bind`] accepts, in bytes: the size of `sun_path` in a Unix socket
/// address, less its closing NUL.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub const MAX_SOCKET_PATH: usize = 107;
/// The longest socket path [`bind`] accepts, in bytes: the size of `sun_path` in a Unix socket
/// address, less its closing NUL.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub const MAX_SOCKET_PATH: usize = 103;

/// The reason in [`SocketError::UnsafeDir`] of a directory whose mode lets others write.
pub const OPEN_TO_OTHERS: &str =
    "an ancestor of the socket directory can be written by group or others and is not sticky";

/// Why there is no socket.
#[derive(Debug, thiserror::Error)]
pub enum SocketError {
    /// Something already sits where the socket goes, and it is not a leftover socket.
    #[error("{path} exists and is a {kind}, not a leftover socket; refusing to remove it")]
    PathTaken { path: PathBuf, kind: &'static str },

    /// The socket's directory is a symlink or not a directory.
    #[error("socket directory {path}: {reason}")]
    InvalidDir { path: PathBuf, reason: &'static str },

    /// The socket's directory, or a directory on the way to it, could be changed by someone
    /// other than this process's user. `path` names that directory. Nothing was changed.
    #[error("{path}: {reason}")]
    UnsafeDir { path: PathBuf, reason: &'static str },

    /// Something answers on the socket path already. Nothing was changed.
    #[error("{path} is in use by a running server")]
    InUse { path: PathBuf },

    /// The socket path does not fit in a Unix socket address. Nothing was created or removed.
    #[error("socket path {path} is longer than the {limit} bytes a Unix socket address holds")]
    PathTooLong { path: PathBuf, limit: usize },

    /// A file system or network call failed.
    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: io::Error,
    },
}

impl SocketError {
    fn io(context: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { context, source }
    }
}

/// A socket bound by [`bind`]: its listener, its canonical path, and its entry.
pub struct Bound {
    pub listener: UnixListener,
    pub path: PathBuf,
    pub entry: Entry,
}

/// A bound socket's entry, held through an open handle of its directory, with the file it was
/// bound as.
pub struct Entry {
    dir: OwnedFd,
    name: &'static str,
    bound: Stat,
}

impl Entry {
    /// Removes the entry if it is still the socket that was bound. It goes through the
    /// directory's handle, so a relative path or a changed working directory does not matter,
    /// and a newer socket in the same place is left alone. Best effort.
    pub fn remove(&self) {
        let ours = rustix::fs::statat(&self.dir, self.name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(
            |found| (found.st_dev, found.st_ino) == (self.bound.st_dev, self.bound.st_ino),
        );
        if ours {
            let _ = rustix::fs::unlinkat(&self.dir, self.name, AtFlags::empty());
        }
    }
}

/// Makes `dir` a directory only its owner can enter, clears a leftover socket named `name` in
/// it, and binds a new one only its owner can connect to. Anything else in the socket's place
/// stays, and the call fails. Every check that can fail runs before the step it guards.
pub fn bind(dir: &Path, name: &'static str) -> Result<Bound, SocketError> {
    let invalid_dir = |reason| SocketError::InvalidDir {
        path: dir.to_owned(),
        reason,
    };
    let Some(dir_name) = dir.file_name() else {
        return Err(invalid_dir("the path does not end in a directory name"));
    };
    let parent = match dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent = std::fs::canonicalize(parent)
        .map_err(SocketError::io("resolve the socket directory's parent"))?;
    let dir = parent.join(dir_name);
    let socket = dir.join(name);
    if socket.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(SocketError::PathTooLong {
            path: socket,
            limit: MAX_SOCKET_PATH,
        });
    }
    check_ancestors(&parent)?;

    // The parent's path is canonical and checked, so it holds no symlink another user can plant.
    let parent_fd = open_dir(rustix::fs::CWD, parent.as_os_str(), OFlags::NOFOLLOW)
        .map_err(io_error("open the socket directory's parent"))?;

    match rustix::fs::mkdirat(&parent_fd, dir_name, Mode::from_raw_mode(0o700)) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(error) => return Err(io_error("create socket directory")(error)),
    }
    // `O_NOFOLLOW` refuses a symlink in the directory's place, `O_DIRECTORY` anything else.
    let dir_fd = match open_dir(&parent_fd, dir_name, OFlags::NOFOLLOW) {
        Ok(fd) => fd,
        Err(Errno::LOOP | Errno::NOTDIR) => {
            return Err(SocketError::InvalidDir {
                path: dir,
                reason: "a symlink or not a directory",
            });
        }
        Err(error) => return Err(io_error("open socket directory")(error)),
    };
    let found = rustix::fs::fstat(&dir_fd).map_err(io_error("stat socket directory"))?;
    if found.st_uid != rustix::process::geteuid().as_raw() {
        return Err(SocketError::UnsafeDir {
            path: dir,
            reason: "the directory belongs to another user",
        });
    }
    rustix::fs::fchmod(&dir_fd, Mode::from_raw_mode(0o700))
        .map_err(io_error("make socket directory private"))?;

    match rustix::fs::statat(&dir_fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => {}
        Err(error) => return Err(io_error("stat socket path")(error)),
        Ok(found) if FileType::from_raw_mode(found.st_mode) == FileType::Socket => {
            if answers(&socket)? {
                return Err(SocketError::InUse { path: socket });
            }
            rustix::fs::unlinkat(&dir_fd, name, AtFlags::empty())
                .map_err(io_error("remove leftover socket"))?;
        }
        Ok(found) => {
            return Err(SocketError::PathTaken {
                path: socket,
                kind: kind(FileType::from_raw_mode(found.st_mode)),
            });
        }
    }
    let listener = UnixListener::bind(&socket).map_err(SocketError::io("bind the socket"))?;
    rustix::fs::chmodat(&dir_fd, name, Mode::from_raw_mode(0o600), AtFlags::empty())
        .map_err(io_error("make socket owner-only"))?;
    let bound = rustix::fs::statat(&dir_fd, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(io_error("stat the bound socket"))?;
    Ok(Bound {
        listener,
        path: socket,
        entry: Entry {
            dir: dir_fd,
            name,
            bound,
        },
    })
}

fn open_dir(
    at: impl std::os::fd::AsFd,
    path: &OsStr,
    extra: OFlags,
) -> rustix::io::Result<OwnedFd> {
    rustix::fs::openat(
        at,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | extra,
        Mode::empty(),
    )
}

/// Every directory from the root down to `parent`, a canonical path, must belong to this user
/// or to root, and be closed to writes from group and others unless its sticky bit is set. In a
/// sticky directory only an entry's owner can rename or remove it, and the next step checks that
/// owner. Checking from the root down means each directory is checked through ancestors that are
/// already known to stay put.
pub fn check_ancestors(parent: &Path) -> Result<(), SocketError> {
    let me = rustix::process::geteuid().as_raw();
    let ancestors: Vec<&Path> = parent.ancestors().collect();
    for &ancestor in ancestors.iter().rev() {
        let unsafe_ancestor = |reason| SocketError::UnsafeDir {
            path: ancestor.to_owned(),
            reason,
        };
        let found = rustix::fs::lstat(ancestor)
            .map_err(io_error("stat an ancestor of the socket directory"))?;
        if FileType::from_raw_mode(found.st_mode) != FileType::Directory {
            return Err(unsafe_ancestor(
                "an ancestor of the socket directory is a symlink or not a directory",
            ));
        }
        if found.st_uid != me && found.st_uid != 0 {
            return Err(unsafe_ancestor(
                "an ancestor of the socket directory belongs to another user",
            ));
        }
        let mode = Mode::from_raw_mode(found.st_mode);
        if mode.intersects(Mode::WGRP | Mode::WOTH) && !mode.contains(Mode::SVTX) {
            return Err(unsafe_ancestor(OPEN_TO_OTHERS));
        }
    }
    Ok(())
}

/// Whether something accepts connections on the socket at `path`. A full backlog counts as an
/// answer.
fn answers(path: &Path) -> Result<bool, SocketError> {
    let probe = probe_socket().map_err(io_error("open a probe socket"))?;
    let address = SocketAddrUnix::new(path).map_err(io_error("address the socket path"))?;
    match rustix::net::connect(&probe, &address) {
        Ok(()) | Err(Errno::AGAIN | Errno::INPROGRESS) => Ok(true),
        Err(Errno::CONNREFUSED | Errno::NOENT) => Ok(false),
        Err(error) => Err(io_error("probe the leftover socket")(error)),
    }
}

/// A non-blocking Unix stream socket that a child this process starts does not inherit.
#[cfg(not(target_vendor = "apple"))]
fn probe_socket() -> rustix::io::Result<OwnedFd> {
    let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
    rustix::net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)
}

/// A non-blocking Unix stream socket that a child this process starts does not inherit. macOS
/// has no flags for this at creation, so they are set right after.
#[cfg(target_vendor = "apple")]
fn probe_socket() -> rustix::io::Result<OwnedFd> {
    let probe = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
    rustix::io::ioctl_fioclex(&probe)?;
    rustix::io::ioctl_fionbio(&probe, true)?;
    Ok(probe)
}

fn io_error(context: &'static str) -> impl FnOnce(Errno) -> SocketError {
    move |errno| SocketError::Io {
        context,
        source: io::Error::from(errno),
    }
}

fn kind(file_type: FileType) -> &'static str {
    match file_type {
        FileType::Symlink => "symlink",
        FileType::Directory => "directory",
        FileType::RegularFile => "regular file",
        _ => "special file",
    }
}
