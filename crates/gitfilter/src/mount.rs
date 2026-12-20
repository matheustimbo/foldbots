//! Starting the filter: the checks that refuse to start, and the mount.

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use fuser::{Config, MountOption, Session, SessionACL};
use rustix::process::{Resource, getrlimit, setrlimit};

use crate::backing::{Backing, Root, casefolded};
use crate::fuse::Fuse;
use crate::limits::{DIR_HANDLES, FILE_HANDLES, SPARE_DESCRIPTORS};
use crate::ops::Filter;
use crate::policy::{Policy, ProjectPath, Side};

/// The name the mount carries in `/proc/mounts`, as `fuse.foldbots-gitfilter`.
pub const FS_NAME: &str = "foldbots-gitfilter";

/// What to serve, where, and how.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The real project folder.
    pub project: PathBuf,
    /// The bot's own git directory, which the mount shows as the project's `.git`. A folder the
    /// user owns, outside the project.
    pub bot_git: PathBuf,
    /// An empty folder the user owns, outside both.
    pub mountpoint: PathBuf,
    /// Paths relative to the project root that nothing may create, change, move, link or
    /// remove, with everything below them, whether they exist or not.
    pub protected: Vec<ProjectPath>,
    /// How long the kernel may keep a name it looked up.
    pub entry_ttl: Duration,
    /// How long the kernel may keep a file's attributes.
    pub attr_ttl: Duration,
    /// The owner's umask, taken from every mode the bot sets.
    pub umask: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("cannot open the project folder {0}: {1}")]
    Project(PathBuf, io::Error),
    #[error("the bot's git directory {0} {1}")]
    BotGit(PathBuf, &'static str),
    #[error("cannot open the bot's git directory {0}: {1}")]
    BotGitOpen(PathBuf, io::Error),
    #[error(
        "the {0} {1} is on a filesystem the filter does not know to compare names exactly ({2}). It serves folders on ext4, xfs, btrfs, tmpfs or f2fs"
    )]
    Filesystem(&'static str, PathBuf, String),
    #[error(
        "the {0} {1} ignores letter case (casefold), where the filesystem also ignores some Unicode characters, so the filter could not judge names there"
    )]
    Casefold(&'static str, PathBuf),
    #[error(
        "the {0} {1} ignores letter case: {2} looked up with its letter case swapped is the same file, so the filter could not judge names there"
    )]
    IgnoresCase(&'static str, PathBuf, String),
    #[error(
        "the {0} {1} is on xfs, which can ignore letter case for the whole filesystem (mkfs.xfs -n version=ci), and the filter found no name there to tell. Put an entry whose name has a letter in it"
    )]
    CannotTellCase(&'static str, PathBuf),
    #[error("the mount point {0} {1}")]
    MountPoint(PathBuf, &'static str),
    #[error("something is already mounted at {0}")]
    AlreadyMounted(PathBuf),
    #[error(
        "the daemon may open only {0} files (RLIMIT_NOFILE), and needs {1} to keep its handles and still unmount"
    )]
    Descriptors(u64, u64),
    #[error("cannot mount at {0}: {1}")]
    Mount(PathBuf, io::Error),
}

/// Checks everything that refuses a start, without mounting, and returns both backing folders
/// opened: the daemon opens each once.
pub fn check(settings: &Settings) -> Result<Backing, StartError> {
    let project_err =
        |err: rustix::io::Errno| StartError::Project(settings.project.clone(), err.into());
    let project = Root::new(&settings.project, Side::Project).map_err(project_err)?;
    let project_at = canonical(&settings.project)
        .map_err(|err| StartError::Project(settings.project.clone(), err))?;
    exact_names(&project, "project folder", &settings.project)?;
    let git = open_bot_git(settings, &project_at)?;
    exact_names(&git, "bot's git directory", &settings.bot_git)?;
    let git_at = canonical(&settings.bot_git)
        .map_err(|err| StartError::BotGitOpen(settings.bot_git.clone(), err))?;
    check_mountpoint(settings, &project_at, &git_at)?;
    Ok(Backing::new(project, git))
}

fn canonical(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
}

/// The folder must be on a filesystem known to compare names exactly, and not casefolded.
fn exact_names(root: &Root, what: &'static str, path: &Path) -> Result<(), StartError> {
    let unreadable = |err: rustix::io::Errno| match root.side() {
        Side::Project => StartError::Project(path.to_path_buf(), err.into()),
        Side::BotGit => StartError::BotGitOpen(path.to_path_buf(), err.into()),
    };
    let kind = match root.filesystem().map_err(unreadable)? {
        Ok(kind) => kind,
        Err(kind) => return Err(StartError::Filesystem(what, path.to_path_buf(), kind)),
    };
    match root.ignores_case(path).map_err(unreadable)? {
        Some((true, name)) => {
            return Err(StartError::IgnoresCase(what, path.to_path_buf(), name));
        }
        None if kind == "xfs" => return Err(StartError::CannotTellCase(what, path.to_path_buf())),
        _ => {}
    }
    if casefolded(&root.open_readable().map_err(unreadable)?) {
        return Err(StartError::Casefold(what, path.to_path_buf()));
    }
    Ok(())
}

fn open_bot_git(settings: &Settings, project: &Path) -> Result<Root, StartError> {
    let at = &settings.bot_git;
    let refuse = |why| Err(StartError::BotGit(at.clone(), why));
    let meta = match std::fs::symlink_metadata(at) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return refuse("does not exist"),
        Err(err) => return Err(StartError::BotGitOpen(at.clone(), err)),
    };
    if meta.file_type().is_symlink() {
        return refuse("is a symlink");
    }
    if !meta.is_dir() {
        return refuse("is not a folder");
    }
    let root = Root::new(at, Side::BotGit)
        .map_err(|err| StartError::BotGitOpen(at.clone(), err.into()))?;
    // The checks below hold for the folder opened, not just the one first looked at.
    let opened = rustix::fs::fstat(root.fd())
        .map_err(|err| StartError::BotGitOpen(at.clone(), err.into()))?;
    if (opened.st_dev, opened.st_ino) != (meta.dev(), meta.ino()) {
        return refuse("changed while the filter started");
    }
    if opened.st_uid != rustix::process::geteuid().as_raw() {
        return refuse("is not owned by this user");
    }
    let canonical = canonical(at).map_err(|err| StartError::BotGitOpen(at.clone(), err))?;
    if canonical.starts_with(project) {
        return refuse("is inside the project");
    }
    if project.starts_with(&canonical) {
        return refuse("holds the project");
    }
    match rustix::fs::statat(root.fd(), "HEAD", rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => {}
        Ok(_) => {
            return refuse(
                "holds an entry named HEAD. The filter stores HEAD as .foldbots-HEAD at every depth, so that git on the host takes no folder of it as a repository: create it empty, or rename each HEAD to .foldbots-HEAD",
            );
        }
        Err(err) => return Err(StartError::BotGitOpen(at.clone(), err.into())),
    }
    Ok(root)
}

fn check_mountpoint(settings: &Settings, project: &Path, git: &Path) -> Result<(), StartError> {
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
    let canonical = canonical(at).map_err(|err| StartError::Mount(at.clone(), err))?;
    if mounted_at(&canonical) {
        return Err(StartError::AlreadyMounted(at.clone()));
    }
    let mut entries = std::fs::read_dir(at).map_err(|err| StartError::Mount(at.clone(), err))?;
    if entries.next().is_some() {
        return refuse("is not empty");
    }
    if canonical.starts_with(project) {
        return refuse("is inside the project");
    }
    if project.starts_with(&canonical) {
        return refuse("holds the project");
    }
    if canonical.starts_with(git) {
        return refuse("is inside the bot's git directory");
    }
    if git.starts_with(&canonical) {
        return refuse("holds the bot's git directory");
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

/// Raises the soft limit on open files to the hard one, and refuses a limit too low for the
/// handle caps plus [`SPARE_DESCRIPTORS`], so running out never keeps the daemon from unmounting.
fn raise_descriptor_limit() -> Result<(), StartError> {
    let need = (FILE_HANDLES + DIR_HANDLES) as u64 + SPARE_DESCRIPTORS;
    let mut limit = getrlimit(Resource::Nofile);
    limit.current = limit.maximum;
    // A refused raise leaves the soft limit as it was, which the check below then judges.
    let _ = setrlimit(Resource::Nofile, limit);
    match getrlimit(Resource::Nofile).current {
        Some(have) if have < need => Err(StartError::Descriptors(have, need)),
        _ => Ok(()),
    }
}

/// Checks, then mounts. When this returns, the mount is live and served by the returned
/// session once it runs. It goes away when the session ends or the process dies: the helper's
/// `auto_unmount` watcher removes it after a kill. Once `stopping` is set, every request fails.
pub fn mount(settings: &Settings, stopping: Arc<AtomicBool>) -> Result<Session<Fuse>, StartError> {
    let backing = check(settings)?;
    raise_descriptor_limit()?;
    let policy = Policy::new(settings.protected.clone());
    let filter = Filter::new(backing, policy, settings.umask)
        .map_err(|err| StartError::Project(settings.project.clone(), err.into()))?;
    let fuse = Fuse::new(filter, settings.entry_ttl, settings.attr_ttl, stopping);
    let mut config = Config::default();
    config.acl = SessionACL::Owner;
    config.mount_options = vec![
        MountOption::FSName(FS_NAME.to_string()),
        MountOption::Subtype(FS_NAME.to_string()),
        MountOption::AutoUnmount,
        MountOption::NoSuid,
        MountOption::NoDev,
    ];
    Session::new(fuse, &settings.mountpoint, &config)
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
