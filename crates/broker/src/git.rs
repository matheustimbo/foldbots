//! The git port: what the broker needs from the tool that brings a bot's commits to its owner's
//! repository and out to a remote, in the broker's own words.
//!
//! A bot commits in a git directory of its own. Its commits reach the owner only through two
//! calls: an import, which makes a branch of the bot's a ref in the owner's repository, in the
//! bot's own namespace, and a publish, which pushes such a ref to a remote the owner has. The
//! broker decides each one against the bot's rule and the owner's grants; the tool behind this
//! port carries out only what the broker allowed, with the commit the broker saw.
//!
//! Every call gets a deadline: the broker's own for the call. The tool ends its work by then and
//! answers within [`PORT_GRACE`] of it; work that has not reached the owner's repository or the
//! remote by then does not reach it later, and work dropped by the broker stops the same way.

use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use node::BotId;
use serde::{Deserialize, Serialize};

use crate::engine::{ProjectId, Slot};

mod masked;
mod shown;

pub use shown::{
    MAX_REMOTE_SAID, MAX_REPORTED_CHARS, MAX_REPORTED_PATH, MAX_REPORTED_PATHS, for_owner,
    reported_paths,
};

/// The most bytes a branch name may have.
pub const MAX_BRANCH_LEN: usize = 200;
/// The most `/`-separated parts a branch name may have.
pub const MAX_BRANCH_PARTS: usize = 8;
/// The most bytes a remote name may have.
pub const MAX_REMOTE_LEN: usize = 64;
/// The most characters of a bot's name.
pub const MAX_BOT_NAME: usize = 64;
/// How long after the deadline it was given a port may take to answer: the time to stop a git
/// that writes, gently, and report what it did.
pub const PORT_GRACE: Duration = Duration::from_secs(5);

/// Whether `name` can name a bot: one to [`MAX_BOT_NAME`] ASCII letters, digits, `-` and `_`, the
/// first a letter or a digit. A policy naming any other bot is invalid, so a bot's git namespace
/// is a single plain part: it never climbs, never reaches `refs/heads` or `HEAD`, and never is
/// another bot's.
pub fn plain_bot_name(name: &str) -> bool {
    (1..=MAX_BOT_NAME).contains(&name.len())
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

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
/// joined by `/`, each a plain part (see [`BranchName::parse`]) other than `HEAD`, at most
/// [`MAX_BRANCH_LEN`] bytes.
///
/// The grammar is this crate's, narrower than git's: no control byte, space, `~^:?*[\`, `@{`,
/// leading `-` or `.`, empty part, `..` or `.lock` part, or `HEAD` can be written, so a branch
/// name never reads as an option, a revision expression, a path that climbs, a lock file, or a
/// symbolic ref of git's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchName(String);

impl BranchName {
    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        let parts = text.split('/').count();
        let fits = text.len() <= MAX_BRANCH_LEN
            && parts <= MAX_BRANCH_PARTS
            && text
                .split('/')
                .all(|part| plain_part(part) && part != "HEAD");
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
    /// The protected paths the imported commits change that the owner's branches do not have, as
    /// [`reported_paths`] shows them: see [`Git::unseen`].
    pub touched_protected: Vec<String>,
}

/// Told the bytes an import wrote to the owner's store, once they are there: by the code that
/// moves them in, whatever the import's outcome and whether or not its call is still awaited.
#[derive(Clone)]
pub struct Charge(Arc<dyn Fn(u64) + Send + Sync>);

impl Charge {
    pub fn new(landed: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self(Arc::new(landed))
    }

    /// A charge that counts nothing: for an import no budget pays.
    pub fn nothing() -> Self {
        Self::new(|_| {})
    }

    pub fn landed(&self, bytes: u64) {
        (self.0)(bytes);
    }
}

impl fmt::Debug for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Charge")
    }
}

/// The bot's namespace in the owner's repository, as an import would find it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Namespace {
    /// How many refs the bot has there.
    pub refs: usize,
    /// Whether the branch asked for is one of them, so an import moves it instead of adding one.
    pub has_branch: bool,
}

/// How a push ended, with the remote's own words cut to [`MAX_REMOTE_SAID`] characters, for the
/// owner's log. They never reach the bot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Published {
    /// Whether the remote took the push. A refusal changed nothing.
    pub accepted: bool,
    pub remote_said: String,
}

/// Why a git call did not go through. Each kind but [`GitError::Moved`], [`GitError::Locked`] and
/// [`GitError::Failed`] left the owner's repository and the remote as they were.
/// [`GitError::Moved`] and [`GitError::Locked`] left every ref and the remote as they were, but
/// may come after the owner's store received the objects of an import: those objects are then
/// unreachable, as after any fetch that was not kept, no ref names them, and their bytes were
/// charged. [`GitError::Failed`] may have changed anything: an import
/// that fails after its objects reached the owner's store, a deadline included, is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum GitError {
    /// No git work is wired for this bot and project.
    #[error("no git work here")]
    Unavailable,
    /// The git the tool was given is older than the oldest it runs: the owner must install a
    /// newer one.
    #[error("git is too old")]
    OldGit,
    /// The deadline passed, or the call was dropped, before the work reached the owner's
    /// repository or the remote.
    #[error("the deadline passed before anything changed")]
    Deadline,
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
    /// The bot's ref in the owner's repository is locked, by a git that holds it or by a lock file
    /// a killed git left; in a reftable repository the lock is the whole repository's. Every
    /// later import of that branch meets it until the lock goes. The owner removes a lock file,
    /// which the tool names in its docs, only after checking that no git runs in the repository;
    /// the tool never removes one.
    #[error(
        "the branch is locked: a running git may hold the lock; check that none runs in the \
         owner's repository before removing the lock file"
    )]
    Locked,
    /// The owner's repository has no remote by that name.
    #[error("no such remote")]
    NoRemote,
    /// The owner's repository is past a bound the tool reads it within: it has more refs than
    /// the tool's bound on a git's output lists. Nothing changed; the bot's commits were not
    /// the reason.
    #[error("the owner's repository has more refs than the tool lists")]
    OwnerBound,
    /// Anything else, a deadline once the work wrote to the owner's repository or the remote
    /// included. It may have changed something.
    #[error("the git work failed")]
    Failed,
}

/// The tool behind the port. Like [`crate::Engine`], it must be safe to cancel at any await, hold
/// the call's [`Slot`] while any work it started for the call goes on, and drop it after. Each
/// call ends its work by `deadline` and answers within [`PORT_GRACE`] of it; work a dropped call
/// had not yet carried to the owner's repository or the remote stops there.
pub trait Git: Send + Sync + 'static {
    /// The commit the bot's own `branch` names now, read as data from its git directory.
    fn tip(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> impl Future<Output = Result<CommitId, GitError>> + Send;

    /// The commit the bot's imported `branch` names in the owner's repository, if any.
    fn imported(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<CommitId>, GitError>> + Send;

    /// The bot's namespace in the owner's repository, and whether `branch` is in it.
    fn namespace(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> impl Future<Output = Result<Namespace, GitError>> + Send;

    /// The protected paths that the commits reachable from the imported `commit`, and from none of
    /// the owner's branches (`refs/heads/`), change, as [`reported_paths`] shows them: what
    /// checking `commit` out would bring that the owner's branches do not have. Protected are the
    /// paths the caller names, and always `.gitattributes`, `.gitmodules` and `.lfsconfig` at any
    /// depth, a new or changed symlink, and a gitlink.
    fn unseen(
        &self,
        bot: &BotId,
        project: &ProjectId,
        commit: &CommitId,
        deadline: Instant,
        slot: Slot,
    ) -> impl Future<Output = Result<Vec<String>, GitError>> + Send;

    /// Carries out an import the broker allowed, with exactly its commit. The bytes it writes to
    /// the owner's store go to `charge` as they land, also when the call was dropped meanwhile
    /// or the import then fails.
    fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        charge: Charge,
        deadline: Instant,
        slot: Slot,
    ) -> impl Future<Output = Result<Imported, GitError>> + Send;

    /// Carries out a publish the broker allowed, with exactly its commit and target.
    fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        deadline: Instant,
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
        _: Instant,
        _: Slot,
    ) -> Result<CommitId, GitError> {
        Err(GitError::Unavailable)
    }

    async fn imported(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &BranchName,
        _: Instant,
        _: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        Err(GitError::Unavailable)
    }

    async fn namespace(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &BranchName,
        _: Instant,
        _: Slot,
    ) -> Result<Namespace, GitError> {
        Err(GitError::Unavailable)
    }

    async fn unseen(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &CommitId,
        _: Instant,
        _: Slot,
    ) -> Result<Vec<String>, GitError> {
        Err(GitError::Unavailable)
    }

    async fn import(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &Import,
        _: Charge,
        _: Instant,
        _: Slot,
    ) -> Result<Imported, GitError> {
        Err(GitError::Unavailable)
    }

    async fn publish(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &Publish,
        _: Instant,
        _: Slot,
    ) -> Result<Published, GitError> {
        Err(GitError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_branch_tells_the_owner_a_running_git_may_hold_it() {
        let said = GitError::Locked.to_string();
        assert!(
            said.contains("running git") && said.contains("check"),
            "{said}"
        );
    }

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
            "a@{1}", "HEAD@{0}", "é", "HEAD", "a/HEAD", "HEAD/a", &long, &deep,
        ] {
            assert_eq!(BranchName::parse(bad), Err(InvalidName), "{bad:?}");
        }
    }

    #[test]
    fn a_bot_name_is_one_plain_part() {
        for good in ["g", "green-1", "b_2", &"b".repeat(MAX_BOT_NAME)] {
            assert!(plain_bot_name(good), "{good:?}");
        }
        for bad in [
            "",
            "a/b",
            "..",
            "-x",
            "_x",
            "a b",
            "a.b",
            "é",
            &"b".repeat(MAX_BOT_NAME + 1),
        ] {
            assert!(!plain_bot_name(bad), "{bad:?}");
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
