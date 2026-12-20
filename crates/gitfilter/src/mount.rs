//! Starting the filter: the checks that refuse to start, and the mount.

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fuser::{Config, MountOption, Session, SessionACL};
use rustix::fs::{AtFlags, FileType};

use crate::backing::{Backing, casefolded};
use crate::fs::GitFilter;
use crate::policy::{Policy, ProjectPath};

/// The name the mount carries in `/proc/mounts`, as `fuse.foldbots-gitfilter`.
pub const FS_NAME: &str = "foldbots-gitfilter";

/// What to serve, where, and how.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The real project folder.
    pub project: PathBuf,
    /// An empty folder the user owns, outside the project.
    pub mountpoint: PathBuf,
    /// Paths relative to the project root that nothing may create, change, move, link or
    /// remove, whether they exist or not.
    pub protected: Vec<ProjectPath>,
    /// How long the kernel may keep a name it looked up.
    pub entry_ttl: Duration,
    /// How long the kernel may keep a file's attributes.
    pub attr_ttl: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("cannot open the project folder {0}: {1}")]
    Project(PathBuf, io::Error),
    #[error(
        "the project's .git is a symlink. A .git that lives elsewhere needs its own design, so the filter does not serve it"
    )]
    GitSymlink,
    #[error(
        "the project's .git is a file, as in a linked worktree or a submodule checkout. Those need their own design, so the filter does not serve them"
    )]
    GitFile,
    #[error(
        "the project folder ignores letter case (casefold), where the filesystem also ignores some Unicode characters, so the filter could not judge names there"
    )]
    Casefold,
    #[error("the mount point {0} {1}")]
    MountPoint(PathBuf, &'static str),
    #[error("something is already mounted at {0}")]
    AlreadyMounted(PathBuf),
    #[error("cannot mount at {0}: {1}")]
    Mount(PathBuf, io::Error),
}

/// Checks everything that refuses a start, without mounting.
pub fn check(settings: &Settings) -> Result<(), StartError> {
    let project_err =
        |err: rustix::io::Errno| StartError::Project(settings.project.clone(), err.into());
    let backing = Backing::open(&settings.project).map_err(project_err)?;
    match rustix::fs::statat(backing.root(), ".git", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => {}
            FileType::Symlink => return Err(StartError::GitSymlink),
            _ => return Err(StartError::GitFile),
        },
        Err(rustix::io::Errno::NOENT) => {}
        Err(err) => return Err(project_err(err)),
    }
    if casefolded(&backing.open_root().map_err(project_err)?) {
        return Err(StartError::Casefold);
    }
    check_mountpoint(settings)
}

fn check_mountpoint(settings: &Settings) -> Result<(), StartError> {
    let at = &settings.mountpoint;
    let refuse = |why| Err(StartError::MountPoint(at.clone(), why));
    let meta = match std::fs::symlink_metadata(at) {
        Ok(meta) => meta,
        Err(err) if err.raw_os_error() == Some(rustix::io::Errno::NOTCONN.raw_os_error()) => {
            return Err(StartError::AlreadyMounted(at.clone()));
        }
        Err(_) => return refuse("does not exist"),
    };
    if meta.file_type().is_symlink() {
        return refuse("is a symlink");
    }
    if !meta.is_dir() {
        return refuse("is not a folder");
    }
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return refuse("is not owned by this user");
    }
    let canonical = at
        .canonicalize()
        .map_err(|err| StartError::Mount(at.clone(), err))?;
    if mounted_at(&canonical) {
        return Err(StartError::AlreadyMounted(at.clone()));
    }
    let mut entries = std::fs::read_dir(at).map_err(|err| StartError::Mount(at.clone(), err))?;
    if entries.next().is_some() {
        return refuse("is not empty");
    }
    let project = settings
        .project
        .canonicalize()
        .map_err(|err| StartError::Project(settings.project.clone(), err))?;
    if canonical.starts_with(&project) {
        return refuse("is inside the project");
    }
    if project.starts_with(&canonical) {
        return refuse("holds the project");
    }
    Ok(())
}

/// Whether `/proc/self/mountinfo` lists a mount at this canonical path.
fn mounted_at(path: &Path) -> bool {
    let Ok(info) = std::fs::read("/proc/self/mountinfo") else {
        // Without it, the mount itself fails on a busy mount point, with the helper's message.
        return false;
    };
    info.split(|b| *b == b'\n').any(|line| {
        line.split(|b| *b == b' ')
            .nth(4)
            .is_some_and(|mount| unescape(mount) == path.as_os_str())
    })
}

/// Undoes mountinfo's octal escapes (`\040` for a space).
fn unescape(field: &[u8]) -> OsString {
    let mut out = Vec::with_capacity(field.len());
    let mut i = 0;
    while let Some(&byte) = field.get(i) {
        let digits = field
            .get(i + 1..i + 4)
            .filter(|d| byte == b'\\' && d.iter().all(|c| (b'0'..=b'7').contains(c)));
        match digits.and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 8).ok()) {
            Some(value) => {
                out.push(value);
                i += 4;
            }
            None => {
                out.push(byte);
                i += 1;
            }
        }
    }
    OsString::from_vec(out)
}

/// Checks, then mounts. When this returns, the mount is live and served by the returned
/// session once it runs. It goes away when the session ends or the process dies: the helper's
/// `auto_unmount` watcher removes it after a kill.
pub fn mount(settings: &Settings) -> Result<Session<GitFilter>, StartError> {
    check(settings)?;
    let policy = Policy::new(settings.protected.clone());
    let filter = GitFilter::new(
        &settings.project,
        policy,
        settings.entry_ttl,
        settings.attr_ttl,
    )
    .map_err(|err| StartError::Project(settings.project.clone(), err.into()))?;
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.mount_options = vec![
        MountOption::FSName(FS_NAME.to_string()),
        MountOption::Subtype(FS_NAME.to_string()),
        MountOption::AutoUnmount,
        MountOption::NoSuid,
        MountOption::NoDev,
    ];
    Session::new(filter, &settings.mountpoint, &config)
        .map_err(|err| StartError::Mount(settings.mountpoint.clone(), err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_escapes() {
        assert_eq!(unescape(b"/a\\040b"), OsString::from("/a b"));
        assert_eq!(unescape(b"/a\\\\b"), OsString::from("/a\\\\b"));
        assert_eq!(unescape(b"/x\\04"), OsString::from("/x\\04"));
    }
}
