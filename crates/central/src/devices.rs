//! The owner's devices: who is let in by a link, who leaves, and what the other devices are told.
//!
//! Every function here is one part of a unit of work: what it changes in the store and in the links
//! counts from the commit on, together.

use crate::changing;
use crate::clock::{Now, millis};
use crate::limits::Limits;
use crate::links::{Fate, Guest, Hash, Link, Verdict};
use crate::making;
use crate::roll::{Authorised, Credential, Credentials, Standing};
use crate::space::{Tx, base64url, digest, fits, named, new_id, random, word};
use client_contract::bounds::{DEVICE_NAME_MAX, DEVICES_MAX};
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// A link as its maker gets it, once. Only the code is a secret, and its `Debug` hides it.
#[derive(Clone, Debug)]
pub(crate) struct NewLink {
    pub id: DeviceLinkId,
    pub code: DeviceLinkCode,
    pub ends_at: Timestamp,
}

/// Why there is no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoLink {
    TooManyDevices,
    /// Its maker made as many in the last minute as it may.
    Busy,
}

/// A device that asks to be let in.
pub(crate) struct Asks {
    pub code: Hash,
    pub key: Hash,
    pub name: Text<DEVICE_NAME_MAX>,
    pub way: DeviceWay,
}

/// What a device that was let in gets, once.
#[derive(Debug)]
pub(crate) struct Paired {
    pub client: ClientId,
    pub token: DeviceToken,
}

/// Why a device left.
#[derive(Clone, Copy)]
pub(crate) enum Left {
    Removed,
    Expired,
}

impl Left {
    fn as_str(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Expired => "expired",
        }
    }
}

fn secret<const N: usize>() -> Sql<String> {
    let mut bytes = [0; N];
    random(&mut bytes)?;
    Ok(base64url(&bytes))
}

/// The authorised devices, the one added first first.
pub(crate) fn list(tx: &Tx<'_>) -> Sql<List<Device, DEVICES_MAX>> {
    let devices = tx
        .sql
        .prepare("SELECT * FROM devices WHERE gone IS NULL ORDER BY ord")?
        .query_map([], |r| {
            Ok(Device {
                client_id: ClientId(r.get("client_id")?),
                name: fits(Text::new(r.get::<_, String>("name")?))?,
                added_at: Timestamp(r.get("added_at")?),
                last_seen_at: Timestamp(r.get("seen_at")?),
                way: named(&r.get::<_, String>("way")?)?,
                noticed: r.get("noticed")?,
                added_by: r.get::<_, Option<String>>("added_by")?.map(ClientId),
                author_removed: r.get("author_removed")?,
            })
        })?
        .collect::<Sql<Vec<_>>>()?;
    fits(List::new(devices))
}

fn count(tx: &Tx<'_>) -> Sql<usize> {
    let sql = "SELECT count(*) FROM devices WHERE gone IS NULL";
    let count: i64 = tx.sql.query_row(sql, [], |r| r.get(0))?;
    Ok(count.unsigned_abs() as usize)
}

pub(crate) fn credentials(tx: &Tx<'_>) -> Sql<Credentials> {
    tx.sql
        .prepare(
            "SELECT d.token, d.gone, d.ord, d.client_id, c.key_hash, d.way
             FROM devices d JOIN clients c USING (client_id)",
        )?
        .query_map([], |r| {
            let token = r.get(0)?;
            let standing = match r.get::<_, Option<String>>(1)?.as_deref() {
                None => Standing::In(Authorised {
                    ord: r.get(2)?,
                    client: ClientId(r.get(3)?),
                    token,
                }),
                Some("expired") => Standing::Expired,
                Some(_) => Standing::Removed,
            };
            let key = r.get(4)?;
            let way: DeviceWay = named(&r.get::<_, String>(5)?)?;
            let outside = way == DeviceWay::Network;
            Ok((
                token,
                Credential {
                    key,
                    outside,
                    standing,
                },
            ))
        })?
        .collect()
}

/// Tells the devices of the list as it is now.
fn tell(tx: &mut Tx<'_>) -> Sql<()> {
    let devices = list(tx)?;
    tx.emit(Event::DevicesChanged(DevicesChanged { devices }))
        .map(drop)
}

/// Ends the open link, when there is one, and tells the devices when one of them made it.
fn end(tx: &mut Tx<'_>, fate: Fate, limits: &Limits) -> Sql<()> {
    let ending = match &fate {
        Fate::Used(guest) => DeviceLinkEnding::Used(UsedLink {
            client_id: guest.client.clone(),
        }),
        Fate::Expired => DeviceLinkEnding::Expired,
        Fate::Cancelled => DeviceLinkEnding::Cancelled,
        Fate::Replaced => DeviceLinkEnding::Replaced,
    };
    let now = tx.moment();
    let Some(Link { id, maker, .. }) = tx.links().end(fate, now, limits) else {
        return Ok(());
    };
    if maker.is_some() {
        let link_id = id;
        tx.emit(Event::DeviceLinkEnded(DeviceLinkEnded { link_id, ending }))?;
    }
    Ok(())
}

/// Ends the open link when its time is over.
fn settle(tx: &mut Tx<'_>, limits: &Limits) -> Sql<()> {
    let now = tx.moment();
    if tx.links().is_due(now, limits) {
        end(tx, Fate::Expired, limits)?;
    }
    Ok(())
}

/// Makes a link for a device, or for the computer's own command. The one that was open ends.
pub(crate) fn make_link(
    tx: &mut Tx<'_>,
    maker: Option<&ClientId>,
    limits: &Limits,
) -> Sql<Result<NewLink, NoLink>> {
    settle(tx, limits)?;
    if count(tx)? >= limits.devices {
        return Ok(Err(NoLink::TooManyDevices));
    }
    let now = tx.moment();
    if !tx.links().may_make(maker, now, limits) {
        return Ok(Err(NoLink::Busy));
    }
    end(tx, Fate::Replaced, limits)?;
    let id = DeviceLinkId(new_id("link"));
    let code = DeviceLinkCode(secret::<16>()?);
    let hash = digest(code.0.as_bytes());
    tx.links().open(id.clone(), hash, maker.cloned(), now);
    let ends = now.wall.0.saturating_add(millis(limits.link_life));
    Ok(Ok(NewLink {
        id,
        code,
        ends_at: Now(ends).timestamp(),
    }))
}

/// Ends the link of a device. Says whether it was over already, or None when it made no such link.
pub(crate) fn end_link(
    tx: &mut Tx<'_>,
    maker: &ClientId,
    id: &DeviceLinkId,
    limits: &Limits,
) -> Sql<Option<bool>> {
    settle(tx, limits)?;
    let its = |link: &Link| link.id == *id && link.maker.as_ref() == Some(maker);
    if tx.links().open_if(its).is_some() {
        end(tx, Fate::Cancelled, limits)?;
        return Ok(Some(false));
    }
    Ok(tx.links().ended_of(maker, id).then_some(true))
}

/// Ends the link of the computer's own command, when it is still open.
pub(crate) fn drop_link(tx: &mut Tx<'_>, id: &DeviceLinkId, limits: &Limits) -> Sql<()> {
    settle(tx, limits)?;
    let its = |link: &Link| link.id == *id && link.maker.is_none();
    if tx.links().open_if(its).is_some() {
        end(tx, Fate::Cancelled, limits)?;
    }
    Ok(())
}

/// Lets a device in, when its code is right. One the list has already keeps its id, its place, and
/// who let it in, and gets a new token in place of the one it had.
pub(crate) fn pair(
    tx: &mut Tx<'_>,
    asks: &Asks,
    limits: &Limits,
) -> Sql<Result<Paired, EntryRefusal>> {
    let now = tx.moment();
    // Judged again: the door did it before this job had its turn.
    let again = match tx.links().judge(&asks.code, &asks.key, now, limits) {
        Verdict::Open => None,
        Verdict::Again(client) => Some(client),
        Verdict::Used => return Ok(Err(EntryRefusal::LinkUsed)),
        Verdict::Over => {
            settle(tx, limits)?;
            return Ok(Err(EntryRefusal::LinkExpired));
        }
        Verdict::Unknown => return Ok(Err(EntryRefusal::LinkUnknown)),
    };
    let token = DeviceToken(secret::<32>()?);
    let hash = digest(token.0.as_bytes());
    let way = word(&asks.way)?;
    if let Some(client) = again {
        let moved = tx.sql.execute(
            "UPDATE devices SET way = ?2 WHERE client_id = ?1 AND gone IS NULL AND way <> ?2",
            params![client.0, way],
        )?;
        tx.sql.execute(
            "UPDATE devices SET token = ?2 WHERE client_id = ?1 AND gone IS NULL",
            params![client.0, hash],
        )?;
        tx.credentials = Some(credentials(tx)?);
        if moved > 0 {
            tell(tx)?;
        }
        return Ok(Ok(Paired { client, token }));
    }

    let others = count(tx)?;
    let known: Option<(String, bool)> = tx
        .sql
        .query_row(
            "SELECT client_id, EXISTS (SELECT 1 FROM devices d
                                       WHERE d.client_id = c.client_id AND d.gone IS NULL)
             FROM clients c WHERE key_hash = ?1",
            [asks.key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let listed = matches!(known, Some((_, true)));
    if !listed && others >= limits.devices {
        return Ok(Err(EntryRefusal::TooManyDevices));
    }
    // The first device has no other to show a notice on.
    let alone = others == usize::from(listed);
    let at = tx.now.timestamp();
    let client = match known {
        Some((client, _)) => ClientId(client),
        None => {
            let client = ClientId(new_id("client"));
            tx.sql.execute(
                "INSERT INTO clients (client_id, key_hash) VALUES (?1, ?2)",
                params![client.0, asks.key],
            )?;
            client
        }
    };
    if listed {
        // A new credential went out, so the others are told again.
        tx.sql.execute(
            "UPDATE devices SET name = ?2, token = ?3, way = ?4, noticed = ?5, seen = ?6, seen_at = ?7
             WHERE client_id = ?1",
            params![client.0, asks.name.as_str(), hash, way, alone, tx.age, at.0],
        )?;
    } else {
        let maker = tx.links().open_if(|_| true).and_then(|l| l.maker.clone());
        tx.sql
            .execute("DELETE FROM devices WHERE client_id = ?1", [&client.0])?;
        tx.sql.execute(
            "INSERT INTO devices
               (client_id, name, token, added_at, seen_at, seen, way, noticed, added_by, author_removed)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, FALSE)",
            params![
                client.0,
                asks.name.as_str(),
                hash,
                at.0,
                tx.age,
                way,
                alone,
                maker.map(|m| m.0)
            ],
        )?;
    }
    tx.credentials = Some(credentials(tx)?);
    tell(tx)?;
    let guest = Guest {
        client: client.clone(),
        name: asks.name.clone(),
        key: asks.key,
        stayed: true,
    };
    end(tx, Fate::Used(guest), limits)?;
    Ok(Ok(Paired { client, token }))
}

/// Takes these devices out of the list, and no other. What each let in stays, and passes to its own
/// author, so the list never names an author it does not have. Each says from then on that its own left.
fn leave(tx: &mut Tx<'_>, devices: &[ClientId], why: Left, limits: &Limits) -> Sql<()> {
    settle(tx, limits)?;
    for ClientId(client) in devices {
        tx.sql.execute(
            "UPDATE devices SET author_removed = TRUE,
               added_by = (SELECT added_by FROM devices WHERE client_id = ?1)
             WHERE added_by = ?1",
            [client],
        )?;
        tx.sql.execute(
            "UPDATE devices SET gone = ?2, gone_age = ?3, added_by = NULL
             WHERE client_id = ?1 AND gone IS NULL",
            params![client, why.as_str(), tx.age],
        )?;
        crate::updates::forget_starts(tx, client)?;
        crate::uploads::leave_with(tx, client)?;
    }
    making::end_those_of_the_gone(tx)?;
    changing::end_those_of_the_gone(tx)?;
    forget(tx, limits)?;
    tx.credentials = Some(credentials(tx)?);
    tell(tx)?;
    let gone = |link: &Link| link.maker.as_ref().is_some_and(|m| devices.contains(m));
    if tx.links().open_if(gone).is_some() {
        end(tx, Fate::Cancelled, limits)?;
    }
    for device in devices {
        tx.links().left(device);
    }
    Ok(())
}

/// Forgets the devices that left long ago, and the oldest past the bound.
fn forget(tx: &Tx<'_>, limits: &Limits) -> Sql<usize> {
    tx.sql.execute(
        "DELETE FROM devices WHERE gone IS NOT NULL AND (gone_age <= ?1 OR ord NOT IN
           (SELECT ord FROM devices WHERE gone IS NOT NULL
            ORDER BY gone_age DESC, ord DESC LIMIT ?2))",
        params![
            tx.age.saturating_sub(millis(limits.remember_gone)),
            limits.gone_remembered as i64
        ],
    )
}

/// What became of a wish to remove a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    Done,
    /// It had left before.
    Already,
    NotFound,
}

pub(crate) fn remove(tx: &mut Tx<'_>, device: &ClientId, limits: &Limits) -> Sql<Removal> {
    let gone: Option<bool> = tx
        .sql
        .query_row(
            "SELECT gone IS NOT NULL FROM devices WHERE client_id = ?1",
            [&device.0],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match gone {
        None => Removal::NotFound,
        Some(true) => Removal::Already,
        Some(false) => {
            leave(tx, std::slice::from_ref(device), Left::Removed, limits)?;
            Removal::Done
        }
    })
}

/// Removes every device, and gives back those there were.
pub(crate) fn remove_all(tx: &mut Tx<'_>, limits: &Limits) -> Sql<Vec<Device>> {
    let all = list(tx)?.to_vec();
    if !all.is_empty() {
        let ids: Vec<ClientId> = all.iter().map(|d| d.client_id.clone()).collect();
        leave(tx, &ids, Left::Removed, limits)?;
    }
    Ok(all)
}

/// Dismisses the notice of a device for all of them. Says whether it was dismissed before, or None
/// when the list has no such device.
pub(crate) fn notice(tx: &mut Tx<'_>, device: &ClientId) -> Sql<Option<bool>> {
    let noticed: Option<bool> = tx
        .sql
        .query_row(
            "SELECT noticed FROM devices WHERE client_id = ?1 AND gone IS NULL",
            [&device.0],
            |r| r.get(0),
        )
        .optional()?;
    if noticed == Some(false) {
        tx.sql.execute(
            "UPDATE devices SET noticed = 1 WHERE client_id = ?1",
            [&device.0],
        )?;
        tell(tx)?;
    }
    Ok(noticed)
}

/// Writes down that the service heard from a device, at most once in a while.
pub(crate) fn seen(tx: &mut Tx<'_>, device: &Authorised, limits: &Limits) -> Sql<()> {
    let written = tx.sql.execute(
        "UPDATE devices SET seen = ?2, seen_at = ?3
         WHERE ord = ?1 AND gone IS NULL AND seen <= ?4",
        params![
            device.ord,
            tx.age,
            tx.now.timestamp().0,
            tx.age.saturating_sub(millis(limits.device_seen_every))
        ],
    )?;
    if written > 0 {
        tell(tx)?;
    }
    Ok(())
}

/// The age a device was last seen at when it is due to be forgotten. What is written down may be behind
/// by `device_seen_every`, and none is forgotten early for that.
fn unused_since(age: i64, limits: &Limits) -> i64 {
    age.saturating_sub(millis(limits.device_unused))
        .saturating_sub(millis(limits.device_seen_every))
}

/// Whether [`tick`] has something to do.
pub(crate) fn is_due(sql: &rusqlite::Connection, age: i64, limits: &Limits) -> Sql<bool> {
    sql.query_row(
        "SELECT EXISTS (SELECT 1 FROM devices WHERE gone IS NULL AND seen <= ?1)
             OR EXISTS (SELECT 1 FROM devices WHERE gone_age <= ?2)",
        [
            unused_since(age, limits),
            age.saturating_sub(millis(limits.remember_gone)),
        ],
        |r| r.get(0),
    )
}

/// Ends a link whose time is over, and forgets the devices not used for long. One that is connected is
/// in use, though it says nothing.
pub(crate) fn tick(tx: &mut Tx<'_>, connected: &[Authorised], limits: &Limits) -> Sql<()> {
    settle(tx, limits)?;
    if !is_due(&tx.sql, tx.age, limits)? {
        return Ok(());
    }
    for device in connected {
        seen(tx, device, limits)?;
    }
    let unused: Vec<ClientId> = tx
        .sql
        .prepare("SELECT client_id FROM devices WHERE gone IS NULL AND seen <= ?1 ORDER BY ord")?
        .query_map([unused_since(tx.age, limits)], |r| Ok(ClientId(r.get(0)?)))?
        .collect::<Sql<_>>()?;
    if !unused.is_empty() {
        leave(tx, &unused, Left::Expired, limits)?;
    } else if forget(tx, limits)? > 0 {
        tx.credentials = Some(credentials(tx)?);
    }
    Ok(())
}
