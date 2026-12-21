//! The owner's repository. Git runs there under the owner's own config, which this tool does not
//! read or change: the cleared environment and [`crate::run::Git`]'s settings switch off hooks,
//! `core.fsmonitor`, automatic maintenance, and the system and global config files. What the
//! repository's own config names still applies: see the crate's docs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

use broker::{CommitId, RemoteName};

use crate::botdir::HashKind;
use crate::error::Error;
use crate::run::{Base, Git, Output};

pub(crate) struct Owner<'a> {
    pub(crate) base: &'a Base,
    pub(crate) git_dir: &'a Path,
}

impl Owner<'_> {
    fn git(&self) -> Git<'_> {
        Git::new(self.base, self.git_dir)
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

    pub(crate) fn kind(&self, deadline: Instant) -> Result<HashKind, Error> {
        let output = self
            .git()
            .args(["rev-parse", "--show-object-format"])
            .run(None, deadline)?;
        match Self::checked(output, "the owner's object format")?
            .stdout
            .as_slice()
        {
            b"sha1\n" => Ok(HashKind::Sha1),
            b"sha256\n" => Ok(HashKind::Sha256),
            _ => Err(Error::Failed(
                "an object format this tool does not know".into(),
            )),
        }
    }

    pub(crate) fn objects(&self) -> PathBuf {
        self.git_dir.join("objects")
    }

    /// The object every ref of the owner's names, each once.
    pub(crate) fn tips(&self, deadline: Instant) -> Result<Vec<String>, Error> {
        let output = self
            .git()
            .args(["for-each-ref", "--format=%(objectname)"])
            .run(None, deadline)?;
        let output = Self::checked(output, "the owner's refs")?;
        let mut tips: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        tips.sort();
        tips.dedup();
        Ok(tips)
    }

    /// The commit `name` holds, `None` when there is no such ref. A symbolic ref there is refused:
    /// an update through it would land on the ref it names.
    pub(crate) fn read_ref(
        &self,
        name: &str,
        deadline: Instant,
    ) -> Result<Option<CommitId>, Error> {
        let output = self
            .git()
            .args([
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(symref)",
                name,
            ])
            .run(None, deadline)?;
        let output = Self::checked(output, "the namespaced ref")?;
        for line in output.stdout.split(|b| *b == b'\n') {
            let mut fields = line.split(|b| *b == 0);
            let (Some(refname), Some(id), Some(symref)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if refname != name.as_bytes() {
                continue;
            }
            if !symref.is_empty() {
                return Err(Error::Refused("the namespaced ref is a symbolic ref"));
            }
            let id = std::str::from_utf8(id)
                .ok()
                .and_then(|id| CommitId::parse(id).ok())
                .ok_or(Error::Refused(
                    "the namespaced ref does not hold a commit id",
                ))?;
            return Ok(Some(id));
        }
        Ok(None)
    }

    /// Adds the objects of the pack at `pack` to the owner's store, each checked again by git.
    pub(crate) fn receive(&self, pack: &Path, memory: u64, deadline: Instant) -> Result<(), Error> {
        let mut file = std::fs::File::open(pack).map_err(|e| Error::Failed(e.to_string()))?;
        let output = self
            .git()
            .args(["index-pack", "--stdin", "--strict", "--threads=1"])
            .memory(memory)
            .run(Some(&mut file), deadline)?;
        Self::checked(output, "the owner's store took no pack").map(drop)
    }

    /// Sets `name` to `new` if it still holds `old` (`None`: if it does not exist), never through
    /// a symbolic ref.
    pub(crate) fn update_ref(
        &self,
        name: &str,
        new: &CommitId,
        old: Option<&CommitId>,
        kind: HashKind,
        deadline: Instant,
    ) -> Result<(), Error> {
        let zero = "0".repeat(kind.hex_len());
        let old_value = old.map_or(zero.as_str(), CommitId::as_str);
        let output = self
            .git()
            .args(["update-ref", "--no-deref", "-m", "foldbots import", name])
            .args([new.as_str(), old_value])
            .run(None, deadline)?;
        if output.ok() {
            return Ok(());
        }
        if self.read_ref(name, deadline)?.as_ref() != old {
            return Err(Error::Moved);
        }
        Self::checked(output, "the namespaced ref was not set").map(drop)
    }

    /// Whether the owner's repository has a remote by this name with a URL.
    pub(crate) fn has_remote(&self, remote: &RemoteName, deadline: Instant) -> Result<bool, Error> {
        let output = self
            .git()
            .args(["config", "--get", &format!("remote.{remote}.url")])
            .run(None, deadline)?;
        Ok(output.ok() && !output.stdout.trim_ascii().is_empty())
    }

    /// Pushes `commit` to `refs/heads/<target>` on the owner's remote `remote`. The environment
    /// is the cleared one with `env` on top: what the owner's settings name for the remote.
    pub(crate) fn push(
        &self,
        remote: &RemoteName,
        refspec: String,
        env: &[(OsString, OsString)],
        deadline: Instant,
    ) -> Result<Output, Error> {
        Ok(self
            .git()
            .args([
                "-c",
                "push.gpgSign=false",
                "-c",
                "push.recurseSubmodules=no",
                "-c",
                "submodule.recurse=false",
                "push",
                "--porcelain",
                "--no-verify",
            ])
            .arg(remote.as_str())
            .arg(refspec)
            .envs(env)
            .run(None, deadline)?)
    }
}
