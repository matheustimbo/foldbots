//! What each report of an engine does to the space.

use crate::admit::{Admitted, admit};
use crate::changing::is_paused;
use crate::commands::end_request;
use crate::engine::{Asked, Denial, Ended, Key, RawText, Refused, Report, Written};
use crate::files;
use crate::limits::{Limits, Timing};
use crate::removed;
use crate::space::{Tx, digest, json, named, new_id, parse, signed, summary};
use crate::tasks;
use client_contract::bounds::{MESSAGE_FILES_MAX, MESSAGE_TEXT_MAX, OPEN_REQUESTS_MAX};
use client_contract::*;
use rusqlite::{Connection, OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// Takes one report. What it changed stays even when it is refused: a piece that cannot be shown
/// fails its message.
pub(crate) fn take(
    tx: &mut Tx<'_>,
    (limits, timing): (&Limits, &Timing),
    bot: &BotId,
    report: &Report,
) -> Sql<Result<(), Refused>> {
    // One that was queued before the bot was removed.
    if removed::is_removed(tx, bot)? {
        return Ok(Err(Refused::Unknown));
    }
    match report {
        Report::Wrote {
            channel,
            message,
            offset,
            text,
        } => wrote(tx, limits, bot, (channel, message), *offset, (text, None)),
        Report::Shows {
            channel,
            message,
            offset,
            words,
            source,
        } => {
            let file = (words, Some(source.as_str()));
            wrote(tx, limits, bot, (channel, message), *offset, file)
        }
        Report::Finished { message } => end_writing(tx, bot, message, None),
        Report::Failed { message } => end_writing(tx, bot, message, Some(FailureReason::Stopped)),
        Report::Asked(asked) => ask(tx, limits, bot, asked),
        Report::RequestEnded { request, how } => request_ended(tx, bot, request, how),
        Report::Activity(BotActivity::Unknown(_)) => Ok(Err(Refused::Invalid)),
        Report::Activity(activity) => set_activity(tx, bot, activity).map(Ok),
        Report::Began { turn, at } => tasks::began(tx, bot, turn, *at),
        Report::Steps {
            turn,
            at,
            title,
            steps,
        } => tasks::gave_steps(tx, bot, turn, *at, title, steps),
        Report::Ended { turn, at, how } => tasks::ended(tx, timing, bot, turn, *at, *how),
    }
}

fn in_channel(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<bool> {
    tx.sql.query_row(
        "SELECT EXISTS (SELECT 1 FROM channel_bots WHERE channel_id = ?1 AND bot_id = ?2)",
        [&channel.0, &bot.0],
        |r| r.get(0),
    )
}

/// What a bot writes under one key.
struct Writing {
    /// The message being written, or the last one.
    ord: i64,
    /// Code points in the messages before it.
    before: u64,
    parts: usize,
    open: bool,
}

fn writing(tx: &Tx<'_>, bot: &BotId, key: &Key) -> Sql<Option<Writing>> {
    tx.sql
        .query_row(
            "SELECT message_ord, before, parts, touched IS NOT NULL
             FROM writings WHERE bot_id = ?1 AND key = ?2",
            [&bot.0, key.as_str()],
            |r| {
                Ok(Writing {
                    ord: r.get(0)?,
                    before: r.get::<_, i64>(1)?.unsigned_abs(),
                    parts: r.get::<_, i64>(2)?.unsigned_abs() as usize,
                    open: r.get(3)?,
                })
            },
        )
        .optional()
}

/// Where the message of a key stands. A text longer than one message holds is several in the store,
/// all but the last one whole, so the last one says how the text ended.
pub(crate) fn written(sql: &Connection, bot: &BotId, key: &Key) -> Sql<Written> {
    let held = sql
        .query_row(
            "SELECT before, length, state, failure
             FROM writings JOIN messages ON ord = message_ord WHERE writings.bot_id = ?1 AND key = ?2",
            [&bot.0, key.as_str()],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?.unsigned_abs(),
                    r.get::<_, i64>(1)?.unsigned_abs(),
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    Ok(match held {
        None => Written::NotHeld,
        Some((whole, length, state, failure)) => match named(&state)? {
            MessageState::Writing => Written::Writing {
                have: whole + length,
            },
            MessageState::Complete => Written::Finished,
            _ => Written::Failed {
                reason: failure.map(|reason| named(&reason)).transpose()?,
                whole,
            },
        },
    })
}

/// The keys of the bot's requests in this channel that did not end, the oldest first.
pub(crate) fn open_requests(sql: &Connection, bot: &BotId, channel: &ChannelId) -> Sql<Vec<Key>> {
    let mut open = sql.prepare(
        "SELECT key FROM requests WHERE bot_id = ?1 AND channel_id = ?2 AND resolution IS NULL
         ORDER BY opened_seq",
    )?;
    let keys = open.query_map([&bot.0, &channel.0], |r| r.get::<_, String>(0))?;
    // Each was a key when the store took it.
    keys.filter_map(|key| key.map(|key| Key::parse(&key).ok()).transpose())
        .collect()
}

fn wrote(
    tx: &mut Tx<'_>,
    limits: &Limits,
    bot: &BotId,
    (channel, key): (&ChannelId, &Key),
    offset: u64,
    // With what the engine finds the file by that these words stand for.
    (raw, file): (&RawText, Option<&str>),
) -> Sql<Result<(), Refused>> {
    let mut held = writing(tx, bot, key)?;
    let (mut length, home) = match &held {
        Some(w) if !w.open => return Ok(Err(Refused::Ended)),
        Some(w) => {
            let (length, home): (u32, String) = tx.sql.query_row(
                "SELECT length, channel_id FROM messages WHERE ord = ?1",
                [w.ord],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            (length as usize, ChannelId(home))
        }
        None => (0, channel.clone()),
    };
    if home != *channel || (held.is_none() && !in_channel(tx, bot, channel)?) {
        return Ok(Err(Refused::Unknown));
    }
    let Some(text) = raw.text().filter(|t| t.len() <= limits.piece_bytes) else {
        if held.is_some() {
            end_writing(tx, bot, key, Some(FailureReason::Unreadable))?.ok();
        }
        return Ok(Err(Refused::Unshowable));
    };
    let have = held.as_ref().map_or(0, |w| w.before) + length as u64;
    let Some(known) = have.checked_sub(offset) else {
        return Ok(Err(Refused::Gap { have }));
    };
    // What the service holds already is skipped.
    let start = text
        .char_indices()
        .nth(usize::try_from(known).unwrap_or(usize::MAX))
        .map_or(text.len(), |(at, _)| at);
    let mut rest = &text[start..];
    // Words of which the service holds some already came with their file.
    let file = file.filter(|_| start == 0);
    if !rest.is_empty() && tx.full {
        if held.is_some() {
            end_writing(tx, bot, key, Some(FailureReason::SpaceFull))?.ok();
        }
        return Ok(Err(Refused::Full));
    }
    while !rest.is_empty() {
        // A file and its words are in one message, which holds a few of them.
        let full = match (&held, file) {
            (Some(w), Some(_)) => {
                length + rest.chars().count() > MESSAGE_TEXT_MAX
                    || files::count(tx, w.ord)? >= MESSAGE_FILES_MAX
            }
            _ => length == MESSAGE_TEXT_MAX,
        };
        if held.is_none() {
            let open: i64 = tx.sql.query_row(
                "SELECT count(*) FROM writings WHERE bot_id = ?1 AND touched IS NOT NULL",
                [&bot.0],
                |r| r.get(0),
            )?;
            if open >= limits.messages_writing as i64 {
                return Ok(Err(Refused::TooMany));
            }
        }
        if held
            .as_ref()
            .is_some_and(|w| full && w.parts >= limits.message_parts)
        {
            end_writing(tx, bot, key, Some(FailureReason::TooLong))?.ok();
            return Ok(Err(Refused::Unshowable));
        }
        let room = if full {
            MESSAGE_TEXT_MAX
        } else {
            MESSAGE_TEXT_MAX - length
        };
        let cut = rest
            .char_indices()
            .nth(room)
            .map_or(rest.len(), |(at, _)| at);
        let (piece, later) = rest.split_at(cut);
        rest = later;
        let count = piece.chars().count();
        let body = crate::space::fits(Text::new(piece))?;
        match &mut held {
            Some(w) if !full => {
                append(tx, w.ord, channel, length, body)?;
                length += count;
            }
            _ => {
                // The first message, or the next one of a text longer than one holds.
                let (before, parts) = match &held {
                    Some(w) => {
                        tx.end_message(w.ord, None)?;
                        (w.before + length as u64, w.parts + 1)
                    }
                    None => (0, 1),
                };
                let ord = start_message(tx, bot, channel, body, count)?;
                tx.sql.execute(
                    "INSERT INTO writings (bot_id, key, message_ord, before, parts, touched)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT DO UPDATE SET
                       message_ord = excluded.message_ord,
                       before = excluded.before,
                       parts = excluded.parts",
                    params![
                        bot.0,
                        key.as_str(),
                        ord,
                        signed(before),
                        parts as i64,
                        tx.age
                    ],
                )?;
                held = Some(Writing {
                    ord,
                    before,
                    parts,
                    open: true,
                });
                length = count;
            }
        }
        if let Some((source, held)) = file.zip(held.as_ref()) {
            files::put(tx, held.ord, (length - count, count), source)?;
        }
    }
    if held.is_some() {
        tx.sql.execute(
            "UPDATE writings SET touched = ?3 WHERE bot_id = ?1 AND key = ?2",
            params![bot.0, key.as_str(), tx.age],
        )?;
    }
    Ok(Ok(()))
}

fn append(
    tx: &mut Tx<'_>,
    ord: i64,
    channel: &ChannelId,
    length: usize,
    text: Text<MESSAGE_TEXT_MAX>,
) -> Sql<()> {
    let id: String = tx.sql.query_row(
        "UPDATE messages SET text = text || ?2, length = length + ?3 WHERE ord = ?1
         RETURNING message_id",
        params![ord, text.as_str(), text.chars().count() as i64],
        |r| r.get(0),
    )?;
    tx.emit(Event::MessageAppended(MessageAppended {
        message_id: MessageId(id),
        channel_id: channel.clone(),
        // At most `MESSAGE_TEXT_MAX`.
        offset: length as u32,
        text,
    }))
    .map(drop)
}

fn start_message(
    tx: &mut Tx<'_>,
    bot: &BotId,
    channel: &ChannelId,
    text: Text<MESSAGE_TEXT_MAX>,
    length: usize,
) -> Sql<i64> {
    let message = Message {
        message_id: MessageId(new_id("msg")),
        channel_id: channel.clone(),
        author: Author::Bot(BotAuthor {
            bot_id: bot.clone(),
        }),
        sent_at: tx.now.timestamp(),
        text,
        attachments: List::default(),
        reply_to: None,
        command_id: None,
        state: MessageState::Writing,
        failure: None,
        routine: None,
        file_count: None,
    };
    tx.sql.execute(
        "INSERT INTO messages (message_id, channel_id, bot_id, sent_at, text, length, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'writing')",
        params![
            message.message_id.0,
            channel.0,
            bot.0,
            message.sent_at.0,
            message.text.as_str(),
            length as i64
        ],
    )?;
    let ord = tx.sql.last_insert_rowid();
    tx.emit(Event::MessageCreated(MessageCreated { message }))?;
    Ok(ord)
}

fn end_writing(
    tx: &mut Tx<'_>,
    bot: &BotId,
    key: &Key,
    failure: Option<FailureReason>,
) -> Sql<Result<(), Refused>> {
    let ord = match writing(tx, bot, key)? {
        None => return Ok(Err(Refused::Unknown)),
        Some(w) if !w.open => return Ok(Err(Refused::Ended)),
        Some(w) => w.ord,
    };
    tx.sql.execute(
        "UPDATE writings SET touched = NULL WHERE bot_id = ?1 AND key = ?2",
        [&bot.0, key.as_str()],
    )?;
    tx.end_message(ord, failure)?;
    Ok(Ok(()))
}

/// Fails every message the bot is writing, in one channel or in all: it stops now.
pub(crate) fn stop_writing(tx: &mut Tx<'_>, bot: &BotId, only: Option<&ChannelId>) -> Sql<()> {
    let open: Vec<String> = tx
        .sql
        .prepare(
            "SELECT key FROM writings JOIN messages ON ord = message_ord
             WHERE writings.bot_id = ?1 AND (?2 IS NULL OR channel_id = ?2) AND touched IS NOT NULL
             ORDER BY message_ord",
        )?
        .query_map(params![bot.0, only.map(|only| &only.0)], |r| r.get(0))?
        .collect::<Sql<_>>()?;
    for key in open {
        end_writing(tx, bot, &named(&key)?, Some(FailureReason::Stopped))?.ok();
    }
    Ok(())
}

/// Fails every message whose last piece came before `limit`, by the space's age, or every one
/// being written when there is no limit: the service started, and no one writes them now.
pub(crate) fn fail_silent(tx: &mut Tx<'_>, limit: Option<i64>) -> Sql<()> {
    let silent: Vec<(String, String)> = tx
        .sql
        .prepare("SELECT bot_id, key FROM writings WHERE touched <= ?1 ORDER BY message_ord")?
        .query_map([limit.unwrap_or(i64::MAX)], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Sql<_>>()?;
    let why = match limit {
        Some(_) => FailureReason::Silent,
        None => FailureReason::ServiceRestarted,
    };
    for (bot, key) in silent {
        end_writing(tx, &BotId(bot), &named(&key)?, Some(why.clone()))?.ok();
    }
    Ok(())
}

/// What the bot's engine said last that it does.
pub(crate) fn activity(tx: &Tx<'_>, bot: &BotId) -> Sql<BotActivity> {
    let held = "SELECT activity FROM bots WHERE bot_id = ?1";
    let held: String = tx.sql.query_row(held, [&bot.0], |r| r.get(0))?;
    parse(&held)
}

pub(crate) fn set_activity(tx: &mut Tx<'_>, bot: &BotId, activity: &BotActivity) -> Sql<()> {
    let changed = tx.sql.execute(
        "UPDATE bots SET activity = ?2 WHERE bot_id = ?1 AND activity <> ?2",
        [&bot.0, &json(activity)?],
    )?;
    // The clients see one the owner paused as paused, whatever its engine says.
    if changed > 0 && !is_paused(tx, bot)? {
        tx.emit(Event::BotActivityChanged(BotActivityChanged {
            bot_id: bot.clone(),
            activity: activity.clone(),
        }))?;
    }
    // What waited for it to be done in one channel goes to it now, and not only at the next try.
    let rests = matches!(
        activity,
        BotActivity::Idle | BotActivity::Done | BotActivity::Error
    );
    if changed > 0 && rests {
        let waits = "SELECT EXISTS (SELECT 1 FROM deliveries WHERE bot_id = ?1)";
        if tx.sql.query_row(waits, [&bot.0], |r| r.get(0))? {
            tx.wake.insert(bot.clone());
        }
    }
    Ok(())
}

fn ask(tx: &mut Tx<'_>, limits: &Limits, bot: &BotId, asked: &Asked) -> Sql<Result<(), Refused>> {
    if !in_channel(tx, bot, &asked.channel)? {
        return Ok(Err(Refused::Unknown));
    }
    let Admitted {
        title,
        summary: line,
        reason,
        detail,
        approvals,
        refusals,
        recommended,
    } = match admit(asked) {
        Ok(admitted) => admitted,
        Err(denial) => return Ok(Err(Refused::Denied(denial))),
    };
    // Without the recommendation, which changes nothing that is asked or answered.
    let content = json(&(
        &asked.channel.0,
        &line,
        &reason,
        &detail,
        &approvals,
        &refusals,
    ))?;
    let content = digest(content.as_bytes());
    let before: Option<([u8; 32], bool)> = tx
        .sql
        .query_row(
            "SELECT digest, resolution IS NOT NULL FROM requests WHERE bot_id = ?1 AND key = ?2",
            [&bot.0, asked.request.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match before {
        Some((digest, _)) if digest != content => {
            return Ok(Err(Refused::Denied(Denial::KeyReused)));
        }
        Some((_, true)) => {
            let on_its_way: bool = tx.sql.query_row(
                "SELECT EXISTS (SELECT 1 FROM deliveries
                 WHERE bot_id = ?1 AND json_extract(body, '$.Answer.request') = ?2)",
                [&bot.0, asked.request.as_str()],
                |r| r.get(0),
            )?;
            return Ok(Err(if on_its_way {
                Refused::Answered
            } else {
                Refused::Ended
            }));
        }
        Some((_, false)) => return Ok(Ok(())),
        None => {}
    }
    let open = |bot: Option<&str>| {
        tx.sql.query_row(
            "SELECT count(*) FROM requests
             WHERE resolution IS NULL AND (?1 IS NULL OR bot_id = ?1)",
            [bot],
            |r| r.get::<_, i64>(0),
        )
    };
    if open(None)? >= OPEN_REQUESTS_MAX as i64 || open(Some(&bot.0))? >= limits.requests_open as i64
    {
        return Ok(Err(Refused::Denied(Denial::TooManyOpen)));
    }
    if tx.full {
        return Ok(Err(Refused::Full));
    }
    if is_paused(tx, bot)? {
        // It ends now. A request that nobody answers may be opened again once it is resumed.
        return Ok(Err(Refused::Unavailable));
    }
    use crate::space::fits;
    let request = BotRequest {
        request_id: BotRequestId(new_id("req")),
        bot_id: bot.clone(),
        channel_id: asked.channel.clone(),
        opened_at: tx.now.timestamp(),
        machine: fits(Text::new(tx.facts.machine.as_str()))?,
        title: fits(Text::new(title))?,
        summary: line,
        reason,
        detail,
        approvals: fits(List::new(approvals))?,
        refusals: fits(List::new(refusals))?,
        recommended,
    };
    let short = summary(&request, tx.newest_place(&request.channel_id)?);
    let shown = json(&short)?;
    let seq = tx.emit(Event::BotRequestOpened(BotRequestOpened { request: short }))?;
    tx.sql.execute(
        "INSERT INTO requests
           (request_id, bot_id, key, channel_id, opened_seq, digest, request, summary)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            request.request_id.0,
            bot.0,
            asked.request.as_str(),
            asked.channel.0,
            signed(seq),
            content,
            json(&request)?,
            shown
        ],
    )?;
    tasks::settle(tx, bot, Some(&asked.channel))?;
    Ok(Ok(()))
}

fn request_ended(tx: &mut Tx<'_>, bot: &BotId, key: &Key, how: &Ended) -> Sql<Result<(), Refused>> {
    let resolution = match how {
        Ended::Answered(RequestAnswer::Unknown(_)) => return Ok(Err(Refused::Invalid)),
        Ended::Answered(answer) => Resolution::Engine(EngineAnswer {
            answer: answer.clone(),
        }),
        Ended::Expired => Resolution::Expired,
        Ended::Withdrawn => Resolution::Withdrawn,
        Ended::TaskCancelled => Resolution::TaskCancelled,
    };
    let held: Option<(String, String, bool)> = tx
        .sql
        .query_row(
            "SELECT request_id, channel_id, resolution IS NOT NULL
             FROM requests WHERE bot_id = ?1 AND key = ?2",
            [&bot.0, key.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match held {
        None => Ok(Err(Refused::Unknown)),
        Some((_, _, true)) => Ok(Err(Refused::Ended)),
        Some((id, channel, false)) => {
            end_request(tx, &BotRequestId(id), &ChannelId(channel), resolution)?;
            Ok(Ok(()))
        }
    }
}
