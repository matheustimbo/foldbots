//! The quarantine: a fresh bare repository this tool makes for one import, under its own config,
//! where the bot's object bytes become objects and are checked before any reach the owner.
//!
//! The bytes reach git only as data, by two paths:
//!
//! - a pack goes to `git index-pack --stdin --fsck-objects`, which checks its checksum, computes
//!   every id from content, resolves every delta under the memory bound, and checks each object's
//!   format;
//! - a loose object's file is copied, under its name, into the quarantine's own object folder.
//!   Git trusts a loose object's name, so `git fsck --strict` then hashes each one and refuses a
//!   name that is not its content's id, and the pack that leaves for the owner is indexed again
//!   there, every id computed anew.
//!
//! Until the bound on objects is checked the quarantine has no alternates, so nothing of the
//! owner's is listed or read; then the owner's object folder becomes its one alternate, by this
//! tool's choice, never the bot's `alternates` file.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

use broker::CommitId;

use crate::botdir::{BotDir, HashKind};
use crate::error::Error;
use crate::limits::{self, Limits};
use crate::run::{Base, Git, Output};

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

    /// Takes the bot's packs and loose objects in, within the bounds on packs and bytes.
    pub(crate) fn ingest(&self, bot: &BotDir) -> Result<(), Error> {
        let mut budget = self.limits.total_bytes;
        let mut spend = |len: u64| -> Result<(), Error> {
            budget = budget.checked_sub(len).ok_or(Error::Refused(
                "the bot's objects are past the bound on bytes",
            ))?;
            Ok(())
        };
        for pack in bot.packs(self.limits.packs, self.limits.total_bytes)? {
            spend(pack.len)?;
            let mut input = pack.file.take(pack.len);
            let output = self
                .git()
                .args(["index-pack", "--stdin", "--fsck-objects", "--threads=1"])
                .arg(format!("--max-input-size={}", pack.len.max(1)))
                .memory(self.limits.memory)
                .run(Some(&mut input), self.deadline)?;
            if !output.ok() {
                return Err(Error::Refused("a pack git does not take"));
            }
        }
        let objects = self.dir.join("objects");
        for path in bot.loose_objects(self.kind, self.limits.objects)? {
            let found = bot.object(&path, self.limits.total_bytes)?;
            spend(found.len)?;
            copy_object(found.file, found.len, &objects, &path)?;
        }
        Ok(())
    }

    /// Lists every object the quarantine holds, from headers alone, and refuses more than the
    /// bound on objects or one larger than the bound on an object's size.
    pub(crate) fn bound(&self) -> Result<(), Error> {
        let output = self
            .git()
            .args([
                "cat-file",
                "--batch-all-objects",
                "--batch-check=%(objectsize)",
                "--unordered",
            ])
            .memory(self.limits.memory)
            .run(None, self.deadline)?;
        if !output.ok() {
            return Err(Error::Refused("an object git cannot read"));
        }
        let mut count = 0usize;
        for line in output
            .stdout
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
        {
            count += 1;
            if count > self.limits.objects {
                return Err(Error::Refused("too many objects"));
            }
            let size: u64 = std::str::from_utf8(line)
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or(Error::Refused("an object git cannot read"))?;
            if size > self.limits.object_bytes {
                return Err(Error::Refused("an object past the bound on size"));
            }
        }
        Ok(())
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

    /// `git fsck --strict` on the quarantine's own objects: every loose object hashed against its
    /// name, every object's format, and the names in trees and `.gitmodules` git refuses.
    pub(crate) fn fsck(&self) -> Result<(), Error> {
        let output = self
            .git()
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

    /// The objects reachable from `commit` and not from any of `tips`, checked to exist: every
    /// parent chain must end in history the owner has. Their number. This walk is also where
    /// `core.maxTreeDepth` bites, as `fsck --no-full` with no refs walks no tree.
    pub(crate) fn connect(&self, commit: &CommitId, tips: &[String]) -> Result<usize, Error> {
        let mut input = revisions(commit, tips);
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
        Ok(output
            .stdout
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .count())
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

    /// Every path a commit reachable from `commit` and not from `tips` changes, against each of
    /// its parents.
    pub(crate) fn changed_paths(
        &self,
        commit: &CommitId,
        tips: &[String],
    ) -> Result<Vec<String>, Error> {
        let mut input = revisions(commit, tips);
        let output = self
            .git()
            .args([
                "log",
                "--stdin",
                "--format=",
                "--name-only",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--diff-merges=separate",
            ])
            .memory(self.limits.memory)
            .run(Some(&mut input), self.deadline)?;
        let output = checked(output, "the changed paths could not be listed")?;
        let mut paths: Vec<String> = output
            .stdout
            .split(|b| *b == 0)
            .map(|p| String::from_utf8_lossy(p.trim_ascii_start()).into_owned())
            .filter(|p| !p.is_empty())
            .collect();
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    /// Packs what [`Quarantine::connect`] found into one pack file under `out`, deltas at most
    /// [`limits::DELTA_DEPTH`] deep, and returns its path.
    pub(crate) fn pack(
        &self,
        commit: &CommitId,
        tips: &[String],
        out: &Path,
    ) -> Result<PathBuf, Error> {
        let mut input = revisions(commit, tips);
        let output = self
            .git()
            .args(["pack-objects", "--revs", "--local", "-q"])
            .arg(format!("--depth={}", limits::DELTA_DEPTH))
            .arg(out)
            .memory(self.limits.memory)
            .run(Some(&mut input), self.deadline)?;
        let output = checked(output, "the objects could not be packed")?;
        let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !self.kind.is_id(name.as_bytes()) {
            return Err(Error::Failed("pack-objects named no pack".into()));
        }
        let mut path = out.as_os_str().to_owned();
        path.push(format!("-{name}.pack"));
        Ok(PathBuf::from(path))
    }
}

/// `commit` and `^tip` for each tip, one per line, as `--stdin` reads them.
fn revisions(commit: &CommitId, tips: &[String]) -> io::Cursor<Vec<u8>> {
    let mut text = format!("{commit}\n");
    for tip in tips {
        text.push('^');
        text.push_str(tip);
        text.push('\n');
    }
    io::Cursor::new(text.into_bytes())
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
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(failed)?;
    let copied = io::copy(&mut file.take(len), &mut out).map_err(failed)?;
    if copied != len {
        return Err(Error::Refused("an object changed while it was read"));
    }
    Ok(())
}
