//! The notices that a device put a bot in a folder that existed.
//!
//! Whoever holds an authorised device could do that to read the folder, so nothing they can do makes a
//! notice go away: a newer one never takes its place, the device that left it cannot dismiss it, and it
//! stays when the bot or the device goes.

use crate::commands::rejected;
use crate::removed;
use crate::space::{Tx, fits, new_id};
use client_contract::bounds::FOLDER_NOTICES_MAX;
use client_contract::*;
use rusqlite::{Row, params};
use std::collections::BTreeSet;

type Sql<T> = rusqlite::Result<T>;

/// The bot has as many notices as it may, and goes to no other folder that exists.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Full;

/// A device put `bot` in the folder `folder`, which existed. The notice waits behind those before it.
pub(crate) fn leave(
    tx: &Tx<'_>,
    bot: &BotId,
    (client, device_name): (&ClientId, &str),
    folder: &FolderName,
) -> Sql<Result<(), Full>> {
    if is_full(tx, bot)? {
        return Ok(Err(Full));
    }
    tx.sql.execute(
        "INSERT INTO notices (notice_id, bot_id, client_id, device_name, folder_name, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new_id("ntc"),
            bot.0,
            client.0,
            device_name,
            folder.0,
            tx.now.timestamp().0
        ],
    )?;
    Ok(Ok(()))
}

pub(crate) fn is_full(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    Ok(count(tx, bot)? >= FOLDER_NOTICES_MAX)
}

fn count(tx: &Tx<'_>, bot: &BotId) -> Sql<usize> {
    let count = "SELECT count(*) FROM notices WHERE bot_id = ?1";
    let count: i64 = tx.sql.query_row(count, [&bot.0], |r| r.get(0))?;
    Ok(count.unsigned_abs() as usize)
}

/// Every notice of the bot, the oldest first, each with how many wait behind it.
fn all(tx: &Tx<'_>, bot: &BotId) -> Sql<Vec<FolderNotice>> {
    let read = |r: &Row<'_>| {
        Ok(FolderNotice {
            notice_id: FolderNoticeId(r.get("notice_id")?),
            client_id: ClientId(r.get("client_id")?),
            device_name: fits(Text::new(r.get::<_, String>("device_name")?))?,
            folder_name: FolderName(r.get("folder_name")?),
            at: Timestamp(r.get("at")?),
            waiting: 0,
        })
    };
    let mut notices: Vec<_> = tx
        .sql
        .prepare("SELECT * FROM notices WHERE bot_id = ?1 ORDER BY ord")?
        .query_map([&bot.0], read)?
        .collect::<Sql<_>>()?;
    for (waiting, notice) in (0..).zip(notices.iter_mut().rev()) {
        notice.waiting = waiting;
    }
    Ok(notices)
}

/// The notice a client is shown: the oldest.
pub(crate) fn shown(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<FolderNotice>> {
    Ok(all(tx, bot)?.into_iter().next())
}

/// Whether the space ever had the bot, as far as it still knows: one the store has nothing else of is known by
/// its notices.
fn is_known(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    let had = "SELECT EXISTS (SELECT 1 FROM bots WHERE bot_id = ?1)";
    let had: bool = tx.sql.query_row(had, [&bot.0], |r| r.get(0))?;
    Ok(had || count(tx, bot)? > 0)
}

pub(crate) fn read(tx: &Tx<'_>, read: &ReadFolderNotices) -> Sql<Reply> {
    if !is_known(tx, &read.bot_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    Ok(Reply::FolderNoticesRead(FolderNoticesRead {
        bot_id: read.bot_id.clone(),
        notices: fits(List::new(all(tx, &read.bot_id)?))?,
    }))
}

/// Dismisses each notice that is the one shown of its bot. All of the command holds, or none of it.
/// Says how many went.
pub(crate) fn dismiss(
    tx: &mut Tx<'_>,
    client: &ClientId,
    seen: &NoticeBots,
) -> Sql<Result<usize, CommandRejection>> {
    let bots: BTreeSet<_> = seen.notices.iter().map(|s| &s.bot_id).collect();
    if seen.notices.is_empty() || bots.len() < seen.notices.len() {
        return Ok(Err(CommandRejection::Invalid));
    }
    let mut go = vec![];
    for SeenNotice { bot_id, notice_id } in seen.notices.iter() {
        if !is_known(tx, bot_id)? {
            return Ok(Err(CommandRejection::NotFound));
        }
        // Any other was dismissed already, or waits where the owner did not see it.
        let shown = shown(tx, bot_id)?.filter(|shown| shown.notice_id == *notice_id);
        go.extend(shown.map(|shown| (bot_id, shown)));
    }
    if go.iter().any(|(_, shown)| shown.client_id == *client) {
        return Ok(Err(CommandRejection::Invalid));
    }
    for (bot, shown) in &go {
        let gone = "DELETE FROM notices WHERE notice_id = ?1";
        tx.sql.execute(gone, [&shown.notice_id.0])?;
        if let Some(bot) = tx.bot(bot)? {
            tx.emit(Event::BotChanged(BotChanged { bot }))?;
        } else if let Some(bot) = removed::removed(tx, bot)? {
            tx.emit(Event::BotRemoved(BotRemoved { bot }))?;
        }
    }
    Ok(Ok(go.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Seed;
    use crate::clock::Clock;
    use crate::store::Store;

    /// No command of the service moves a bot yet, so the bound is asked for here.
    #[test]
    fn a_bot_with_as_many_notices_as_it_may_have_takes_no_other() {
        let lab = tempfile::tempdir().expect("a scratch folder");
        let path = lab.path().join("store/central.db");
        let mut store = Store::open(&path, Clock::system()).expect("a store");
        let space = Text::new("Casa").expect("short");
        let machine = Text::new("torre").expect("short");
        store.seed(&Seed::empty(space, machine)).expect("seeded");
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(&mut store, &facts, false).expect("begun");
        let client = ClientId("client_1".into());
        let bot = |id: &str| BotId(id.into());
        let put = |id: &str, folder: &str| {
            let folder = FolderName(folder.into());
            leave(&tx, &bot(id), (&client, "phone"), &folder).expect("asked")
        };
        for n in 0..FOLDER_NOTICES_MAX {
            assert_eq!(put("one", &n.to_string()), Ok(()));
        }
        assert_eq!(put("one", "last"), Err(Full));
        let notices = all(&tx, &bot("one")).expect("read");
        assert_eq!(notices.len(), 20);
        assert_eq!(
            (&notices[0].folder_name.0[..], notices[0].waiting),
            ("0", 19)
        );
        // Another bot has a count of its own.
        assert_eq!(put("two", "a"), Ok(()));
    }
}
