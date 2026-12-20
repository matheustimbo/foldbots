//! The real project folder, reached only beneath its root. Every access the daemon makes to it
//! goes through here: an `openat2` from the root with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
//! RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`, or an `*at` call on a folder opened that way, with a
//! single [`Name`] and no symlink followed.

use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags, Stat};
use rustix::io::Errno;

use crate::policy::{Name, ProjectPath};

const RESOLVE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::NO_XDEV);

/// `FS_CASEFOLD_FL`, the folder flag of case-insensitive lookups on ext4, f2fs and tmpfs.
const FS_CASEFOLD_FL: u32 = 0x4000_0000;

/// FUSE's node id for the root folder.
pub const ROOT_NODE: u64 = 1;

pub struct Backing {
    root: OwnedFd,
    dev: u64,
    root_ino: u64,
}

impl Backing {
    pub fn open(project: &Path) -> Result<Backing, Errno> {
        let root = fs::open(
            project,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let stat = fs::fstat(&root)?;
        Ok(Backing {
            root,
            dev: stat.st_dev,
            root_ino: stat.st_ino,
        })
    }

    /// Opens a project path. Fails rather than follow a symlink, leave the root, or cross into
    /// another mount.
    pub fn open_path(
        &self,
        path: &ProjectPath,
        flags: OFlags,
        mode: Mode,
    ) -> Result<OwnedFd, Errno> {
        retry(|| {
            fs::openat2(
                &self.root,
                path.to_os_string(),
                flags | OFlags::CLOEXEC,
                mode,
                RESOLVE,
            )
        })
    }

    /// Opens one entry of a folder this module opened, under the same rules.
    pub fn open_in(
        &self,
        dir: &OwnedFd,
        name: &Name,
        flags: OFlags,
        mode: Mode,
    ) -> Result<OwnedFd, Errno> {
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

    /// The folder at `path`, checked to be the node `node`.
    pub fn open_dir(&self, path: &ProjectPath, node: u64) -> Result<OwnedFd, Errno> {
        let dir = self.open_path(path, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?;
        self.check_node(&fs::fstat(&dir)?, node)?;
        Ok(dir)
    }

    /// The entry `name` in `dir`, as it is: a symlink is not followed.
    pub fn stat_in(&self, dir: &OwnedFd, name: &Name) -> Result<Stat, Errno> {
        fs::statat(dir, name.as_os_str(), AtFlags::SYMLINK_NOFOLLOW)
    }

    pub fn stat_root(&self) -> Result<Stat, Errno> {
        fs::fstat(&self.root)
    }

    /// The FUSE node id of what `stat` describes: its inode number, so that `st_ino` through the
    /// mount matches the real one, and git's index stays valid on both sides. `EXDEV` for
    /// anything on another filesystem, where inode numbers could collide.
    pub fn node_of(&self, stat: &Stat) -> Result<u64, Errno> {
        if stat.st_dev != self.dev {
            return Err(Errno::XDEV);
        }
        if stat.st_ino == self.root_ino {
            return Ok(ROOT_NODE);
        }
        if stat.st_ino == ROOT_NODE {
            // Only the root may have the root's node id.
            return Err(Errno::IO);
        }
        Ok(stat.st_ino)
    }

    pub fn check_node(&self, stat: &Stat, node: u64) -> Result<(), Errno> {
        if self.node_of(stat)? == node {
            Ok(())
        } else {
            Err(Errno::STALE)
        }
    }

    pub fn root(&self) -> &OwnedFd {
        &self.root
    }

    pub fn root_ino(&self) -> u64 {
        self.root_ino
    }

    /// The root as a readable folder, for calls that refuse an `O_PATH` descriptor.
    pub fn open_root(&self) -> Result<OwnedFd, Errno> {
        self.open_path(
            &ProjectPath::root(),
            OFlags::RDONLY | OFlags::DIRECTORY,
            Mode::empty(),
        )
    }
}

/// Whether lookups in this folder ignore letter case. A folder that cannot be read counts as
/// case-insensitive: the caller then refuses what it cannot judge.
pub fn casefolded(dir: &impl AsFd) -> bool {
    match fs::ioctl_getflags(dir) {
        Ok(flags) => flags.bits() & FS_CASEFOLD_FL != 0,
        Err(Errno::NOTTY | Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => false,
        Err(_) => true,
    }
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
