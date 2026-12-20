//! A folder listing, read from the real folder as the kernel asks for it, never copied whole.
//!
//! The offsets the kernel sees are positions in the listing as this daemon shows it. A request at
//! the position the last one stopped at goes on reading; any other position reads the folder again
//! from its start, which costs time but never shows an entry twice in one pass, and is refused
//! past [`SEEK_ENTRIES`].

use std::ffi::{OsStr, OsString};
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;

use rustix::fs::{AtFlags, Dir, FileType};
use rustix::io::Errno;

use crate::backing::shown;
use crate::limits::SEEK_ENTRIES;
use crate::policy::Side;

/// One entry of the listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The real inode number, in the listing's backing folder.
    pub ino: u64,
    pub kind: FileType,
    pub name: OsString,
    /// The mount's `.git`, the bot's git directory: it has no inode in this folder.
    pub git_root: bool,
}

pub struct Listing {
    dir: Dir,
    side: Side,
    /// The mount's root: its listing shows the bot's git directory as `.git`, and no entry of
    /// the project named `.git` in any letter case.
    root: bool,
    /// Entries shown so far in this pass.
    pos: u64,
    /// The entry the last request could not fit, shown first by the next.
    pending: Option<Entry>,
    injected: bool,
}

impl Listing {
    /// `fd` is the folder, opened to read, in the backing folder `side`. `root` when it is the
    /// mount's root.
    pub fn new(fd: OwnedFd, side: Side, root: bool) -> Result<Listing, Errno> {
        Ok(Listing {
            dir: Dir::new(fd)?,
            side,
            root,
            pos: 0,
            pending: None,
            injected: false,
        })
    }

    /// Shows entries from position `offset` until `add` says the reply is full. `add` gets the
    /// entry and the offset of the one after it.
    pub fn fill(
        &mut self,
        offset: u64,
        mut add: impl FnMut(&Entry, u64) -> bool,
    ) -> Result<(), Errno> {
        if offset != self.pos {
            // Reaching it means reading the folder again from its start, under the daemon's lock.
            if offset > SEEK_ENTRIES {
                return Err(Errno::INVAL);
            }
            self.dir.rewind();
            self.pos = 0;
            self.pending = None;
            self.injected = false;
            while self.pos < offset {
                if self.next()?.is_none() {
                    return Ok(());
                }
                self.pos += 1;
            }
        }
        loop {
            let entry = match self.pending.take() {
                Some(entry) => entry,
                None => match self.next()? {
                    Some(entry) => entry,
                    None => return Ok(()),
                },
            };
            if add(&entry, self.pos + 1) {
                self.pending = Some(entry);
                return Ok(());
            }
            self.pos += 1;
        }
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn fd(&self) -> Result<BorrowedFd<'_>, Errno> {
        self.dir.fd()
    }

    fn next(&mut self) -> Result<Option<Entry>, Errno> {
        if !self.injected {
            self.injected = true;
            if self.root {
                return Ok(Some(Entry {
                    ino: 0,
                    kind: FileType::Directory,
                    name: OsString::from(".git"),
                    git_root: true,
                }));
            }
        }
        loop {
            let Some(entry) = self.dir.read() else {
                return Ok(None);
            };
            let entry = entry?;
            let disk = OsStr::from_bytes(entry.file_name().to_bytes());
            if self.root && disk.as_bytes().eq_ignore_ascii_case(b".git") {
                continue;
            }
            let Some(name) = shown(self.side, disk) else {
                continue;
            };
            let kind = match entry.file_type() {
                FileType::Unknown => {
                    rustix::fs::statat(self.dir.fd()?, disk, AtFlags::SYMLINK_NOFOLLOW)
                        .map(|stat| FileType::from_raw_mode(stat.st_mode))
                        .unwrap_or(FileType::RegularFile)
                }
                kind => kind,
            };
            return Ok(Some(Entry {
                ino: entry.ino(),
                kind,
                name: name.to_owned(),
                git_root: false,
            }));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;

    use rustix::fs::{Mode, OFlags};

    use super::*;

    fn listing(dir: &std::path::Path, root: bool) -> Listing {
        let fd = rustix::fs::open(dir, OFlags::RDONLY | OFlags::DIRECTORY, Mode::empty()).unwrap();
        Listing::new(fd, Side::Project, root).unwrap()
    }

    /// Reads the whole listing, `per_call` entries per request, as the kernel would.
    fn read_all(l: &mut Listing, per_call: usize) -> Vec<OsString> {
        let mut names = Vec::new();
        let mut offset = 0;
        loop {
            let mut got = 0;
            l.fill(offset, |entry, next| {
                if got == per_call {
                    return true;
                }
                got += 1;
                names.push(entry.name.clone());
                offset = next;
                false
            })
            .unwrap();
            if got == 0 {
                return names;
            }
        }
    }

    #[test]
    fn a_listing_read_in_small_steps_shows_each_entry_once() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..500 {
            fs::write(dir.path().join(format!("f{i}")), "").unwrap();
        }
        let mut l = listing(dir.path(), false);
        let mut names = read_all(&mut l, 7);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 502, "500 files, . and ..");
    }

    #[test]
    fn an_offset_out_of_order_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..20 {
            fs::write(dir.path().join(format!("f{i}")), "").unwrap();
        }
        let mut l = listing(dir.path(), false);
        let mut first = Vec::new();
        l.fill(0, |e, _| {
            first.push(e.name.clone());
            first.len() == 5
        })
        .unwrap();
        let mut again = Vec::new();
        l.fill(2, |e, _| {
            again.push(e.name.clone());
            again.len() == 2
        })
        .unwrap();
        assert_eq!(again[..1], first[2..3]);
    }

    /// D6: a position that is not the next one reads the folder again only so far.
    #[test]
    fn a_far_position_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let far = usize::try_from(crate::limits::SEEK_ENTRIES).unwrap() + 10;
        for i in 0..far {
            fs::write(dir.path().join(format!("f{i}")), "").unwrap();
        }
        let mut l = listing(dir.path(), false);
        let one = |l: &mut Listing, at| l.fill(at, |_, _| true);
        assert_eq!(
            one(&mut l, crate::limits::SEEK_ENTRIES + 1),
            Err(Errno::INVAL)
        );
        assert_eq!(one(&mut l, crate::limits::SEEK_ENTRIES), Ok(()));
        assert_eq!(one(&mut l, 0), Ok(()));
    }

    #[test]
    fn the_root_shows_the_bot_s_git_and_hides_the_project_s() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join("a"), "").unwrap();
        let mut l = listing(dir.path(), true);
        let mut seen = Vec::new();
        l.fill(0, |e, _| {
            seen.push(e.clone());
            false
        })
        .unwrap();
        let gits: Vec<_> = seen.iter().filter(|e| e.name == ".git").collect();
        assert_eq!(gits.len(), 1);
        assert!(gits[0].git_root);
        assert_eq!(seen.len(), 4, "{seen:?}");
    }
}
