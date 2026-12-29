//! The files that bots show in their messages: which there are, how the bytes of each come, and where they go.
//! [The crate's docs](crate#the-files-a-bot-shows) say the rules.

use crate::commands::rejected;
use crate::core::{Job, Lane, Shared};
use crate::engine::{Engine, Shown};
use crate::limits::{Limits, Timing};
use crate::picture;
use crate::space::{Tx, fits, json, new_id, parse, word};
use client_contract::bounds::FILE_BYTES_MAX;
use client_contract::*;
use rusqlite::{OptionalExtension, Row, params};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};

type Sql<T> = rusqlite::Result<T>;

/// How many files lose their bytes, or go, at once. The rest follows.
const PIECE: i64 = 16;

/// One the engine is to get.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Coming {
    pub ord: i64,
    pub file: Shown,
}

/// How many stand in a message.
pub(crate) fn count(tx: &Tx<'_>, message: i64) -> Sql<usize> {
    let count = "SELECT count(*) FROM files WHERE message_ord = ?1";
    tx.sql
        .query_row(count, [message], |r| r.get::<_, i64>(0))
        .map(|count| count.unsigned_abs() as usize)
}

/// Puts a file in a message, in the unit of work that wrote its words there.
pub(crate) fn put(
    tx: &mut Tx<'_>,
    message: i64,
    (at, length): (usize, usize),
    source: &str,
) -> Sql<()> {
    tx.sql.execute(
        "INSERT INTO files (file_id, message_ord, at, length, source, since, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'coming')",
        params![
            new_id("file"),
            message,
            at as i64,
            length as i64,
            source,
            tx.age
        ],
    )?;
    tx.fetch = true;
    changed(tx, message)
}

fn file(r: &Row<'_>) -> Sql<MessageFile> {
    let picture: Option<String> = r.get("picture")?;
    let missing: Option<String> = r.get("missing")?;
    Ok(MessageFile {
        file_id: FileId(r.get("file_id")?),
        at: r.get("at")?,
        length: r.get("length")?,
        state: match r.get::<_, String>("state")?.as_str() {
            "coming" => FileState::Coming,
            "ready" => FileState::Ready,
            _ => FileState::Missing,
        },
        picture: picture.map(|picture| parse(&picture)).transpose()?,
        missing: missing.map(|why| crate::space::named(&why)).transpose()?,
    })
}

fn of<const MOST: usize>(tx: &Tx<'_>, message: i64) -> Sql<List<MessageFile, MOST>> {
    let files = tx
        .sql
        .prepare("SELECT * FROM files WHERE message_ord = ?1 ORDER BY ord")?
        .query_map([message], file)?
        .collect::<Sql<Vec<_>>>()?;
    fits(List::new(files))
}

/// Tells every client of the files of a message.
fn changed(tx: &mut Tx<'_>, message: i64) -> Sql<()> {
    let files = of(tx, message)?;
    let (message_id, channel_id) = tx.sql.query_row(
        "SELECT message_id, channel_id FROM messages WHERE ord = ?1",
        [message],
        |r| Ok((MessageId(r.get(0)?), ChannelId(r.get(1)?))),
    )?;
    tx.emit(Event::MessageFilesChanged(MessageFilesChanged {
        message_id,
        channel_id,
        files,
    }))
    .map(drop)
}

pub(crate) fn read(tx: &Tx<'_>, read: &ReadMessageFiles) -> Sql<Reply> {
    let ReadMessageFiles {
        channel_id,
        message_id,
    } = read;
    let message = match tx.has_channel(channel_id)? {
        true => tx.place(channel_id, message_id)?,
        false => None,
    };
    let Some(message) = message else {
        return Ok(rejected(CommandRejection::NotFound));
    };
    Ok(Reply::MessageFilesRead(MessageFilesRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        channel_id: channel_id.clone(),
        message_id: message_id.clone(),
        files: of(tx, message)?,
    }))
}

/// The bytes of a file that is ready, in a channel that is still there.
pub(crate) fn bytes(sql: &rusqlite::Connection, file: &FileId) -> Sql<Option<Vec<u8>>> {
    sql.query_row(
        "SELECT bytes FROM files JOIN file_bytes USING (ord) JOIN messages ON messages.ord = message_ord
           JOIN channels USING (channel_id)
         WHERE file_id = ?1 AND files.state = 'ready' AND NOT gone",
        [&file.0],
        |r| r.get(0),
    )
    .optional()
}

/// The first one that did not come, but for these.
pub(crate) fn next(sql: &rusqlite::Connection, but: &[i64]) -> Sql<Option<Coming>> {
    sql.query_row(
        "SELECT files.ord, bot_id, channel_id, source FROM files JOIN messages ON messages.ord = message_ord
         WHERE files.state = 'coming' AND files.ord NOT IN (SELECT value FROM json_each(?1))
         ORDER BY files.ord LIMIT 1",
        [json(&but)?],
        |r| {
            Ok(Coming {
                ord: r.get(0)?,
                file: Shown {
                    bot: BotId(r.get(1)?),
                    channel: ChannelId(r.get(2)?),
                    source: r.get(3)?,
                },
            })
        },
    )
    .optional()
}

/// Writes what came of one, and says so. One that waits no more, as when its bot was removed, stays as it is.
pub(crate) fn came(
    tx: &mut Tx<'_>,
    limits: &Limits,
    ord: i64,
    came: Result<(Picture, Vec<u8>), FileMissing>,
) -> Sql<()> {
    let waits = "SELECT message_ord FROM files WHERE ord = ?1 AND state = 'coming'";
    let message = tx.sql.query_row(waits, [ord], |r| r.get(0)).optional()?;
    let Some(message) = message else {
        return Ok(());
    };
    let held = crate::uploads::HELD;
    let held: i64 = tx.sql.query_row(held, [], |r| r.get(0))?;
    let has_room =
        |size: usize| !tx.full && held.unsigned_abs() + size as u64 <= limits.files_bytes;
    let came = match came {
        Ok((_, bytes)) if !has_room(bytes.len()) => Err(FileMissing::NoRoom),
        came => came,
    };
    match came {
        Ok((picture, bytes)) => {
            tx.sql.execute(
                "INSERT INTO file_bytes (ord, size, bytes) VALUES (?1, ?2, ?3)",
                params![ord, bytes.len() as i64, bytes],
            )?;
            tx.sql.execute(
                "UPDATE files SET state = 'ready', source = NULL, picture = ?2 WHERE ord = ?1",
                params![ord, json(&picture)?],
            )?;
        }
        Err(why) => {
            tx.sql.execute(
                "UPDATE files SET state = 'missing', source = NULL, missing = ?2 WHERE ord = ?1",
                params![ord, word(&why)?],
            )?;
        }
    }
    changed(tx, message)
}

/// The files that a bot showed go with it. No event says so of each: a
/// client that holds a page of its conversation hears it when it asks for one of them, which is not there.
pub(crate) fn leave_with(tx: &Tx<'_>, bot: &BotId, own: &str) -> Sql<()> {
    tx.sql
        .execute(
            "UPDATE files SET state = 'missing', source = NULL, picture = NULL, missing = ?2
             WHERE state <> 'missing' AND message_ord IN (SELECT ord FROM messages WHERE bot_id = ?1 OR channel_id = ?3)",
            params![bot.0, word(&FileMissing::Removed)?,own],
        )
        .map(drop)
}

/// Files whose bytes nobody can ask for any more.
const LEFT: &str = "SELECT ord FROM file_bytes JOIN files USING (ord) WHERE state = 'missing'";

/// Whether [`sweep`] has something to do.
pub(crate) fn is_due(
    sql: &rusqlite::Connection,
    age: i64,
    limits: &Limits,
    timing: &Timing,
) -> Sql<bool> {
    let due = format!(
        "SELECT EXISTS (SELECT 1 FROM uploads WHERE since <= ?2) OR EXISTS ({LEFT}) OR EXISTS (SELECT 1 FROM files WHERE state = 'coming' AND since <= ?1)"
    );
    sql.query_row(
        &due,
        [over(age, timing), crate::uploads::over(age, limits)],
        |r| r.get(0),
    )
}

/// What came by then and did not come is not asked for again.
fn over(age: i64, timing: &Timing) -> i64 {
    let within = i64::try_from(timing.file_comes_within.as_millis()).unwrap_or(i64::MAX);
    age.saturating_sub(within)
}

/// Gives up what did not come in time, and lets the next bytes go that nobody can ask for.
pub(crate) fn sweep(tx: &mut Tx<'_>, limits: &Limits, timing: &Timing) -> Sql<()> {
    tx.sql.execute(
        "DELETE FROM uploads WHERE since<=?1",
        [crate::uploads::over(tx.age, limits)],
    )?;
    let late = tx
        .sql
        .prepare("SELECT ord FROM files WHERE state = 'coming' AND since <= ?1 ORDER BY ord")?
        .query_map([over(tx.age, timing)], |r| r.get(0))?
        .collect::<Sql<Vec<i64>>>()?;
    for ord in late {
        came(tx, limits, ord, Err(FileMissing::Unavailable))?;
    }
    let piece = format!("DELETE FROM file_bytes WHERE ord IN ({LEFT} LIMIT ?1)");
    tx.sql.execute(&piece, [PIECE]).map(drop)
}

/// Deletes the next files of a removed channel. Whether there may be more: its messages wait for that, because each
/// takes its files along, and many large ones at once would hold everybody up.
pub(crate) fn sweep_channel(tx: &Tx<'_>, channel: &str) -> Sql<bool> {
    let piece = "DELETE FROM files WHERE ord IN
       (SELECT files.ord FROM files JOIN messages ON messages.ord = message_ord WHERE channel_id = ?1 LIMIT ?2)";
    Ok(tx.sql.execute(piece, params![channel, PIECE])? == PIECE as usize)
}

/// How long one that the engine could not get now waits, and since when.
struct Rest {
    until: Instant,
    wait: Duration,
}

/// Gets the files that the bots show, a few at once, until the service stops. What it did not get when it stopped is
/// still in the store, and is asked for again.
pub(crate) async fn fetch<E: Engine>(shared: Arc<Shared>, engine: Arc<E>) {
    let mut at_work = JoinSet::new();
    let mut busy = Vec::<i64>::new();
    let mut rests = BTreeMap::<i64, Rest>::new();
    loop {
        let now = Instant::now();
        let (mut next, mut unread) = (None, false);
        if busy.len() < shared.limits.files_at_once {
            let resting = rests.iter().filter(|(_, rest)| rest.until > now);
            let but = resting.map(|(ord, _)| *ord).chain(busy.iter().copied());
            let (answer, found) = oneshot::channel();
            let job = Job::NextFile(but.collect(), answer);
            if shared.queue.push(Lane::Files, job).is_err() {
                return;
            }
            match found.await {
                Ok(found) => next = found,
                // The store could not be read. There may be a file, and no one will say so.
                Err(_) => unread = true,
            }
        }
        if let Some(Coming { ord, file }) = next {
            busy.push(ord);
            let (shared, engine) = (shared.clone(), engine.clone());
            at_work.spawn(async move { (ord, get(&shared, &*engine, ord, file).await) });
            continue;
        }
        let first = rests.values().map(|rest| rest.until).filter(|at| *at > now);
        let first = first.chain(unread.then(|| now + shared.timing.tick)).min();
        // With nothing to wait for but the next file, nothing wakes it.
        let wakes = async {
            match first {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            Some(ended) = at_work.join_next() => {
                let Ok((ord, is_done)) = ended else { return };
                busy.retain(|other| *other != ord);
                if is_done {
                    rests.remove(&ord);
                } else {
                    let retry = shared.timing.retry;
                    let wait = rests.get(&ord).map_or(retry, |rest| (rest.wait * 2).min(retry * 64));
                    rests.insert(ord, Rest { until: Instant::now() + wait, wait });
                }
            }
            () = shared.files.notified() => {}
            () = wakes => {
                // One that was given up meanwhile is not asked for, and would stay here for good.
                rests.retain(|_, rest| rest.until + shared.timing.file_comes_within > now);
            }
        }
    }
}

/// Whether what came of it is written.
async fn get<E: Engine>(shared: &Shared, engine: &E, ord: i64, file: Shown) -> bool {
    let Ok(Ok(got)) = timeout(shared.timing.file, engine.fetch(file)).await else {
        return false;
    };
    let came = got.and_then(|bytes| match bytes.len() > FILE_BYTES_MAX {
        true => Err(FileMissing::TooLarge),
        false => picture::read(&bytes).map(|picture| (picture, bytes)),
    });
    let (answer, written) = oneshot::channel();
    let job = Job::FileCame(ord, Box::new(came), answer);
    shared.queue.push(Lane::Files, job).is_ok() && written.await.is_ok()
}
