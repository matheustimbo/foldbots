//! The four operations, blocking: a branch's tip in the bot's git directory, an imported ref's
//! value, an import, and a publish.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use broker::git::MAX_REPORTED_PATHS;
use broker::{BranchName, CommitId, Import, Imported, Publish, Published};
use node::BotId;

use crate::botdir::BotDir;
use crate::error::Error;
use crate::limits::Limits;
use crate::owner::Owner;
use crate::quarantine::Quarantine;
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

/// The oldest git this tool runs, as `(major, minor)`: the one its checks were measured on. An
/// older git may lack one, such as `core.maxTreeDepth`, and would ignore the setting in silence.
pub const OLDEST_GIT: (u32, u32) = (2, 56);

/// The most characters of a bot's name in its namespace.
pub const MAX_BOT_NAME: usize = 64;

/// The ref an import writes: `refs/foldbots/<bot>/<branch>`. The bot's name must be one to
/// [`MAX_BOT_NAME`] ASCII letters, digits, `-` and `_`, the first a letter or a digit, so no bot
/// can name a namespace that is another's, or reach `refs/heads` or `HEAD`; the branch is a
/// [`BranchName`], whose grammar keeps it inside the namespace.
pub fn namespaced_ref(bot: &BotId, branch: &BranchName) -> Result<String, Error> {
    let name = bot.as_str();
    let plain = (1..=MAX_BOT_NAME).contains(&name.len())
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !plain {
        return Err(Error::Refused("the bot's name cannot name a namespace"));
    }
    Ok(format!("refs/foldbots/{name}/{branch}"))
}

/// One operation's folders: an empty home, an empty hooks folder, an empty template, and room
/// for the quarantine. Gone when dropped.
struct Scratch {
    dir: tempfile::TempDir,
    base: Base,
}

impl Scratch {
    fn new(settings: &Settings) -> Result<Self, Error> {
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
        };
        let deadline = Instant::now() + settings.limits.import_time;
        let version = Git::new(&base, &base.home)
            .arg("version")
            .run(None, deadline)?;
        if !version.ok() || git_version(&version.stdout).is_none_or(|v| v < OLDEST_GIT) {
            return Err(Error::OldGit);
        }
        Ok(Self { dir, base })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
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
    bot_dir: &Path,
    owner_git_dir: &Path,
    branch: &BranchName,
) -> Result<CommitId, Error> {
    let scratch = Scratch::new(settings)?;
    let deadline = Instant::now() + settings.limits.import_time;
    let owner = Owner {
        base: &scratch.base,
        git_dir: owner_git_dir,
    };
    let kind = owner.kind(deadline)?;
    BotDir::open(bot_dir)?.tip(branch, kind)
}

/// The commit the bot's imported `branch` holds in the owner's repository.
pub fn imported(
    settings: &Settings,
    bot: &BotId,
    owner_git_dir: &Path,
    branch: &BranchName,
) -> Result<Option<CommitId>, Error> {
    let name = namespaced_ref(bot, branch)?;
    let scratch = Scratch::new(settings)?;
    let deadline = Instant::now() + settings.limits.import_time;
    Owner {
        base: &scratch.base,
        git_dir: owner_git_dir,
    }
    .read_ref(&name, deadline)
}

/// Brings `import.commit` from `bot_dir` to the owner's repository as the bot's namespaced ref
/// for `import.branch`, after every check. Reports the changed paths that are `protected` (the
/// paths the owner's git config names as programs), or under one.
pub fn import(
    settings: &Settings,
    bot: &BotId,
    bot_dir: &Path,
    owner_git_dir: &Path,
    protected: &[String],
    import: &Import,
) -> Result<Imported, Error> {
    let name = namespaced_ref(bot, &import.branch)?;
    let scratch = Scratch::new(settings)?;
    let deadline = Instant::now() + settings.limits.import_time;
    let owner = Owner {
        base: &scratch.base,
        git_dir: owner_git_dir,
    };
    let kind = owner.kind(deadline)?;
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
        deadline,
    )?;
    quarantine.ingest(&bot_dir)?;
    quarantine.bound()?;
    quarantine.borrow(&owner.objects())?;
    quarantine.fsck()?;
    quarantine.is_commit(&import.commit)?;
    let tips = owner.tips(deadline)?;
    let new_objects = quarantine.connect(&import.commit, &tips)?;
    let old = owner.read_ref(&name, deadline)?;
    if old.as_ref() == Some(&import.commit) {
        return Ok(Imported::default());
    }
    if let Some(old) = &old
        && !import.force
        && !quarantine.is_ancestor(old, &import.commit)?
    {
        return Err(Error::NotFastForward);
    }
    let touched_protected = touched(&quarantine.changed_paths(&import.commit, &tips)?, protected);
    if new_objects > 0 {
        let pack = quarantine.pack(&import.commit, &tips, &scratch.path("transfer"))?;
        owner.receive(&pack, settings.limits.memory, deadline)?;
    }
    owner.update_ref(&name, &import.commit, old.as_ref(), kind, deadline)?;
    Ok(Imported { touched_protected })
}

/// The `changed` paths that are a `protected` path or below one, compared without ASCII case as
/// the owner's filesystem may, at most [`MAX_REPORTED_PATHS`].
fn touched(changed: &[String], protected: &[String]) -> Vec<String> {
    let below = |path: &str, top: &str| {
        let top = top.trim_end_matches('/');
        path.len() >= top.len()
            && path
                .get(..top.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(top))
            && path
                .get(top.len()..)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    changed
        .iter()
        .filter(|path| protected.iter().any(|top| below(path, top)))
        .take(MAX_REPORTED_PATHS)
        .cloned()
        .collect()
}

/// Pushes `publish.commit`, which must still be the bot's imported `publish.branch`, to
/// `refs/heads/<publish.target>` on the owner's remote `publish.remote`, with `env` on top of
/// the cleared environment. No force unless `publish.force`.
pub fn publish(
    settings: &Settings,
    bot: &BotId,
    owner_git_dir: &Path,
    env: &[(OsString, OsString)],
    publish: &Publish,
) -> Result<Published, Error> {
    let name = namespaced_ref(bot, &publish.branch)?;
    let scratch = Scratch::new(settings)?;
    let deadline = Instant::now() + settings.limits.push_time;
    let owner = Owner {
        base: &scratch.base,
        git_dir: owner_git_dir,
    };
    match owner.read_ref(&name, deadline)? {
        Some(commit) if commit == publish.commit => {}
        Some(_) => return Err(Error::Moved),
        None => return Err(Error::NoBranch),
    }
    if !owner.has_remote(&publish.remote, deadline)? {
        return Err(Error::NoRemote);
    }
    let force = if publish.force { "+" } else { "" };
    let refspec = format!("{force}{}:refs/heads/{}", publish.commit, publish.target);
    let output = owner.push(&publish.remote, refspec, env, deadline)?;
    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Published {
        accepted: output.ok(),
        remote_said: shown(&said),
    })
}

/// `text` cut to [`broker::git::MAX_REMOTE_SAID`] characters, each control character but a
/// newline shown as `?`.
fn shown(text: &str) -> String {
    text.chars()
        .take(broker::git::MAX_REMOTE_SAID)
        .map(|c| if c.is_control() && c != '\n' { '?' } else { c })
        .collect()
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
        assert!(Some((2, 56)) >= Some(OLDEST_GIT) && Some((2, 55)) < Some(OLDEST_GIT));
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

    #[test]
    fn a_protected_path_or_one_below_it_is_reported() {
        let changed: Vec<String> = [
            ".husky/pre-commit",
            ".HUSKY/x",
            ".huskyrc",
            "src/a",
            "tool.json",
        ]
        .map(String::from)
        .into();
        let protected = [".husky".to_owned(), "tool.json".to_owned()];
        assert_eq!(
            touched(&changed, &protected),
            [".husky/pre-commit", ".HUSKY/x", "tool.json"]
        );
    }
}
