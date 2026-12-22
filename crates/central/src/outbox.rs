//! What waits to be written to one connection, bounded in bytes.

use crate::limits::Timing;
use crate::pace::Pace;
use client_contract::CloseReason;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// How a connection ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// The service closes it, and says why.
    Closed(CloseReason),
    /// The client closed it, or it broke.
    Gone,
}

impl Ending {
    /// The close frame's status code and reason.
    pub fn frame(&self) -> (u16, &str) {
        match self {
            Self::Closed(why) => (why.code(), why.as_str()),
            Self::Gone => (1000, ""),
        }
    }

    /// Whether the client is there, reads, and has something to hear: it then has the time to take
    /// what is due. One that is not would only keep its seat.
    pub fn is_patient(&self) -> bool {
        match self {
            Self::Closed(why) => !matches!(
                why,
                CloseReason::Silent | CloseReason::SlowReader | CloseReason::GoingAway
            ),
            Self::Gone => false,
        }
    }
}

/// Bytes of pongs waiting for one connection past which it is closed. A client that reads takes
/// each at once.
pub(crate) const PONGS_MAX: usize = 64 << 10;
/// What a waiting ping or pong costs beside its payload: its frame's header, and its place in the
/// queue.
const PING_COST: usize = 64;

/// What waits for all connections together, and the bound on it.
pub(crate) struct Total {
    bytes: AtomicUsize,
    max: usize,
    takes_within: Duration,
    starts_within: Duration,
    /// Every connection's, its client greeted or not, until its task ends.
    outboxes: Mutex<Vec<Weak<Outbox>>>,
}

impl Total {
    pub fn new(max: usize, timing: &Timing) -> Arc<Self> {
        Arc::new(Self {
            bytes: AtomicUsize::new(0),
            max,
            takes_within: timing.takes_within,
            starts_within: timing.starts_within,
            outboxes: Mutex::default(),
        })
    }

    pub fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    /// The outbox of a new connection with this pace, which holds at most `max` bytes.
    pub fn outbox(self: &Arc<Self>, max: usize, pace: Arc<Pace>) -> Arc<Outbox> {
        let outbox = Arc::new(Outbox {
            inner: Mutex::new(Inner {
                items: VecDeque::new(),
                bytes: 0,
                pongs: 0,
                since: Instant::now(),
                moved: Instant::now(),
                ending: None,
                cut: false,
            }),
            changed: Notify::new(),
            ended: Notify::new(),
            max,
            pace,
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

    /// Past the bound, cuts connections until it holds. The first is the one whose bytes waited the
    /// most: how many they are, times how long since its client last took any, as a share of how
    /// long that may be. One that took some of what waits for it reads, and may take `takes_within`
    /// over the next. One that took none of it has shown nothing, and has `starts_within`. So a
    /// client that reads slowly goes after one that does not read, though it may have as much
    /// waiting, and for longer. What a cut connection still holds is on its way out, and counts
    /// against no one else.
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
                let took = out.pace.took();
                let waited = inner.moved.max(took).elapsed();
                let may_wait = if took > inner.since {
                    self.takes_within
                } else {
                    self.starts_within
                };
                // In nanoseconds, so that the share of a short wait is not lost to rounding.
                let share = (1 + waited.as_nanos()) * 1_000 / may_wait.as_micros().max(1);
                let held = (inner.bytes as u128 * share, inner.bytes);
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
            out.cut(Ending::Closed(CloseReason::SlowReader));
            left -= bytes;
        }
    }
}

pub(crate) struct Outbox {
    inner: Mutex<Inner>,
    changed: Notify,
    ended: Notify,
    max: usize,
    pace: Arc<Pace>,
    total: Arc<Total>,
}

struct Inner {
    items: VecDeque<Item>,
    /// Bytes waiting, the item being written included.
    bytes: usize,
    /// How many of them are pongs.
    pongs: usize,
    /// Since when something waits without a break.
    since: Instant,
    /// When the client last took a whole frame, or when the oldest byte came if that was later. The
    /// pace knows of the parts of one.
    moved: Instant,
    /// Why the connection ends, once the items before it are written.
    ending: Option<Ending>,
    /// The connection ends now, whatever waits.
    cut: bool,
}

enum Item {
    Frame(Utf8Bytes),
    Pong(usize),
    Ping,
}

impl Item {
    fn cost(&self) -> usize {
        match self {
            Self::Frame(frame) => frame.len(),
            Self::Pong(cost) => *cost,
            Self::Ping => PING_COST,
        }
    }
}

pub(crate) enum Next {
    Frame(Utf8Bytes),
    /// The WebSocket library holds a pong of this cost: flush it out.
    Pong(usize),
    /// The service's own ping.
    Ping(usize),
    Close(Ending),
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
        self.add(Item::Pong(len + PING_COST));
    }

    /// Asks the client's WebSocket library whether it is still there.
    pub fn ping(&self) {
        self.add(Item::Ping);
    }

    fn add(&self, item: Item) {
        let mut inner = self.lock();
        if inner.ending.is_some() {
            return;
        }
        let cost = item.cost();
        let pongs = match item {
            Item::Pong(_) => cost,
            Item::Frame(_) | Item::Ping => 0,
        };
        if inner.bytes + cost > self.max || inner.pongs + pongs > PONGS_MAX {
            drop(inner);
            return self.cut(Ending::Closed(CloseReason::SlowReader));
        }
        if inner.bytes == 0 {
            inner.since = Instant::now();
            inner.moved = inner.since;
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
    pub fn end(&self, why: Ending) {
        self.lock().ending.get_or_insert(why);
        self.changed.notify_one();
        self.ended.notify_one();
    }

    /// Ends the connection now, and frees what waits.
    pub fn cut(&self, why: Ending) {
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

    /// Resolves once [`Outbox::is_ending`], and says why. One task awaits it.
    pub async fn ended(&self) -> Ending {
        loop {
            if let Some(why) = self.lock().ending.clone() {
                return why;
            }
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
                    Some(Item::Ping) => return Next::Ping(PING_COST),
                    None => {}
                }
                if let Some(why) = inner.ending.clone() {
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
    use std::time::Duration;

    fn total(max: usize) -> Arc<Total> {
        Total::new(max, &Timing::default())
    }

    fn outbox(total: &Arc<Total>, max: usize) -> Arc<Outbox> {
        total.outbox(max, Arc::default())
    }

    #[tokio::test]
    async fn an_outbox_past_its_bound_frees_what_it_holds_and_closes() {
        let total = total(1_000);
        let out = outbox(&total, 10);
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
            Next::Close(Ending::Closed(CloseReason::SlowReader))
        ));
        out.push("late".into());
        assert_eq!(total.bytes(), 0);
    }

    #[tokio::test]
    async fn an_end_waits_for_the_frames_before_it() {
        let total = total(1_000);
        let out = outbox(&total, 100);
        out.push("reply".into());
        out.end(Ending::Closed(CloseReason::UndecodableFrame));
        out.end(Ending::Closed(CloseReason::GoingAway));
        assert!(matches!(out.next().await, Next::Frame(_)));
        assert!(matches!(
            out.next().await,
            Next::Close(Ending::Closed(CloseReason::UndecodableFrame))
        ));
        drop(out);
        assert_eq!(total.bytes(), 0);
    }

    #[tokio::test]
    async fn past_the_total_the_one_that_does_not_read_goes_whatever_the_others_hold() {
        let total = total(100);
        let (deaf, draining, quiet) = (
            outbox(&total, 100),
            outbox(&total, 100),
            outbox(&total, 100),
        );
        deaf.push("x".repeat(45).into());
        draining.push("x".repeat(40).into());
        // Both are being written, and one of the two is closing.
        assert!(matches!(deaf.next().await, Next::Frame(_)));
        assert!(matches!(draining.next().await, Next::Frame(_)));
        draining.end(Ending::Closed(CloseReason::UndecodableFrame));
        std::thread::sleep(Duration::from_millis(20));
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
        let total = total(100);
        let (reads, deaf, other) = (
            outbox(&total, 100),
            outbox(&total, 100),
            outbox(&total, 100),
        );
        reads.push("x".repeat(30).into());
        reads.push("x".repeat(30).into());
        std::thread::sleep(Duration::from_millis(40));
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
        let total = total(100);
        let (slow, gone, other) = (
            outbox(&total, 100),
            outbox(&total, 100),
            outbox(&total, 100),
        );
        slow.push("x".repeat(60).into());
        std::thread::sleep(Duration::from_millis(20));
        gone.push("x".repeat(20).into());
        assert!(matches!(gone.next().await, Next::Frame(_)));
        gone.cut(Ending::Gone);
        // More than the bound with the frame on its way out, and less without it.
        other.push("x".repeat(30).into());
        assert_eq!(total.bytes(), 110);
        assert!(!slow.is_ending() && !other.is_ending());
    }

    #[tokio::test(start_paused = true)]
    async fn past_the_total_one_that_takes_a_little_goes_after_one_that_took_nothing() {
        use tokio::time::advance;
        let second = Duration::from_secs(1);
        let total = Total::new(100, &Timing::default());
        let pace = Arc::new(Pace::default());
        let slow = total.outbox(100, pace.clone());
        advance(second).await;
        slow.push("x".repeat(40).into());
        advance(20 * second).await;
        pace.take();
        // It took some 3 seconds ago, and the deaf one's bytes wait for a fifth of one.
        advance(Duration::from_millis(2_800)).await;
        let deaf = outbox(&total, 100);
        deaf.push("x".repeat(40).into());
        advance(Duration::from_millis(200)).await;
        let third = outbox(&total, 100);
        third.push("x".repeat(30).into());
        assert!(deaf.lock().cut);
        assert!(!slow.is_ending() && !third.is_ending());
        // Once it takes nothing for longer than it may, it is no better than a deaf one.
        advance(8 * second).await;
        let fourth = outbox(&total, 100);
        fourth.push("x".repeat(20).into());
        advance(Duration::from_millis(50)).await;
        third.cut(Ending::Gone);
        fourth.push("x".repeat(50).into());
        assert!(slow.lock().cut);
        assert!(!fourth.is_ending());
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_just_asked_is_not_cut_for_those_that_read_a_little() {
        use tokio::time::advance;
        let total = Total::new(100, &Timing::default());
        let pace = Arc::new(Pace::default());
        let trickles = total.outbox(100, pace.clone());
        trickles.push("x".repeat(60).into());
        advance(Duration::from_secs(1)).await;
        pace.take();
        advance(Duration::from_secs(1)).await;
        let asked = outbox(&total, 100);
        asked.push("x".repeat(30).into());
        advance(Duration::from_millis(50)).await;
        asked.push("x".repeat(30).into());
        assert!(trickles.lock().cut);
        assert!(!asked.is_ending());
    }
}
