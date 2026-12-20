//! What can go wrong setting up an exit. No variant carries a credential or anything the bot sent.

use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ExitError {
    /// The upstream URL cannot be used: not a URL, not HTTPS on a host other than loopback, or
    /// more than a scheme, a host, and a port.
    #[error("invalid upstream: {reason}")]
    InvalidUpstream { reason: &'static str },

    /// The credential file can be read by someone other than its owner. Nothing was read from it.
    #[error("credential file {path} has mode {mode:o}; it must allow no access to group or others")]
    CredentialPermissions { path: PathBuf, mode: u32 },

    /// The credential file is not a regular file, or its content cannot be a header value.
    #[error("credential file {path}: {reason}")]
    InvalidCredential { path: PathBuf, reason: &'static str },

    /// A file system or network call failed.
    #[error("{context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: io::Error,
    },
}

impl ExitError {
    pub(crate) fn io(context: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { context, source }
    }
}
