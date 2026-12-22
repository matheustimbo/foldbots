//! What can go wrong setting up an exit. No variant carries a credential or anything the bot sent.

use private_socket::SocketError;
use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ExitError {
    /// The upstream URL cannot be used: not a URL, not HTTPS on a host other than loopback, or
    /// more than a scheme, a host, and a port.
    #[error("invalid upstream: {reason}")]
    InvalidUpstream { reason: &'static str },

    /// The HTTPS client for the upstream cannot be built, most often because the host has no
    /// usable root certificate. `reason` holds the whole chain of causes.
    #[error("cannot build the HTTPS client for the upstream: {reason}")]
    UpstreamTls { reason: String },

    /// The extra root file cannot be read or holds no certificate.
    #[error("extra root {path}: {reason}")]
    InvalidRoot { path: PathBuf, reason: String },

    /// The credential file can be read by someone other than its owner. Nothing was read from it.
    #[error("credential file {path} has mode {mode:o}; it must allow no access to group or others")]
    CredentialPermissions { path: PathBuf, mode: u32 },

    /// The credential file belongs to another user. Nothing was read from it.
    #[error("credential file {path} belongs to user {owner}, not to this process's user")]
    CredentialOwner { path: PathBuf, owner: u32 },

    /// The credential file is not a regular file, or its content cannot be a header value.
    #[error("credential file {path}: {reason}")]
    InvalidCredential { path: PathBuf, reason: &'static str },

    /// Something already sits where the socket goes, and it is not a leftover socket.
    #[error("{path} exists and is a {kind}, not a leftover socket; refusing to remove it")]
    SocketPathTaken { path: PathBuf, kind: &'static str },

    /// The socket's directory is a symlink or not a directory.
    #[error("socket directory {path}: {reason}")]
    InvalidSocketDir { path: PathBuf, reason: &'static str },

    /// The socket's directory, or a directory on the way to it, could be changed by someone
    /// other than this process's user. `path` names that directory. Nothing was changed.
    #[error("{path}: {reason}")]
    UnsafeSocketDir { path: PathBuf, reason: &'static str },

    /// Something answers on the socket path already, most likely another exit. Nothing was
    /// changed. Each exit needs its own directory.
    #[error("{path} is in use by a running server; each exit needs its own directory")]
    SocketInUse { path: PathBuf },

    /// The socket path does not fit in a Unix socket address. Nothing was created or removed.
    #[error("socket path {path} is longer than the {limit} bytes a Unix socket address holds")]
    SocketPathTooLong { path: PathBuf, limit: usize },

    /// A field of [`Limits`](crate::Limits) is out of range. Nothing was created.
    #[error("limits: {field} must be {bound}")]
    InvalidLimits { field: &'static str, bound: String },

    /// [`Exit::open`](crate::Exit::open) was called outside a Tokio runtime.
    #[error("an exit opens only inside a Tokio runtime")]
    NoRuntime,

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

impl From<SocketError> for ExitError {
    fn from(error: SocketError) -> Self {
        match error {
            SocketError::PathTaken { path, kind } => Self::SocketPathTaken { path, kind },
            SocketError::InvalidDir { path, reason } => Self::InvalidSocketDir { path, reason },
            SocketError::UnsafeDir { path, reason } => Self::UnsafeSocketDir { path, reason },
            SocketError::InUse { path } => Self::SocketInUse { path },
            SocketError::PathTooLong { path, limit } => Self::SocketPathTooLong { path, limit },
            SocketError::Io { context, source } => Self::Io { context, source },
        }
    }
}
