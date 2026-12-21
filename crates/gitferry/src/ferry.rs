//! The operations, blocking: a branch's tip in the bot's git directory, an imported ref's value,
//! the bot's namespace, the report of a commit's protected changes, an import, and a publish.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use broker::git::{MAX_REMOTE_SAID, plain_bot_name};
use broker::{BranchName, Charge, CommitId, Import, Imported, Namespace, Publish, Published};
use node::BotId;

use crate::botdir::BotDir;
use crate::error::Error;
use crate::limits::Limits;
use crate::owner::Owner;
use crate::quarantine::Quarantine;
use crate::report;
use crate::run::{Base, Git};

/// How this tool runs git.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The git program, by absolute path.
    pub git: PathBuf,
    /// `PATH` for git and what it starts.
    pub path: OsString,
    /// A folder the tool owns, where each operation makes its quarantine and empty folders.
    pub work: PathBuf,
    pub limits: Limits,
}

/// What the caller of one operation gives it: the time it must end by, and a flag the caller sets
/// when it stops waiting. Work that has not yet written to the owner's repository or the remote
/// stops at either.
#[derive(Clone, Debug)]
pub struct Caller {
    pub deadline: Instant,
    pub cancel: Arc<AtomicBool>,
}

impl Caller {
    /// A caller that waits until `deadline`.
    pub fn until(deadline: Instant) -> Self {
        Self {
            deadline,
            cancel: Arc::default(),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// The oldest git this tool runs, as `(major, minor)`: the oldest its whole suite was measured
/// on. An older one lacks `core.maxTreeDepth` and would ignore the setting in silence.
pub const OLDEST_GIT: (u32, u32) = (2, 43);

/// The ref an import writes: `refs/foldbots/<bot>/<branch>`. The bot's name must be a plain one
/// ([`plain_bot_name`]), as the broker's policy requires, so no bot can name a namespace that is
/// another's, or reach `refs/heads` or `HEAD`; the branch is a [`BranchName`], whose grammar keeps
/// it inside the namespace.
pub fn namespaced_ref(bot: &BotId, branch: &BranchName) -> Result<String, Error> {
    Ok(format!("{}{branch}", namespace_of(bot)?))
}

fn namespace_of(bot: &BotId) -> Result<String, Error> {
    if !plain_bot_name(bot.as_str()) {
        return Err(Error::Refused("the bot's name cannot name a namespace"));
    }
    Ok(format!("refs/foldbots/{bot}/"))
}

/// One operation's folders: an empty home, an empty hooks folder, an empty template, and room
/// for the quarantine. Gone when dropped.
struct Scratch {
    dir: tempfile::TempDir,
    base: Base,
}

impl Scratch {
    fn new(settings: &Settings, caller: &Caller) -> Result<Self, Error> {
        let failed = |e: std::io::Error| Error::Failed(e.to_string());
        let dir = tempfile::Builder::new()
            .prefix("gitferry-")
            .tempdir_in(&settings.work)
            .map_err(failed)?;
        for name in ["home", "hooks", "template"] {
            fs::create_dir(dir.path().join(name)).map_err(failed)?;
        }
        let base = Base {
            git: settings.git.clone(),
            path: settings.path.clone(),
            home: dir.path().join("home"),
            hooks: dir.path().join("hooks"),
            output: settings.limits.output,
            cancel: caller.cancel.clone(),
        };
        let version = Git::new(&base, &base.home)
            .arg("version")
            .run(None, caller.deadline)?;
        if !version.ok() || git_version(&version.stdout).is_none_or(|v| v < OLDEST_GIT) {
            return Err(Error::OldGit);
        }
        Ok(Self { dir, base })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn owner<'a>(&'a self, git_dir: &'a Path) -> Owner<'a> {
        Owner {
            base: &self.base,
            git_dir,
        }
    }
}

/// `(major, minor)` from what `git version` prints.
fn git_version(said: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(said).ok()?.trim_end();
    let mut parts = text.strip_prefix("git version ")?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The commit the bot's `branch` names, read as data from `bot_dir`; ids are the owner's kind.
pub fn tip(
    settings: &Settings,
    caller: &Caller,
    bot_dir: &Path,
    owner_git_dir: &Path,
    branch: &BranchName,
) -> Result<CommitId, Error> {
    let scratch = Scratch::new(settings, caller)?;
    let kind = scratch.owner(owner_git_dir).kind(caller.deadline)?;
    BotDir::open(bot_dir)?.tip(branch, kind)
}

/// The commit the bot's imported `branch` holds in the owner's repository.
pub fn imported(
    settings: &Settings,
    caller: &Caller,
    bot: &BotId,
    owner_git_dir: &Path,
    branch: &BranchName,
) -> Result<Option<CommitId>, Error> {
    let name = namespaced_ref(bot, branch)?;
    let scratch = Scratch::new(settings, caller)?;
    scratch
        .owner(owner_git_dir)
        .read_ref(&name, caller.deadline)
}

/// How many refs the bot has in its namespace of the owner's repository, and whether `branch` is
/// one.
pub fn namespace(
    settings: &Settings,
    caller: &Caller,
    bot: &BotId,
    owner_git_dir: &Path,
    branch: &BranchName,
) -> Result<Namespace, Error> {
    let prefix = namespace_of(bot)?;
    let name = namespaced_ref(bot, branch)?;
    let scratch = Scratch::new(settings, caller)?;
    let found = scratch
        .owner(owner_git_dir)
        .namespace(&prefix, &name, caller.deadline)?;
    Ok(Namespace {
        refs: found.refs,
        has_branch: found.has,
    })
}

/// The protected paths the commits reachable from `commit`, which the owner's repository holds,
/// and from none of the owner's branches change: see [`broker::Git::unseen`]. `protected` adds
/// the paths the owner's git config names as programs.
pub fn unseen(
    settings: &Settings,
    caller: &Caller,
    owner_git_dir: &Path,
    protected: &[String],
    commit: &CommitId,
) -> Result<Vec<String>, Error> {
    let scratch = Scratch::new(settings, caller)?;
    let owner = scratch.owner(owner_git_dir);
    let branches = owner.branches(caller.deadline)?;
    let git = Git::new(&scratch.base, owner_git_dir).memory(settings.limits.memory);
    report::protected_changes(git, commit, &branches, protected, caller.deadline)
}

/// Brings `import.commit` from `bot_dir` to the owner's repository as the bot's namespaced ref
/// for `import.branch`, after every check, and reports its protected changes as [`unseen`] does.
///
/// The checks end [`Limits::owner_time`] before the deadline; an import with less time left, or
/// whose caller left, stops before it writes to the owner's repository. The bytes of a pack that
/// moves into the owner's store go to `charge` once it is there, whatever follows.
#[allow(clippy::too_many_arguments)]
pub fn import(
    settings: &Settings,
    caller: &Caller,
    bot: &BotId,
    bot_dir: &Path,
    owner_git_dir: &Path,
    protected: &[String],
    import: &Import,
    charge: &Charge,
) -> Result<Imported, Error> {
    let prefix = namespace_of(bot)?;
    let name = namespaced_ref(bot, &import.branch)?;
    let scratch = Scratch::new(settings, caller)?;
    let end = caller
        .deadline
        .min(Instant::now() + settings.limits.import_time);
    let checks_end = end
        .checked_sub(settings.limits.owner_time)
        .ok_or(Error::Deadline)?;
    let owner = scratch.owner(owner_git_dir);
    let kind = owner.kind(checks_end)?;
    if import.commit.as_str().len() != kind.hex_len() {
        return Err(Error::Refused("a commit id of another hash"));
    }
    let bot_dir = BotDir::open(bot_dir)?;
    let quarantine = Quarantine::create(
        &scratch.base,
        scratch.path("quarantine"),
        &scratch.path("template"),
        kind,
        &settings.limits,
        checks_end,
    )?;
    quarantine.ingest(&bot_dir)?;
    let own = quarantine.bound()?;
    quarantine.borrow(&owner.objects())?;
    quarantine.fsck()?;
    quarantine.is_commit(&import.commit)?;
    let base = owner.base(&prefix, checks_end)?;
    let new_objects = quarantine.connect(&import.commit, &base, &own)?;
    let branches = owner.branches(checks_end)?;
    if !branches.is_empty() && quarantine.has_new_root(&import.commit, &base)? {
        return Err(Error::Refused(
            "a root commit, and the owner's repository has branches",
        ));
    }
    let touched_protected = quarantine.protected_changes(&import.commit, &branches, protected)?;
    let old = owner.read_ref(&name, checks_end)?;
    if old.as_ref() == Some(&import.commit) {
        return Ok(Imported { touched_protected });
    }
    if let Some(old) = &old
        && !import.force
        && !quarantine.is_ancestor(old, &import.commit)?
    {
        return Err(Error::NotFastForward);
    }
    if owner.namespace(&prefix, &name, checks_end)?.clash {
        return Err(Error::Refused(
            "the branch clashes with another of the bot's",
        ));
    }
    // The owner's repository changes only with the time kept for it, for a caller still
    // waiting, and while the ref holds what the checks read with no lock on it. Checked before
    // a pack is built, so a branch that cannot move costs none, and again right before the pack
    // moves in.
    let ready = || -> Result<(), Error> {
        if caller.cancelled() || Instant::now() >= checks_end {
            return Err(Error::Deadline);
        }
        if owner.read_ref(&name, end)? != old {
            return Err(Error::Moved);
        }
        if owner.locked(&name) {
            return Err(Error::Locked);
        }
        Ok(())
    };
    ready()?;
    let mut staging = if new_objects > 0 {
        let shared = owner.shared(checks_end)?;
        Some(owner.staging(shared)?)
    } else {
        None
    };
    let pack = staging.as_ref().map(|dir| dir.path().join("incoming.pack"));
    let count = match &pack {
        Some(pack) => quarantine.pack(&import.commit, &base, pack)?,
        None => 0,
    };
    ready()?;
    let written = match (staging.as_mut(), pack.filter(|_| count > 0)) {
        (Some(staging), Some(pack)) => {
            owner.receive(staging, &pack, settings.limits.memory, charge, end)?
        }
        _ => false,
    };
    drop(staging);
    owner
        .update_ref(&name, &import.commit, old.as_ref(), kind, end)
        .map_err(|error| match error {
            // Each says the ref did not move, and allows for objects left in the store.
            Error::Moved | Error::Locked | Error::Failed(_) => error,
            error if written => Error::Failed(format!(
                "{error}, after the objects reached the owner's store, where they stay unreachable"
            )),
            error => error,
        })?;
    Ok(Imported { touched_protected })
}

/// Pushes `publish.commit`, which must still be the bot's imported `publish.branch`, to
/// `refs/heads/<publish.target>` on the owner's remote `publish.remote`, with `env` on top of
/// the cleared environment. No force unless `publish.force`.
pub fn publish(
    settings: &Settings,
    caller: &Caller,
    bot: &BotId,
    owner_git_dir: &Path,
    env: &[(OsString, OsString)],
    publish: &Publish,
) -> Result<Published, Error> {
    let name = namespaced_ref(bot, &publish.branch)?;
    let scratch = Scratch::new(settings, caller)?;
    let end = caller
        .deadline
        .min(Instant::now() + settings.limits.push_time);
    let owner = scratch.owner(owner_git_dir);
    match owner.read_ref(&name, end)? {
        Some(commit) if commit == publish.commit => {}
        Some(_) => return Err(Error::Moved),
        None => return Err(Error::NoBranch),
    }
    if !owner.has_remote(&publish.remote, end)? {
        return Err(Error::NoRemote);
    }
    if caller.cancelled() {
        return Err(Error::Deadline);
    }
    let force = if publish.force { "+" } else { "" };
    let refspec = format!("{force}{}:refs/heads/{}", publish.commit, publish.target);
    let output = owner.push(&publish.remote, refspec, env, end)?;
    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Published {
        accepted: output.ok(),
        remote_said: broker::git::for_owner(&said, MAX_REMOTE_SAID, true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_git_reports() {
        assert_eq!(git_version(b"git version 2.56.1\n"), Some((2, 56)));
        assert_eq!(git_version(b"git version 3.0.0.rc1\n"), Some((3, 0)));
        assert_eq!(git_version(b"git version 2.43.0\n"), Some((2, 43)));
        for odd in [
            &b""[..],
            b"git version\n",
            b"git version x.y\n",
            b"hub version 2.56.1\n",
        ] {
            assert_eq!(git_version(odd), None, "{odd:?}");
        }
        assert!(Some((2, 43)) >= Some(OLDEST_GIT) && Some((2, 42)) < Some(OLDEST_GIT));
    }

    #[test]
    fn a_namespace_is_the_bots_own() {
        let branch = BranchName::parse("fix/x").expect("branch");
        assert_eq!(
            namespaced_ref(&BotId::new("green-1"), &branch),
            Ok("refs/foldbots/green-1/fix/x".into())
        );
        for bad in [
            "",
            "a/b",
            "..",
            "-x",
            "_x",
            "a b",
            "a.b",
            "é",
            &"b".repeat(65),
        ] {
            assert!(
                namespaced_ref(&BotId::new(bad), &branch).is_err(),
                "{bad:?}"
            );
        }
    }
}
