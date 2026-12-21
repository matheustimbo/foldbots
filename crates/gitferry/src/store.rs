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

use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use rustix::fs::{CWD, FlockOperation, Mode, OFlags, RenameFlags};

use crate::error::Error;

const PREFIX: &str = "foldbots-incoming-";
const MOVED: &str = "moved";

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
    /// A whole pack of that name was there already, holding the same objects: nothing moved.
    Present,
}

/// A staging folder inside the owner's object folder. Dropped, it is removed, then its lock goes.
pub(crate) struct Staging {
    dir: tempfile::TempDir,
    moved: File,
    _lock: File,
}

impl Staging {
    /// Sweeps the leftovers of dead imports out of `objects`, then makes a staging folder there,
    /// on the filesystem of `objects/pack`, so a move is a rename.
    pub(crate) fn new(objects: &Path) -> Result<Self, Error> {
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
                "{} is on another filesystem than {}, so a pack could not move in whole; \
                 nothing was written",
                objects.display(),
                pack.display()
            )));
        }
        Ok(Self {
            dir,
            moved,
            _lock: lock,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Gives the pack `staged` (its `.idx` and `.rev` beside it), which git named `name`, the
    /// modes `shared` makes, and moves it into `into`, index last, so git sees it whole or not
    /// at all. A move never replaces a file; one that fails takes back only what this call moved,
    /// and none of it once an index of that name is in place.
    pub(crate) fn land(
        &mut self,
        staged: &Path,
        name: &str,
        into: &Path,
        shared: Shared,
    ) -> Result<Landed, Error> {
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
            std::fs::set_permissions(&from, PermissionsExt::from_mode(shared.mode(given)))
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
                Err(error) => {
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
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn shared_settings_are_read_as_git_reads_them() {
        // Each row as git 2.56.1 read it (exp3/pack-modes-values*.log, config-valueless-*.log).
        let rows: [(Option<&[u8]>, Option<Shared>); 24] = [
            (None, Some(Shared::Group)),
            (Some(b""), Some(Shared::Umask)),
            (Some(b"umask"), Some(Shared::Umask)),
            (Some(b"false"), Some(Shared::Umask)),
            (Some(b"OFF"), Some(Shared::Umask)),
            (Some(b"0"), Some(Shared::Umask)),
            (Some(b"00"), Some(Shared::Umask)),
            (Some(b"group"), Some(Shared::Group)),
            (Some(b"TRUE"), Some(Shared::Group)),
            (Some(b"Yes"), Some(Shared::Group)),
            (Some(b"01"), Some(Shared::Group)),
            (Some(b"all"), Some(Shared::All)),
            (Some(b"everybody"), Some(Shared::All)),
            (Some(b"02"), Some(Shared::All)),
            (Some(b"0640"), Some(Shared::Perm(0o640))),
            (Some(b"06640"), Some(Shared::Perm(0o640))),
            (Some(b"1777"), Some(Shared::Perm(0o777))),
            (Some(b"0400"), None),
            (Some(b"10"), None),
            (Some(b"Umask"), None),
            (Some(b"WORLD"), None),
            (Some(b" true"), None),
            (Some(b"0o640"), None),
            (Some(b"0644x"), None),
        ];
        for (value, read) in rows {
            assert_eq!(
                Shared::parse(value),
                read,
                "{:?}",
                value.map(String::from_utf8_lossy)
            );
        }
        // And the modes each gives a pack written 0644 or 0444 (umask 022) or 0400 (umask 077).
        assert_eq!(Shared::Umask.mode(0o644), 0o444);
        assert_eq!(Shared::Umask.mode(0o400), 0o400);
        assert_eq!(Shared::Group.mode(0o400), 0o440);
        assert_eq!(Shared::All.mode(0o400), 0o444);
        assert_eq!(Shared::Perm(0o640).mode(0o444), 0o440);
        assert_eq!(Shared::Perm(0o600).mode(0o444), 0o400);
    }

    fn objects() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let objects = dir.path().join("objects");
        std::fs::create_dir_all(objects.join("pack")).expect("mkdir");
        (dir, objects)
    }

    /// A pack's three files, made up, staged in `staging` as `incoming`.
    fn staged(staging: &Staging) -> PathBuf {
        let pack = staging.path().join("incoming.pack");
        for ext in ["pack", "rev", "idx"] {
            // A file a failed move left here is read-only by then.
            let _ = std::fs::remove_file(pack.with_extension(ext));
            std::fs::write(pack.with_extension(ext), ext).expect("write");
        }
        pack
    }

    /// What a process death does to a staging folder: its lock goes, the folder stays.
    fn die(staging: Staging) -> PathBuf {
        let Staging { dir, moved, _lock } = staging;
        drop((moved, _lock));
        dir.keep()
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_dead_imports_leftovers_go_and_nothing_else_does() {
        let (_dir, objects) = objects();
        let pack = objects.join("pack");
        // A dead import that moved a whole pack, one that died before its index moved, and one
        // that died while it checked its pack.
        let mut whole = Staging::new(&objects).expect("staging");
        let at = staged(&whole);
        assert_eq!(
            whole.land(&at, "aa", &pack, Shared::Umask),
            Ok(Landed::Moved)
        );
        die(whole);
        let mut halfway = Staging::new(&objects).expect("staging");
        let at = staged(&halfway);
        assert_eq!(
            halfway.land(&at, "bb", &pack, Shared::Umask),
            Ok(Landed::Moved)
        );
        std::fs::remove_file(pack.join("pack-bb.idx")).expect("rm");
        die(halfway);
        let checking = Staging::new(&objects).expect("staging");
        staged(&checking);
        die(checking);
        // Not this crate's to remove: a live import's folder, a folder with no list, a pack
        // nobody listed, and listed names that are not a pack's.
        let live = Staging::new(&objects).expect("staging");
        staged(&live);
        std::fs::create_dir(objects.join("foldbots-incoming-unlisted")).expect("mkdir");
        std::fs::write(pack.join("pack-cc.pack"), "theirs").expect("write");
        let odd = objects.join("foldbots-incoming-odd");
        std::fs::create_dir(&odd).expect("mkdir");
        std::fs::write(
            odd.join(MOVED),
            "../config\npack-zz.pack\npack-cc.pack.x\npack-ee.keep\n",
        )
        .expect("w");
        std::fs::write(pack.join("pack-ee.keep"), "").expect("write");
        std::fs::write(objects.join("config"), "").expect("write");
        let live_path = live.path().to_owned();

        let next = Staging::new(&objects).expect("staging");
        // Another test's thread forking a child holds, until the child's exec, a copy of every
        // descriptor, a dead import's lock included: the sweep then leaves that folder for a
        // later import. Sweep again until no such copy is held.
        for _ in 0..100 {
            if !pack.join("pack-bb.pack").exists() && listing(&objects).len() == 5 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            sweep(&objects);
        }

        assert_eq!(
            listing(&pack),
            [
                "pack-aa.idx",
                "pack-aa.pack",
                "pack-aa.rev",
                "pack-cc.pack",
                "pack-ee.keep"
            ]
        );
        let mut folders: Vec<String> = listing(&objects)
            .into_iter()
            .filter(|n| n.starts_with(PREFIX))
            .collect();
        folders.sort();
        let mut expected = vec![
            "foldbots-incoming-unlisted".to_owned(),
            live_path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned(),
            next.path()
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned(),
        ];
        expected.sort();
        assert_eq!(folders, expected);
        assert!(objects.join("config").exists());
        assert_eq!(
            listing(&live_path),
            ["incoming.idx", "incoming.pack", "incoming.rev", MOVED]
        );
        drop(live);
        drop(next);
    }

    #[test]
    fn a_failed_move_takes_back_only_what_it_moved() {
        let (_dir, objects) = objects();
        let pack = objects.join("pack");
        let mut staging = Staging::new(&objects).expect("staging");
        let at = staged(&staging);
        // A folder where the index goes: its move fails, after the `.pack` and `.rev`.
        std::fs::create_dir(pack.join("pack-dd.idx")).expect("mkdir");
        assert!(matches!(
            staging.land(&at, "dd", &pack, Shared::Umask),
            Err(Error::Failed(_))
        ));
        assert_eq!(listing(&pack), ["pack-dd.idx"]);
        // A `.pack` of that name already there, not this call's: nothing moves, it stays.
        std::fs::remove_dir(pack.join("pack-dd.idx")).expect("rm");
        std::fs::write(pack.join("pack-dd.pack"), "theirs").expect("write");
        let at = staged(&staging);
        assert!(matches!(
            staging.land(&at, "dd", &pack, Shared::Umask),
            Err(Error::Failed(_))
        ));
        assert_eq!(listing(&pack), ["pack-dd.pack"]);
        assert_eq!(
            std::fs::read(pack.join("pack-dd.pack")).expect("read"),
            b"theirs"
        );
        // A whole pack of that name: nothing moves.
        std::fs::write(pack.join("pack-dd.idx"), "theirs").expect("write");
        let at = staged(&staging);
        assert_eq!(
            staging.land(&at, "dd", &pack, Shared::Umask),
            Ok(Landed::Present)
        );
        assert_eq!(listing(&pack), ["pack-dd.idx", "pack-dd.pack"]);
    }

    /// Run by [`a_staging_folder_on_another_filesystem_is_refused`] in a mount namespace of its
    /// own, where `objects/pack` under the folder `FOLDBOTS_STORE_PROBE` names is a mount.
    #[test]
    #[ignore = "run in a mount namespace by a_staging_folder_on_another_filesystem_is_refused"]
    fn store_xdev_probe() {
        let Some(root) = std::env::var_os("FOLDBOTS_STORE_PROBE") else {
            return;
        };
        let objects = PathBuf::from(root).join("objects");
        let refused = Staging::new(&objects);
        assert!(
            matches!(&refused, Err(Error::Failed(text)) if text.contains("another filesystem")),
            "{:?}",
            refused.err()
        );
        let left: Vec<String> = listing(&objects)
            .into_iter()
            .filter(|n| n.starts_with(PREFIX))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        std::fs::write(objects.join("pack/probe-ran"), "").expect("mark");
    }

    #[test]
    fn a_staging_folder_on_another_filesystem_is_refused() {
        let (dir, objects) = objects();
        // Control: on one filesystem a staging folder is made.
        drop(Staging::new(&objects).expect("staging"));
        let script = "mount -t tmpfs lab \"$1/objects/pack\" || exit 1\n\
                      exec \"$2\" --exact store::tests::store_xdev_probe --ignored --quiet";
        if crate::mounts::in_namespace("FOLDBOTS_STORE_PROBE", dir.path(), script) {
            // The mark went to the mount, gone with the namespace: the probe left nothing here.
            assert_eq!(listing(&objects.join("pack")), Vec::<String>::new());
            assert_eq!(listing(&objects), ["pack"]);
        }
    }
}
