//! The owner's repository. Git runs there under the owner's own config, which this tool does not
//! read or change: the cleared environment and [`crate::run::Git`]'s settings switch off hooks,
//! `core.fsmonitor`, automatic maintenance, and the system and global config files. What the
//! repository's own config names still applies: see the crate's docs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

use broker::{Charge, CommitId, RemoteName};

use crate::botdir::HashKind;
use crate::error::Error;
use crate::limits;
use crate::quarantine::FSCK_ERRORS;
use crate::run::{Base, Git, Output, RunError};
use crate::store::{Landed, Shared, Staging};

/// The flags of every push, each switching off something the owner's config could add to it
/// (see the crate's docs for where each comes from).
const PUSH_FLAGS: [&str; 8] = [
    "-c",
    "push.pushOption=",
    "-c",
    "push.negotiate=false",
    "push",
    "--porcelain",
    "--no-verify",
    "--no-follow-tags",
];
const PUSH_NEGATIONS: [&str; 2] = ["--no-signed", "--no-recurse-submodules"];

pub(crate) struct Owner<'a> {
    pub(crate) base: &'a Base,
    pub(crate) git_dir: &'a Path,
}

/// The bot's refs in its namespace as an import finds them.
pub(crate) struct Namespace {
    pub(crate) refs: usize,
    pub(crate) has: bool,
    /// Another of the bot's refs is a folder where this one would be a file, or the reverse.
    pub(crate) clash: bool,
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

    /// The object each of the owner's branches (`refs/heads/`) and each ref under `namespace`
    /// (the bot's own, ending in `/`) names, each once: the history an import may rest on.
    pub(crate) fn base(&self, namespace: &str, deadline: Instant) -> Result<Vec<String>, Error> {
        self.names_under(&["refs/heads/", namespace], "%(objectname)", deadline)
    }

    /// The commit each of the owner's branches (`refs/heads/`) names, each once: what a report
    /// compares against.
    pub(crate) fn branches(&self, deadline: Instant) -> Result<Vec<String>, Error> {
        self.names_under(&["refs/heads/"], "%(objectname)", deadline)
    }

    fn names_under(
        &self,
        prefixes: &[&str],
        format: &str,
        deadline: Instant,
    ) -> Result<Vec<String>, Error> {
        let output = self
            .git()
            .arg("for-each-ref")
            .arg(format!("--format={format}"))
            .args(prefixes)
            .run(None, deadline)
            .map_err(|error| match error {
                RunError::Overflow => Error::OwnerBound,
                error => Error::from(error),
            })?;
        let output = Self::checked(output, "the owner's refs")?;
        let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// The refs under `prefix` (the bot's namespace, ending in `/`), and how `name` sits among
    /// them.
    pub(crate) fn namespace(
        &self,
        prefix: &str,
        name: &str,
        deadline: Instant,
    ) -> Result<Namespace, Error> {
        let refs = self.names_under(&[prefix], "%(refname)", deadline)?;
        let under = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
        Ok(Namespace {
            refs: refs.len(),
            has: refs.iter().any(|r| r == name),
            clash: refs.iter().any(|r| under(r, name) || under(name, r)),
        })
    }

    /// The commit `name` holds, `None` when there is no such ref. A symbolic ref there is refused:
    /// an update through it would land on the ref it names.
    pub(crate) fn read_ref(
        &self,
        name: &str,
        deadline: Instant,
    ) -> Result<Option<CommitId>, Error> {
        self.read_ref_with(self.git(), name, deadline)
    }

    /// [`Owner::read_ref`] by `git`, which says how it is stopped.
    fn read_ref_with(
        &self,
        git: Git<'_>,
        name: &str,
        deadline: Instant,
    ) -> Result<Option<CommitId>, Error> {
        let output = git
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

    /// A new staging folder inside the owner's object folder, where an import's pack is written
    /// and checked before it moves in with the modes `shared` gives: see [`crate::store`].
    pub(crate) fn staging(&self, shared: Shared) -> Result<Staging, Error> {
        Staging::new(&self.objects(), shared)
    }

    /// What the owner's `core.sharedRepository` makes of a received pack's modes. Its last value
    /// counts, as git reads it (`exp3/config-valueless-2.56.1.log`).
    pub(crate) fn shared(&self, deadline: Instant) -> Result<Shared, Error> {
        let output = self
            .git()
            .args([
                "config",
                "--null",
                "--get-regexp",
                "^core\\.sharedrepository$",
            ])
            .run(None, deadline)?;
        // No such key: git says nothing and ends with 1. Anything else it says is a failure.
        if !output.ok() && !(output.stdout.is_empty() && output.stderr.is_empty()) {
            return Self::checked(output, "the owner's core.sharedRepository")
                .map(|_| Shared::Umask);
        }
        let Some(last) = output.stdout.split(|b| *b == 0).rfind(|r| !r.is_empty()) else {
            return Ok(Shared::Umask);
        };
        let value = last
            .iter()
            .position(|b| *b == b'\n')
            .and_then(|at| last.get(at + 1..));
        Shared::parse(value).ok_or_else(|| {
            Error::Failed(
                "the owner's core.sharedRepository is a value this tool does not read: write it \
                 as umask, group, all, true, false or an octal mode the owner can read and write"
                    .into(),
            )
        })
    }

    /// Checks the pack at `pack`, inside `staging`, with the owner's `git index-pack --strict`,
    /// every object and link, then moves it into the owner's `objects/pack` with the modes the
    /// staging folder was made with, its index last, so git sees it whole or not at all, and
    /// tells `charge` its bytes. A pack git refuses is a refusal. Whether it wrote to the
    /// owner's store: not when a whole pack of the same name was there already, or another
    /// import was moving it in.
    pub(crate) fn receive(
        &self,
        staging: &mut Staging,
        pack: &Path,
        memory: u64,
        charge: &Charge,
        deadline: Instant,
    ) -> Result<bool, Error> {
        let bytes = std::fs::metadata(pack).map_or(0, |m| m.len());
        let promoted: Vec<String> = FSCK_ERRORS.iter().map(|id| format!("{id}=error")).collect();
        let output = self
            .git()
            .args(["index-pack", "--threads=1"])
            .arg(format!("--strict={}", promoted.join(",")))
            .arg(pack)
            .memory(memory)
            .gently()
            .run(None, deadline)?;
        if !output.ok() {
            return Err(Error::Refused("the owner's store refused the objects"));
        }
        let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !name.bytes().all(|b| b.is_ascii_hexdigit()) || name.is_empty() {
            return Err(Error::Failed("index-pack named no pack".into()));
        }
        match staging.land(pack, &name, &self.objects().join("pack"))? {
            Landed::Moved => {
                charge.landed(bytes);
                Ok(true)
            }
            Landed::Present => Ok(false),
        }
    }

    /// Sets `name` to `new` if it still holds `old` (`None`: if it does not exist), never through
    /// a symbolic ref. Stopped at its deadline gently, so a git that can removes its lock. A git
    /// that does not end well is judged by the ref, read again gently, so a caller that left does
    /// not skip the look: `new` there is success, whatever git said; `old` is git's failure, or
    /// [`Error::Locked`] while a lock stands; anything else, or a ref that cannot be read, is
    /// [`Error::Failed`], since the update may have landed before something else moved the ref.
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
            .gently()
            .run(None, deadline);
        if output.as_ref().is_ok_and(Output::ok) {
            return Ok(());
        }
        let now = self
            .read_ref_with(self.git().gently(), name, Instant::now() + limits::GRACE)
            .map_err(|error| {
                Error::Failed(format!(
                    "the namespaced ref could not be read once its update started: {error}"
                ))
            })?;
        if now.as_ref() == Some(new) {
            return Ok(());
        }
        if now.as_ref() != old {
            return Err(Error::Failed(
                "the namespaced ref holds neither what the import read nor its commit once its \
                 update ended: the update may have landed before something else moved it"
                    .into(),
            ));
        }
        if self.locked(name) {
            return Err(Error::Locked);
        }
        match output {
            Ok(output) => Self::checked(output, "the namespaced ref was not set").map(drop),
            Err(stopped) => Err(Error::from(stopped)),
        }
    }

    /// Whether a lock stands on `name`: its own lock file, or the reftable's list's in a reftable
    /// repository, which are what git 2.56.1 locks for a held update
    /// (`exp3/lock-files-2.56.1.log`). This tool never removes one.
    pub(crate) fn locked(&self, name: &str) -> bool {
        [
            format!("{name}.lock"),
            "reftable/tables.list.lock".to_owned(),
        ]
        .iter()
        .any(|lock| std::fs::symlink_metadata(self.git_dir.join(lock)).is_ok())
    }

    /// Whether the owner's repository has `remote` as one remote with exactly one URL a push
    /// goes to. A remote group (`remotes.<name>`) of that name, which a push would expand to its
    /// members, or a remote whose push reaches several URLs, is not one.
    pub(crate) fn has_remote(&self, remote: &RemoteName, deadline: Instant) -> Result<bool, Error> {
        if !self
            .values(&format!("remotes.{remote}"), deadline)?
            .is_empty()
        {
            return Ok(false);
        }
        let pushurls = self.values(&format!("remote.{remote}.pushurl"), deadline)?;
        let urls = if pushurls.is_empty() {
            self.values(&format!("remote.{remote}.url"), deadline)?
        } else {
            pushurls
        };
        Ok(urls.len() == 1)
    }

    /// The values of the multi-valued `key` as git reads them: an empty value clears the ones
    /// before it.
    fn values(&self, key: &str, deadline: Instant) -> Result<Vec<Vec<u8>>, Error> {
        let output = self
            .git()
            .args(["config", "--null", "--get-all", key])
            .run(None, deadline)?;
        let mut values = Vec::new();
        let Some(listed) = output.stdout.strip_suffix(b"\0") else {
            return Ok(values);
        };
        for value in listed.split(|b| *b == 0) {
            if value.is_empty() {
                values.clear();
            } else {
                values.push(value.to_vec());
            }
        }
        Ok(values)
    }

    /// Pushes with `refspec` to the owner's remote `remote`. The environment is the cleared one
    /// with `env` on top: what the owner's settings name for the remote. Stopped at its deadline
    /// gently; a push stopped may have landed.
    pub(crate) fn push(
        &self,
        remote: &RemoteName,
        refspec: String,
        env: &[(OsString, OsString)],
        deadline: Instant,
    ) -> Result<Output, Error> {
        self.git()
            .args(PUSH_FLAGS)
            .args(PUSH_NEGATIONS)
            .arg("--")
            .arg(remote.as_str())
            .arg(refspec)
            .envs(env)
            .gently()
            .run(None, deadline)
            .map_err(|stopped| Error::Failed(stopped.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Repo {
        _dir: tempfile::TempDir,
        base: Base,
        git_dir: PathBuf,
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(30)
    }

    fn repo() -> Repo {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in ["home", "hooks"] {
            std::fs::create_dir(dir.path().join(name)).expect("mkdir");
        }
        // Where CI names the git it built and its version, that git, never the system's (as
        // `tests/support` does).
        let version = std::env::var("FOLDBOTS_GITFERRY_GIT_VERSION").ok();
        assert!(
            version.is_none() || std::env::var_os("FOLDBOTS_GITFERRY_GIT").is_some(),
            "FOLDBOTS_GITFERRY_GIT_VERSION is set and FOLDBOTS_GITFERRY_GIT is not"
        );
        let git = std::env::var_os("FOLDBOTS_GITFERRY_GIT")
            .map(PathBuf::from)
            .or_else(|| {
                ["/usr/bin/git", "/usr/local/bin/git", "/bin/git"]
                    .iter()
                    .map(PathBuf::from)
                    .find(|p| p.is_file())
            })
            .expect("git in FOLDBOTS_GITFERRY_GIT, /usr/bin, /usr/local/bin or /bin");
        if let Some(version) = version {
            let said = std::process::Command::new(&git)
                .arg("version")
                .env_clear()
                .output()
                .expect("git version");
            assert_eq!(
                String::from_utf8_lossy(&said.stdout).trim(),
                format!("git version {version}"),
                "FOLDBOTS_GITFERRY_GIT_VERSION names the git this suite must run"
            );
        }
        let base = Base {
            git,
            path: "/usr/bin:/bin".into(),
            home: dir.path().join("home"),
            hooks: dir.path().join("hooks"),
            output: crate::limits::OUTPUT,
            cancel: Default::default(),
        };
        let git_dir = dir.path().join("owner.git");
        let init = Git::new(&base, &git_dir)
            .args(["init", "--bare", "-q", "--object-format=sha1"])
            .run(None, deadline())
            .expect("init");
        assert!(init.ok());
        Repo {
            _dir: dir,
            base,
            git_dir,
        }
    }

    fn commit(repo: &Repo, message: &str) -> CommitId {
        let ident: Vec<(OsString, OsString)> = [
            ("GIT_AUTHOR_NAME", "lab"),
            ("GIT_AUTHOR_EMAIL", "lab@example.invalid"),
            ("GIT_COMMITTER_NAME", "lab"),
            ("GIT_COMMITTER_EMAIL", "lab@example.invalid"),
        ]
        .iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let tree = Git::new(&repo.base, &repo.git_dir)
            .arg("mktree")
            .run(Some(&mut &b""[..]), deadline())
            .expect("mktree");
        let tree = String::from_utf8(tree.stdout).expect("utf-8");
        let made = Git::new(&repo.base, &repo.git_dir)
            .args(["commit-tree", tree.trim(), "-m", message])
            .envs(&ident)
            .run(None, deadline())
            .expect("commit-tree");
        CommitId::parse(String::from_utf8(made.stdout).expect("utf-8").trim()).expect("id")
    }

    #[test]
    fn a_lock_on_the_ref_or_on_the_reftable_list_is_seen() {
        let repo = repo();
        let owner = Owner {
            base: &repo.base,
            git_dir: &repo.git_dir,
        };
        let name = "refs/foldbots/green/work";
        assert!(!owner.locked(name));
        // The files the git on this machine locks for a held update, one per ref format
        // (exp3/lock-files-2.56.1.log), made here by hand so a git older than reftable runs it.
        for lock in ["refs/foldbots/green/work.lock", "reftable/tables.list.lock"] {
            let path = repo.git_dir.join(lock);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, "").expect("lock");
            assert!(owner.locked(name), "{lock}");
            std::fs::remove_file(&path).expect("rm");
            assert!(!owner.locked(name), "{lock}");
        }
    }

    #[test]
    fn the_ref_moves_only_from_the_value_it_was_read_at() {
        let repo = repo();
        let owner = Owner {
            base: &repo.base,
            git_dir: &repo.git_dir,
        };
        let [a, b, c] = ["a", "b", "c"].map(|m| commit(&repo, m));
        let name = "refs/foldbots/green/work";
        let set = |new: &CommitId, old: Option<&CommitId>| {
            owner.update_ref(name, new, old, HashKind::Sha1, deadline())
        };
        set(&a, None).expect("create");
        // Another import moved it from `a` to `b` after this one read `a`.
        set(&b, Some(&a)).expect("move");
        // Lost at the update itself: the ref holds neither value, so what the update did is
        // unknown.
        for old in [Some(&a), None] {
            assert!(matches!(set(&c, old), Err(Error::Failed(_))), "{old:?}");
        }
        assert_eq!(owner.read_ref(name, deadline()), Ok(Some(b)));
    }
}
