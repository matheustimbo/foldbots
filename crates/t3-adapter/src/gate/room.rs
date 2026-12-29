//! How much of the node service the callers of the gate may take up, all of them together. The node runs the bots
//! too, and whoever has the central service must not be able to end it by asking much.
//!
//! | What | How much | Past that | What the owner's own use comes to |
//! |---|---|---|---|
//! | Messages heard whose command is not over | [`HEARD`], 32 MiB | the call is told [`super::NO_ANSWER`], and the connector tries again | one message for each bot at a time, half a megabyte at T3 Code's own limit: more than 60 of the longest |
//! | Answers that wait for their caller | [`TOLD`], 64 MiB, and one that is longer goes alone | T3 Code is asked for no more until they went | the connector takes each as it comes |
//! | Changes held of streams whose caller took no part yet | [`HELD`], 32 MiB | T3 Code is not asked for the next | what comes while the connector reads one |
//! | Threads and settings on their way from T3 Code | [`READS`], 8 | the others wait their turn | a read takes a moment |
//! | Calls to T3 Code outside its WebSocket, each on a connection of its own | [`APART`], 4 | the same | one at a start, and one for each new thread |
//! | Streams | [`STREAMS`], 512 | as for messages | one for each channel of a bot |
//!
//! So what a caller can make the node hold is some 130 MiB, some 16 more of short calls, 8 answers of T3 Code's as
//! long as the longest thread, and for each stream the one change that T3 Code sends ahead.
//!
//! **A stop passes all of it.** It is short, and what is [`SHORT`] needs no room. It asks T3 Code for nothing first,
//! and the gate hears a caller also while that one takes no answer. What it does need is a connection: a program that
//! takes all of them, or asks for more on its own than one may, keeps the stops out that would come by
//! those. Only a program of the owner's own user can, and the central service has one connection to itself. T3 Code's
//! own app stops a bot at any time.

use std::sync::Arc;

use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const HEARD: usize = 32 << 20;
const TOLD: usize = 64 << 20;
const HELD: usize = 32 << 20;
const READS: usize = 8;
const APART: usize = 4;
const STREAMS: usize = 512;

/// What weighs no more is heard without room for it. All that a caller may ask at once is still little.
const SHORT: usize = 4 << 10;

/// What is taken up, until it is dropped.
pub(super) type Taken = OwnedSemaphorePermit;

pub(super) struct Room {
    heard: Arc<Semaphore>,
    told: Arc<Semaphore>,
    held: Arc<Semaphore>,
    reads: Arc<Semaphore>,
    apart: Arc<Semaphore>,
    streams: Arc<Semaphore>,
}

impl Default for Room {
    fn default() -> Self {
        let of = |size| Arc::new(Semaphore::new(size));
        Self {
            heard: of(HEARD),
            told: of(TOLD),
            held: of(HELD),
            reads: of(READS),
            apart: of(APART),
            streams: of(STREAMS),
        }
    }
}

impl Room {
    /// For a call that weighs so much, until it is over. `Err` when there is none now.
    pub fn hears(&self, weight: usize) -> Result<Option<Taken>, ()> {
        match weight <= SHORT {
            true => Ok(None),
            false => now(&self.heard, weight).map(Some).ok_or(()),
        }
    }

    /// For a stream, until it ends.
    pub fn follows(&self) -> Option<Taken> {
        now(&self.streams, 1)
    }

    /// Waits for room for an answer of so many bytes, until it went.
    pub async fn tells(&self, bytes: usize) -> Taken {
        wait(&self.told, bytes.min(TOLD)).await
    }

    /// For what is held of a stream. When there is not enough, it is all there is.
    pub fn holds(&self, weight: usize) -> Option<Taken> {
        now(&self.held, weight.min(self.held.available_permits()))
    }

    /// Whether more of a stream may be held.
    pub fn has_more(&self) -> bool {
        self.held.available_permits() > 0
    }

    /// Waits to ask T3 Code for what can be long, until what came is let go or has room of its own.
    pub async fn reads(&self) -> Taken {
        wait(&self.reads, 1).await
    }

    /// Waits to ask T3 Code on another connection than the caller's.
    pub async fn apart(&self) -> Taken {
        wait(&self.apart, 1).await
    }
}

fn units(size: usize) -> u32 {
    u32::try_from(size).unwrap_or(u32::MAX)
}

fn now(of: &Arc<Semaphore>, size: usize) -> Option<Taken> {
    of.clone().try_acquire_many_owned(units(size)).ok()
}

async fn wait(of: &Arc<Semaphore>, size: usize) -> Taken {
    let taken = of.clone().acquire_many_owned(units(size)).await;
    taken.expect("no room is ever closed")
}

/// How many bytes this takes up in memory, more or less: many small things take more than their text does.
pub(super) fn weight(value: &Value) -> usize {
    const EACH: usize = size_of::<Value>();
    EACH + match value {
        Value::String(text) => text.len(),
        Value::Array(all) => all.iter().map(weight).sum(),
        Value::Object(all) => {
            let each = |(name, value): (&String, &Value)| EACH + name.len() + weight(value);
            all.iter().map(each).sum()
        }
        _ => 0,
    }
}
