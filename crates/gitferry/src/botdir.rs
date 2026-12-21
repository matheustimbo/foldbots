//! The bot's git directory, read as data. Every file is opened below one handle on the folder,
//! with no symlink followed at any component, no magic link, no other mount, and no climbing out
//! (`openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS |
//! RESOLVE_NO_XDEV`). Only regular files are read, each up to a bound. Nothing else of the
//! folder is read: not its config, hooks, alternates, `commondir`, `gitdir`, index or logs.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::path::Path;

use broker::{BranchName, CommitId};
use rustix::fs::{Dir, FileType, Mode, OFlags, ResolveFlags};
use rustix::io::Errno;

use crate::error::Error;
use crate::limits;

/// The hash a repository's object ids are made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashKind {
    Sha1,
    Sha256,
}

impl HashKind {
    pub(crate) fn hex_len(self) -> usize {
        match self {
            HashKind::Sha1 => 40,
            HashKind::Sha256 => 64,
        }
    }

    /// Whether `text` is a full object id of this kind, in lowercase.
    pub(crate) fn is_id(self, text: &[u8]) -> bool {
        text.len() == self.hex_len() && text.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            HashKind::Sha1 => "sha1",
            HashKind::Sha256 => "sha256",
        }
    }
}

const BENEATH: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::NO_XDEV);

/// A handle on the bot's git directory.
pub(crate) struct BotDir {
    root: OwnedFd,
}

/// A file of the bot's objects to copy, and how many bytes it has.
pub(crate) struct Found {
    pub(crate) file: File,
    pub(crate) len: u64,
}

/// The bytes a pack starts with: `PACK`, a version and an object count.
pub(crate) const PACK_HEADER: usize = 12;

impl Found {
    /// Reads a pack's header from the start of the file and returns the object count it claims.
    pub(crate) fn pack_header(&mut self) -> Result<([u8; PACK_HEADER], u32), Error> {
        let mut header = [0u8; PACK_HEADER];
        std::io::Read::read_exact(&mut self.file, &mut header)
            .map_err(|_| Error::Refused("a pack shorter than its header"))?;
        let [p, a, c, k, v0, v1, v2, v3, n0, n1, n2, n3] = header;
        let version = u32::from_be_bytes([v0, v1, v2, v3]);
        if [p, a, c, k] != *b"PACK" || !matches!(version, 2 | 3) {
            return Err(Error::Refused("a pack whose header is not git's"));
        }
        Ok((header, u32::from_be_bytes([n0, n1, n2, n3])))
    }
}

impl BotDir {
    /// Opens the folder at `path`, which must be a folder and not a symlink.
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        let root = rustix::fs::open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| match e {
            Errno::LOOP | Errno::NOTDIR => {
                Error::Refused("the bot's git directory is not a folder")
            }
            _ => Error::Refused("the bot's git directory cannot be opened"),
        })?;
        Ok(Self { root })
    }

    /// Opens `path` below the root. `None` when no such entry exists.
    fn beneath(&self, path: &str, flags: OFlags) -> Result<Option<OwnedFd>, Error> {
        let flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        match rustix::fs::openat2(&self.root, path, flags, Mode::empty(), BENEATH) {
            Ok(fd) => Ok(Some(fd)),
            Err(Errno::NOENT | Errno::NOTDIR) => Ok(None),
            Err(Errno::LOOP) => Err(Error::Refused("a symlink in the bot's git directory")),
            Err(Errno::XDEV) => Err(Error::Refused("a path that leaves the bot's git directory")),
            Err(_) => Err(Error::Refused(
                "a path of the bot's git directory cannot be opened",
            )),
        }
    }

    /// The regular file at `path` with its length, at most `max` bytes. `None` when it does not
    /// exist.
    fn regular(&self, path: &str, max: u64) -> Result<Option<Found>, Error> {
        let Some(fd) = self.beneath(path, OFlags::RDONLY)? else {
            return Ok(None);
        };
        let stat = rustix::fs::fstat(&fd).map_err(|_| Error::Refused("a file cannot be read"))?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(Error::Refused("not a regular file where one is expected"));
        }
        let len = u64::try_from(stat.st_size).unwrap_or(u64::MAX);
        if len > max {
            return Err(Error::Refused("a file past its bound"));
        }
        Ok(Some(Found {
            file: File::from(fd),
            len,
        }))
    }

    fn read(&self, path: &str, max: u64) -> Result<Option<Vec<u8>>, Error> {
        let Some(found) = self.regular(path, max)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(found.file, max + 1), &mut bytes)
            .map_err(|_| Error::Refused("a file cannot be read"))?;
        if bytes.len() as u64 > max {
            return Err(Error::Refused("a file past its bound"));
        }
        Ok(Some(bytes))
    }

    /// The commit the bot's branch names: its loose ref, following symbolic refs only inside
    /// `refs/heads/`, else its line in `packed-refs`.
    pub(crate) fn tip(&self, branch: &BranchName, kind: HashKind) -> Result<CommitId, Error> {
        let mut name = format!("refs/heads/{branch}");
        for _ in 0..=limits::SYMREF_HOPS {
            let Some(bytes) = self.read(&name, limits::REF_FILE)? else {
                return self.packed(&name, kind)?.ok_or(Error::NoBranch);
            };
            match loose(&bytes, kind)? {
                Loose::Id(id) => return Ok(id),
                Loose::Symbolic(target) => name = format!("refs/heads/{target}"),
            }
        }
        Err(Error::Refused("too many symbolic refs"))
    }

    fn packed(&self, name: &str, kind: HashKind) -> Result<Option<CommitId>, Error> {
        let Some(bytes) = self.read("packed-refs", limits::PACKED_REFS)? else {
            return Ok(None);
        };
        packed(&bytes, name.as_bytes(), kind)
    }

    /// Every pack file in `objects/pack`, by its git name, with no more than `max` of them.
    pub(crate) fn packs(&self, max: usize, max_bytes: u64) -> Result<Vec<Found>, Error> {
        let names = self.names(
            "objects/pack",
            |name| {
                name.strip_prefix("pack-")
                    .and_then(|n| n.strip_suffix(".pack"))
                    .is_some_and(|hex| {
                        HashKind::Sha1.is_id(hex.as_bytes())
                            || HashKind::Sha256.is_id(hex.as_bytes())
                    })
            },
            max,
            "too many packs",
        )?;
        names
            .into_iter()
            .map(|name| {
                self.regular(&format!("objects/pack/{name}"), max_bytes)?
                    .ok_or(Error::Refused("a pack went away"))
            })
            .collect()
    }

    /// The paths of every loose object, `objects/<2 hex>/<rest>`, at most `max`.
    pub(crate) fn loose_objects(&self, kind: HashKind, max: usize) -> Result<Vec<String>, Error> {
        let rest = kind.hex_len() - 2;
        let fans = self.names(
            "objects",
            HashKind::is_hex_byte_pair,
            256,
            "too many folders",
        )?;
        let mut found = Vec::new();
        for fan in fans {
            let names = self.names(
                &format!("objects/{fan}"),
                |name| {
                    name.len() == rest
                        && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                },
                max - found.len(),
                "too many objects",
            )?;
            found.extend(
                names
                    .into_iter()
                    .map(|name| format!("objects/{fan}/{name}")),
            );
        }
        Ok(found)
    }

    /// One loose object found by [`BotDir::loose_objects`], at most `max` bytes.
    pub(crate) fn object(&self, path: &str, max: u64) -> Result<Found, Error> {
        self.regular(path, max)?
            .ok_or(Error::Refused("an object went away"))
    }

    /// The names in the folder at `path` that `keep` takes, or none when it does not exist. More
    /// than `max` of them is refused with `too_many`, and so is a folder with more than
    /// [`limits::OTHER_ENTRIES`] other entries; reading stops at the first entry past either.
    fn names(
        &self,
        path: &str,
        keep: impl Fn(&str) -> bool,
        max: usize,
        too_many: &'static str,
    ) -> Result<Vec<String>, Error> {
        let Some(fd) = self.beneath(path, OFlags::RDONLY | OFlags::DIRECTORY)? else {
            return Ok(Vec::new());
        };
        let dir = Dir::read_from(&fd).map_err(|_| Error::Refused("a folder cannot be read"))?;
        let mut names = Vec::new();
        let mut others = 0usize;
        for entry in dir {
            let entry = entry.map_err(|_| Error::Refused("a folder cannot be read"))?;
            match entry.file_name().to_str() {
                Ok("." | "..") => {}
                Ok(name) if keep(name) => {
                    if names.len() == max {
                        return Err(Error::Refused(too_many));
                    }
                    names.push(name.to_owned());
                }
                _ => {
                    others += 1;
                    if others > limits::OTHER_ENTRIES {
                        return Err(Error::Refused("too many other entries in a folder"));
                    }
                }
            }
        }
        names.sort();
        Ok(names)
    }
}

impl HashKind {
    fn is_hex_byte_pair(name: &str) -> bool {
        name.len() == 2 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

enum Loose {
    Id(CommitId),
    /// The branch a symbolic ref names inside `refs/heads/`.
    Symbolic(BranchName),
}

/// A loose ref file: an object id and a newline, or `ref: refs/heads/<branch>` and a newline.
fn loose(bytes: &[u8], kind: HashKind) -> Result<Loose, Error> {
    let line = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if kind.is_id(line) {
        let text = std::str::from_utf8(line).map_err(|_| Error::Refused("not an object id"))?;
        return CommitId::parse(text)
            .map(Loose::Id)
            .map_err(|_| Error::Refused("not an object id"));
    }
    let target = line
        .strip_prefix(b"ref: refs/heads/")
        .and_then(|t| std::str::from_utf8(t).ok())
        .and_then(|t| BranchName::parse(t).ok())
        .ok_or(Error::Refused(
            "a ref file that is neither an id nor a branch of refs/heads",
        ))?;
    Ok(Loose::Symbolic(target))
}

/// The id `packed-refs` gives `name`. Every line must be a header (first line only), `<id>
/// <name>`, or a peeled `^<id>` after a ref line; any other line refuses the whole file, and so
/// does `name` given twice.
fn packed(bytes: &[u8], name: &[u8], kind: HashKind) -> Result<Option<CommitId>, Error> {
    let crafted = Error::Refused("a packed-refs line that is not a ref");
    if bytes.is_empty() {
        return Ok(None);
    }
    let body = bytes
        .strip_suffix(b"\n")
        .ok_or(Error::Refused("packed-refs does not end a line"))?;
    let mut found = None;
    let mut after_ref = false;
    for (number, line) in body.split(|b| *b == b'\n').enumerate() {
        if number == 0 && line.starts_with(b"# pack-refs with:") {
            continue;
        }
        if let Some(peeled) = line.strip_prefix(b"^") {
            if !after_ref || !kind.is_id(peeled) {
                return Err(crafted);
            }
            after_ref = false;
            continue;
        }
        let split = kind.hex_len();
        let (id, rest) = (line.get(..split), line.get(split..));
        let (Some(id), Some(rest)) = (id, rest) else {
            return Err(crafted);
        };
        let Some(ref_name) = rest.strip_prefix(b" ") else {
            return Err(crafted);
        };
        let plain =
            ref_name.starts_with(b"refs/") && ref_name.iter().all(|b| *b > b' ' && *b != 0x7f);
        if !kind.is_id(id) || !plain {
            return Err(crafted);
        }
        after_ref = true;
        if ref_name == name {
            if found.is_some() {
                return Err(Error::Refused("a ref packed twice"));
            }
            let text = std::str::from_utf8(id).map_err(|_| Error::Refused("not an object id"))?;
            found = Some(CommitId::parse(text).map_err(|_| Error::Refused("not an object id"))?);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn find(text: &str, name: &str) -> Result<Option<CommitId>, Error> {
        packed(text.as_bytes(), name.as_bytes(), HashKind::Sha1)
    }

    #[test]
    fn packed_refs_are_read_exactly() {
        let file = format!(
            "# pack-refs with: peeled fully-peeled sorted \n{A} refs/heads/main\n{B} refs/tags/v1\n^{A}\n"
        );
        assert_eq!(
            find(&file, "refs/heads/main")
                .expect("valid")
                .map(|c| c.to_string()),
            Some(A.into())
        );
        assert_eq!(find(&file, "refs/heads/other").expect("valid"), None);
        assert_eq!(find("", "refs/heads/main").expect("valid"), None);
    }

    #[test]
    fn a_crafted_line_refuses_the_whole_file() {
        for file in [
            format!("{A} refs/heads/main"),
            format!("{A}  refs/heads/main\n"),
            format!("{A} refs/heads/ma in\n"),
            format!("{A} refs/heads/m\u{1}\n"),
            format!("{A} HEAD\n"),
            format!("{A}\n"),
            format!("{} refs/heads/main\n", A.to_uppercase()),
            format!("{A}a refs/heads/main\n"),
            format!("^{A}\n{A} refs/heads/main\n"),
            format!("{A} refs/heads/x\n^{A}\n^{A}\n"),
            format!("{A} refs/heads/x\n# pack-refs with: x\n"),
            "ref: refs/heads/x\n".to_owned(),
            format!("{A} refs/heads/main\n{B} refs/heads/main\n"),
        ] {
            assert!(find(&file, "refs/heads/main").is_err(), "{file:?}");
        }
    }

    #[test]
    fn a_loose_ref_is_an_id_or_a_branch_of_refs_heads() {
        assert!(matches!(
            loose(format!("{A}\n").as_bytes(), HashKind::Sha1),
            Ok(Loose::Id(_))
        ));
        assert!(matches!(
            loose(b"ref: refs/heads/x\n", HashKind::Sha1),
            Ok(Loose::Symbolic(_))
        ));
        for bad in [
            "ref: refs/remotes/x\n",
            "ref: ../../x\n",
            "ref: refs/heads/../../x\n",
            "ref: HEAD\n",
            "ref: refs/heads/x.lock\n",
            "",
            "\n",
            &format!("{A}\n\n"),
            &format!(" {A}\n"),
            &format!("{A} x\n"),
        ] {
            assert!(loose(bad.as_bytes(), HashKind::Sha1).is_err(), "{bad:?}");
        }
        assert!(loose(format!("{A}\n").as_bytes(), HashKind::Sha256).is_err());
    }

    /// A lab folder holding the bot's folder `bot` and a file `secret` beside it.
    fn lab() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical");
        std::fs::create_dir_all(root.join("bot/refs/heads")).expect("mkdir");
        std::fs::write(root.join("secret"), "outside\n").expect("write");
        (dir, root)
    }

    #[test]
    fn a_path_that_climbs_or_starts_at_the_root_is_refused() {
        let (_dir, root) = lab();
        let bot = BotDir::open(&root.join("bot")).expect("open");
        let absolute = root.join("secret");
        for path in [
            "../secret",
            "refs/../../secret",
            absolute.to_str().expect("utf-8"),
        ] {
            assert!(bot.read(path, 64).is_err(), "{path}");
        }
        // Control: each path names the file outside, as the kernel resolves it with no flag.
        assert!(std::fs::read(root.join("bot/refs/../../secret")).is_ok());
    }

    #[test]
    fn no_symlinks_alone_refuses_a_magic_link() {
        // The flag set also names `NO_MAGICLINKS`; this shows it is not what refuses a magic
        // link, so no test can tell it is gone. The magic link is this process's own descriptor
        // of a lab file.
        let (_dir, root) = lab();
        let file = std::fs::File::open(root.join("secret")).expect("open");
        let number = std::os::fd::AsRawFd::as_raw_fd(&file).to_string();
        let fds = rustix::fs::open(
            "/proc/self/fd",
            OFlags::RDONLY | OFlags::DIRECTORY,
            Mode::empty(),
        )
        .expect("/proc/self/fd");
        let refused = rustix::fs::openat2(
            &fds,
            number.as_str(),
            OFlags::RDONLY,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        );
        assert_eq!(refused.err(), Some(Errno::LOOP));
        // Control: with no flag, the magic link opens the file.
        let opened = rustix::fs::openat2(
            &fds,
            number.as_str(),
            OFlags::RDONLY,
            Mode::empty(),
            ResolveFlags::empty(),
        );
        assert!(opened.is_ok());
    }

    /// Run by [`a_mount_inside_the_folder_is_refused`] in a mount namespace of its own, where
    /// `refs/heads/x` of the folder `FOLDBOTS_XDEV_PROBE` names is a mount holding a ref `b`.
    #[test]
    #[ignore = "run in a mount namespace by a_mount_inside_the_folder_is_refused"]
    fn xdev_probe() {
        let Some(root) = std::env::var_os("FOLDBOTS_XDEV_PROBE") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        // Control: the ref is there, across the mount.
        assert!(
            std::fs::read(root.join("refs/heads/x/b")).is_ok(),
            "control"
        );
        let bot = BotDir::open(&root).expect("open");
        assert!(matches!(
            bot.read("refs/heads/x/b", 64),
            Err(Error::Refused("a path that leaves the bot's git directory"))
        ));
        std::fs::write(root.join("probe-ran"), "").expect("mark");
    }

    #[test]
    fn a_mount_inside_the_folder_is_refused() {
        let (_dir, root) = lab();
        let bot = root.join("bot");
        std::fs::create_dir(bot.join("refs/heads/x")).expect("mkdir");
        let script = "mount -t tmpfs lab \"$1/refs/heads/x\" || exit 1\n\
                      echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa > \"$1/refs/heads/x/b\"\n\
                      exec \"$2\" --exact botdir::tests::xdev_probe --ignored --quiet";
        let exe = std::env::current_exe().expect("exe");
        let unshare = |args: &[&std::ffi::OsStr]| {
            std::process::Command::new("unshare")
                .args(["--user", "--map-root-user", "--mount"])
                .args(args)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("FOLDBOTS_XDEV_PROBE", &bot)
                .output()
        };
        if !unshare(&["true".as_ref()]).is_ok_and(|out| out.status.success()) {
            eprintln!("skipped: no unprivileged mount namespace here");
            return;
        }
        let out = unshare(&[
            "sh".as_ref(),
            "-c".as_ref(),
            script.as_ref(),
            "sh".as_ref(),
            bot.as_os_str(),
            exe.as_os_str(),
        ])
        .expect("unshare");
        assert!(
            out.status.success() && bot.join("probe-ran").exists(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
