//! The places of connections that have no seat yet. When all are taken, the one that has been there
//! longest makes way for the next: a client that asks at once spends a moment here, and one that only
//! sits here is the one to go. One that showed the credential of a device may keep its place.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

pub(crate) struct Places {
    free: Arc<Semaphore>,
    there: Mutex<There>,
    /// The most that may keep their place.
    most_kept: usize,
}

#[derive(Default)]
struct There {
    /// Those that may be asked to go, in the order they came.
    may_go: BTreeMap<u64, Arc<Notify>>,
    /// How many are not to be asked.
    kept: usize,
}

/// A connection's place, given back when it drops.
pub(crate) struct Place {
    places: Arc<Places>,
    came: u64,
    asked_to_go: Arc<Notify>,
    kept: AtomicBool,
    _permit: OwnedSemaphorePermit,
}

impl Places {
    /// Of `count` places at most `kept` can be kept, and never all: one more connection waits for one of
    /// the others to go.
    pub fn new(count: usize, kept: usize) -> Arc<Self> {
        Arc::new(Self {
            free: Arc::new(Semaphore::new(count)),
            there: Mutex::default(),
            most_kept: kept.min(count.saturating_sub(1)),
        })
    }

    fn there(&self) -> MutexGuard<'_, There> {
        self.there.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for the connection that came as number `came`. It waits for the one that makes way to be
    /// gone, so there are never more connections than places.
    pub async fn take(self: &Arc<Self>, came: u64) -> Option<Place> {
        let permit = match self.free.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                if let Some((_, longest)) = self.there().may_go.pop_first() {
                    longest.notify_one();
                }
                // Never closed.
                self.free.clone().acquire_owned().await.ok()?
            }
        };
        let asked_to_go = Arc::new(Notify::new());
        self.there().may_go.insert(came, asked_to_go.clone());
        Some(Place {
            places: self.clone(),
            came,
            asked_to_go,
            kept: AtomicBool::new(false),
            _permit: permit,
        })
    }
}

impl Place {
    /// Resolves when the connection is to make way.
    pub async fn asked_to_go(&self) {
        self.asked_to_go.notified().await;
    }

    /// Has the connection stay, however long it has been here, unless as many as may do. One that was asked
    /// to go already still goes.
    pub fn keep(&self) {
        let mut there = self.places.there();
        if there.kept < self.places.most_kept && there.may_go.remove(&self.came).is_some() {
            there.kept += 1;
            self.kept.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut there = self.places.there();
        if *self.kept.get_mut() {
            there.kept -= 1;
        } else {
            there.may_go.remove(&self.came);
        }
    }
}
