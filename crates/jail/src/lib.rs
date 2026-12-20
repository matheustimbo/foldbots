//! Confines a bot's provider process on Linux with bubblewrap.

mod argv;
mod entry;
mod error;
mod spec;
#[cfg(test)]
mod test_support;

pub use argv::HOSTNAME;
pub use entry::{ENTRY_FAILED, Entry, MAX_CONNECTIONS, PORT_ENV};
pub use error::JailError;
pub use spec::{Jail, Project, ProjectSource, SYSTEM, Spec};
