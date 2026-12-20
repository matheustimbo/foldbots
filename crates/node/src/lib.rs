//! The node service: the host side of each bot's sandbox.

pub mod error;
pub mod exit;
pub mod log;
pub mod route;
mod socket;
pub mod upstream;

pub use error::ExitError;
pub use exit::{
    BotId, Exit, ExitBody, ExitConfig, MAX_REQUEST_BODY, SOCKET_NAME, ToolsEndpoint, body,
};
pub use log::{DECISIONS_KEPT, Decision, LOGGED_PATH_LEN};
pub use route::{Route, route};
pub use upstream::{Credential, CredentialKind, Upstream};
