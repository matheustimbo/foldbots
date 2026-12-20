//! The two real folders behind the mount, reached only beneath their roots. Every access the
//! daemon makes to them goes through here: an `openat2` from a root with `RESOLVE_BENEATH |
//! RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`, or an `*at` call on a folder
//! opened that way, with a single [`Name`] and no symlink followed.

use std::ffi::OsStr;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags, Stat};
use rustix::io::Errno;

use crate::policy::{Name, ProjectPath, RepoNames, Side};

const RESOLVE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::NO_XDEV);

/// The name `HEAD` has on disk in the bot's git directory, at every depth. Git takes no folder
/// without an entry named exactly `HEAD` as a repository, so git on the host takes no folder of
/// the bot's git directory as one, by any path. A ref name component cannot start with `.`, so
/// git never makes an entry of this name itself.
pub const STORED_HEAD: &str = ".foldbots-HEAD";

/// The name on disk of the entry the mount shows as `name` in a folder of `side`. `None` for
/// [`STORED_HEAD`] in the bot's git directory: it does not exist for the bot.
pub fn on_disk(side: Side, name: &Name) -> Option<Name> {
    if side == Side::Project {
        return Some(name.clone());
    }
    match name.as_os_str().as_bytes() {
        b"HEAD" => Name::new(OsStr::new(STORED_HEAD)),
        bytes if bytes == STORED_HEAD.as_bytes() => None,
        _ => Some(name.clone()),
    }
}

/// The name the mount shows for the entry `disk` of a folder of `side`: [`on_disk`] backwards.
/// `None` for an entry named `HEAD` on disk in the bot's git directory, which only the host can
/// have put there, and which no name through the mount reaches.
pub fn shown(side: Side, disk: &OsStr) -> Option<&OsStr> {
    if side == Side::Project {
        return Some(disk);
    }
    match disk.as_bytes() {
        b"HEAD" => None,
        bytes if bytes == STORED_HEAD.as_bytes() => Some(OsStr::new("HEAD")),
        _ => Some(disk),
    }
}

/// `FS_CASEFOLD_FL`, the folder flag of case-insensitive lookups on ext4, f2fs and tmpfs.
const FS_CASEFOLD_FL: u32 = 0x4000_0000;

/// The filesystems whose names are case-sensitive unless a folder has the casefold flag, by the
/// `f_type` of `statfs`.
const KNOWN: [(i64, &str); 5] = [
    (0xEF53, "ext4"),
    (0x5846_5342, "xfs"),
    (0x9123_683E, "btrfs"),
    (0x0102_1994, "tmpfs"),
    (0xF2F5_2010, "f2fs"),
];

/// Names of other common types, for the error that refuses them.
const OTHER: [(i64, &str); 13] = [
    (0x6573_5546, "fuse"),
    (0x6969, "nfs"),
    (0x794C_7630, "overlay"),
    (0x4d44, "vfat"),
    (0x2011_BAB0, "exfat"),
    (0x7366_746e, "ntfs3"),
    (0xFE53_4D42, "smb2"),
    (0xFF53_4D42, "cifs"),
    (0x2FC1_2FC1, "zfs"),
    (0x0102_1997, "9p"),
    (0xCA45_1A4E, "bcachefs"),
    (0x9fa0, "proc"),
    (0x7371_7368, "squashfs"),
];

/// Who a file is: the backing folder it lives in, and its device and inode there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub side: Side,
    pub dev: u64,
    pub ino: u64,
}

/// One backing folder's root.
pub struct Root {
    fd: OwnedFd,
    side: Side,
    dev: u64,
    ino: u64,
}

impl Root {
    /// Opens a backing folder once, as an `O_PATH` handle every later access starts from. A
    /// symlink is not followed.
    pub fn new(path: &Path, side: Side) -> Result<Root, Errno> {
        let fd = fs::open(
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )?;
        let stat = fs::fstat(&fd)?;
        Ok(Root {
            fd,
            side,
            dev: stat.st_dev,
            ino: stat.st_ino,
        })
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn dev(&self) -> u64 {
        self.dev
    }

    pub fn key(&self) -> Key {
        Key {
            side: self.side,
            dev: self.dev,
            ino: self.ino,
        }
    }

    /// The filesystem's type name when its names are case-sensitive by default, or the name (or
    /// number) of a type the daemon does not know as such.
    pub fn filesystem(&self) -> Result<Result<&'static str, String>, Errno> {
        let kind: i64 = fs::fstatfs(&self.fd)?.f_type;
        if let Some((_, name)) = KNOWN.iter().find(|(magic, _)| *magic == kind) {
            return Ok(Ok(name));
        }
        Ok(Err(match OTHER.iter().find(|(magic, _)| *magic == kind) {
            Some((_, name)) => (*name).to_string(),
            None => format!("of type {kind:#x}"),
        }))
    }

    /// The root as a readable folder, for calls that refuse an `O_PATH` descriptor.
    pub fn open_readable(&self) -> Result<OwnedFd, Errno> {
        self.open(
            &ProjectPath::root(),
            OFlags::RDONLY | OFlags::DIRECTORY,
            Mode::empty(),
        )
    }

    pub fn fd(&self) -> &OwnedFd {
        &self.fd
    }

    /// Opens a path beneath this root, given by the names the mount shows. Fails rather than
    /// follow a symlink, leave the root, or cross into another mount.
    pub fn open(&self, path: &ProjectPath, flags: OFlags, mode: Mode) -> Result<OwnedFd, Errno> {
        let mut disk = ProjectPath::root();
        for name in path.components() {
            disk = disk.join(&on_disk(self.side, name).ok_or(Errno::NOENT)?);
        }
        retry(|| {
            fs::openat2(
                &self.fd,
                disk.to_os_string(),
                flags | OFlags::CLOEXEC,
                mode,
                RESOLVE,
            )
        })
    }

    /// The key of what `stat` describes. `EXDEV` for anything on another filesystem than the
    /// root's, such as a btrfs subvolume, so inode numbers on one side never collide.
    pub fn key_of(&self, stat: &Stat) -> Result<Key, Errno> {
        if stat.st_dev != self.dev {
            return Err(Errno::XDEV);
        }
        Ok(Key {
            side: self.side,
            dev: stat.st_dev,
            ino: stat.st_ino,
        })
    }
}

/// Both backing folders.
pub struct Backing {
    project: Root,
    git: Root,
}

impl Backing {
    pub fn new(project: Root, git: Root) -> Backing {
        Backing { project, git }
    }

    pub fn root(&self, side: Side) -> &Root {
        match side {
            Side::Project => &self.project,
            Side::BotGit => &self.git,
        }
    }
}

/// Opens one entry of a folder this module opened, under the same rules.
pub fn open_in(dir: &OwnedFd, name: &Name, flags: OFlags, mode: Mode) -> Result<OwnedFd, Errno> {
    retry(|| {
        fs::openat2(
            dir,
            name.as_os_str(),
            flags | OFlags::CLOEXEC,
            mode,
            RESOLVE,
        )
    })
}

/// The entry `name` in `dir`, as it is: a symlink is not followed.
pub fn stat_in(dir: &impl AsFd, name: &Name) -> Result<Stat, Errno> {
    fs::statat(dir, name.as_os_str(), AtFlags::SYMLINK_NOFOLLOW)
}

/// Which of git's repository names `dir` holds, looked up as git looks them up: the filesystem
/// folds letter case where the folder does. A name that cannot be looked up counts as present, so
/// what the daemon cannot see is judged as a repository.
pub fn repo_names(dir: &impl AsFd) -> RepoNames {
    let [head, commondir, objects, refs] = RepoNames::NAMES.map(|name| {
        !matches!(
            fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
            Err(Errno::NOENT)
        )
    });
    RepoNames {
        head,
        commondir,
        objects,
        refs,
    }
}

/// Whether git takes `dir` as a repository: [`repo_names`], with one lookup when `HEAD` is not
/// there.
pub fn is_repository(dir: &impl AsFd) -> bool {
    !matches!(
        fs::statat(dir, "HEAD", AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    ) && repo_names(dir).is_repository()
}

/// Whether lookups in this folder ignore letter case, `None` when its flags cannot be read.
pub fn casefold_flag(dir: &impl AsFd) -> Option<bool> {
    match fs::ioctl_getflags(dir) {
        Ok(flags) => Some(flags.bits() & FS_CASEFOLD_FL != 0),
        Err(Errno::NOTTY | Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => Some(false),
        Err(_) => None,
    }
}

/// [`casefold_flag`], where a folder whose flags cannot be read counts as case-insensitive: the
/// caller then refuses what it cannot judge.
pub fn casefolded(dir: &impl AsFd) -> bool {
    casefold_flag(dir).unwrap_or(true)
}

/// `openat2` with `RESOLVE_BENEATH` may answer `EAGAIN` while a rename races it.
fn retry(mut open: impl FnMut() -> Result<OwnedFd, Errno>) -> Result<OwnedFd, Errno> {
    let mut tries = 0;
    loop {
        match open() {
            Err(Errno::AGAIN) if tries < 8 => tries += 1,
            other => return other,
        }
    }
}
