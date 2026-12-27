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
    #[error(
        "the bot's git directory {0} holds an entry named HEAD at {1}. The filter stores HEAD as .foldbots-HEAD at every depth, so that git on the host takes no folder of it as a repository: create it empty, or rename each HEAD to .foldbots-HEAD"
    )]
    BotGitHead(PathBuf, PathBuf),
    #[error("cannot open the bot's git directory {0}: {1}")]
    BotGitOpen(PathBuf, io::Error),
    #[error("cannot tell where the project's .git at {0} leads: {1}")]
    ProjectGit(PathBuf, io::Error),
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
    // The checks below look at the project by its path, and hold for the folder opened.
    let there = std::fs::metadata(&project_at)
        .map_err(|err| StartError::Project(settings.project.clone(), err))?;
    let opened = project.key();
    if (there.dev(), there.ino()) != (opened.dev, opened.ino) {
        let changed = io::Error::other("changed while the filter started");
        return Err(StartError::Project(settings.project.clone(), changed));
    }
    exact_names(&project, "project folder", &settings.project)?;
    let owner_git = owner_git_dirs(&project_at)
        .map_err(|err| StartError::ProjectGit(project_at.join(".git"), err))?;
    let git = open_bot_git(settings, &project_at, &owner_git)?;
    exact_names(&git, "bot's git directory", &settings.bot_git)?;
    let git_at = canonical(&settings.bot_git)
        .map_err(|err| StartError::BotGitOpen(settings.bot_git.clone(), err))?;
    check_mountpoint(settings, &project_at, &git_at, &owner_git)?;
    Ok(Backing::new(project, git))
}

fn canonical(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
}

/// Where one folder stands to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Same,
    Inside,
    Holds,
    Apart,
}

/// Where the folder at canonical path `a` stands to the one at `b`, by path and by device and
/// inode: a bind mount shows one folder under two paths.
fn place(a: &Path, b: &Path) -> io::Result<Place> {
    let id = |path: &Path| std::fs::metadata(path).map(|meta| (meta.dev(), meta.ino()));
    let (of_a, of_b) = (id(a)?, id(b)?);
    if a == b || of_a == of_b {
        return Ok(Place::Same);
    }
    let below = |inner: &Path, outer: &Path, of_outer| -> io::Result<bool> {
        if inner.starts_with(outer) {
            return Ok(true);
        }
        for above in inner.ancestors().skip(1) {
            if id(above)? == of_outer {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if below(a, b, of_b)? {
        return Ok(Place::Inside);
    }
    if below(b, a, of_a)? {
        return Ok(Place::Holds);
    }
    Ok(Place::Apart)
}

/// The project's own git directories, canonical: where its `.git` leads (a folder, a symlink to
/// one, or a file naming one with `gitdir:`), and that folder's `commondir` when it has one. None
/// when the project has no `.git`. A `.git` or `commondir` that exists but leads nowhere, or is
/// neither a folder nor a regular file, is an error: the start cannot tell what git would read.
fn owner_git_dirs(project: &Path) -> io::Result<Vec<PathBuf>> {
    let dot = project.join(".git");
    match std::fs::symlink_metadata(&dot) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other?,
    };
    let named = |text: &str| PathBuf::from(text.trim_end_matches(['\n', '\r']));
    let dir = if std::fs::metadata(&dot)?.is_dir() {
        canonical(&dot)?
    } else {
        let text = git_file(&dot)?;
        let Some(path) = text.strip_prefix("gitdir: ") else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a file that does not start with gitdir:",
            ));
        };
        // Relative to the folder that holds `.git`, as git reads it.
        canonical(&project.join(named(path)))?
    };
    let mut dirs = vec![dir.clone()];
    let common = dir.join("commondir");
    match std::fs::symlink_metadata(&common) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        other => {
            other?;
            dirs.push(canonical(&dir.join(named(&git_file(&common)?)))?);
        }
    }
    Ok(dirs)
}

/// The bytes a `.git` file or a `commondir` may hold: a path, its prefix and a line end.
const GIT_FILE_BYTES: u64 = 4096 + 64;

/// The text of the regular file at `path`, a symlink followed, as git reads a `.git` file or a
/// `commondir`. Anything but a regular file, or a file past [`GIT_FILE_BYTES`], is an error, and
/// a FIFO is not waited on.
fn git_file(path: &Path) -> io::Result<String> {
    use std::io::Read;
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?;
    let file = std::fs::File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "neither a folder nor a regular file",
        ));
    }
    let mut text = String::new();
    file.take(GIT_FILE_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > GIT_FILE_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too long"));
    }
    Ok(text)
}

/// What the case probe says of a root on a filesystem of `kind`.
#[derive(Debug, PartialEq, Eq)]
enum Case {
    /// A name looked up with its letter case swapped is the same file.
    Ignored(String),
    /// No name to try, on xfs, which can ignore letter case for the whole filesystem.
    CannotTell,
    /// The probe found the names exact, or the casefold flag, checked next, tells.
    ByFlag,
}

/// [`Root::ignores_case`]'s answer `probe`, judged for a filesystem of `kind`.
fn letter_case(kind: &str, probe: Option<(bool, String)>) -> Case {
    match probe {
        Some((true, name)) => Case::Ignored(name),
        None if kind == "xfs" => Case::CannotTell,
        _ => Case::ByFlag,
    }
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
    match letter_case(kind, root.ignores_case(path).map_err(unreadable)?) {
        Case::Ignored(name) => {
            return Err(StartError::IgnoresCase(what, path.to_path_buf(), name));
        }
        Case::CannotTell => return Err(StartError::CannotTellCase(what, path.to_path_buf())),
        Case::ByFlag => {}
    }
    if casefolded(&root.open_readable().map_err(unreadable)?) {
        return Err(StartError::Casefold(what, path.to_path_buf()));
    }
    Ok(())
}

fn open_bot_git(
    settings: &Settings,
    project: &Path,
    owner_git: &[PathBuf],
) -> Result<Root, StartError> {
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
    let place =
        |of: &Path| place(&canonical, of).map_err(|err| StartError::BotGitOpen(at.clone(), err));
    match place(project)? {
        Place::Same | Place::Inside => return refuse("is inside the project"),
        Place::Holds => return refuse("holds the project"),
        Place::Apart => {}
    }
    let places = owner_git
        .iter()
        .map(|dir| place(dir))
        .collect::<Result<Vec<_>, _>>()?;
    if places.contains(&Place::Same) {
        return refuse("is the project's own git directory");
    }
    if places.contains(&Place::Inside) {
        return refuse("is inside the project's own git directory");
    }
    if places.contains(&Place::Holds) {
        return refuse("holds the project's own git directory");
    }
    match root.find_head() {
        Ok(None) => Ok(root),
        Ok(Some(head)) => Err(StartError::BotGitHead(
            at.clone(),
            PathBuf::from(head.to_os_string()),
        )),
        Err(rustix::io::Errno::XDEV) => refuse(
            "holds more entries or deeper folders than the filter checks for HEAD at start, or another filesystem",
        ),
        Err(err) => Err(StartError::BotGitOpen(at.clone(), err.into())),
    }
}

fn check_mountpoint(
    settings: &Settings,
    project: &Path,
    git: &Path,
    owner_git: &[PathBuf],
) -> Result<(), StartError> {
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
    let place = |of: &Path| place(&canonical, of).map_err(|err| StartError::Mount(at.clone(), err));
    match place(project)? {
        Place::Same | Place::Inside => return refuse("is inside the project"),
        Place::Holds => return refuse("holds the project"),
        Place::Apart => {}
    }
    match place(git)? {
        Place::Same | Place::Inside => return refuse("is inside the bot's git directory"),
        Place::Holds => return refuse("holds the bot's git directory"),
        Place::Apart => {}
    }
    for dir in owner_git {
        match place(dir)? {
            Place::Same | Place::Inside => {
                return refuse("is inside the project's own git directory");
            }
            Place::Holds => return refuse("holds the project's own git directory"),
            Place::Apart => {}
        }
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
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_escapes() {
        assert_eq!(unescape(b"/a\\040b"), OsString::from("/a b"));
        assert_eq!(unescape(b"/a\\\\b"), OsString::from("/a\\\\b"));
        assert_eq!(unescape(b"/x\\04"), OsString::from("/x\\04"));
    }

    /// D5: where the project's `.git` leads, as git reads it; what git would not read refuses.
    #[test]
    fn the_project_s_git_is_followed() {
        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().canonicalize().unwrap();
        let (project, common) = (root.join("p"), root.join("c"));
        let own = common.join("worktrees/p");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        assert!(owner_git_dirs(&project).unwrap().is_empty());
        std::fs::write(own.join("commondir"), "../..\r\n").unwrap();
        std::fs::write(project.join(".git"), "gitdir: ../c/worktrees/p\n").unwrap();
        assert_eq!(
            owner_git_dirs(&project).unwrap(),
            [own.clone(), common.clone()]
        );
        std::fs::write(project.join(".git"), "../c/worktrees/p\n").unwrap();
        assert!(owner_git_dirs(&project).is_err());
        std::fs::write(project.join(".git"), "gitdir: ../nowhere\n").unwrap();
        assert!(owner_git_dirs(&project).is_err());

        assert_eq!(place(&own, &common).unwrap(), Place::Inside);
        assert_eq!(place(&common, &own).unwrap(), Place::Holds);
        assert_eq!(place(&common, &common).unwrap(), Place::Same);
        assert_eq!(place(&project, &common).unwrap(), Place::Apart);
    }

    /// E5: every filesystem the filter knows, with every answer of the case probe.
    #[test]
    fn letter_case_is_judged_per_filesystem() {
        for kind in ["ext4", "xfs", "btrfs", "tmpfs", "f2fs"] {
            let swapped = Some((true, "A".to_string()));
            assert_eq!(letter_case(kind, swapped), Case::Ignored("A".into()));
            let exact = Some((false, "A".to_string()));
            assert_eq!(letter_case(kind, exact), Case::ByFlag, "{kind}");
            let untold = if kind == "xfs" {
                Case::CannotTell
            } else {
                Case::ByFlag
            };
            assert_eq!(letter_case(kind, None), untold, "{kind}");
        }
    }

    /// A project folder `p` in a fresh lab, canonical.
    fn project_lab() -> (tempfile::TempDir, PathBuf) {
        let lab = tempfile::tempdir().unwrap();
        let project = lab.path().canonicalize().unwrap().join("p");
        std::fs::create_dir(&project).unwrap();
        (lab, project)
    }

    /// E2: a `.git` symlink that leads nowhere refuses the start.
    #[test]
    fn a_dangling_git_symlink_refuses() {
        let (_lab, project) = project_lab();
        std::os::unix::fs::symlink("../nowhere", project.join(".git")).unwrap();
        assert!(owner_git_dirs(&project).is_err());
    }

    /// E2: a `commondir` that leads nowhere refuses the start.
    #[test]
    fn a_dangling_commondir_refuses() {
        let (_lab, project) = project_lab();
        std::fs::create_dir(project.join(".git")).unwrap();
        std::os::unix::fs::symlink("../nowhere", project.join(".git/commondir")).unwrap();
        assert!(owner_git_dirs(&project).is_err());
    }

    /// E2: a `.git` file or `commondir` is read only up to its bound.
    #[test]
    fn a_git_file_is_read_up_to_its_bound() {
        let (_lab, project) = project_lab();
        let file = project.join("f");
        let fits = "a".repeat(GIT_FILE_BYTES as usize);
        std::fs::write(&file, &fits).unwrap();
        assert_eq!(git_file(&file).unwrap(), fits);
        std::fs::write(&file, fits + "a").unwrap();
        assert!(git_file(&file).is_err());
    }

    /// E2: a FIFO at `.git` refuses the start, which neither waits on it nor takes what a
    /// writer put in it.
    #[test]
    fn a_fifo_at_git_refuses_without_waiting() {
        use rustix::fs::{CWD, FileType, Mode, OFlags};
        let (_lab, project) = project_lab();
        let dot = project.join(".git");
        rustix::fs::mknodat(CWD, &dot, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let empty = project.clone();
        std::thread::spawn(move || tx.send(owner_git_dirs(&empty).is_err()));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true));

        let writer =
            rustix::fs::open(&dot, OFlags::RDWR | OFlags::NONBLOCK, Mode::empty()).unwrap();
        rustix::io::write(&writer, b"gitdir: .\n").unwrap();
        assert!(owner_git_dirs(&project).is_err());
        let mut left = [0u8; 16];
        assert_eq!(rustix::io::read(&writer, &mut left), Ok(10));
    }
}
