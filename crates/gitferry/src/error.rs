//! Why a call of this crate did not go through.

use broker::GitError;

use crate::run::RunError;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("no such branch")]
    NoBranch,
    /// The bot's git directory or its commits failed a check or a bound; the text says which.
    #[error("refused: {0}")]
    Refused(&'static str),
    #[error("not a fast-forward")]
    NotFastForward,
    #[error("the ref moved")]
    Moved,
    #[error("no such remote")]
    NoRemote,
    /// The git this tool was given is older than [`crate::ferry::OLDEST_GIT`], or says no
    /// version.
    #[error("git is older than the one this tool was measured on")]
    OldGit,
    #[error("a deadline passed")]
    Deadline,
    /// A step failed that should not: the text is git's, for the owner, never the bot.
    #[error("git failed: {0}")]
    Failed(String),
}

impl From<RunError> for Error {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Deadline => Error::Deadline,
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
            Error::NoRemote => GitError::NoRemote,
            Error::OldGit => GitError::Unavailable,
            Error::Deadline | Error::Failed(_) => GitError::Failed,
        }
    }
}
