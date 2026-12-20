//! The place an exit's socket lives: a private directory, and in it one owner-only socket.
//!
//! The steps run on an open handle of the directory where `rustix` has a handle form that also
//! works on macOS: `fstat`, `fchmod`, `statat`, `unlinkat` and `chmodat`. Binding and the probe
//! for a live socket have no such form, so they use the path. That is sound because the directory
//! and its parent must belong to this process's user (or the parent to root) and be closed to
//! everyone else, so only that user can swap a path between two steps.

use std::ffi::OsStr;
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketType};
use tokio::net::UnixListener;

use crate::error::ExitError;

/// The longest socket path an exit accepts, in bytes: the size of `sun_path` in a Unix socket
/// address, less its closing NUL.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub const MAX_SOCKET_PATH: usize = 107;
/// The longest socket path an exit accepts, in bytes: the size of `sun_path` in a Unix socket
/// address, less its closing NUL.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub const MAX_SOCKET_PATH: usize = 103;

/// Makes `dir` a directory only its owner can enter, clears a leftover socket named `name` in
/// it, and binds a new one only its owner can connect to. Anything else in the socket's place
/// stays, and the call fails. Every check that can fail runs before the step it guards.
pub(crate) fn bind(dir: &Path, name: &str) -> Result<(UnixListener, PathBuf), ExitError> {
    let socket = dir.join(name);
    if socket.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(ExitError::SocketPathTooLong {
            path: socket,
            limit: MAX_SOCKET_PATH,
        });
    }
    let invalid_dir = |reason| ExitError::InvalidSocketDir {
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

    let parent_fd = open_dir(rustix::fs::CWD, parent.as_os_str(), OFlags::empty())
        .map_err(io_error("open the socket directory's parent"))?;
    let found =
        rustix::fs::fstat(&parent_fd).map_err(io_error("stat the socket directory's parent"))?;
    check_parent(parent, &found)?;

    match rustix::fs::mkdirat(&parent_fd, dir_name, Mode::from_raw_mode(0o700)) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(error) => return Err(io_error("create socket directory")(error)),
    }
    // `O_NOFOLLOW` refuses a symlink in the directory's place, `O_DIRECTORY` anything else.
    let dir_fd = match open_dir(&parent_fd, dir_name, OFlags::NOFOLLOW) {
        Ok(fd) => fd,
        Err(Errno::LOOP | Errno::NOTDIR) => {
            return Err(invalid_dir("a symlink or not a directory"));
        }
        Err(error) => return Err(io_error("open socket directory")(error)),
    };
    let found = rustix::fs::fstat(&dir_fd).map_err(io_error("stat socket directory"))?;
    if found.st_uid != rustix::process::geteuid().as_raw() {
        return Err(ExitError::UnsafeSocketDir {
            path: dir.to_owned(),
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
                return Err(ExitError::SocketInUse { path: socket });
            }
            rustix::fs::unlinkat(&dir_fd, name, AtFlags::empty())
                .map_err(io_error("remove leftover socket"))?;
        }
        Ok(found) => {
            return Err(ExitError::SocketPathTaken {
                path: socket,
                kind: kind(FileType::from_raw_mode(found.st_mode)),
            });
        }
    }
    let listener = UnixListener::bind(&socket).map_err(ExitError::io("bind exit socket"))?;
    rustix::fs::chmodat(&dir_fd, name, Mode::from_raw_mode(0o600), AtFlags::empty())
        .map_err(io_error("make socket owner-only"))?;
    Ok((listener, socket))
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

/// The parent must belong to this user or to root, and be closed to writes from anyone else.
fn check_parent(parent: &Path, found: &Stat) -> Result<(), ExitError> {
    let unsafe_parent = |reason| ExitError::UnsafeSocketDir {
        path: parent.to_owned(),
        reason,
    };
    let owner = found.st_uid;
    if owner != rustix::process::geteuid().as_raw() && owner != 0 {
        return Err(unsafe_parent(
            "the socket directory's parent belongs to another user",
        ));
    }
    if Mode::from_raw_mode(found.st_mode).intersects(Mode::WGRP | Mode::WOTH) {
        return Err(unsafe_parent(
            "the socket directory's parent can be written by group or others",
        ));
    }
    Ok(())
}

/// Whether something accepts connections on the socket at `path`. A full backlog counts as an
/// answer.
fn answers(path: &Path) -> Result<bool, ExitError> {
    let probe = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None)
        .map_err(io_error("open a probe socket"))?;
    rustix::io::ioctl_fionbio(&probe, true).map_err(io_error("open a probe socket"))?;
    let address = SocketAddrUnix::new(path).map_err(io_error("address the socket path"))?;
    match rustix::net::connect(&probe, &address) {
        Ok(()) | Err(Errno::AGAIN | Errno::INPROGRESS) => Ok(true),
        Err(Errno::CONNREFUSED | Errno::NOENT) => Ok(false),
        Err(error) => Err(io_error("probe the leftover socket")(error)),
    }
}

fn io_error(context: &'static str) -> impl FnOnce(Errno) -> ExitError {
    move |errno| ExitError::Io {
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
