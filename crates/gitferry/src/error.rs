//! Why a call of this crate did not go through.

use broker::GitError;

use crate::run::RunError;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("no such branch")]
    NoBranch,
    /// The bot's git directory or its commits failed a check or a bound; the text says which.
    /// Nothing of the owner's changed.
    #[error("refused: {0}")]
    Refused(&'static str),
    /// Nothing of the owner's changed.
    #[error("not a fast-forward")]
    NotFastForward,
    /// The namespaced ref did not move: it no longer held what the import read when the import
    /// looked last, before its objects were received. A ref found moved once the update has
    /// started is [`Error::Failed`]: the update may have landed first.
    #[error("the ref moved")]
    Moved,
    /// The namespaced ref is locked: a git holds its lock, or a git that was killed while it held
    /// it left the lock file (`exp3/lock-files-2.56.1.log`). The ref did not move. The owner's store
    /// may hold the import's objects, unreachable, when the lock was met after they were
    /// received. This tool never removes a lock: once no git runs in the repository, the owner
    /// removes `refs/foldbots/<bot>/<branch>.lock` under the git directory
    /// (`reftable/tables.list.lock` in a reftable repository, which locks the whole repository
    /// and may be a running git's).
    #[error(
        "the bot's branch is locked in the owner's repository: a running git may hold the lock; \
         check that none runs there before removing the lock file"
    )]
    Locked,
    #[error("no such remote")]
    NoRemote,
    /// A listing of the owner's refs is past [`crate::Limits::output`]: the owner has more refs
    /// than this tool reads. Nothing changed.
    #[error("the owner's refs are past the bound on output")]
    OwnerBound,
    /// The git this tool was given is older than [`crate::ferry::OLDEST_GIT`], or says no
    /// version.
    #[error("git is older than the oldest this tool runs")]
    OldGit,
    /// The deadline passed, or the caller stopped waiting, before the work wrote to the owner's
    /// repository or the remote: nothing changed. Past the first write an import that runs out
    /// of time is [`Error::Failed`].
    #[error("a deadline passed before anything changed")]
    Deadline,
    /// A step failed that should not: the text is git's, for the owner, never the bot. It may
    /// have changed something.
    #[error("git failed: {0}")]
    Failed(String),
}

impl From<RunError> for Error {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Deadline | RunError::Cancelled => Error::Deadline,
            RunError::Overflow => Error::Refused("git's output is past the bound on output"),
            RunError::Io(error) => Error::Failed(error.to_string()),
        }
    }
}

impl From<Error> for GitError {
    fn from(error: Error) -> Self {
        match error {
            Error::NoBranch => GitError::NoBranch,
            Error::Refused(_) => GitError::Refused,
            Error::NotFastForward => GitError::NotFastForward,
            Error::Moved => GitError::Moved,
            Error::Locked => GitError::Locked,
            Error::NoRemote => GitError::NoRemote,
            Error::OwnerBound => GitError::OwnerBound,
            Error::OldGit => GitError::OldGit,
            Error::Deadline => GitError::Deadline,
            Error::Failed(_) => GitError::Failed,
        }
    }
}
