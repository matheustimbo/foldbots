//! The git port: what the broker needs from the tool that brings a bot's commits to its owner's
//! repository and out to a remote, in the broker's own words.
//!
//! A bot commits in a git directory of its own. Its commits reach the owner only through two
//! calls: an import, which makes a branch of the bot's a ref in the owner's repository, in the
//! bot's own namespace, and a publish, which pushes such a ref to a remote the owner has. The
//! broker decides each one against the bot's rule and the owner's grants; the tool behind this
//! port carries out only what the broker allowed, with the commit the broker saw.

use std::fmt;
use std::future::Future;

use node::BotId;
use serde::{Deserialize, Serialize};

use crate::engine::{ProjectId, Slot};

/// The most bytes a branch name may have.
pub const MAX_BRANCH_LEN: usize = 200;
/// The most `/`-separated parts a branch name may have.
pub const MAX_BRANCH_PARTS: usize = 8;
/// The most bytes a remote name may have.
pub const MAX_REMOTE_LEN: usize = 64;

/// Whether `part` is one part of a name: ASCII letters, digits, `.`, `-` and `_`, the first a
/// letter or a digit, not ending in `.` or `.lock`, with no `..`.
fn plain_part(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !part.ends_with('.')
        && !part.ends_with(".lock")
        && !part.contains("..")
}

/// A branch, as a bot names one of its own or a remote's: one to [`MAX_BRANCH_PARTS`] parts
/// joined by `/`, each a plain part (see [`BranchName::parse`]), at most [`MAX_BRANCH_LEN`] bytes.
///
/// The grammar is this crate's, narrower than git's: no control byte, space, `~^:?*[\`, `@{`,
/// leading `-` or `.`, empty part, `..` or `.lock` part can be written, so a branch name never
/// reads as an option, a revision expression, a path that climbs, or a lock file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchName(String);

impl BranchName {
    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        let parts = text.split('/').count();
        let fits = text.len() <= MAX_BRANCH_LEN
            && parts <= MAX_BRANCH_PARTS
            && text.split('/').all(plain_part);
        fits.then(|| Self(text.to_owned())).ok_or(InvalidName)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A remote of the owner's repository, by name: one plain part of at most [`MAX_REMOTE_LEN`]
/// bytes. The name is all a bot or a rule can say; where it leads is the owner's configuration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RemoteName(String);

impl RemoteName {
    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        (text.len() <= MAX_REMOTE_LEN && plain_part(text))
            .then(|| Self(text.to_owned()))
            .ok_or(InvalidName)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A full commit id: 40 lowercase hexadecimal digits (SHA-1) or 64 (SHA-256).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommitId(String);

impl CommitId {
    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        let fits = matches!(text.len(), 40 | 64)
            && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        fits.then(|| Self(text.to_owned())).ok_or(InvalidName)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CommitId({})", self.0)
    }
}

macro_rules! text_conversions {
    ($($name:ident),*) => {$(
        impl TryFrom<String> for $name {
            type Error = InvalidName;

            fn try_from(text: String) -> Result<Self, InvalidName> {
                Self::parse(&text)
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> String {
                name.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

text_conversions!(BranchName, RemoteName, CommitId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a valid name")]
pub struct InvalidName;

/// Bring the bot's `branch`, at `commit`, to the owner's repository as the ref the tool names for
/// it in the bot's namespace. Only a fast-forward of that ref unless `force`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Import {
    pub branch: BranchName,
    pub commit: CommitId,
    pub force: bool,
}

/// Push `commit`, the value of the bot's imported `branch`, to `target` on the owner's remote
/// `remote`. No force unless `force`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Publish {
    pub branch: BranchName,
    pub commit: CommitId,
    pub remote: RemoteName,
    pub target: BranchName,
    pub force: bool,
}

/// One git action with every value an owner's grant binds: the source commit, the target, and
/// the force flag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GitAction {
    Import(Import),
    Publish(Publish),
}

/// What an import found. The import went through; this is a report for the owner, not a
/// refusal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// The paths the imported commits change that the owner's git configuration names as
    /// programs (hooks, filters, included config), at most [`MAX_REPORTED_PATHS`].
    pub touched_protected: Vec<String>,
}

/// How a push ended, with the remote's own words cut to [`MAX_REMOTE_SAID`] characters, for the
/// owner's log. They never reach the bot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Published {
    /// Whether the remote took the push. A refusal changed nothing.
    pub accepted: bool,
    pub remote_said: String,
}

/// The most paths an import reports.
pub const MAX_REPORTED_PATHS: usize = 100;
/// The most characters of a remote's answer kept.
pub const MAX_REMOTE_SAID: usize = 2000;

/// Why a git call did not go through. Every kind but [`GitError::Failed`] left the owner's
/// repository and the remote as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum GitError {
    /// No git work is wired for this bot and project.
    #[error("no git work here")]
    Unavailable,
    /// The bot has no such branch, or no imported one by that name.
    #[error("no such branch")]
    NoBranch,
    /// The bot's git directory or its commits failed a check or a bound.
    #[error("refused by a check")]
    Refused,
    /// Not a fast-forward, and the call had no force.
    #[error("not a fast-forward")]
    NotFastForward,
    /// The ref moved since the broker decided.
    #[error("the ref moved")]
    Moved,
    /// The owner's repository has no remote by that name.
    #[error("no such remote")]
    NoRemote,
    /// Anything else, a deadline included. It may have changed something.
    #[error("the git work failed")]
    Failed,
}

/// The tool behind the port. Like [`crate::Engine`], it must be safe to cancel at any await, hold
/// the call's [`Slot`] while any work it started for the call goes on, and drop it after.
pub trait Git: Send + Sync + 'static {
    /// The commit the bot's own `branch` names now, read as data from its git directory.
    fn tip(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        slot: Slot,
    ) -> impl Future<Output = Result<CommitId, GitError>> + Send;

    /// The commit the bot's imported `branch` names in the owner's repository, if any.
    fn imported(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<CommitId>, GitError>> + Send;

    /// Carries out an import the broker allowed, with exactly its commit.
    fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        slot: Slot,
    ) -> impl Future<Output = Result<Imported, GitError>> + Send;

    /// Carries out a publish the broker allowed, with exactly its commit and target.
    fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        slot: Slot,
    ) -> impl Future<Output = Result<Published, GitError>> + Send;
}

/// No git work: every call answers [`GitError::Unavailable`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoGit;

impl Git for NoGit {
    async fn tip(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &BranchName,
        _: Slot,
    ) -> Result<CommitId, GitError> {
        Err(GitError::Unavailable)
    }

    async fn imported(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &BranchName,
        _: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        Err(GitError::Unavailable)
    }

    async fn import(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &Import,
        _: Slot,
    ) -> Result<Imported, GitError> {
        Err(GitError::Unavailable)
    }

    async fn publish(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &Publish,
        _: Slot,
    ) -> Result<Published, GitError> {
        Err(GitError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_name_is_plain_parts() {
        for good in [
            "main",
            "feat/x",
            "a.b-c_d/e1",
            "foldbots/green/fix-1",
            "v1.2",
        ] {
            assert!(BranchName::parse(good).is_ok(), "{good:?}");
        }
        let long = "a".repeat(MAX_BRANCH_LEN + 1);
        let deep = ["a"; MAX_BRANCH_PARTS + 1].join("/");
        for bad in [
            "", "/", "a/", "/a", "a//b", "..", "a/../b", "a..b", "x.lock", "a/x.lock", "a.", "-x",
            ".x", "_x", "a b", "a\nb", "a\u{7f}", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b",
            "a@{1}", "HEAD@{0}", "é", &long, &deep,
        ] {
            assert_eq!(BranchName::parse(bad), Err(InvalidName), "{bad:?}");
        }
    }

    #[test]
    fn a_remote_name_is_one_plain_part() {
        assert!(RemoteName::parse("origin").is_ok());
        assert!(RemoteName::parse("my-fork.2").is_ok());
        for bad in [
            "",
            "a/b",
            "-o",
            "..",
            "x.lock",
            "a b",
            &"r".repeat(MAX_REMOTE_LEN + 1),
        ] {
            assert_eq!(RemoteName::parse(bad), Err(InvalidName), "{bad:?}");
        }
    }

    #[test]
    fn a_commit_id_is_full_lowercase_hex() {
        assert!(CommitId::parse(&"a".repeat(40)).is_ok());
        assert!(CommitId::parse(&"0".repeat(64)).is_ok());
        for bad in [
            "a".repeat(39),
            "a".repeat(41),
            "A".repeat(40),
            "g".repeat(40),
            "HEAD".into(),
            String::new(),
        ] {
            assert_eq!(CommitId::parse(&bad), Err(InvalidName), "{bad:?}");
        }
    }
}
