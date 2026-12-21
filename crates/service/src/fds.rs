//! File descriptors: the one resource the parts leave to the process to sum across bots.
//!
//! Each exit bounds its own (`node`'s docs count them): at most [`node::MAX_CONNECTIONS`] for the
//! bot, as many upstream connections for the calls in flight plus
//! [`node::IDLE_UPSTREAM_CONNECTIONS`] idle, its listener, and the handle of its socket's folder.
//! The service raises its soft limit to the hard one at start and starts a bot only while the
//! rest holds that bot's worst case, past a reserve for the process itself, the engine's
//! connections included.

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// One exit's worst case in descriptors, with the defaults.
pub const PER_BOT: usize = 2 * node::MAX_CONNECTIONS + node::IDLE_UPSTREAM_CONNECTIONS + 2;

/// Descriptors kept for the process itself: the runtime, standard streams, the engine's
/// connection and the processes it starts, the policy and credential files while read.
pub const RESERVE: usize = 128;

/// Raises the soft limit to the hard one, and returns what is left for exits past [`RESERVE`].
pub fn room() -> usize {
    let limit = getrlimit(Resource::Nofile);
    let raised = Rlimit {
        current: limit.maximum,
        maximum: limit.maximum,
    };
    let current = match setrlimit(Resource::Nofile, raised) {
        Ok(()) => limit.maximum,
        Err(_) => limit.current,
    };
    let current = current.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
    current.saturating_sub(RESERVE)
}
