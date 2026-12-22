//! The links that authorise a device. They live in memory alone, as the contract says, so none is open
//! after a restart. Of a code only the SHA-256 is kept, here too.

use crate::clock::{Moment, millis};
use crate::limits::Limits;
use client_contract::bounds::DEVICE_NAME_MAX;
use client_contract::{ClientId, DeviceLinkId, Text};
use std::collections::VecDeque;

pub(crate) type Hash = [u8; 32];

const MINUTE: i64 = 60_000;

#[derive(Clone)]
pub(crate) struct Link {
    pub id: DeviceLinkId,
    code: Hash,
    /// The device that made it. None for the computer's own command.
    pub maker: Option<ClientId>,
    made: Moment,
}

impl Link {
    /// Whether its time is over by either clock. The steady one can stop while the computer sleeps, and
    /// someone may set the other back.
    fn is_over(&self, now: Moment, limits: &Limits) -> bool {
        let life = millis(limits.link_life);
        now.steady.saturating_sub(self.made.steady) >= life
            || now.wall.0.saturating_sub(self.made.wall.0) >= life
    }
}

/// How a link ended.
#[derive(Clone)]
pub(crate) enum Fate {
    Used(Guest),
    Expired,
    Cancelled,
    Replaced,
}

/// The device a link let in.
#[derive(Clone)]
pub(crate) struct Guest {
    pub client: ClientId,
    pub name: Text<DEVICE_NAME_MAX>,
    pub key: Hash,
    /// It was authorised ever since, so it may ask again for an answer that was lost.
    pub stayed: bool,
}

#[derive(Clone)]
struct Over {
    link: Link,
    fate: Fate,
    /// On the steady clock.
    at: i64,
}

/// What a code is good for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It opens the link.
    Open,
    /// It opened it before for this same key, whose answer may be lost.
    Again(ClientId),
    Used,
    /// The link ended, and let no one in.
    Over,
    Unknown,
}

#[derive(Clone, Default)]
pub(crate) struct Links {
    open: Option<Link>,
    /// The last ones that ended, the newest last.
    over: VecDeque<Over>,
    /// Who made one in the last minute, and when on the steady clock.
    made: Vec<(Option<ClientId>, i64)>,
}

impl Links {
    pub fn judge(&self, code: &Hash, key: &Hash, now: Moment, limits: &Limits) -> Verdict {
        if let Some(open) = self.open.as_ref().filter(|open| open.code == *code) {
            return if open.is_over(now, limits) {
                Verdict::Over
            } else {
                Verdict::Open
            };
        }
        let remembered =
            |over: &&Over| now.steady.saturating_sub(over.at) < millis(limits.links_remembered_for);
        let over = self.over.iter().filter(remembered);
        match over.rev().find(|over| over.link.code == *code) {
            None => Verdict::Unknown,
            Some(over) => match &over.fate {
                Fate::Used(guest)
                    if guest.stayed && guest.key == *key && !over.link.is_over(now, limits) =>
                {
                    Verdict::Again(guest.client.clone())
                }
                Fate::Used(_) => Verdict::Used,
                Fate::Expired | Fate::Cancelled | Fate::Replaced => Verdict::Over,
            },
        }
    }

    /// Whether `maker` made fewer links in the last minute than it may.
    pub fn may_make(&self, maker: Option<&ClientId>, now: Moment, limits: &Limits) -> bool {
        let recent = |(by, at): &&(Option<ClientId>, i64)| {
            by.as_ref() == maker && now.steady.saturating_sub(*at) < MINUTE
        };
        self.made.iter().filter(recent).count() < limits.links_per_minute
    }

    /// Opens a link. The one before must have [ended](Self::end).
    pub fn open(&mut self, id: DeviceLinkId, code: Hash, maker: Option<ClientId>, made: Moment) {
        debug_assert!(self.open.is_none());
        self.made
            .retain(|(_, at)| made.steady.saturating_sub(*at) < MINUTE);
        self.made.push((maker.clone(), made.steady));
        self.open = Some(Link {
            id,
            code,
            maker,
            made,
        });
    }

    /// Ends the open link, when there is one.
    pub fn end(&mut self, fate: Fate, now: Moment, limits: &Limits) -> Option<Link> {
        let link = self.open.take()?;
        self.over.push_back(Over {
            link: link.clone(),
            fate,
            at: now.steady,
        });
        while self.over.len() > limits.links_remembered {
            self.over.pop_front();
        }
        Some(link)
    }

    /// The open link, when `pick` takes it.
    pub fn open_if(&self, pick: impl Fn(&Link) -> bool) -> Option<&Link> {
        self.open.as_ref().filter(|open| pick(open))
    }

    /// Whether the open link's time is over.
    pub fn is_due(&self, now: Moment, limits: &Limits) -> bool {
        self.open_if(|open| open.is_over(now, limits)).is_some()
    }

    /// The open link of this device.
    pub fn open_of(&self, maker: &ClientId, now: Moment, limits: &Limits) -> Option<DeviceLinkId> {
        self.open_if(|open| open.maker.as_ref() == Some(maker) && !open.is_over(now, limits))
            .map(|open| open.id.clone())
    }

    /// Whether this device made the link `id`, which ended.
    pub fn ended_of(&self, maker: &ClientId, id: &DeviceLinkId) -> bool {
        let of = |over: &Over| over.link.id == *id && over.link.maker.as_ref() == Some(maker);
        self.over.iter().any(of)
    }

    /// How the link `id` ended. None while it is open.
    pub fn fate(&self, id: &DeviceLinkId) -> Option<Fate> {
        if self.open_if(|open| open.id == *id).is_some() {
            return None;
        }
        let over = self.over.iter().find(|over| over.link.id == *id);
        // One that is not remembered went to make room for newer ones.
        Some(over.map_or(Fate::Replaced, |over| over.fate.clone()))
    }

    /// This client is not authorised any more: no link lets it in a second time.
    pub fn left(&mut self, client: &ClientId) {
        for over in &mut self.over {
            if let Fate::Used(guest) = &mut over.fate
                && guest.client == *client
            {
                guest.stayed = false;
            }
        }
    }
}
