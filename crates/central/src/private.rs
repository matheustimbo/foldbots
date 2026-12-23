//! Files and folders that belong to this process's user alone: the one rule the store and the
//! configuration file are held to.

use rustix::fs::OFlags;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum NotPrivate {
    #[error("{0} {1}")]
    Unsafe(PathBuf, &'static str),
    #[error("{0}: {1}")]
    Io(PathBuf, io::Error),
}

/// The path of `name` in `folder` with no link in it. The way to the folder may pass one: it is
/// resolved here, once, and the rule holds for the folder it ends at.
pub(crate) fn within(folder: &Path, name: &std::ffi::OsStr) -> Result<PathBuf, NotPrivate> {
    Ok(self::folder(folder)?.join(name))
}

/// The path of `folder` with no link in it.
pub(crate) fn folder(folder: &Path) -> Result<PathBuf, NotPrivate> {
    let failed = |e| NotPrivate::Io(folder.to_owned(), e);
    let folder = std::fs::canonicalize(folder).map_err(failed)?;
    let found = std::fs::metadata(&folder).map_err(failed)?;
    judge(&folder, &found)?;
    Ok(folder)
}

/// Opens a file, never through a link, and refuses one that is not a regular file of this user
/// alone.
pub(crate) fn open(path: &Path, options: &mut OpenOptions) -> Result<File, NotPrivate> {
    let failed = |e| NotPrivate::Io(path.to_owned(), e);
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = options
        .custom_flags(flags.bits() as i32)
        .open(path)
        .map_err(failed)?;
    let found = file.metadata().map_err(failed)?;
    if !found.is_file() {
        return Err(NotPrivate::Unsafe(path.to_owned(), "is not a regular file"));
    }
    judge(path, &found)?;
    Ok(file)
}

fn judge(path: &Path, found: &Metadata) -> Result<(), NotPrivate> {
    let why = if found.uid() != rustix::process::geteuid().as_raw() {
        "belongs to another user"
    } else if found.mode() & 0o077 != 0 {
        "is open to other users: allow it to its owner alone (chmod go=)"
    } else {
        return Ok(());
    };
    Err(NotPrivate::Unsafe(path.to_owned(), why))
}
