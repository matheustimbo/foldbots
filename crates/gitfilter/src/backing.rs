//! The two real folders behind the mount, reached only beneath their roots. Every access the
//! daemon makes to them goes through here: an `openat2` from a root with `RESOLVE_BENEATH |
//! RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`, or an `*at` call on a folder
//! opened that way, with a single [`Name`] and no symlink followed.

use std::ffi::OsStr;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, ResolveFlags, Stat};
use rustix::io::Errno;

use crate::limits::WALK_ENTRIES;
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
    /// Opens a backing folder once, as an `O_PATH` handle every later access starts from. No
    /// symlink is followed, in any place of the path: whoever may write above the folder could
    /// have put one there after the caller checked the path. So the caller names the folder as it
    /// resolves.
    pub fn new(path: &Path, side: Side) -> Result<Root, Errno> {
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let resolve = ResolveFlags::NO_SYMLINKS;
        let fd = retry(|| fs::openat2(fs::CWD, path, flags, Mode::empty(), resolve))?;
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

    /// Whether lookups in this root ignore ASCII letter case, told by looking up a name with its
    /// letter case swapped: an entry of the root, or else the root's own name (`path`'s last
    /// component) in its parent on the same filesystem. Answers with the name it tried, or
    /// `None` when there is no name to try.
    pub fn ignores_case(&self, path: &Path) -> Result<Option<(bool, String)>, Errno> {
        let tried = |name: &OsStr, answer: Option<bool>| {
            answer.map(|answer| (answer, name.to_string_lossy().into_owned()))
        };
        let mut dir = fs::Dir::new(self.open_readable()?)?;
        while let Some(entry) = dir.read() {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if let Some(answer) = tried(name, swapped_is_same(&self.fd, name)?) {
                return Ok(Some(answer));
            }
        }
        let canonical = path.canonicalize().map_err(|_| Errno::NOENT)?;
        let (Some(parent), Some(name)) = (canonical.parent(), canonical.file_name()) else {
            return Ok(None);
        };
        let parent = fs::open(parent, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?;
        if fs::fstat(&parent)?.st_dev != self.dev {
            return Ok(None);
        }
        Ok(tried(name, swapped_is_same(&parent, name)?))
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
        self.open_disk(&disk, flags, mode)
    }

    /// The path of an entry named `HEAD` on disk at or below this root, if there is one: in the
    /// bot's git directory only the host can have put it there. Symlinks are not followed. Past
    /// [`WALK_ENTRIES`] entries, below [`crate::limits::PATH_DEPTH`] folders, or on another
    /// filesystem, the answer is `EXDEV`.
    pub fn find_head(&self) -> Result<Option<ProjectPath>, Errno> {
        let mut pending = vec![ProjectPath::root()];
        let mut seen = 0usize;
        while let Some(path) = pending.pop() {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK;
            let mut dir = fs::Dir::new(self.open_disk(&path, flags, Mode::empty())?)?;
            while let Some(entry) = dir.read() {
                let entry = entry?;
                let bytes = entry.file_name().to_bytes();
                if bytes == b"." || bytes == b".." {
                    continue;
                }
                seen += 1;
                if seen > WALK_ENTRIES {
                    return Err(Errno::XDEV);
                }
                let name = Name::new(OsStr::from_bytes(bytes)).ok_or(Errno::IO)?;
                let below = path.join(&name);
                if bytes == b"HEAD" {
                    return Ok(Some(below));
                }
                if is_folder(entry.file_type(), || stat_in(&dir.fd()?, &name))? {
                    if !below.fits() {
                        return Err(Errno::XDEV);
                    }
                    pending.push(below);
                }
            }
        }
        Ok(None)
    }

    /// Opens a path beneath this root, given by the names on disk.
    fn open_disk(&self, disk: &ProjectPath, flags: OFlags, mode: Mode) -> Result<OwnedFd, Errno> {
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

/// Whether a listed entry of type `kind` is a folder, asking `stat` when the listing does not
/// say.
pub fn is_folder(
    kind: FileType,
    stat: impl FnOnce() -> Result<Stat, Errno>,
) -> Result<bool, Errno> {
    Ok(match kind {
        FileType::Directory => true,
        FileType::Unknown => FileType::from_raw_mode(stat()?.st_mode) == FileType::Directory,
        _ => false,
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
    let [head, commondir, objects, refs] = RepoNames::NAMES.map(|name| present(dir, name));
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
    present(dir, "HEAD") && repo_names(dir).is_repository()
}

/// [`is_repository`] for a change of `dir`'s mode alone, which shows or hides names but changes
/// none: a folder that cannot be searched is none, since git, which runs as the same user, sees
/// none of its names either. So the bot can undo its own `chmod 000`.
pub fn is_repository_to_a_mode_change(dir: &impl AsFd) -> bool {
    fs::accessat(dir, ".", fs::Access::EXEC_OK, AtFlags::EACCESS).is_ok() && is_repository(dir)
}

/// Whether `name` is in `dir`, for [`repo_names`].
fn present(dir: &impl AsFd, name: &str) -> bool {
    !matches!(
        fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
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

/// Whether `name` in `dir`, looked up with its ASCII letter case swapped, is the same file: the
/// folder ignores letter case. `None` when `name` has no ASCII letter, or is a file with more than
/// one link, whose other name might differ only in case.
fn swapped_is_same(dir: &impl AsFd, name: &OsStr) -> Result<Option<bool>, Errno> {
    let bytes = name.as_bytes();
    if !bytes.iter().any(u8::is_ascii_alphabetic) {
        return Ok(None);
    }
    let swapped: Vec<u8> = bytes
        .iter()
        .map(|b| match b {
            b'a'..=b'z' => b.to_ascii_uppercase(),
            _ => b.to_ascii_lowercase(),
        })
        .collect();
    let original = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let other = match fs::statat(dir, OsStr::from_bytes(&swapped), AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => return Ok(Some(false)),
        other => other?,
    };
    if (other.st_dev, other.st_ino) != (original.st_dev, original.st_ino) {
        return Ok(Some(false));
    }
    let folder = fs::FileType::from_raw_mode(original.st_mode) == fs::FileType::Directory;
    Ok((folder || original.st_nlink == 1).then_some(true))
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs as stdfs;

    use super::*;

    fn ignores_case(dir: &Path) -> Option<(bool, String)> {
        Root::new(dir, Side::Project)
            .unwrap()
            .ignores_case(dir)
            .unwrap()
    }

    /// A link is not followed in any place of the path: who may write above the folder could put one there.
    #[test]
    fn a_link_anywhere_on_the_way_is_not_followed() {
        let base = tempfile::tempdir().unwrap();
        let base = base.path().canonicalize().unwrap();
        stdfs::create_dir_all(base.join("real/src")).unwrap();
        std::os::unix::fs::symlink("real", base.join("above")).unwrap();
        std::os::unix::fs::symlink("src", base.join("real/last")).unwrap();
        let open = |path: &str| Root::new(&base.join(path), Side::Project).map(drop);
        assert_eq!(open("real/src"), Ok(()));
        assert_eq!(open("above/src"), Err(Errno::LOOP));
        assert_eq!(open("real/last"), Err(Errno::LOOP));
    }

    /// E4: the start finds a `HEAD` at any depth of the bot's git directory, below folders by
    /// their names on disk, and refuses past the walk's bound.
    #[test]
    fn a_head_is_found_at_any_depth_within_the_bound() {
        let base = tempfile::tempdir().unwrap();
        let find = || Root::new(base.path(), Side::BotGit).unwrap().find_head();
        let deep = base.path().join("x").join(STORED_HEAD).join("y");
        stdfs::create_dir_all(&deep).unwrap();
        assert_eq!(find(), Ok(None));
        stdfs::write(deep.join("HEAD"), "").unwrap();
        let found = find().unwrap().unwrap().to_os_string();
        assert_eq!(found, OsStr::new("x/.foldbots-HEAD/y/HEAD"));
        stdfs::remove_file(deep.join("HEAD")).unwrap();
        // The three folders count as entries.
        for i in 0..WALK_ENTRIES - 3 {
            stdfs::write(deep.join(i.to_string()), "").unwrap();
        }
        assert_eq!(find(), Ok(None));
        stdfs::write(deep.join("one-more"), "").unwrap();
        assert_eq!(find(), Err(Errno::XDEV));

        let tall = tempfile::tempdir().unwrap();
        let mut at = tall.path().to_path_buf();
        for _ in 0..crate::limits::PATH_DEPTH {
            at.push("d");
        }
        stdfs::create_dir_all(&at).unwrap();
        let find = || Root::new(tall.path(), Side::BotGit).unwrap().find_head();
        assert_eq!(find(), Ok(None));
        stdfs::create_dir(at.join("d")).unwrap();
        assert_eq!(find(), Err(Errno::XDEV));
    }

    /// D3: the start tells a case-sensitive folder by an entry, or by its own name in its parent.
    #[test]
    fn a_case_sensitive_folder_is_told_by_a_name() {
        let base = tempfile::tempdir().unwrap();
        let with_entry = base.path().join("1");
        stdfs::create_dir(&with_entry).unwrap();
        stdfs::write(with_entry.join("Readme"), "").unwrap();
        assert_eq!(ignores_case(&with_entry), Some((false, "Readme".into())));
        let empty = base.path().join("empty");
        stdfs::create_dir(&empty).unwrap();
        assert_eq!(ignores_case(&empty), Some((false, "empty".into())));
        let nameless = base.path().join("2");
        stdfs::create_dir(&nameless).unwrap();
        assert_eq!(ignores_case(&nameless), None);
        // Two links whose names differ only in case tell nothing.
        let links = base.path().join("3");
        stdfs::create_dir(&links).unwrap();
        stdfs::write(links.join("a"), "").unwrap();
        stdfs::hard_link(links.join("a"), links.join("A")).unwrap();
        assert_eq!(ignores_case(&links), None);
    }
}
