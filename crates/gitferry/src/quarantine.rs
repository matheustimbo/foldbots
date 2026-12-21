//! The quarantine: a fresh bare repository this tool makes for one import, under its own config,
//! where the bot's object bytes become objects and are checked before any reach the owner.
//!
//! Every object the bot holds becomes a loose object of the quarantine, by two paths:
//!
//! - a pack, once its header's object count fits the bound, goes to `git unpack-objects`, which
//!   checks its checksum, computes every id from content, resolves every delta under the memory
//!   bound, and writes each object loose;
//! - a loose object's file is copied, under its name, into the quarantine's own object folder.
//!   Git trusts a loose object's name; `git fsck` then hashes each one and refuses a name that is
//!   not its content's id.
//!
//! So one check sees every object: `git fsck --strict --no-full` reads the quarantine's loose
//! objects, which are all of them, and checks each one's format, the names in every tree, and
//! every `.gitmodules` blob a tree names, also one held only by the owner. The pack that leaves
//! for the owner is indexed again there by `git index-pack --strict`, every id computed anew.
//!
//! Until the bound on objects is checked the quarantine has no alternates, so nothing of the
//! owner's is listed or read; then the owner's object folder becomes its one alternate, by this
//! tool's choice, never the bot's `alternates` file.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use broker::CommitId;

use crate::botdir::{BotDir, HashKind, PACK_HEADER};
use crate::error::Error;
use crate::limits::{self, Limits};
use crate::report::{self, revisions};
use crate::run::{Base, Git, Output};

/// The checks `fsck --strict` leaves as notices that this tool makes errors: a symlinked
/// `.gitattributes`, `.gitignore` or `.mailmap`, whose target git would read as the file, and a
/// `.gitmodules` git cannot parse.
pub(crate) const FSCK_ERRORS: [&str; 4] = [
    "gitattributesSymlink",
    "gitignoreSymlink",
    "mailmapSymlink",
    "gitmodulesParse",
];

pub(crate) struct Quarantine<'a> {
    base: &'a Base,
    dir: PathBuf,
    kind: HashKind,
    limits: &'a Limits,
    deadline: Instant,
}

impl<'a> Quarantine<'a> {
    /// A fresh bare repository at `dir`, made from an empty template, so it holds no hook and no
    /// config but git's own.
    pub(crate) fn create(
        base: &'a Base,
        dir: PathBuf,
        template: &Path,
        kind: HashKind,
        limits: &'a Limits,
        deadline: Instant,
    ) -> Result<Self, Error> {
        let mut template_arg = std::ffi::OsString::from("--template=");
        template_arg.push(template);
        let output = Git::new(base, &dir)
            .args(["init", "--bare", "--quiet"])
            .arg(template_arg)
            .arg(format!("--object-format={}", kind.name()))
            .run(None, deadline)?;
        checked(output, "the quarantine could not be made")?;
        Ok(Self {
            base,
            dir,
            kind,
            limits,
            deadline,
        })
    }

    fn git(&self) -> Git<'_> {
        Git::new(self.base, &self.dir)
    }

    /// Takes the bot's packs and loose objects in, within the bounds on packs, bytes and objects.
    pub(crate) fn ingest(&self, bot: &BotDir) -> Result<(), Error> {
        let mut budget = self.limits.total_bytes;
        let mut spend = |len: u64| -> Result<(), Error> {
            budget = budget.checked_sub(len).ok_or(Error::Refused(
                "the bot's objects are past the bound on bytes",
            ))?;
            Ok(())
        };
        let mut claimed = 0usize;
        for mut pack in bot.packs(self.limits.packs, self.limits.total_bytes)? {
            spend(pack.len)?;
            let (header, count) = pack.pack_header()?;
            claimed = claimed.saturating_add(usize::try_from(count).unwrap_or(usize::MAX));
            if claimed > self.limits.objects {
                return Err(Error::Refused("too many objects"));
            }
            let rest = pack.len.saturating_sub(PACK_HEADER as u64);
            let mut input = io::Cursor::new(header).chain(pack.file.take(rest));
            let output = self
                .git()
                .args(["unpack-objects", "-q"])
                .arg(format!("--max-input-size={}", pack.len.max(1)))
                .memory(self.limits.memory)
                .run(Some(&mut input), self.deadline)?;
            if !output.ok() {
                return Err(Error::Refused("a pack git does not take"));
            }
        }
        let objects = self.dir.join("objects");
        let left = self.limits.objects.saturating_sub(claimed);
        for path in bot.loose_objects(self.kind, left)? {
            let found = bot.object(&path, self.limits.total_bytes)?;
            spend(found.len)?;
            copy_object(found.file, found.len, &objects, &path)?;
        }
        Ok(())
    }

    /// Lists every object the quarantine holds, from headers alone, refuses more than the bound
    /// on objects or one larger than the bound on an object's size, and returns their ids.
    pub(crate) fn bound(&self) -> Result<HashSet<Vec<u8>>, Error> {
        let output = self
            .git()
            .args([
                "cat-file",
                "--batch-all-objects",
                "--batch-check=%(objectname) %(objectsize)",
                "--unordered",
            ])
            .memory(self.limits.memory)
            .run(None, self.deadline)?;
        if !output.ok() {
            return Err(Error::Refused("an object git cannot read"));
        }
        let mut own = HashSet::new();
        for line in output
            .stdout
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
        {
            if own.len() == self.limits.objects {
                return Err(Error::Refused("too many objects"));
            }
            let (id, size) = line
                .iter()
                .position(|b| *b == b' ')
                .and_then(|at| Some((line.get(..at)?, line.get(at + 1..)?)))
                .ok_or(Error::Refused("an object git cannot read"))?;
            let size: u64 = std::str::from_utf8(size)
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or(Error::Refused("an object git cannot read"))?;
            if size > self.limits.object_bytes {
                return Err(Error::Refused("an object past the bound on size"));
            }
            own.insert(id.to_vec());
        }
        Ok(own)
    }

    /// Makes `objects` the quarantine's one alternate.
    pub(crate) fn borrow(&self, objects: &Path) -> Result<(), Error> {
        let mut line = objects.as_os_str().as_encoded_bytes().to_vec();
        if line.contains(&b'\n') {
            return Err(Error::Failed(
                "the owner's object folder has a newline in its path".into(),
            ));
        }
        line.push(b'\n');
        fs::write(self.dir.join("objects/info/alternates"), line)
            .map_err(|e| Error::Failed(e.to_string()))
    }

    /// `git fsck --strict` on the quarantine's objects, all loose: every one hashed against its
    /// name, every object's format, the names in trees and the `.gitmodules` blobs git refuses,
    /// and [`FSCK_ERRORS`].
    pub(crate) fn fsck(&self) -> Result<(), Error> {
        let mut git = self.git();
        for id in FSCK_ERRORS {
            git = git.args(["-c", &format!("fsck.{id}=error")]);
        }
        let output = git
            .args([
                "fsck",
                "--strict",
                "--no-full",
                "--no-dangling",
                "--no-progress",
            ])
            .memory(self.limits.memory)
            .run(None, self.deadline)?;
        if output.ok() {
            Ok(())
        } else {
            Err(Error::Refused("fsck found a broken or refused object"))
        }
    }

    /// Whether `commit` is a commit the quarantine or the owner holds.
    pub(crate) fn is_commit(&self, commit: &CommitId) -> Result<(), Error> {
        let output = self
            .git()
            .args(["cat-file", "-t", commit.as_str()])
            .run(None, self.deadline)?;
        if output.ok() && output.stdout == b"commit\n" {
            Ok(())
        } else {
            Err(Error::Refused(
                "the branch does not name a commit the bot holds",
            ))
        }
    }

    /// The objects reachable from `commit` and from none of `base` (the owner's branches and the
    /// bot's own namespace), checked to exist and to be the quarantine's `own`: an object of the
    /// owner's that no ref of `base` reaches is not taken, whatever else reaches it, so whether
    /// the owner holds one cannot change the outcome. Their number.
    ///
    /// `rev-list` takes as reached from `base` the tips themselves and the trees of the commits
    /// where the walk meets `base`, not every older object: a bot that names an older blob of
    /// the owner's must bring it too. This walk is also where `core.maxTreeDepth` bites, as
    /// `fsck --no-full` with no refs walks no tree.
    pub(crate) fn connect(
        &self,
        commit: &CommitId,
        base: &[String],
        own: &HashSet<Vec<u8>>,
    ) -> Result<usize, Error> {
        let mut input = revisions(commit, base);
        let output = self
            .git()
            .args(["rev-list", "--objects", "--no-object-names", "--stdin"])
            .memory(self.limits.memory)
            .run(Some(&mut input), self.deadline)?;
        if !output.ok() {
            return Err(Error::Refused(
                "the commit's history does not reach the owner's, or nests past the bound on depth",
            ));
        }
        let needed: Vec<&[u8]> = output
            .stdout
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .collect();
        if needed.iter().any(|id| !own.contains(*id)) {
            return Err(Error::Refused(
                "the commit needs an object neither the bot holds nor the owner's branches or the bot's namespace reach",
            ));
        }
        Ok(needed.len())
    }

    /// Whether a commit reachable from `commit` and from none of `tips` has no parent.
    pub(crate) fn has_new_root(&self, commit: &CommitId, tips: &[String]) -> Result<bool, Error> {
        let mut input = revisions(commit, tips);
        let output = self
            .git()
            .args(["rev-list", "--max-parents=0", "--max-count=1", "--stdin"])
            .run(Some(&mut input), self.deadline)?;
        let output = checked(output, "the root commits could not be listed")?;
        Ok(!output.stdout.is_empty())
    }

    /// Whether `old` is an ancestor of `new`.
    pub(crate) fn is_ancestor(&self, old: &CommitId, new: &CommitId) -> Result<bool, Error> {
        let output = self
            .git()
            .args(["merge-base", "--is-ancestor", old.as_str(), new.as_str()])
            .run(None, self.deadline)?;
        match output.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(Error::Failed("an ancestry check failed".into())),
        }
    }

    /// The protected paths the commits reachable from `commit` and from none of `tips` change: see
    /// [`report`].
    pub(crate) fn protected_changes(
        &self,
        commit: &CommitId,
        tips: &[String],
        protected: &[String],
    ) -> Result<Vec<String>, Error> {
        let git = self.git().memory(self.limits.memory);
        report::protected_changes(git, commit, tips, protected, self.deadline)
    }

    /// Writes what [`Quarantine::connect`] found as one pack to `out`, deltas at most
    /// [`limits::DELTA_DEPTH`] deep, and returns the object count its header gives.
    pub(crate) fn pack(
        &self,
        commit: &CommitId,
        tips: &[String],
        out: &Path,
    ) -> Result<u32, Error> {
        let mut input = revisions(commit, tips);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
            .map_err(|e| Error::Failed(e.to_string()))?;
        let mut written: io::Result<()> = Ok(());
        let output = self
            .git()
            .args(["pack-objects", "--revs", "--local", "--stdout", "-q"])
            .arg(format!("--depth={}", limits::DELTA_DEPTH))
            .memory(self.limits.memory)
            .stream(Some(&mut input), self.deadline, &mut |chunk| {
                if written.is_ok() {
                    written = file.write_all(chunk);
                }
            })?;
        checked(output, "the objects could not be packed")?;
        written.map_err(|e| Error::Failed(e.to_string()))?;
        let mut header = [0u8; PACK_HEADER];
        File::open(out)
            .and_then(|mut f| f.read_exact(&mut header))
            .map_err(|e| Error::Failed(e.to_string()))?;
        let [.., n0, n1, n2, n3] = header;
        Ok(u32::from_be_bytes([n0, n1, n2, n3]))
    }
}

fn checked(output: Output, what: &str) -> Result<Output, Error> {
    if output.ok() {
        Ok(output)
    } else {
        Err(Error::Failed(format!(
            "{what}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Copies `len` bytes of `file` to `objects/<path below objects>` in a new file.
fn copy_object(file: File, len: u64, objects: &Path, path: &str) -> Result<(), Error> {
    let relative = path
        .strip_prefix("objects/")
        .ok_or(Error::Failed("an object path outside objects".into()))?;
    let target = objects.join(relative);
    let failed = |e: io::Error| Error::Failed(e.to_string());
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    let mut out = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
    {
        Ok(out) => out,
        // The same object, also in one of the bot's packs: git wrote it, from its content.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        Err(e) => return Err(failed(e)),
    };
    let copied = io::copy(&mut file.take(len), &mut out).map_err(failed)?;
    if copied != len {
        return Err(Error::Refused("an object changed while it was read"));
    }
    Ok(())
}
