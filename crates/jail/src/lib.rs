//! Confines a bot's provider process on Linux with bubblewrap.

mod argv;
mod error;
mod spec;
#[cfg(test)]
mod test_support;

pub use argv::HOSTNAME;
pub use error::JailError;
pub use spec::{Jail, Project, ProjectSource, SYSTEM, Spec};
