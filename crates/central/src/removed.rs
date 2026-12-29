//! The bots the owner removed: what stays of each to be read. Its rows stay in `bots`, `app_bots` and
//! `channels`, and `bots.removed_at` says that it is no longer of a space: `removed_bots` is a view of that.

use crate::commands::rejected;
use crate::computer::BotAt;
use crate::files;
use crate::notices;
use crate::space::{Tx, fits, parse};
use client_contract::bounds::{
    PAGE_REMOVED_BOTS_MAX, REMOVED_BOT_NOTICES_PAGE_MAX, REMOVED_BOTS_PAGE_MAX,
};
use client_contract::*;
use rusqlite::{OptionalExtension, params};
use std::collections::BTreeSet;

type Sql<T> = rusqlite::Result<T>;

/// The place of a removed bot among them, or `None` for any other.
fn place(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<i64>> {
    let ord = "SELECT ord FROM removed_bots WHERE bot_id = ?1";
    tx.sql.query_row(ord, [&bot.0], |r| r.get(0)).optional()
}

pub(crate) fn is_removed(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    Ok(place(tx, bot)?.is_some())
}

/// Writes that the bot is no longer of its space, and takes it out of the channels it shared, which it gives.
/// The next event has to be the one that tells of it, because its place among the removed is that one's `seq`.
pub(crate) fn leave_space(tx: &Tx<'_>, bot: &BotId) -> Sql<Vec<ChannelId>> {
    let mut shared = tx.channels_of(bot)?;
    // Its own conversation has no name, and nobody else in it.
    let own: String = tx.sql.query_row(
        "SELECT channel_id FROM channels JOIN channel_bots USING (channel_id)
          WHERE bot_id = ?1 AND name IS NULL ORDER BY channels.ord LIMIT 1",
        [&bot.0],
        |r| r.get(0),
    )?;
    shared.retain(|channel| channel.0 != own);
    tx.sql.execute(
        "DELETE FROM channel_bots WHERE bot_id = ?1 AND channel_id <> ?2",
        [&bot.0, &own],
    )?;
    tx.sql.execute(
        "UPDATE bots SET removed_seq = ?2, removed_at = ?3 WHERE bot_id = ?1",
        params![bot.0, tx.position()? + 1, tx.now.timestamp().0],
    )?;
    files::leave_with(tx, bot, &own)?;
    Ok(shared)
}

fn face(tx: &Tx<'_>, bot: &BotId) -> Sql<BotFace> {
    tx.sql.query_row(
        "SELECT name, job, look FROM bots WHERE bot_id = ?1",
        [&bot.0],
        |r| {
            let job = r.get::<_, Option<String>>(1)?;
            Ok(BotFace {
                bot_id: bot.clone(),
                name: fits(Text::new(r.get::<_, String>(0)?))?,
                job: job.map(|job| fits(Text::new(job))).transpose()?,
                look: parse(&r.get::<_, String>(2)?)?,
            })
        },
    )
}

pub(crate) fn removed(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<RemovedBot>> {
    let row = tx
        .sql
        .query_row(
            "SELECT channel_id, space_id, removed_at FROM removed_bots WHERE bot_id = ?1",
            [&bot.0],
            |r| {
                Ok((
                    ChannelId(r.get(0)?),
                    SpaceId(r.get(1)?),
                    Timestamp(r.get(2)?),
                ))
            },
        )
        .optional()?;
    let Some((channel_id, space_id, removed_at)) = row else {
        return Ok(None);
    };
    let BotFace {
        bot_id,
        name,
        job,
        look,
    } = face(tx, bot)?;
    Ok(Some(RemovedBot {
        bot_id,
        name,
        job,
        look,
        space_id,
        last_message: tx.newest(&channel_id)?,
        channel_id,
        removed_at,
        folder_notice: notices::shown(tx, bot)?,
    }))
}

/// The last `most` that `wanted` picks of those removed before the one at `before`, the one removed first
/// first, and whether there are more.
fn last(
    tx: &Tx<'_>,
    before: Option<i64>,
    most: usize,
    wanted: &str,
) -> Sql<(Vec<(i64, BotId)>, bool)> {
    let mut bots = tx
        .sql
        .prepare(&format!(
            "SELECT ord, bot_id FROM removed_bots WHERE ord < ?1 AND {wanted}
             ORDER BY ord DESC LIMIT ?2"
        ))?
        .query_map(params![before.unwrap_or(i64::MAX), most as i64 + 1], |r| {
            Ok((r.get(0)?, BotId(r.get(1)?)))
        })?
        .collect::<Sql<Vec<_>>>()?;
    let older = bots.len() > most;
    bots.truncate(most);
    bots.reverse();
    Ok((bots, older))
}

/// The removed bots just before the one at `before`, or the last ones, with whether there are more.
fn page<const MOST: usize>(
    tx: &Tx<'_>,
    before: Option<i64>,
) -> Sql<(List<RemovedBot, MOST>, bool)> {
    let (bots, older) = last(tx, before, MOST, "TRUE")?;
    let bots = bots
        .iter()
        .filter_map(|(_, bot)| removed(tx, bot).transpose())
        .collect::<Sql<Vec<_>>>()?;
    Ok((fits(List::new(bots))?, older))
}

/// The notices of the bots removed before the one at `before`, or of the last ones: the one that is shown of
/// each. With whether there are more.
fn notices_page<const MOST: usize>(
    tx: &Tx<'_>,
    before: Option<i64>,
) -> Sql<(List<RemovedBotNotice, MOST>, bool)> {
    let (bots, older) = last(tx, before, MOST, "bot_id IN (SELECT bot_id FROM notices)")?;
    let mut found = vec![];
    for (_, bot) in bots {
        if let Some(notice) = notices::shown(tx, &bot)? {
            let bot = face(tx, &bot)?;
            found.push(RemovedBotNotice { bot, notice });
        }
    }
    Ok((fits(List::new(found))?, older))
}

/// What the state says of the removed bots.
pub(crate) fn in_state(tx: &Tx<'_>, state: StateRead) -> Sql<StateRead> {
    let (bots, older) = page(tx, None)?;
    let first = bots.first().map(|bot: &RemovedBot| place(tx, &bot.bot_id));
    let (notices, older_notices) = match first.transpose()?.flatten() {
        Some(first) => notices_page(tx, Some(first))?,
        None => Default::default(),
    };
    Ok(StateRead {
        removed_bots: Some(bots),
        older_removed_bots: Some(older),
        removed_bot_notices: Some(notices),
        older_removed_bot_notices: Some(older_notices),
        ..state
    })
}

/// Where a page starts, or the refusal of a bot that was not removed.
fn cursor(tx: &Tx<'_>, before: Option<&BotId>) -> Sql<Result<Option<i64>, Reply>> {
    let Some(before) = before else {
        return Ok(Ok(None));
    };
    Ok(match place(tx, before)? {
        None => Err(rejected(CommandRejection::NotFound)),
        found => Ok(found),
    })
}

pub(crate) fn read(tx: &Tx<'_>, read: &ReadRemovedBots) -> Sql<Reply> {
    if !tx.facts.abilities.contains(&Ability::RemoveBots) {
        return Ok(rejected(CommandRejection::NotOffered));
    }
    let before = match cursor(tx, read.before.as_ref())? {
        Ok(before) => before,
        Err(refused) => return Ok(refused),
    };
    let (removed_bots, has_older) = page::<REMOVED_BOTS_PAGE_MAX>(tx, before)?;
    Ok(Reply::RemovedBotsRead(RemovedBotsRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        removed_bots,
        has_older,
    }))
}

pub(crate) fn read_notices(tx: &Tx<'_>, read: &ReadRemovedBotNotices) -> Sql<Reply> {
    let before = match cursor(tx, read.before.as_ref())? {
        Ok(before) => before,
        Err(refused) => return Ok(refused),
    };
    let (notices, has_older) = notices_page::<REMOVED_BOT_NOTICES_PAGE_MAX>(tx, before)?;
    Ok(Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        notices,
        has_older,
    }))
}

/// The removed bots among the authors of a page, whose items are taken from the newest on. A page has items of
/// no more of them than it can name, so it ends before one too many.
#[derive(Default)]
pub(crate) struct Faces {
    known: BTreeSet<BotId>,
    faces: Vec<BotFace>,
}

impl Faces {
    /// Whether an item of this author fits the page.
    pub fn take(&mut self, tx: &Tx<'_>, author: Option<&BotId>) -> Sql<bool> {
        let Some(bot) = author.filter(|bot| !self.known.contains(bot)) else {
            return Ok(true);
        };
        if is_removed(tx, bot)? {
            if self.faces.len() >= PAGE_REMOVED_BOTS_MAX {
                return Ok(false);
            }
            self.faces.push(face(tx, bot)?);
        }
        self.known.insert(bot.clone());
        Ok(true)
    }

    pub fn list(self) -> Sql<Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>> {
        if self.faces.is_empty() {
            return Ok(None);
        }
        fits(List::new(self.faces)).map(Some)
    }
}

/// The computer has nothing of the bot any more.
pub(crate) fn let_go(tx: &Tx<'_>, bot: &BotId) -> Sql<()> {
    let gone = "UPDATE app_bots SET let_go = TRUE WHERE bot_id = ?1";
    tx.sql.execute(gone, [&bot.0]).map(drop)
}

/// The removed bots of which the computer may still have something.
pub(crate) fn held(tx: &Tx<'_>) -> Sql<Vec<BotAt>> {
    tx.sql
        .prepare(
            "SELECT bot_id, generation FROM removed_bots JOIN app_bots USING (bot_id)
             WHERE NOT let_go ORDER BY removed_bots.ord",
        )?
        .query_map([], |r| {
            Ok(BotAt {
                bot: BotId(r.get(0)?),
                generation: r.get::<_, i64>(1)?.unsigned_abs(),
            })
        })?
        .collect()
}
