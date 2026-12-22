//! What waits to be written to one connection, bounded in bytes.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// Why the service closes a connection. A client sees the name as the close frame's reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// The client sent a frame the service cannot decode.
    UndecodableFrame,
    /// The client's contract version is older than the oldest served.
    UnsupportedVersion,
    /// The client did not say `hello` in time.
    HelloTimeout,
    /// The client reads slower than the service writes, past the bound.
    SlowReader,
    /// The service is stopping.
    GoingAway,
    /// The client closed the connection, or it broke.
    Gone,
}

impl CloseReason {
    /// The close frame's status code and reason.
    pub fn code(self) -> (u16, &'static str) {
        match self {
            Self::UndecodableFrame => (1007, "undecodableFrame"),
            Self::UnsupportedVersion => (1008, "unsupportedVersion"),
            Self::HelloTimeout => (1008, "helloTimeout"),
            Self::SlowReader => (1013, "slowReader"),
            Self::GoingAway => (1001, "goingAway"),
            Self::Gone => (1000, ""),
        }
    }
}

/// Bytes of pongs waiting for one connection past which it is closed. A client that reads takes
/// each at once.
pub(crate) const PONGS_MAX: usize = 64 << 10;
/// What a waiting pong costs beside its payload: its frame's header, and its place in the queue.
const PONG_COST: usize = 64;

/// What waits for all connections together, and the bound on it.
pub(crate) struct Total {
    bytes: AtomicUsize,
    max: usize,
    /// Every connection's, its client greeted or not, until its task ends.
    outboxes: Mutex<Vec<Weak<Outbox>>>,
}

impl Total {
    pub fn new(max: usize) -> Arc<Self> {
        Arc::new(Self {
            bytes: AtomicUsize::new(0),
            max,
            outboxes: Mutex::default(),
        })
    }

    pub fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    /// The outbox of a new connection, which holds at most `max` bytes.
    pub fn outbox(self: &Arc<Self>, max: usize) -> Arc<Outbox> {
        let outbox = Arc::new(Outbox {
            inner: Mutex::new(Inner {
                items: VecDeque::new(),
                bytes: 0,
                pongs: 0,
                moved: Instant::now(),
                ending: None,
                cut: false,
            }),
            changed: Notify::new(),
            ended: Notify::new(),
            max,
            total: self.clone(),
        });
        let mut outboxes = self.lock();
        outboxes.retain(|known| known.strong_count() > 0);
        outboxes.push(Arc::downgrade(&outbox));
        outbox
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Weak<Outbox>>> {
        self.outboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Past the bound, cuts connections until it holds. The first is the one whose bytes waited
    /// the most: how many they are, times how long since its client last took a frame. A client
    /// that reads may have as much waiting as one that does not, just after it asked for it, but
    /// not for long. What a cut connection still holds is on its way out, and counts against no
    /// one else.
    fn keep(&self) {
        if self.bytes() <= self.max {
            return;
        }
        let outboxes = self.lock();
        let mut holding: Vec<(u128, usize, Arc<Outbox>)> = outboxes
            .iter()
            .filter_map(Weak::upgrade)
            .filter_map(|out| {
                let inner = out.lock();
                let waited = 1 + inner.moved.elapsed().as_micros();
                let held = (inner.bytes as u128 * waited, inner.bytes);
                let holds = !inner.cut && inner.bytes > 0;
                drop(inner);
                holds.then_some((held.0, held.1, out))
            })
            .collect();
        holding.sort_unstable_by_key(|(waited, ..)| std::cmp::Reverse(*waited));
        let mut left: usize = holding.iter().map(|(_, bytes, _)| bytes).sum();
        for (_, bytes, out) in holding {
            if left <= self.max {
                return;
            }
            out.cut(CloseReason::SlowReader);
            left -= bytes;
        }
    }
}

pub(crate) struct Outbox {
    inner: Mutex<Inner>,
    changed: Notify,
    ended: Notify,
    max: usize,
    total: Arc<Total>,
}

struct Inner {
    items: VecDeque<Item>,
    /// Bytes waiting, the item being written included.
    bytes: usize,
    /// How many of them are pongs.
    pongs: usize,
    /// When the client last took a whole frame, or when the oldest byte came if that was later. One
    /// that is still taking a large frame does not move it.
    moved: Instant,
    /// Why the connection ends, once the items before it are written.
    ending: Option<CloseReason>,
    /// The connection ends now, whatever waits.
    cut: bool,
}

enum Item {
    Frame(Utf8Bytes),
    Pong(usize),
}

impl Item {
    fn cost(&self) -> usize {
        match self {
            Self::Frame(frame) => frame.len(),
            Self::Pong(cost) => *cost,
        }
    }
}

pub(crate) enum Next {
    Frame(Utf8Bytes),
    /// The WebSocket library holds a pong of this cost: flush it out.
    Pong(usize),
    Close(CloseReason),
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a frame. Past the connection's bound it is cut instead: a client that lost a frame
    /// must not go on, and one that comes back reads the state.
    pub fn push(&self, frame: Utf8Bytes) {
        self.add(Item::Frame(frame));
    }

    /// Counts the pong the WebSocket library owes for a ping of `len` bytes.
    pub fn pong(&self, len: usize) {
        self.add(Item::Pong(len + PONG_COST));
    }

    fn add(&self, item: Item) {
        let mut inner = self.lock();
        if inner.ending.is_some() {
            return;
        }
        let cost = item.cost();
        let pongs = match item {
            Item::Pong(_) => cost,
            Item::Frame(_) => 0,
        };
        if inner.bytes + cost > self.max || inner.pongs + pongs > PONGS_MAX {
            drop(inner);
            return self.cut(CloseReason::SlowReader);
        }
        if inner.bytes == 0 {
            inner.moved = Instant::now();
        }
        inner.bytes += cost;
        inner.pongs += pongs;
        inner.items.push_back(item);
        self.total.bytes.fetch_add(cost, Ordering::Relaxed);
        drop(inner);
        self.changed.notify_one();
        self.total.keep();
    }

    /// Ends the connection once what waits is written. The first reason holds.
    pub fn end(&self, why: CloseReason) {
        self.lock().ending.get_or_insert(why);
        self.changed.notify_one();
        self.ended.notify_one();
    }

    /// Ends the connection now, and frees what waits.
    pub fn cut(&self, why: CloseReason) {
        let mut inner = self.lock();
        inner.ending.get_or_insert(why);
        inner.cut = true;
        let freed: usize = inner.items.drain(..).map(|item| item.cost()).sum();
        inner.bytes -= freed;
        self.total.bytes.fetch_sub(freed, Ordering::Relaxed);
        drop(inner);
        self.changed.notify_one();
        self.ended.notify_one();
    }

    /// Bytes waiting, the item being written included.
    pub fn waiting(&self) -> usize {
        self.lock().bytes
    }

    /// Whether the connection takes nothing more: what is pushed now reaches no one.
    pub fn is_ending(&self) -> bool {
        self.lock().ending.is_some()
    }

    /// Resolves once [`Outbox::is_ending`]. One task awaits it.
    pub async fn ended(&self) {
        while !self.is_ending() {
            self.ended.notified().await;
        }
    }

    /// The next thing to write. One task calls it, and [`Outbox::written`] after each item.
    pub async fn next(&self) -> Next {
        loop {
            {
                let mut inner = self.lock();
                match inner.items.pop_front() {
                    Some(Item::Frame(frame)) => return Next::Frame(frame),
                    Some(Item::Pong(cost)) => {
                        inner.pongs -= cost;
                        return Next::Pong(cost);
                    }
                    None => {}
                }
                if let Some(why) = inner.ending {
                    return Next::Close(why);
                }
            }
            self.changed.notified().await;
        }
    }

    /// An item from [`Outbox::next`] left memory, sent or not.
    pub fn written(&self, cost: usize) {
        let mut inner = self.lock();
        inner.bytes -= cost;
        inner.moved = Instant::now();
        self.total.bytes.fetch_sub(cost, Ordering::Relaxed);
    }

    /// Resolves once the connection is cut. The task that writes awaits it beside a write.
    pub async fn is_cut(&self) {
        loop {
            if self.lock().cut {
                return;
            }
            self.changed.notified().await;
        }
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let left = self.lock().bytes;
        self.total.bytes.fetch_sub(left, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_outbox_past_its_bound_frees_what_it_holds_and_closes() {
        let total = Total::new(1_000);
        let out = total.outbox(10);
        out.push("12345".into());
        out.push("67890".into());
        assert_eq!((out.waiting(), total.bytes()), (10, 10));
        let Next::Frame(first) = out.next().await else {
            panic!("a frame waits");
        };
        // The one being written still counts: it is still in memory.
        out.push("x".into());
        assert!(out.lock().cut);
        assert_eq!(total.bytes(), first.len());
        out.written(first.len());
        assert_eq!((out.waiting(), total.bytes()), (0, 0));
        assert!(matches!(
            out.next().await,
            Next::Close(CloseReason::SlowReader)
        ));
        out.push("late".into());
        assert_eq!(total.bytes(), 0);
    }

    #[tokio::test]
    async fn an_end_waits_for_the_frames_before_it() {
        let total = Total::new(1_000);
        let out = total.outbox(100);
        out.push("reply".into());
        out.end(CloseReason::UndecodableFrame);
        out.end(CloseReason::GoingAway);
        assert!(matches!(out.next().await, Next::Frame(_)));
        assert!(matches!(
            out.next().await,
            Next::Close(CloseReason::UndecodableFrame)
        ));
        drop(out);
        assert_eq!(total.bytes(), 0);
    }

    #[tokio::test]
    async fn past_the_total_the_one_that_does_not_read_goes_whatever_the_others_hold() {
        let total = Total::new(100);
        let (deaf, draining, quiet) = (total.outbox(100), total.outbox(100), total.outbox(100));
        deaf.push("x".repeat(45).into());
        draining.push("x".repeat(40).into());
        // Both are being written, and one of the two is closing.
        assert!(matches!(deaf.next().await, Next::Frame(_)));
        assert!(matches!(draining.next().await, Next::Frame(_)));
        draining.end(CloseReason::UndecodableFrame);
        std::thread::sleep(std::time::Duration::from_millis(20));
        // As much as the largest, and only now.
        quiet.push("x".repeat(45).into());
        assert!(deaf.lock().cut);
        assert!(!quiet.is_ending());
        assert!(!draining.lock().cut, "one cut was enough");
        // The next one over goes too, though the first has not let its frame go yet.
        quiet.push("x".repeat(30).into());
        assert!(draining.lock().cut);
        assert!(!quiet.is_ending());
    }

    #[tokio::test]
    async fn a_client_that_takes_frames_is_not_the_one_cut_though_some_always_wait() {
        let total = Total::new(100);
        let (reads, deaf, other) = (total.outbox(100), total.outbox(100), total.outbox(100));
        reads.push("x".repeat(30).into());
        reads.push("x".repeat(30).into());
        std::thread::sleep(std::time::Duration::from_millis(40));
        deaf.push("x".repeat(40).into());
        // It has had something waiting for longer than the deaf one, and just took a frame.
        let Next::Frame(frame) = reads.next().await else {
            panic!("a frame waits");
        };
        reads.written(frame.len());
        other.push("x".repeat(31).into());
        assert!(deaf.lock().cut);
        assert!(!reads.is_ending() && !other.is_ending());
    }

    #[tokio::test]
    async fn what_a_cut_connection_still_holds_costs_no_other_its_place() {
        let total = Total::new(100);
        let (slow, gone, other) = (total.outbox(100), total.outbox(100), total.outbox(100));
        slow.push("x".repeat(60).into());
        std::thread::sleep(std::time::Duration::from_millis(20));
        gone.push("x".repeat(20).into());
        assert!(matches!(gone.next().await, Next::Frame(_)));
        gone.cut(CloseReason::Gone);
        // More than the bound with the frame on its way out, and less without it.
        other.push("x".repeat(30).into());
        assert_eq!(total.bytes(), 110);
        assert!(!slow.is_ending() && !other.is_ending());
    }
}
