//! File descriptors: the resource of its own process the service sums across bots.
//!
//! Each exit bounds its own (`node`'s docs count them): at most [`node::MAX_CONNECTIONS`] for the
//! bot, as many upstream connections for the calls in flight plus
//! [`node::IDLE_UPSTREAM_CONNECTIONS`] idle, its listener, and the handle of its socket's folder.
//! The engine's calls for the bot add theirs: at most [`broker::MAX_ENGINE_CALLS_PER_BOT`] at once,
//! each holding what the engine says one costs ([`broker::Provision::descriptors_per_call`]).
//!
//! The service raises its soft limit to the hard one at start, and says so in its start-up
//! report. It starts a bot only while what is left, past what is open already and a reserve for
//! the process itself, holds that bot's worst case. A bot whose start fails gives its share back.

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// One exit's worst case in descriptors, with the defaults.
pub const PER_EXIT: usize = 2 * node::MAX_CONNECTIONS + node::IDLE_UPSTREAM_CONNECTIONS + 2;

/// Descriptors kept for the process itself past those open at start: the runtime's, the
/// engine's connections, the policy and credential files while read. Of the engine's, the gate for the central
/// service has 30 at most, whatever is asked of it: its socket, one caller that is turned away, 3 for each of 8 callers (its
/// own connection, the one to the engine behind it, and one that may be left of making that), and 4 for what the engine is
/// asked apart from those (`t3-adapter`, `gate/room.rs`).
pub const RESERVE: usize = 128;

/// One bot's worst case: its exit's, and its engine calls' at the bound.
pub fn per_bot(per_engine_call: usize) -> usize {
    PER_EXIT.saturating_add(per_engine_call.saturating_mul(broker::MAX_ENGINE_CALLS_PER_BOT))
}

/// What the process may still open for bots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Descriptors left for bots.
    pub left: usize,
    /// The soft limit, before and after this start raised it to the hard one.
    pub raised: Option<(u64, u64)>,
}

/// Raises the soft limit to the hard one, and returns what is left for bots past those open
/// now and [`RESERVE`].
pub fn room() -> Room {
    let limit = getrlimit(Resource::Nofile);
    let raised = Rlimit {
        current: limit.maximum,
        maximum: limit.maximum,
    };
    let (current, raised) = match setrlimit(Resource::Nofile, raised) {
        Ok(()) if limit.current != limit.maximum => {
            (limit.maximum, limit.current.zip(limit.maximum))
        }
        Ok(()) => (limit.maximum, None),
        Err(_) => (limit.current, None),
    };
    let current = current.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
    Room {
        left: current.saturating_sub(open()).saturating_sub(RESERVE),
        raised,
    }
}

/// The descriptors this process holds open now.
fn open() -> usize {
    std::fs::read_dir("/proc/self/fd")
        // The listing's own handle is one of them.
        .map(|entries| entries.count().saturating_sub(1))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// An engine's share counts, and no claim of one overflows the sum.
    #[test]
    fn a_bots_share_holds_its_engine_calls_and_saturates() {
        assert_eq!(
            super::per_bot(8),
            super::PER_EXIT + 8 * broker::MAX_ENGINE_CALLS_PER_BOT
        );
        assert_eq!(super::per_bot(usize::MAX), usize::MAX);
    }
}
