//! A picture that a bot shows, read by the node for the owner. The gate looks first whether the bot shows it
//! ([`crate::shown`]). This says what the bot may show, and reads it.
//!
//! **What a bot names is no right to read.** What is read here goes to the owner's devices, by way of a service that
//! faces the network.
//!
//! - **A bot with a wall** shows what is in its own folder and nothing else. Each step of the way is opened from the one
//!   before it, through no link and into no other mount, so it cannot lead out, also not when the bot changes it
//!   meanwhile. What the bot does not have itself is refused too: git's own folder, which the bot has another one in
//!   place of, by whatever name leads to it.
//! - **A bot with no wall** is the owner's own user, and can write into a message what any file of theirs holds. So it
//!   shows any picture that this user can read.
//! - **It is a picture**, by its bytes ([`central::picture`]), of a bounded size. Nothing else goes out by this way, whoever
//!   asks: no text, no key.
//! - **What was looked at is what is read**: the size and the kind of the file are those of what was opened, and the way
//!   there is not gone a second time. A pipe or a device is not opened to be read.

use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::{Component, Path, PathBuf};

use broker::{Sight, Workplace};
use client_contract::FileMissing;
use client_contract::bounds::FILE_BYTES_MAX;
use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, ResolveFlags, Stat, fstat, openat, openat2, statat,
};
use rustix::io::Errno;

use crate::shown;

/// How often a step is tried again that a rename somewhere came between.
const RACES: usize = 16;

const PLACE: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

/// The bytes of the picture that a bot at this place shows by this path. It waits for the disk.
pub(super) fn picture(place: &Workplace, path: &str) -> Result<Vec<u8>, FileMissing> {
    let as_it_is = read(place, Path::new(path));
    match (as_it_is, shown::decoded(path)) {
        // Some write a path in a mark as an address has it.
        (Err(FileMissing::NotFound), Some(plain)) if plain != path && !plain.contains('\0') => {
            read(place, Path::new(&plain))
        }
        (read, _) => read,
    }
}

fn read(place: &Workplace, path: &Path) -> Result<Vec<u8>, FileMissing> {
    let at = match &place.sees {
        Sight::Folder(inside) => in_folder(&place.folder, inside, path)?,
        Sight::All => {
            let path = place.folder.join(path);
            let flags = OFlags::PATH | OFlags::CLOEXEC;
            openat(CWD, &path, flags, Mode::empty()).map_err(why)?
        }
    };
    let stat = fstat(&at).map_err(why)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(FileMissing::NotFound);
    }
    if stat.st_size > FILE_BYTES_MAX as i64 {
        return Err(FileMissing::TooLarge);
    }
    // The same file, now to be read. The one above is only a place.
    let own = PathBuf::from(format!("/proc/self/fd/{}", at.as_raw_fd()));
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = openat(CWD, &own, flags, Mode::empty()).map_err(why)?;
    let mut bytes = Vec::with_capacity(usize::try_from(stat.st_size).unwrap_or(0));
    // One that grows meanwhile is cut here, and then too large.
    std::fs::File::from(file)
        .take(FILE_BYTES_MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FileMissing::NotFound)?;
    central::picture::read(&bytes).map(|_| bytes)
}

/// Opens what a bot names in its folder, which the bot has at `inside`.
fn in_folder(folder: &Path, inside: &Path, path: &Path) -> Result<OwnedFd, FileMissing> {
    let path = match path.is_absolute() {
        true => path
            .strip_prefix(inside)
            .map_err(|_| FileMissing::Outside)?,
        false => path,
    };
    let mut at = openat(CWD, folder, PLACE | OFlags::DIRECTORY, Mode::empty()).map_err(why)?;
    for part in path.components() {
        let name = match part {
            // Of the bot's project, or of one in it.
            Component::Normal(name) if name.eq_ignore_ascii_case(".git") => {
                return Err(FileMissing::Outside);
            }
            Component::Normal(name) => name,
            Component::CurDir => continue,
            _ => return Err(FileMissing::Outside),
        };
        let next = step(&at, name)?;
        if is_git(&at, &next)? {
            return Err(FileMissing::Outside);
        }
        at = next;
    }
    Ok(at)
}

/// What has this name in the folder: through no link, and in no other mount.
fn step(at: &OwnedFd, name: &std::ffi::OsStr) -> Result<OwnedFd, FileMissing> {
    let resolve = ResolveFlags::BENEATH
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_XDEV;
    let mut tries = 0;
    let next = loop {
        match openat2(at, name, PLACE, Mode::empty(), resolve) {
            Err(Errno::AGAIN) if tries < RACES => tries += 1,
            opened => break opened.map_err(why)?,
        }
    };
    let stat = fstat(&next).map_err(why)?;
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Symlink => Err(FileMissing::Outside),
        _ => Ok(next),
    }
}

/// Whether this is git's own by another name: a folder can take several for one, as a casefolded one does.
fn is_git(at: &OwnedFd, opened: &OwnedFd) -> Result<bool, FileMissing> {
    let same = |a: &Stat, b: &Stat| (a.st_dev, a.st_ino) == (b.st_dev, b.st_ino);
    match statat(at.as_fd(), ".git", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(git) => Ok(same(&git, &fstat(opened).map_err(why)?)),
        Err(Errno::NOENT | Errno::NOTDIR) => Ok(false),
        // It may be there. Nothing is shown of a folder that cannot be asked.
        Err(_) => Err(FileMissing::Outside),
    }
}

fn why(error: Errno) -> FileMissing {
    match error {
        Errno::LOOP | Errno::XDEV => FileMissing::Outside,
        _ => FileMissing::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The start of a PNG, with a mark of its own after it.
    fn png(mark: &str) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x02\x08\x02\0\0\0".to_vec();
        png.extend(mark.as_bytes());
        png
    }

    /// The owner's home, with the folder of a bot in it.
    struct Lab(tempfile::TempDir);

    impl Lab {
        fn new() -> Self {
            let lab = Self(tempfile::tempdir().expect("a folder"));
            for folder in ["bot/out", "bot/.git", "bot/deep/.git", "own"] {
                std::fs::create_dir_all(lab.at(folder)).expect("made");
            }
            for file in [
                "bot/a.png",
                "bot/out/b c.png",
                "bot/.git/g.png",
                "bot/deep/.git/g.png",
                "own/secret.png",
            ] {
                lab.has(file, &png(file));
            }
            lab
        }

        fn at(&self, path: &str) -> PathBuf {
            self.0.path().canonicalize().expect("a folder").join(path)
        }

        fn has(&self, path: &str, bytes: &[u8]) {
            std::fs::write(self.at(path), bytes).expect("written");
        }

        fn walled(&self, path: &str) -> Result<Vec<u8>, FileMissing> {
            let place = Workplace {
                folder: self.at("bot"),
                sees: Sight::Folder("/work".into()),
            };
            picture(&place, path)
        }

        fn open(&self, path: &str) -> Result<Vec<u8>, FileMissing> {
            let place = Workplace {
                folder: self.at("bot"),
                sees: Sight::All,
            };
            picture(&place, path)
        }
    }

    #[test]
    fn a_bot_with_a_wall_shows_what_is_in_its_folder() {
        let lab = Lab::new();
        for path in ["a.png", "./a.png", "/work/a.png", "/work/./a.png"] {
            assert_eq!(lab.walled(path), Ok(png("bot/a.png")), "{path}");
        }
        for path in ["/work/out/b c.png", "out/b%20c.png"] {
            assert_eq!(lab.walled(path), Ok(png("bot/out/b c.png")), "{path}");
        }
        assert_eq!(lab.walled("none.png"), Err(FileMissing::NotFound));
        assert_eq!(lab.walled("a.png/b.png"), Err(FileMissing::NotFound));
    }

    #[test]
    fn nothing_leads_a_bot_with_a_wall_out_of_its_folder() {
        let lab = Lab::new();
        let own = lab.at("own/secret.png");
        symlink(&own, lab.at("bot/link.png")).expect("linked");
        symlink(lab.at("own"), lab.at("bot/way")).expect("linked");
        symlink("a.png", lab.at("bot/near.png")).expect("linked");
        for path in [
            own.to_str().expect("a path"),
            lab.at("bot/a.png").to_str().expect("a path"),
            "../own/secret.png",
            "/work/../own/secret.png",
            "%2e%2e/own/secret.png",
            "out/../a.png",
            "link.png",
            "way/secret.png",
            "near.png",
            "/proc/self/environ",
            "/workshop/a.png",
        ] {
            let why = lab.walled(path);
            assert_eq!(why, Err(FileMissing::Outside), "{path}");
        }
    }

    /// The bot has a git folder of its own in place of this one, and does not see the owner's.
    #[test]
    fn a_bot_with_a_wall_shows_nothing_of_the_owners_git() {
        let lab = Lab::new();
        for path in [
            ".git/g.png",
            ".GIT/g.png",
            "deep/.git/g.png",
            "deep/.Git/g.png",
        ] {
            assert_eq!(lab.walled(path), Err(FileMissing::Outside), "{path}");
        }
        // Another name of the same, as a casefolded folder takes.
        let (at, git) = (lab.at("bot"), lab.at("bot/.git"));
        let open = |path: &Path| openat(CWD, path, PLACE, Mode::empty()).expect("opened");
        assert_eq!(is_git(&open(&at), &open(&git)), Ok(true));
        assert_eq!(is_git(&open(&at), &open(&at.join("out"))), Ok(false));
    }

    /// The bot puts a link where its file was, again and again, while it is read.
    #[test]
    fn a_way_that_changes_meanwhile_never_leads_out() {
        let lab = Arc::new(Lab::new());
        lab.has("bot/out/a.png", &png("mine"));
        std::fs::create_dir(lab.at("bot/other")).expect("made");
        symlink(lab.at("own"), lab.at("bot/link")).expect("linked");
        lab.has("own/a.png", &png("secret"));
        let over = Arc::new(AtomicBool::new(false));
        let swaps = std::thread::spawn({
            let (lab, over) = (lab.clone(), over.clone());
            move || {
                let (out, link) = (lab.at("bot/out"), lab.at("bot/link"));
                while !over.load(Ordering::SeqCst) {
                    let flags = rustix::fs::RenameFlags::EXCHANGE;
                    rustix::fs::renameat_with(CWD, &out, CWD, &link, flags).expect("swapped");
                }
            }
        });
        let mut read = 0;
        for _ in 0..20_000 {
            match lab.walled("out/a.png") {
                Ok(bytes) => {
                    assert_eq!(bytes, png("mine"));
                    read += 1;
                }
                Err(why) => assert!(
                    matches!(why, FileMissing::Outside | FileMissing::NotFound),
                    "{why:?}"
                ),
            }
        }
        over.store(true, Ordering::SeqCst);
        swaps.join().expect("swapped");
        assert!(read > 0, "it never met the bot's own");
    }

    #[test]
    fn a_bot_with_no_wall_shows_any_picture_of_the_owners() {
        let lab = Lab::new();
        let own = lab.at("own/secret.png");
        symlink(&own, lab.at("bot/link.png")).expect("linked");
        for path in [
            own.to_str().expect("a path"),
            "../own/secret.png",
            "link.png",
        ] {
            assert_eq!(lab.open(path), Ok(png("own/secret.png")), "{path}");
        }
        assert_eq!(lab.open("a.png"), Ok(png("bot/a.png")));
        assert_eq!(lab.open("/none.png"), Err(FileMissing::NotFound));
    }

    #[test]
    fn only_a_picture_goes_out_and_nothing_is_waited_for() {
        let lab = Lab::new();
        lab.has("bot/key.png", b"-----BEGIN OPENSSH PRIVATE KEY-----");
        lab.has("bot/x.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>");
        lab.has("bot/shut.png", &png(""));
        let shut = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(lab.at("bot/shut.png"), shut).expect("shut");
        let large = std::fs::File::create(lab.at("bot/large.png")).expect("made");
        large.set_len(FILE_BYTES_MAX as u64 + 1).expect("long");
        let pipe = lab.at("bot/pipe.png");
        let kind = FileType::Fifo;
        rustix::fs::mknodat(CWD, &pipe, kind, Mode::RUSR | Mode::WUSR, 0).expect("a pipe");
        for read in [Lab::walled, Lab::open] {
            for (path, why) in [
                ("key.png", FileMissing::NotShown),
                ("x.svg", FileMissing::NotShown),
                ("large.png", FileMissing::TooLarge),
                ("shut.png", FileMissing::NotFound),
                ("pipe.png", FileMissing::NotFound),
                ("out", FileMissing::NotFound),
                ("", FileMissing::NotFound),
            ] {
                assert_eq!(read(&lab, path), Err(why), "{path}");
            }
        }
        assert_eq!(lab.open("/dev/zero"), Err(FileMissing::NotFound));
    }
}
