//! What the service holds in memory of its devices and links. The core changes it after each commit.
//! The door reads it, so a stranger costs the core no job and the disk no read.

use crate::called::Called;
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
    /// The hash of the key it was given with.
    pub key: Hash,
    /// It was given by the outside name, and never went to another program of this computer.
    pub outside: bool,
    pub standing: Standing,
}

impl Credential {
    /// Whether its token counts beside this key, for who called the service so.
    ///
    /// A browser sends its cookie to every port of the computer, so on a loopback name the token alone says
    /// nothing. By the outside name it is enough, if it was given there: Safari clears the key and keeps
    /// the cookie, and that must not log a phone out. One given on the loopback needs its key there too, or
    /// a program that caught its cookie would call the service by the other name.
    fn fits(&self, key: &Hash, called: Called<'_>) -> bool {
        self.key == *key || (self.outside && matches!(called, Called::Outside(_)))
    }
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
    /// A credential whose device just got another, by its token, and until when on the steady clock it is
    /// remembered.
    replaced: Vec<(Hash, Credential, i64)>,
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
                if let Standing::In(device) = &known.standing
                    && inner.ends(device) == Some(CloseReason::GoingAway)
                {
                    let until = now.saturating_add(millis(limits.replaced_for));
                    inner.replaced.push((token, known, until));
                }
            }
        }
        if let Some(links) = links {
            inner.links = links;
        }
        drop(inner);
        self.changed.notify_waiters();
    }

    /// Whom a token with this hash belongs to, when what came with it fits.
    fn whose(
        &self,
        token: &Hash,
        key: &Hash,
        called: Called<'_>,
    ) -> Result<Authorised, EntryRefusal> {
        match self.lock().credentials.get(token) {
            Some(known) if known.fits(key, called) => match &known.standing {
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
        called: Called<'_>,
    ) -> Result<(Authorised, &'a Carried<'h>), EntryRefusal> {
        let mut why = EntryRefusal::NotPaired;
        for one in carried {
            match self.whose(&one.hash, key, called) {
                Ok(device) => return Ok((device, one)),
                Err(EntryRefusal::NotPaired) => {}
                Err(known) => why = known,
            }
        }
        Err(why)
    }

    /// Whether one of these was as good as `whose` says until its device got another a moment before `now`.
    pub fn was_replaced(
        &self,
        carried: &[Carried<'_>],
        key: &Hash,
        called: Called<'_>,
        now: i64,
    ) -> bool {
        let inner = self.lock();
        let mut replaced = inner.replaced.iter();
        replaced.any(|(token, known, until)| {
            now < *until && known.fits(key, called) && carried.iter().any(|one| one.hash == *token)
        })
    }

    /// The device one of these is the credential of, when it is in and the credential good without its key.
    pub fn known(&self, carried: &[Carried<'_>]) -> Option<Authorised> {
        let inner = self.lock();
        carried.iter().find_map(|one| {
            let known = inner.credentials.get(&one.hash)?;
            match &known.standing {
                Standing::In(device) if known.outside => Some(device.clone()),
                _ => None,
            }
        })
    }

    /// Whether one of these may let its bearer in once the key is known, or why none does. It lets nobody in: it only
    /// keeps who has no credential from taking the room of a long body, which is where the key is.
    pub fn may_know(&self, carried: &[Carried<'_>], now: i64) -> Result<(), EntryRefusal> {
        let inner = self.lock();
        let mut why = EntryRefusal::NotPaired;
        for one in carried {
            let mut replaced = inner.replaced.iter();
            if replaced.any(|(token, _, until)| now < *until && *token == one.hash) {
                return Ok(());
            }
            match inner.credentials.get(&one.hash).map(|it| &it.standing) {
                Some(Standing::In(_)) => return Ok(()),
                Some(Standing::Removed) => why = EntryRefusal::DeviceRemoved,
                Some(Standing::Expired) => why = EntryRefusal::DeviceExpired,
                None => {}
            }
        }
        Err(why)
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
