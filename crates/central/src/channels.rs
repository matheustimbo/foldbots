//! The channels the owner makes: what each command does to one, who leaves it, and what a bot hears there. The
//! crate's docs say the rules.

use crate::changing::end_requests;
use crate::commands::{accepted, rejected};
use crate::core::News;
use crate::engine::{Body, Said, Seat, Shared};
use crate::files;
use crate::making;
use crate::names;
use crate::reports;
use crate::routines;
use crate::space::{OF_CHANNEL, Tx, json, new_id, parse};
use crate::spaces;
use crate::tasks;
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// The most characters of what others said that one message brings to a bot. Two messages of the longest.
const HEARD_MAX: usize = 2 * bounds::MESSAGE_TEXT_MAX;

/// How many messages, and how many requests, of a removed channel are deleted at once.
const PIECE: i64 = 500;

/// A channel the owner made. `None` when it is not there, and a name of `None` for a bot's own conversation.
fn named(tx: &Tx<'_>, channel: &ChannelId) -> Sql<Option<(Option<String>, SpaceId)>> {
    let held = "SELECT name, space_id FROM live_channels WHERE channel_id = ?1";
    let read = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, SpaceId(r.get(1)?)));
    tx.sql.query_row(held, [&channel.0], read).optional()
}

/// Whether another channel of the space than `but` has the name, whatever its capitals, accents, and extra
/// spaces.
fn has_name(tx: &Tx<'_>, space: &SpaceId, name: &str, but: Option<&ChannelId>) -> Sql<bool> {
    let key = names::key(name);
    let others = tx
        .sql
        .prepare(
            "SELECT name FROM live_channels
             WHERE space_id = ?1 AND name IS NOT NULL AND channel_id IS NOT ?2",
        )?
        .query_map(params![space.0, but.map(|but| &but.0)], |r| r.get(0))?
        .collect::<Sql<Vec<String>>>()?;
    Ok(others.iter().any(|other| names::key(other) == key))
}

/// Why these are not the bots of a channel of this space.
fn wrong_with(tx: &Tx<'_>, space: &SpaceId, bots: &[BotId]) -> Sql<Option<CommandRejection>> {
    let twice = (1..)
        .zip(bots)
        .any(|(next, bot)| bots[next..].contains(bot));
    if bots.len() < 2 || twice {
        return Ok(Some(CommandRejection::Invalid));
    }
    let mut elsewhere = false;
    for bot in bots {
        match tx.bot(bot)? {
            None => return Ok(Some(CommandRejection::NotFound)),
            Some(bot) => elsewhere |= bot.space_id.as_ref() != Some(space),
        }
    }
    Ok(elsewhere.then_some(CommandRejection::Invalid))
}

pub(crate) fn make(tx: &mut Tx<'_>, make: &MakeChannel) -> Sql<Reply> {
    let MakeChannel {
        space_id,
        name,
        bot_ids,
    } = make;
    if is_blank(name) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if !spaces::exists(tx, space_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    if let Some(why) = wrong_with(tx, space_id, bot_ids)? {
        return Ok(rejected(why));
    }
    if has_name(tx, space_id, name, None)? {
        return Ok(rejected(CommandRejection::NameTaken));
    }
    if making::channels_are_full(tx)? {
        return Ok(rejected(CommandRejection::TooMany));
    }
    let channel = ChannelId(new_id("ch"));
    tx.sql.execute(
        "INSERT INTO channels (channel_id, name, space_id) VALUES (?1, ?2, ?3)",
        [&channel.0, name.as_str(), &space_id.0],
    )?;
    seat(tx, &channel, bot_ids)?;
    changed(tx, &channel)?;
    for bot in bot_ids.iter() {
        moved(tx, bot)?;
    }
    Ok(Reply::ChannelMade(ChannelMade {
        channel_id: channel,
    }))
}

pub(crate) fn edit(tx: &mut Tx<'_>, edit: &EditChannel) -> Sql<Reply> {
    let EditChannel {
        channel_id: channel,
        name,
        bot_ids,
    } = edit;
    let Some((own_name, space)) = named(tx, channel)? else {
        return Ok(rejected(CommandRejection::NotFound));
    };
    let nothing = name.is_none() && bot_ids.is_none();
    if own_name.is_none() || nothing || name.as_ref().is_some_and(|name| is_blank(name)) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if let Some(bots) = bot_ids
        && let Some(why) = wrong_with(tx, &space, bots)?
    {
        return Ok(rejected(why));
    }
    let new_name = name.as_ref().map(Text::as_str);
    let new_name = new_name.filter(|name| Some(*name) != own_name.as_deref());
    if let Some(name) = new_name {
        if has_name(tx, &space, name, Some(channel))? {
            return Ok(rejected(CommandRejection::NameTaken));
        }
        let set = "UPDATE channels SET name = ?2 WHERE channel_id = ?1";
        tx.sql.execute(set, [&channel.0, name])?;
    }
    let before = tx.bots_of(channel)?;
    let after = bot_ids.as_ref().map_or(&before[..], |bots| bots);
    if new_name.is_none() && *after == before {
        return Ok(accepted(false));
    }
    let left: Vec<_> = before.iter().filter(|bot| !after.contains(bot)).collect();
    let came: Vec<_> = after.iter().filter(|bot| !before.contains(bot)).collect();
    for bot in &left {
        leave(tx, bot, channel)?;
        routines::lose(tx, channel, Some(bot), &PauseReason::BotLeftChannel)?;
    }
    if *after != before {
        seat(tx, channel, after)?;
    }
    changed(tx, channel)?;
    for bot in left.into_iter().chain(came) {
        moved(tx, bot)?;
    }
    Ok(accepted(false))
}

/// Takes a channel out of the app, with everything that goes on there. **This is the moment it happened.** What
/// was said there is deleted after it: see [`sweep`].
pub(crate) fn remove(tx: &mut Tx<'_>, remove: &RemoveChannel) -> Sql<Reply> {
    let channel = &remove.channel_id;
    match named(tx, channel)? {
        None => return Ok(rejected(CommandRejection::NotFound)),
        Some((None, _)) => return Ok(rejected(CommandRejection::Invalid)),
        Some(_) => {}
    }
    let bots = tx.bots_of(channel)?;
    for bot in &bots {
        leave(tx, bot, channel)?;
    }
    routines::lose(tx, channel, None, &PauseReason::ChannelRemoved)?;
    let gone = "UPDATE channels SET gone = TRUE WHERE channel_id = ?1";
    tx.sql.execute(gone, [&channel.0])?;
    tx.emit(Event::ChannelRemoved(ChannelRemoved {
        channel_id: channel.clone(),
    }))?;
    for bot in &bots {
        moved(tx, bot)?;
    }
    Ok(accepted(false))
}

/// Tells every client how the channel is now.
fn changed(tx: &mut Tx<'_>, channel: &ChannelId) -> Sql<()> {
    let channel = tx.channel(channel)?;
    tx.emit(Event::ChannelChanged(ChannelChanged { channel }))
        .map(drop)
}

/// Keeps the channels the service says a bot is in as they are.
fn moved(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    let channels = tx.channels_of(bot)?;
    tx.news.push(News::Moves(bot.clone(), channels));
    Ok(())
}

/// Seats these bots in the channel, in this order. One that was there goes on from what it heard, and one that
/// comes hears nothing of what was said before.
fn seat(tx: &Tx<'_>, channel: &ChannelId, bots: &[BotId]) -> Sql<()> {
    let sat = tx
        .sql
        .prepare("DELETE FROM channel_bots WHERE channel_id = ?1 RETURNING bot_id, came, heard")?
        .query_map([&channel.0], |r| {
            Ok((BotId(r.get(0)?), r.get(1)?, r.get(2)?))
        })?
        .collect::<Sql<Vec<(BotId, i64, i64)>>>()?;
    let newest = "SELECT coalesce(max(ord), 0) FROM messages WHERE channel_id = ?1";
    let newest: i64 = tx.sql.query_row(newest, [&channel.0], |r| r.get(0))?;
    let now = tx.position()?;
    for (ord, bot) in (0_i64..).zip(bots) {
        let held = sat.iter().find(|(sat, ..)| sat == bot);
        let (came, heard) = held.map_or((newest, now), |(_, came, heard)| (*came, *heard));
        tx.sql.execute(
            "INSERT INTO channel_bots (channel_id, ord, bot_id, came, heard)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![channel.0, ord, bot.0, came, heard],
        )?;
    }
    Ok(())
}

/// The bot starts over in every channel it is in: it hears nothing of what was said there until now. Gives the
/// channels, and those it left without its engine having been told.
pub(crate) fn start_over(tx: &Tx<'_>, bot: &BotId) -> Sql<(Vec<Seat>, Vec<ChannelId>)> {
    let now = "UPDATE channel_bots SET came =
                 (SELECT coalesce(max(ord), 0) FROM messages
                  WHERE messages.channel_id = channel_bots.channel_id)
               WHERE bot_id = ?1";
    tx.sql.execute(now, [&bot.0])?;
    // What waits for it was written before too, and stays without what the others had said.
    let waiting = "UPDATE deliveries SET body = json_set(body,
                     '$.Message.shared.others', json('[]'), '$.Message.shared.cut', json('false'))
                   WHERE bot_id = ?1 AND json_type(body, '$.Message.shared') = 'object'";
    tx.sql.execute(waiting, [&bot.0])?;
    let left = "DELETE FROM deliveries WHERE bot_id = ?1 AND json_type(body, '$.Left') IS NOT NULL
                RETURNING json_extract(body, '$.Left.channel')";
    let left = tx
        .sql
        .prepare(left)?
        .query_map([&bot.0], |r| Ok(ChannelId(r.get(0)?)))?
        .collect::<Sql<_>>()?;
    let seats = "SELECT channel_id, name FROM channels JOIN channel_bots USING (channel_id)
                 WHERE bot_id = ?1 ORDER BY channels.ord";
    let read = |r: &rusqlite::Row<'_>| {
        Ok(Seat {
            channel: ChannelId(r.get(0)?),
            name: r.get(1)?,
        })
    };
    let mut seats = tx.sql.prepare(seats)?;
    let seats = seats.query_map([&bot.0], read)?.collect::<Sql<_>>()?;
    Ok((seats, left))
}

/// Takes a bot out of a channel: what it asked and wrote there ends, and what waited for it there is dropped.
/// Its task there is cancelled. The word that it left is a delivery, so no kill keeps it from the engine.
fn leave(tx: &mut Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<()> {
    tasks::leave(tx, bot, Some(channel))?;
    end_requests(tx, bot, Some(channel))?;
    reports::stop_writing(tx, bot, Some(channel))?;
    let waiting = format!(
        "DELETE FROM deliveries WHERE bot_id = ?1
           AND coalesce({OF_CHANNEL}, json_extract(body, '$.Left.channel')) = ?2"
    );
    tx.sql.execute(&waiting, [&bot.0, &channel.0])?;
    let seat = "DELETE FROM channel_bots WHERE channel_id = ?1 AND bot_id = ?2";
    tx.sql.execute(seat, [&channel.0, &bot.0])?;
    drop_from_moves(tx, bot, channel)?;
    let channel = channel.clone();
    tx.deliver(bot, &Body::Left { channel })
}

/// Has the bot take nothing along from a channel it left, when the word that it went to another folder still
/// waits. What it did there in the old one ends all the same.
fn drop_from_moves(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<()> {
    let waiting = "SELECT id, body FROM deliveries
                   WHERE bot_id = ?1 AND json_type(body, '$.Moved') IS NOT NULL";
    let waiting = tx
        .sql
        .prepare(waiting)?
        .query_map([&bot.0], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Sql<Vec<(i64, String)>>>()?;
    for (id, body) in waiting {
        let Body::Moved(mut moved) = parse(&body)? else {
            continue;
        };
        let seats = moved.channels.len();
        moved.channels.retain(|seat| seat.channel != *channel);
        if moved.channels.len() < seats {
            moved.left.push(channel.clone());
            let set = "UPDATE deliveries SET body = ?2 WHERE id = ?1";
            tx.sql
                .execute(set, params![id, json(&Body::Moved(moved))?])?;
        }
    }
    Ok(())
}

/// What a message in this channel brings a bot of what was said there to others: all that ended since its last
/// message there, and began since it came. `None` in the bot's own conversation.
pub(crate) fn hears(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<Option<Shared>> {
    let (name, came, heard): (Option<String>, i64, i64) = tx.sql.query_row(
        "SELECT name, came, heard FROM channels JOIN channel_bots USING (channel_id)
         WHERE channel_id = ?1 AND bot_id = ?2",
        [&channel.0, &bot.0],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let Some(name) = name else { return Ok(None) };
    let mut said = tx.sql.prepare(
        "SELECT bots.name, text FROM messages LEFT JOIN bots USING (bot_id)
         WHERE channel_id = ?1 AND ended_seq > ?2 AND messages.ord > ?3 AND bot_id IS NOT ?4
         ORDER BY messages.ord DESC",
    )?;
    let mut said = said.query(params![channel.0, heard, came, bot.0])?;
    let (mut others, mut room, mut cut) = (Vec::new(), HEARD_MAX, false);
    while let Some(row) = said.next()? {
        let (by, text): (_, String) = (row.get(0)?, row.get(1)?);
        if is_blank(&text) {
            continue;
        }
        let long = text.chars().count();
        if room == 0 {
            cut = true;
            break;
        }
        cut = long > room;
        let text = text.chars().skip(long.saturating_sub(room)).collect();
        room -= long.min(room);
        others.push(Said { by, text });
        if cut {
            break;
        }
    }
    others.reverse();
    Ok(Some(Shared { name, others, cut }))
}

/// The bot was handed all there is up to this event.
pub(crate) fn heard(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId, seq: i64) -> Sql<()> {
    let heard = "UPDATE channel_bots SET heard = ?3 WHERE channel_id = ?1 AND bot_id = ?2";
    let row = params![channel.0, bot.0, seq];
    tx.sql.execute(heard, row).map(drop)
}

/// Whether something of a removed channel is still to be deleted.
pub(crate) fn is_due(sql: &rusqlite::Connection) -> Sql<bool> {
    let due = "SELECT EXISTS (SELECT 1 FROM channels WHERE gone)";
    sql.query_row(due, [], |r| r.get(0))
}

/// Deletes the next piece of a removed channel, and in the end the channel. A kill only delays the rest.
pub(crate) fn sweep(tx: &Tx<'_>) -> Sql<()> {
    let gone = "SELECT channel_id FROM channels WHERE gone ORDER BY ord LIMIT 1";
    let gone: Option<String> = tx.sql.query_row(gone, [], |r| r.get(0)).optional()?;
    let Some(gone) = gone else { return Ok(()) };
    if files::sweep_channel(tx, &gone)? {
        return Ok(());
    }
    for of_messages in ["writings", "tasks"] {
        let piece = format!(
            "DELETE FROM {of_messages} WHERE message_ord IN
               (SELECT ord FROM messages WHERE channel_id = ?1 ORDER BY ord LIMIT ?2)"
        );
        tx.sql.execute(&piece, params![gone, PIECE])?;
    }
    let mut left = false;
    for table in ["messages", "requests"] {
        let piece = format!(
            "DELETE FROM {table} WHERE ord IN
               (SELECT ord FROM {table} WHERE channel_id = ?1 ORDER BY ord LIMIT ?2)"
        );
        left |= tx.sql.execute(&piece, params![gone, PIECE])? == PIECE as usize;
    }
    if !left {
        let channel = "DELETE FROM channels WHERE channel_id = ?1";
        tx.sql.execute(channel, [&gone])?;
    }
    Ok(())
}
