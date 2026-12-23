//! The owner's object store as an import writes to it: a staging folder inside it, where the pack
//! is written and checked; the modes git's own receive would give the pack; and the moves into
//! `objects/pack`, each refusing to replace a file, the index last.
//!
//! How a leftover is recognised. A staging folder is `objects/foldbots-incoming-<random>`. The
//! import that made it holds an exclusive `flock` on it while it lives; the kernel lets go of the
//! lock when the process dies. Its file `moved` lists, one name a line, each file the import
//! moved into `objects/pack`, written right after the move. A move never replaces a file
//! (`RENAME_NOREPLACE`), so each listed file is one the import made. Before it stages a pack, an
//! import sweeps: each `foldbots-incoming-*` folder whose lock it takes and that holds `moved` is
//! a dead import's. Each `.pack` and `.rev` listed there whose `.idx` is not in `objects/pack` is
//! removed, then the folder. A listed file whose `.idx` is there belongs to a whole pack and stays.
//! A folder with no `moved` is one being made, or one whose import died before it wrote anything
//! to `objects/pack`: it stays. A death between a move and its line leaves that one file unlisted:
//! git does not read a `.pack` that has no `.idx` (`git count-objects -v` counts it as garbage),
//! and the owner removes it by hand.
//!
//! A filesystem that does not refuse a rename over a file (`RENAME_NOREPLACE`, which some network
//! and FUSE filesystems lack) is found when the staging folder is made, by a rename tried there,
//! and refused before a pack is built.

use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::fs::{CWD, FlockOperation, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

use crate::error::Error;

const PREFIX: &str = "foldbots-incoming-";
const MOVED: &str = "moved";
/// How long a move that meets another import's `.pack` or `.rev` of the same name waits for that
/// import's `.idx`: it moves its three files one right after the other.
const ANOTHER_IMPORT: Duration = Duration::from_secs(2);

/// What `core.sharedRepository` makes of the modes of a pack git receives. Measured with git
/// 2.56.1 (`exp3/pack-modes*.log`): a pack starts read-only, `0444` less the umask; `group` adds
/// `0440`, `all` adds `0444`, and an octal mode `m` gives `m & 0444` whatever the umask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shared {
    Umask,
    Group,
    All,
    Perm(u32),
}

impl Shared {
    /// The setting the last value of `core.sharedRepository` names, `None` for the key with no
    /// `=` at all (git reads it as true), as git 2.56.1 reads each spelling
    /// (`exp3/pack-modes-values*.log`, `config-valueless-2.56.1.log`). `None` back: a value git
    /// refuses, or one this tool does not read (git also takes, say, `0x1b4` and `-1`).
    pub(crate) fn parse(value: Option<&[u8]>) -> Option<Self> {
        let Some(value) = value else {
            return Some(Self::Group);
        };
        match value {
            b"umask" => return Some(Self::Umask),
            b"group" => return Some(Self::Group),
            b"all" | b"world" | b"everybody" => return Some(Self::All),
            b"" => return Some(Self::Umask),
            _ => {}
        }
        let word = value.to_ascii_lowercase();
        match word.as_slice() {
            b"true" | b"yes" | b"on" => return Some(Self::Group),
            b"false" | b"no" | b"off" => return Some(Self::Umask),
            _ => {}
        }
        if value.len() > 8 || !value.iter().all(|b| (b'0'..=b'7').contains(b)) {
            return None;
        }
        let mode = value
            .iter()
            .fold(0u32, |mode, digit| mode * 8 + u32::from(digit - b'0'));
        match mode {
            0 => Some(Self::Umask),
            1 => Some(Self::Group),
            2 => Some(Self::All),
            // Git refuses a mode that does not let the owner read and write.
            mode if mode & 0o600 != 0o600 => None,
            mode => Some(Self::Perm(mode & 0o777)),
        }
    }

    /// The mode of a pack file written with `given`.
    fn mode(self, given: u32) -> u32 {
        let read_only = given & 0o444;
        match self {
            Self::Umask => read_only,
            Self::Group => read_only | 0o440,
            Self::All => read_only | 0o444,
            Self::Perm(mode) => mode & 0o444,
        }
    }
}

/// How a pack met `objects/pack`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Landed {
    /// Its files moved in.
    Moved,
    /// A whole pack of that name was there already, or another import of the same objects moved
    /// it in meanwhile: nothing of this import's moved.
    Present,
}

/// A staging folder inside the owner's object folder, and the modes its pack gets. Dropped, it
/// is removed, then its lock goes.
pub(crate) struct Staging {
    dir: tempfile::TempDir,
    moved: File,
    _lock: File,
    shared: Shared,
    /// [`ANOTHER_IMPORT`], but in a test that must not depend on how fast the other one is.
    another_import: Duration,
}

impl Staging {
    /// Sweeps the leftovers of dead imports out of `objects`, then makes a staging folder there,
    /// on the filesystem of `objects/pack`, so a move is a rename, and on one that refuses a
    /// rename over a file. Its pack will get the modes `shared` makes.
    pub(crate) fn new(objects: &Path, shared: Shared) -> Result<Self, Error> {
        sweep(objects);
        let failed = |e: std::io::Error| Error::Failed(format!("the staging folder: {e}"));
        let dir = tempfile::Builder::new()
            .prefix(PREFIX)
            .tempdir_in(objects)
            .map_err(failed)?;
        let lock = File::open(dir.path()).map_err(failed)?;
        rustix::fs::flock(&lock, FlockOperation::LockExclusive).map_err(|e| failed(e.into()))?;
        let moved = File::options()
            .append(true)
            .create_new(true)
            .open(dir.path().join(MOVED))
            .map_err(failed)?;
        let pack = objects.join("pack");
        let device = |path: &Path| std::fs::metadata(path).map(|m| m.dev()).map_err(failed);
        if device(dir.path())? != device(&pack)? {
            return Err(Error::Failed(format!(
                "{} is on another filesystem than {}, so a pack could not move in whole; the \
                 staging folder made to find out was removed, and nothing reached objects/pack",
                objects.display(),
                pack.display()
            )));
        }
        refuses_replacing(dir.path()).map_err(|said| {
            Error::Failed(format!(
                "the filesystem of {} does not refuse a rename over a file (RENAME_NOREPLACE: \
                 {said}), so a pack could not move in without replacing another's; the staging \
                 folder made to find out, and the two files it renamed, were removed, and nothing \
                 reached objects/pack",
                objects.display()
            ))
        })?;
        Ok(Self {
            dir,
            moved,
            _lock: lock,
            shared,
            another_import: ANOTHER_IMPORT,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Gives the pack `staged` (its `.idx` and `.rev` beside it), which git named `name`, the
    /// modes the folder was made with, and moves it into `into`, index last, so git sees it whole
    /// or not at all. A move never replaces a file. One that meets another import's `.pack` or
    /// `.rev` of that name waits [`ANOTHER_IMPORT`] for its `.idx`, and the pack is then
    /// present. One that fails takes back only what this call moved, and none of it once an
    /// index of that name is in place.
    pub(crate) fn land(&mut self, staged: &Path, name: &str, into: &Path) -> Result<Landed, Error> {
        let failed = |e: std::io::Error| Error::Failed(format!("moving the pack in: {e}"));
        let mut files = Vec::new();
        for ext in ["pack", "rev", "idx"] {
            let from = staged.with_extension(ext);
            if ext == "rev" && !from.exists() {
                continue;
            }
            let given = std::fs::metadata(&from)
                .map_err(failed)?
                .permissions()
                .mode();
            std::fs::set_permissions(&from, PermissionsExt::from_mode(self.shared.mode(given)))
                .map_err(failed)?;
            files.push((from, format!("pack-{name}.{ext}")));
        }
        let whole = |idx: &Path| std::fs::symlink_metadata(idx).is_ok_and(|m| m.is_file());
        let idx = into.join(format!("pack-{name}.idx"));
        if whole(&idx) {
            return Ok(Landed::Present);
        }
        let mut moved = Vec::new();
        for (from, file) in files {
            let to = into.join(&file);
            let result = rustix::fs::renameat_with(CWD, &from, CWD, &to, RenameFlags::NOREPLACE)
                .map_err(std::io::Error::from)
                .and_then(|()| {
                    moved.push(to.clone());
                    writeln!(self.moved, "{file}")
                });
            match result {
                Ok(()) => {}
                // Another import of the same objects moved its index in between: the pack is
                // whole.
                Err(_) if file.ends_with(".idx") && whole(&idx) => return Ok(Landed::Moved),
                // Another import of the same objects is moving its files in: its index comes
                // next.
                Err(error)
                    if error.kind() == std::io::ErrorKind::AlreadyExists
                        && !file.ends_with(".idx")
                        && waited_for(&idx, self.another_import, whole) =>
                {
                    return Ok(if moved.is_empty() {
                        Landed::Present
                    } else {
                        Landed::Moved
                    });
                }
                Err(error) => {
                    // Git's own receive takes a pack file already there as its own and goes on
                    // to move its index in (`finalize_object_file` in git 2.43.0's
                    // `object-file.c` accepts `EEXIST`), so once an index of that name is in
                    // place, what this call moved may belong to that whole pack.
                    if !whole(&idx) {
                        for done in moved {
                            let _ = std::fs::remove_file(done);
                        }
                    }
                    return Err(failed(error));
                }
            }
        }
        Ok(Landed::Moved)
    }
}

/// Whether `idx` becomes whole within `wait`.
fn waited_for(idx: &Path, wait: Duration, whole: impl Fn(&Path) -> bool) -> bool {
    let until = Instant::now() + wait;
    while !whole(idx) {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Whether a rename over a file with `RENAME_NOREPLACE` is refused (`EEXIST`) in `dir`, as a
/// move into `objects/pack` needs; what the filesystem did otherwise.
fn refuses_replacing(dir: &Path) -> Result<(), String> {
    let [from, to] = ["probe-from", "probe-to"].map(|name| dir.join(name));
    for path in [&from, &to] {
        File::create_new(path).map_err(|e| e.to_string())?;
    }
    let renamed = rustix::fs::renameat_with(CWD, &from, CWD, &to, RenameFlags::NOREPLACE);
    for path in [&from, &to] {
        let _ = std::fs::remove_file(path);
    }
    match renamed {
        Err(Errno::EXIST) => Ok(()),
        Err(errno) => Err(std::io::Error::from(errno).to_string()),
        Ok(()) => Err("it replaced the file".into()),
    }
}

/// Removes what dead imports left in `objects`: see the module's docs. Best effort: what it
/// cannot read or remove stays.
fn sweep(objects: &Path) {
    let Ok(entries) = std::fs::read_dir(objects) else {
        return;
    };
    for entry in entries.flatten() {
        let folder = entry.file_name();
        if !folder.to_string_lossy().starts_with(PREFIX)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let path = entry.path();
        let Ok(lock) = rustix::fs::open(
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            continue;
        };
        if rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
            continue;
        }
        let Ok(listed) = std::fs::read_to_string(path.join(MOVED)) else {
            continue;
        };
        let pack = objects.join("pack");
        for file in listed.lines().filter(|file| is_pack_file(file)) {
            let Some((stem, _)) = file.rsplit_once('.') else {
                continue;
            };
            if !pack.join(format!("{stem}.idx")).exists() {
                let _ = std::fs::remove_file(pack.join(file));
            }
        }
        let _ = std::fs::remove_dir_all(&path);
    }
}

/// `pack-<hex>.pack`, `.rev` or `.idx`: a name a staging folder lists.
fn is_pack_file(file: &str) -> bool {
    let Some(rest) = file.strip_prefix("pack-") else {
        return false;
    };
    let Some((hex, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && ["pack", "rev", "idx"].contains(&ext)
}

#[cfg(test)]
mod tests;
