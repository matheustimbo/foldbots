//! The queue in front of the store: one lane for each connection and each bot, served in turns.
//!
//! The next job comes from the lane that has waited longest since its last one. So a job that
//! reaches the front of its own lane waits for at most one job of every other lane, however many
//! jobs another client or a bot has queued.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

pub(crate) struct Queue<L, J> {
    inner: Mutex<Inner<L, J>>,
    ready: Condvar,
}

struct Inner<L, J> {
    lanes: HashMap<L, VecDeque<J>>,
    /// The lanes that hold a job, in the order they are served.
    turns: VecDeque<L>,
    closed: bool,
}

impl<L: Clone + Eq + Hash, J> Queue<L, J> {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                lanes: HashMap::new(),
                turns: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner<L, J>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a job to its lane. Gives it back once the queue is closed.
    pub fn push(&self, lane: L, job: J) -> Result<(), J> {
        let mut inner = self.lock();
        if inner.closed {
            return Err(job);
        }
        let jobs = inner.lanes.entry(lane.clone()).or_default();
        jobs.push_back(job);
        if jobs.len() == 1 {
            inner.turns.push_back(lane);
        }
        self.ready.notify_one();
        Ok(())
    }

    /// The next job, or `None` once the queue is closed and empty.
    pub fn pop(&self) -> Option<J> {
        let mut inner = self.lock();
        loop {
            if let Some(lane) = inner.turns.pop_front() {
                let jobs = inner.lanes.get_mut(&lane)?;
                let job = jobs.pop_front();
                if jobs.is_empty() {
                    inner.lanes.remove(&lane);
                } else {
                    inner.turns.push_back(lane);
                }
                return job;
            }
            if inner.closed {
                return None;
            }
            inner = self
                .ready
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// How many lanes hold a job, and how many jobs they hold.
    pub fn size(&self) -> (usize, usize) {
        let inner = self.lock();
        let jobs = inner.lanes.values().map(VecDeque::len).sum();
        (inner.lanes.len(), jobs)
    }

    /// Takes no more jobs. The ones queued are still served.
    pub fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_lane_delays_another_by_one_job() {
        let queue = Queue::new();
        for n in 0..1000 {
            queue.push("flood", n).expect("open");
        }
        assert_eq!(queue.pop(), Some(0));
        queue.push("calm", 5000).expect("open");
        queue.push("calm", 5001).expect("open");
        let served: Vec<i32> = std::iter::from_fn(|| queue.pop()).take(5).collect();
        assert_eq!(served, [1, 5000, 2, 5001, 3]);
    }

    #[test]
    fn a_closed_queue_serves_what_it_holds_and_takes_no_more() {
        let queue = Queue::new();
        queue.push(1, "a").expect("open");
        queue.close();
        assert_eq!(queue.push(1, "b"), Err("b"));
        assert_eq!(queue.pop(), Some("a"));
        assert_eq!(queue.pop(), None);
    }
}
