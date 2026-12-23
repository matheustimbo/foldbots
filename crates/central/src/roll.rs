//! What the service holds in memory of its devices and links. The core changes it after each commit.
//! The door reads it, so a stranger costs the core no job and the disk no read.

use crate::clock::{Moment, millis};
use crate::entry::Carried;
use crate::limits::Limits;
use crate::links::{Fate, Hash, Links, Verdict};
use client_contract::{ClientId, CloseReason, DeviceLinkId, EntryRefusal};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::Notify;

const MINUTE: i64 = 60_000;

/// A device, as it was authorised once (see `ord` in the schema), with the credential it proved that by.
#[derive(Clone)]
pub(crate) struct Authorised {
    pub ord: i64,
    pub client: ClientId,
    /// The hash of its token.
    pub token: Hash,
}

/// What a token is good for.
#[derive(Clone)]
pub(crate) struct Credential {
    /// The hash of the key it was given with. A browser sends its cookie to every port of the computer,
    /// so on the loopback the token counts only with that key.
    pub key: Hash,
    pub standing: Standing,
}

#[derive(Clone)]
pub(crate) enum Standing {
    In(Authorised),
    Removed,
    Expired,
}

/// Every credential the service knows, by the hash of its token.
pub(crate) type Credentials = HashMap<Hash, Credential>;

#[derive(Default)]
pub(crate) struct Roll {
    inner: Mutex<Inner>,
    /// Told when a link may have ended, or a credential.
    changed: Notify,
}

#[derive(Default)]
struct Inner {
    links: Links,
    credentials: Credentials,
    /// The token and the key of a credential whose device just got another, and until when on the steady
    /// clock they are remembered.
    replaced: Vec<(Hash, Hash, i64)>,
    /// When a wrong code came in the last minute, on the steady clock.
    wrong: VecDeque<i64>,
}

impl Roll {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn links(&self) -> Links {
        self.lock().links.clone()
    }

    /// Takes what a commit changed, at `now` on the steady clock.
    pub fn publish(
        &self,
        links: Option<Links>,
        credentials: Option<Credentials>,
        now: i64,
        limits: &Limits,
    ) {
        let mut inner = self.lock();
        if let Some(credentials) = credentials {
            let before = std::mem::replace(&mut inner.credentials, credentials);
            inner.replaced.retain(|(.., until)| now < *until);
            for (token, known) in before {
                if let Standing::In(device) = known.standing
                    && inner.ends(&device) == Some(CloseReason::GoingAway)
                {
                    let until = now.saturating_add(millis(limits.replaced_for));
                    inner.replaced.push((token, known.key, until));
                }
            }
        }
        if let Some(links) = links {
            inner.links = links;
        }
        drop(inner);
        self.changed.notify_waiters();
    }

    /// Whom a token with this hash belongs to, when it comes with its key.
    fn whose(&self, token: &Hash, key: &Hash) -> Result<Authorised, EntryRefusal> {
        match self.lock().credentials.get(token) {
            Some(known) if known.key == *key => match &known.standing {
                Standing::In(device) => Ok(device.clone()),
                Standing::Removed => Err(EntryRefusal::DeviceRemoved),
                Standing::Expired => Err(EntryRefusal::DeviceExpired),
            },
            _ => Err(EntryRefusal::NotPaired),
        }
    }

    /// The first of these that is good with this key, or why none is: what the service knows of one says
    /// more than that it knows nothing of another.
    pub fn best<'a, 'h>(
        &self,
        carried: &'a [Carried<'h>],
        key: &Hash,
    ) -> Result<(Authorised, &'a Carried<'h>), EntryRefusal> {
        let mut why = EntryRefusal::NotPaired;
        for one in carried {
            match self.whose(&one.hash, key) {
                Ok(device) => return Ok((device, one)),
                Err(EntryRefusal::NotPaired) => {}
                Err(known) => why = known,
            }
        }
        Err(why)
    }

    /// Whether one of these, with this key, was good until its device got another a moment before `now`.
    pub fn was_replaced(&self, carried: &[Carried<'_>], key: &Hash, now: i64) -> bool {
        let inner = self.lock();
        let mut replaced = inner.replaced.iter();
        replaced.any(|(token, its_key, until)| {
            now < *until && its_key == key && carried.iter().any(|one| one.hash == *token)
        })
    }

    /// Why a connection opened with this credential is to end, or none while it is good.
    pub fn ends(&self, device: &Authorised) -> Option<CloseReason> {
        self.lock().ends(device)
    }

    /// Resolves once a connection opened with this credential is to end, and says why.
    pub async fn until_ends(&self, device: &Authorised) -> CloseReason {
        self.until(|inner| inner.ends(device)).await
    }

    /// Whether the core should hear of a code. A wrong one counts against the bound of all callers, which
    /// never refuses a right one: anyone could else keep the owner's devices out by guessing.
    pub fn admits(
        &self,
        code: &Hash,
        key: &Hash,
        now: Moment,
        limits: &Limits,
    ) -> Result<(), EntryRefusal> {
        let mut inner = self.lock();
        match inner.links.judge(code, key, now, limits) {
            Verdict::Open | Verdict::Again(_) => Ok(()),
            Verdict::Used => Err(EntryRefusal::LinkUsed),
            Verdict::Over => Err(EntryRefusal::LinkExpired),
            Verdict::Unknown => {
                let wrong = &mut inner.wrong;
                wrong.retain(|at| now.steady.saturating_sub(*at) < MINUTE);
                if wrong.len() >= limits.wrong_codes_per_minute {
                    return Err(EntryRefusal::TooManyAttempts);
                }
                wrong.push_back(now.steady);
                Err(EntryRefusal::LinkUnknown)
            }
        }
    }

    /// Resolves once the link `id` ended, and says how.
    pub async fn ended(&self, id: &DeviceLinkId) -> Fate {
        self.until(|inner| inner.links.fate(id)).await
    }

    async fn until<T>(&self, found: impl Fn(&Inner) -> Option<T>) -> T {
        loop {
            let mut changed = std::pin::pin!(self.changed.notified());
            changed.as_mut().enable();
            let found = found(&self.lock());
            if let Some(found) = found {
                return found;
            }
            changed.await;
        }
    }
}

impl Inner {
    fn ends(&self, device: &Authorised) -> Option<CloseReason> {
        let now = self.credentials.values().find_map(|c| match &c.standing {
            Standing::In(found) if found.ord == device.ord => Some(found),
            _ => None,
        });
        match now {
            Some(now) if now.token == device.token => None,
            // It was let in again, and is to come back with its new credential. "Removed" would have it
            // drop what it holds and stay away.
            Some(_) => Some(CloseReason::GoingAway),
            None => Some(CloseReason::DeviceRemoved),
        }
    }
}
