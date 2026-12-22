//! The places of connections that have no seat yet. When all are taken, the one that has been there
//! longest makes way for the next: a client that asks at once spends a moment here, and one that only
//! sits here is the one to go.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

pub(crate) struct Places {
    free: Arc<Semaphore>,
    /// Those that may be asked to go, in the order they came. One that is not to be asked, whatever
    /// the reason, only has to be taken out.
    there: Mutex<BTreeMap<u64, Arc<Notify>>>,
}

/// A connection's place, given back when it drops.
pub(crate) struct Place {
    places: Arc<Places>,
    came: u64,
    asked_to_go: Arc<Notify>,
    _permit: OwnedSemaphorePermit,
}

impl Places {
    pub fn new(count: usize) -> Arc<Self> {
        Arc::new(Self {
            free: Arc::new(Semaphore::new(count)),
            there: Mutex::default(),
        })
    }

    fn there(&self) -> MutexGuard<'_, BTreeMap<u64, Arc<Notify>>> {
        self.there.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for the connection that came as number `came`. It waits for the one that makes way to be
    /// gone, so there are never more connections than places.
    pub async fn take(self: &Arc<Self>, came: u64) -> Option<Place> {
        let permit = match self.free.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                if let Some((_, longest)) = self.there().pop_first() {
                    longest.notify_one();
                }
                // Never closed.
                self.free.clone().acquire_owned().await.ok()?
            }
        };
        let asked_to_go = Arc::new(Notify::new());
        self.there().insert(came, asked_to_go.clone());
        Some(Place {
            places: self.clone(),
            came,
            asked_to_go,
            _permit: permit,
        })
    }
}

impl Place {
    /// Resolves when the connection is to make way.
    pub async fn asked_to_go(&self) {
        self.asked_to_go.notified().await;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.places.there().remove(&self.came);
    }
}
