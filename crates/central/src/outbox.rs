//! What waits to be written to one connection, bounded in bytes.

use crate::limits::Timing;
use crate::pace::Pace;
use client_contract::CloseReason;
use std::collections::{HashMap, VecDeque};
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

/// Counted on top of the time each byte waited, so that a client that fills the bound at once weighs
/// something from the start.
const WAITED_ALREADY: Duration = Duration::from_millis(500);

/// What waits for all connections together, and the bound on it.
pub(crate) struct Total {
    bytes: AtomicUsize,
    max: usize,
    takes_within: Duration,
    /// Every connection's, its client greeted or not, until its task ends.
    outboxes: Mutex<Vec<Weak<Outbox>>>,
}

impl Total {
    pub fn new(max: usize, timing: &Timing) -> Arc<Self> {
        Arc::new(Self {
            bytes: AtomicUsize::new(0),
            max,
            takes_within: timing.takes_within,
            outboxes: Mutex::default(),
        })
    }

    pub fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    /// The outbox of a new connection of this client, with this pace. It holds at most `max` bytes.
    pub fn outbox(self: &Arc<Self>, client: [u8; 32], max: usize, pace: Arc<Pace>) -> Arc<Outbox> {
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
            client,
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

    /// Past the bound, cuts connections until it holds. The first is of the client whose bytes
    /// waited the most: each byte for as long as its connection has not taken a whole frame, and all
    /// of that times how many they are. So one that asks for little is not cut for those that ask for
    /// much, however late it reads and however many connections they share it over. A client that
    /// took no byte for `takes_within` goes before one that did, when it has as much waiting. What a
    /// cut connection still holds is on its way out, and counts against no one else.
    fn keep(&self) {
        if self.bytes() <= self.max {
            return;
        }
        let outboxes = self.lock();
        let mut holding: Vec<Holding> = outboxes
            .iter()
            .filter_map(Weak::upgrade)
            .filter_map(|out| Holding::of(out, self.takes_within))
            .collect();
        loop {
            // What waits for each client, and for how long.
            let mut clients = HashMap::<_, (usize, u128)>::new();
            for held in &holding {
                let (bytes, waited) = clients.entry(held.out.client).or_default();
                *bytes += held.bytes;
                *waited += held.waited;
            }
            if clients.values().map(|(bytes, _)| bytes).sum::<usize>() <= self.max {
                return;
            }
            let of = |n: usize| clients[&holding[n].out.client];
            let weight = |n: &usize| {
                let (bytes, waited) = of(*n);
                (bytes as u128 * waited, holding[*n].waited)
            };
            let all = 0..holding.len();
            let Some(mut first) = all.clone().max_by_key(weight) else {
                return;
            };
            if !holding[first].deaf {
                let deaf = all.filter(|&n| holding[n].deaf && of(n).0 >= of(first).0);
                first = deaf.max_by_key(weight).unwrap_or(first);
            }
            let first = holding.swap_remove(first);
            first.out.cut(Ending::Closed(CloseReason::SlowReader));
        }
    }
}

/// What a connection holds while too much waits for all.
struct Holding {
    bytes: usize,
    /// Its client took no byte for longer than one that reads may.
    deaf: bool,
    /// Its bytes, times the microseconds since the client last took a whole frame, and
    /// [`WAITED_ALREADY`].
    waited: u128,
    out: Arc<Outbox>,
}

impl Holding {
    /// None when it was cut, or nothing waits for it.
    fn of(out: Arc<Outbox>, takes_within: Duration) -> Option<Self> {
        let inner = out.lock();
        let (bytes, moved, cut) = (inner.bytes, inner.moved, inner.cut);
        drop(inner);
        (!cut && bytes > 0).then(|| Self {
            bytes,
            deaf: moved.max(out.pace.took()).elapsed() > takes_within,
            waited: bytes as u128 * (moved.elapsed() + WAITED_ALREADY).as_micros(),
            out,
        })
    }
}

pub(crate) struct Outbox {
    inner: Mutex<Inner>,
    changed: Notify,
    ended: Notify,
    /// The hash of the client's key.
    client: [u8; 32],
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
    use tokio::time::advance;

    fn total(max: usize) -> Arc<Total> {
        Total::new(max, &Timing::default())
    }

    /// The outbox of a client with no other.
    fn outbox(total: &Arc<Total>, max: usize) -> Arc<Outbox> {
        let known = u8::try_from(total.lock().len()).expect("few");
        total.outbox([100 + known; 32], max, Arc::default())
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

    #[tokio::test(start_paused = true)]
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
        advance(Duration::from_secs(10)).await;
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

    #[tokio::test(start_paused = true)]
    async fn a_client_that_takes_frames_is_not_the_one_cut_though_some_always_wait() {
        let total = total(100);
        let (reads, deaf, other) = (
            outbox(&total, 100),
            outbox(&total, 100),
            outbox(&total, 100),
        );
        reads.push("x".repeat(30).into());
        reads.push("x".repeat(30).into());
        advance(Duration::from_millis(40)).await;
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

    #[tokio::test(start_paused = true)]
    async fn what_a_cut_connection_still_holds_costs_no_other_its_place() {
        let total = total(100);
        let (slow, gone, other) = (
            outbox(&total, 100),
            outbox(&total, 100),
            outbox(&total, 100),
        );
        slow.push("x".repeat(60).into());
        advance(Duration::from_millis(20)).await;
        gone.push("x".repeat(20).into());
        assert!(matches!(gone.next().await, Next::Frame(_)));
        gone.cut(Ending::Gone);
        // More than the bound with the frame on its way out, and less without it.
        other.push("x".repeat(30).into());
        assert_eq!(total.bytes(), 110);
        assert!(!slow.is_ending() && !other.is_ending());
    }

    #[tokio::test(start_paused = true)]
    async fn past_the_total_what_waits_counts_by_client_and_not_by_connection() {
        let total = total(100);
        let pauses = total.outbox([1; 32], 100, Arc::default());
        pauses.push("x".repeat(30).into());
        advance(Duration::from_secs(5)).await;
        // Each has less waiting than it, and for less long. Together they are one client.
        let reads: Vec<_> = (0..4)
            .map(|_| total.outbox([2; 32], 100, Arc::default()))
            .collect();
        for out in &reads {
            advance(Duration::from_secs(2)).await;
            out.push("x".repeat(20).into());
        }
        assert!(!pauses.is_ending());
        let cut: Vec<_> = reads.iter().map(|out| out.is_ending()).collect();
        assert_eq!(cut, [true, false, false, false]);
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_fills_the_bound_at_once_goes_before_one_that_is_at_it_for_long() {
        let total = total(100);
        let slow = total.outbox([1; 32], 100, Arc::default());
        slow.push("x".repeat(10).into());
        advance(Duration::from_secs(25)).await;
        let floods: Vec<_> = (0..8)
            .map(|_| total.outbox([2; 32], 100, Arc::default()))
            .collect();
        for out in &floods {
            out.push("x".repeat(12).into());
        }
        assert!(!slow.is_ending());
        assert!(floods.iter().any(|out| out.is_ending()));
    }

    #[tokio::test(start_paused = true)]
    async fn many_that_hold_a_little_and_read_nothing_do_not_get_one_cut_that_asks_for_more() {
        let total = total(100);
        let deaf: Vec<_> = (0..9).map(|_| outbox(&total, 100)).collect();
        for out in &deaf {
            out.push("x".repeat(10).into());
        }
        advance(Duration::from_secs(5)).await;
        let asks = outbox(&total, 100);
        asks.push("x".repeat(15).into());
        advance(Duration::from_secs(1)).await;
        asks.push("x".repeat(5).into());
        assert!(!asks.is_ending());
        assert!(deaf.iter().any(|out| out.is_ending()));
    }

    #[tokio::test(start_paused = true)]
    async fn of_equals_one_that_takes_no_byte_goes_before_one_at_the_same_frame_for_longer() {
        for (deaf_for, goes) in [(29, "slow"), (31, "deaf")] {
            let total = total(100);
            let pace = Arc::new(Pace::default());
            let slow = total.outbox([1; 32], 100, pace.clone());
            slow.push("x".repeat(40).into());
            advance(Duration::from_secs(20)).await;
            let deaf = outbox(&total, 100);
            deaf.push("x".repeat(40).into());
            advance(Duration::from_secs(deaf_for)).await;
            pace.take();
            outbox(&total, 100).push("x".repeat(40).into());
            let cut = (slow.is_ending(), deaf.is_ending());
            assert_eq!(cut, (goes == "slow", goes == "deaf"), "{deaf_for}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_takes_no_byte_is_not_cut_for_one_that_has_more_waiting() {
        let total = total(100);
        let pace = Arc::new(Pace::default());
        let slow = total.outbox([1; 32], 100, pace.clone());
        slow.push("x".repeat(60).into());
        let pauses = outbox(&total, 100);
        pauses.push("x".repeat(20).into());
        advance(Duration::from_secs(31)).await;
        pace.take();
        outbox(&total, 100).push("x".repeat(30).into());
        assert!(slow.is_ending() && !pauses.is_ending());
    }
}
