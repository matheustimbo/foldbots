//! The places of connections that have no seat yet. When all are taken, the one that has been there
//! longest makes way for the next: a client that asks at once spends a moment here, and one that only
//! sits here is the one to go. One that showed the credential of a device may keep its place, for as long
//! as that device is in.

use crate::roll::{Authorised, Roll};
use std::collections::BTreeMap;
use std::future::pending;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, SetOnce};

pub(crate) struct Places {
    free: Arc<Semaphore>,
    there: Mutex<There>,
    /// The most that may keep their place.
    most_kept: usize,
    /// The most of one device that may.
    most_per_device: usize,
}

#[derive(Default)]
struct There {
    /// Those that may be asked to go, in the order they came.
    may_go: BTreeMap<u64, Arc<Notify>>,
    /// Those that are not to be asked, each with the `ord` of its device.
    kept: BTreeMap<u64, i64>,
}

/// A connection's place, given back when it drops.
pub(crate) struct Place {
    places: Arc<Places>,
    came: u64,
    asked_to_go: Arc<Notify>,
    kept_for: SetOnce<Authorised>,
    _permit: OwnedSemaphorePermit,
}

impl Places {
    /// Of `count` places at most `kept` can be kept, `per_device` of them for one device, and never all: one
    /// more connection waits for one of the others to go.
    pub fn new(count: usize, kept: usize, per_device: usize) -> Arc<Self> {
        Arc::new(Self {
            free: Arc::new(Semaphore::new(count)),
            there: Mutex::default(),
            most_kept: kept.min(count.saturating_sub(1)),
            most_per_device: per_device,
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
            kept_for: SetOnce::new(),
            _permit: permit,
        })
    }
}

impl Place {
    /// Resolves when the connection is to make way. When the credential it is kept for ends, it may be asked
    /// to again, and before any that came later. It is not cut: the answer that says so may be on its way.
    pub async fn makes_way(&self, roll: &Roll) {
        let outlives_device = async {
            roll.until_ends(self.kept_for.wait().await).await;
            self.let_go();
            pending::<()>().await;
        };
        tokio::select! {
            () = self.asked_to_go.notified() => {}
            () = outlives_device => {}
        }
    }

    /// Has the connection stay for this device, however long it has been here, unless as many as may do. One
    /// that was asked to go already still goes.
    pub fn keep(&self, device: Authorised) {
        let mut there = self.places.there();
        let its = there.kept.values().filter(|ord| **ord == device.ord);
        let is_room =
            there.kept.len() < self.places.most_kept && its.count() < self.places.most_per_device;
        if is_room && there.may_go.remove(&self.came).is_some() {
            there.kept.insert(self.came, device.ord);
            self.kept_for.set(device).ok();
        }
    }

    fn let_go(&self) {
        let mut there = self.places.there();
        if there.kept.remove(&self.came).is_some() {
            there.may_go.insert(self.came, self.asked_to_go.clone());
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut there = self.places.there();
        there.kept.remove(&self.came);
        there.may_go.remove(&self.came);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use client_contract::ClientId;

    fn device(ord: i64) -> Authorised {
        Authorised {
            ord,
            client: ClientId(format!("client_{ord}")),
            token: [0; 32],
        }
    }

    /// Without this the protection would be over for good once as many connections came and went.
    #[tokio::test]
    async fn a_kept_place_is_anothers_once_its_connection_is_gone() {
        let places = Places::new(4, 2, 2);
        for round in 0..3 {
            let mut taken = vec![];
            for came in 0..3 {
                let place = places.take(10 * round + came).await.expect("a place");
                place.keep(device(1));
                taken.push(place);
            }
            assert_eq!(places.there().kept.len(), 2, "round {round}");
            assert_eq!(places.there().may_go.len(), 1, "round {round}");
        }
        let there = places.there();
        assert!(there.kept.is_empty() && there.may_go.is_empty());
    }
}
