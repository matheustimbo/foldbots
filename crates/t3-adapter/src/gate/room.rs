//! How much of the node service the callers of the gate may take up, all of them together. The node runs the bots
//! too, and whoever has the central service must not be able to end it by asking much.
//!
//! | What | How much | Past that | What the owner's own use comes to |
//! |---|---|---|---|
//! | Messages heard whose command is not over | [`HEARD`], 32 MiB | the call is told [`super::NO_ANSWER`], and the connector tries again | one message for each bot at a time, half a megabyte at T3 Code's own limit: more than 60 of the longest, or 5 with all the pictures that one may carry, 5.3 MiB |
//! | Answers that wait for their caller | [`TOLD`], 64 MiB, and one that is longer goes alone | T3 Code is asked for no more until they went | the connector takes each as it comes |
//! | Changes held of streams whose caller took no part yet | [`HELD`], 32 MiB | T3 Code is not asked for the next | what comes while the connector reads one |
//! | Threads and settings on their way from T3 Code | [`READS`], 8 | the others wait their turn | a read takes a moment: on 0.1.17, 100 threads of 0.9 MB that open at once all did in 0.7 s |
//! | Commands that T3 Code has not answered | [`COMMANDS`], 64 | the same | one for each bot at a time |
//! | Those of them that only stop, apart from the others | [`STOPS`], 64, and [`STOPS_OF_ONE`], 8, for one thread | the same | one for a turn |
//! | Calls to T3 Code outside its WebSocket, each on a connection of its own | [`APART`], 4 | the same | one at a start, and one for each new thread |
//! | Pictures that a bot shows, read from the disk and on their way to the caller's room | [`FILES`], 2 | the same | two, while the owner's devices show new ones |
//! | Messages whose pictures are on their way to T3 Code | [`SENDS`], 2, for [`SEND_TIME`] | the same | one for each bot at a time. Apart from the last, so that no file of a bot's keeps the owner's out |
//! | Reads of the disk for those, until the disk is done with each | [`DISK`], 8, and [`DISK_OF_ONE`], 2, for one bot | the call is told that there is no answer, and the connector tries again | the same two |
//! | Streams | [`STREAMS`], 384, and [`STREAMS_OF_ONE`], 4, for one thread | as for messages | one for each channel of a bot, and one more for a moment |
//!
//! **What is taken back keeps its place** until T3 Code answered, or until it had [`super::TURN_MAX`] for it: it works on
//! at what it was asked.
//!
//! **A disk may never answer**, as one over the network. Nobody waits for it longer than [`DISK_TIME`], and it keeps
//! no place of [`FILES`] after that. So a bot whose disk hangs loses its own pictures alone. Four such bots at once
//! would keep those of all out, until a disk answers or the node starts again.
//!
//! So what a caller can make the node hold is some 130 MiB, some 16 more of short calls, some 60 of messages
//! that 8 connections did not send whole yet, some 50 for two pictures, some 60 for those that a slow disk still reads
//! and nobody waits for, 8 answers of T3 Code's as long as the longest thread, and **for each stream up to two changes that nothing here counts**: the one that waits for room to be told,
//! and the one that T3 Code sends ahead. One thread has 4 streams, so to make much of that takes a long change in each
//! of many threads.
//!
//! **A stop passes all of it.** It is short, and what is [`SHORT`] needs no room. It asks T3 Code for nothing first, has
//! places that no other command takes, and the gate hears a caller also while that one takes no answer. Were T3 Code to
//! answer no stop in one thread, those of the others would still pass. What it does need is a connection: a program that
//! takes all of them, or asks for more on its own than one may, keeps the stops out that would come by
//! those. Only a program of the owner's own user can, and the central service has one connection to itself. T3 Code's
//! own app stops a bot at any time.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const HEARD: usize = 32 << 20;
const TOLD: usize = 64 << 20;
const HELD: usize = 32 << 20;
const READS: usize = 8;
const APART: usize = 4;
/// Below what one connection may ask at once ([`super::CALLS_MAX`]), so that one with all of them still stops a bot.
const STREAMS: usize = 384;
const STREAMS_OF_ONE: usize = 4;
const FILES: usize = 2;
const SENDS: usize = 2;
/// How long all the pictures of a message may take on their way to T3 Code, which is on this computer.
const SEND_TIME: Duration = Duration::from_secs(20);
/// More than [`FILES`] of them: one that never comes back keeps nobody out.
const DISK: usize = 8;
const DISK_OF_ONE: usize = 2;
/// How long one is waited for. A disk that works takes a part of a second for the largest picture.
const DISK_TIME: Duration = Duration::from_secs(10);
const COMMANDS: usize = 64;
const STOPS: usize = 64;
const STOPS_OF_ONE: usize = 8;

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
    streams_of: Each,
    files: Arc<Semaphore>,
    sends: Arc<Semaphore>,
    /// Of all bots, and of one: each is taken until the disk is done with it.
    disk: Arc<Semaphore>,
    disk_of: Each,
    commands: Arc<Semaphore>,
    stops: Arc<Semaphore>,
    stops_of: Each,
    disk_time: Duration,
    send_time: Duration,
}

/// So much room for each thread. One that has none taken is forgotten.
struct Each {
    size: usize,
    of: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl Each {
    fn new(size: usize) -> Self {
        let of = Mutex::default();
        Self { size, of }
    }

    fn of(&self, thread: &str) -> Arc<Semaphore> {
        let mut all = self.of.lock().unwrap_or_else(PoisonError::into_inner);
        // What is taken, or waited for, holds it too.
        all.retain(|_, room| Arc::strong_count(room) > 1);
        let new = || Arc::new(Semaphore::new(self.size));
        all.entry(thread.to_owned()).or_insert_with(new).clone()
    }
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
            streams_of: Each::new(STREAMS_OF_ONE),
            files: of(FILES),
            sends: of(SENDS),
            disk: of(DISK),
            disk_of: Each::new(DISK_OF_ONE),
            commands: of(COMMANDS),
            stops: of(STOPS),
            stops_of: Each::new(STOPS_OF_ONE),
            disk_time: DISK_TIME,
            send_time: SEND_TIME,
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

    /// For a stream of this thread, until it ends.
    pub fn follows(&self, thread: &str) -> Option<[Taken; 2]> {
        Some([now(&self.streams_of.of(thread), 1)?, now(&self.streams, 1)?])
    }

    /// Waits to send a command.
    pub async fn commands(&self) -> Vec<Taken> {
        vec![wait(&self.commands, 1).await]
    }

    /// Waits to send one that only stops something in this thread.
    pub async fn stops(&self, thread: &str) -> Vec<Taken> {
        let of_this = wait(&self.stops_of.of(thread), 1).await;
        vec![of_this, wait(&self.stops, 1).await]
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

    /// Waits to read a picture from the disk, until its answer has room of its own.
    pub async fn files(&self) -> Taken {
        wait(&self.files, 1).await
    }

    /// Hands the pictures of a message to T3 Code. `None` when that does not take them in time: then its place is
    /// free for others.
    pub async fn sends<T>(&self, hands: impl Future<Output = T>) -> Option<T> {
        let _place = wait(&self.sends, 1).await;
        tokio::time::timeout(self.send_time, hands).await.ok()
    }

    /// Reads a picture from the disk of this bot, by itself: a disk that does not answer must not hold what else the
    /// node does. `None` when it does not answer in time, or when too many are read still. Then `place` is free for
    /// others, and what is asked of the disk keeps another until it comes back.
    pub async fn read_disk<T: Send + 'static>(
        &self,
        bot: &str,
        place: Taken,
        read: impl FnOnce() -> T + Send + 'static,
    ) -> Option<(T, Taken)> {
        let kept = [now(&self.disk_of.of(bot), 1)?, now(&self.disk, 1)?];
        let reading = tokio::task::spawn_blocking(move || {
            let _kept = kept;
            read()
        });
        let read = tokio::time::timeout(self.disk_time, reading).await;
        Some((read.ok()?.ok()?, place))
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

/// How long this is as text, without making it.
pub(super) fn length(value: &Value) -> usize {
    struct Counts(usize);
    impl std::io::Write for Counts {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counts = Counts(0);
    // Neither a value nor the counting can fail.
    let _ = serde_json::to_writer(&mut counts, value);
    counts.0
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// A room, and the disks of bots that do not answer until what comes with it is dropped.
    fn room() -> Room {
        Room {
            disk_time: Duration::from_millis(50),
            send_time: Duration::from_millis(50),
            ..Room::default()
        }
    }

    async fn reads(
        room: &Room,
        bot: &str,
        read: impl FnOnce() + Send + 'static,
    ) -> Option<((), Taken)> {
        let asked = async {
            let place = room.files().await;
            room.read_disk(bot, place, read).await
        };
        tokio::time::timeout(Duration::from_secs(5), asked)
            .await
            .expect("no read waits for one that never comes back")
    }

    /// T3 Code may take each picture for as long as one call may last, and a message has eight.
    #[tokio::test]
    async fn pictures_that_t3_code_does_not_take_keep_no_other_message_out() {
        let room = room();
        let send = async |takes: bool| {
            let hands = async {
                if !takes {
                    std::future::pending::<()>().await;
                }
            };
            let sent = tokio::time::timeout(Duration::from_secs(5), room.sends(hands)).await;
            sent.expect("nobody waits for ever")
        };
        let stuck = futures_util::future::join_all([send(false), send(false), send(false)]).await;
        assert_eq!(stuck, [None, None, None]);
        assert_eq!(send(true).await, Some(()));
    }

    #[tokio::test]
    async fn a_disk_that_does_not_answer_keeps_no_other_bot_out() {
        let room = room();
        let (stuck, hangs) = mpsc::channel::<()>();
        let hangs = Arc::new(Mutex::new(hangs));
        let hang = || {
            let hangs = hangs.clone();
            // Until the other end is dropped.
            move || _ = hangs.lock().unwrap_or_else(PoisonError::into_inner).recv()
        };
        for _ in 0..FILES {
            assert!(reads(&room, "a", hang()).await.is_none());
        }
        assert!(reads(&room, "b", || ()).await.is_some());

        // The bot has none left: what it asks for next does not even begin, until one of them came back.
        assert!(reads(&room, "a", || ()).await.is_none());
        // Nor may many bots together hold more than there is.
        for bot in ["c", "d", "e"] {
            for _ in 0..DISK_OF_ONE {
                assert!(reads(&room, bot, hang()).await.is_none());
            }
        }
        assert_eq!(room.disk.available_permits(), 0);
        assert!(reads(&room, "f", || ()).await.is_none());

        drop(stuck);
        let all = room.disk.acquire_many(units(DISK));
        let all = tokio::time::timeout(Duration::from_secs(5), all).await;
        drop(all.expect("each gives its place back"));
        assert!(reads(&room, "a", || ()).await.is_some());
    }
}
