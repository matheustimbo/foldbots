//! The space in the store: what every change goes through, and the reads of a client.
//!
//! A [`Tx`] is one unit of work: one SQLite transaction, the time it runs at, and the events it
//! caused. The caller commits it, and only then lets an event or a reply out.

use crate::clock::{Moment, Now};
use crate::core::News;
use crate::errands::Errand;
use crate::files;
use crate::links::Links;
use crate::making;
use crate::notices;
use crate::origin::Address;
use crate::removed::{self, Faces};
use crate::roll::{Credentials, Roll};
use crate::spaces;
use crate::store::{Store, StoreError};
use crate::updates::{self, Watch};
use client_contract::bounds::{
    BOTS_MAX, CHANNEL_BOTS_MAX, CHANNELS_MAX, ENDED_REQUESTS_MAX, PAGE_MAX, PREVIEW_MAX,
};
use client_contract::*;
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::types::Type;
use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::sync::Arc;

type Sql<T> = rusqlite::Result<T>;

/// The events the log keeps. Nothing the contract says needs an old one: a client that comes
/// back reads the state.
pub(crate) const EVENTS_KEPT: i64 = 10_000;

/// The channel a delivery is for, read out of its body. None for what is for the bot as a whole.
pub(crate) const OF_CHANNEL: &str =
    "coalesce(json_extract(body, '$.Message.channel'), json_extract(body, '$.Answer.channel'),
       json_extract(body, '$.GoOn.channel'), json_extract(body, '$.Stop.channel'))";

/// What never changes while the store is open.
pub(crate) struct Facts {
    pub owner: PersonId,
    pub machine: String,
    pub secret: Vec<u8>,
    /// The parts of contract version 5 that work in this run. What the updater adds is not among them: it
    /// comes and goes while the service runs.
    pub abilities: Vec<Ability>,
    /// What is known of the updater. None for a service that has none. Only a commit changes it.
    pub updater: Option<Watch>,
    /// The engine tells of turns, so the service keeps [tasks](crate::tasks).
    pub tasks: bool,
    /// The service keeps [routines](crate::routines), which it does only with tasks.
    pub routines: bool,
    /// The space's age from which an engine has said what became of the turns while nobody heard it.
    pub heard: i64,
    /// The computer is within reach.
    pub near: bool,
    /// Where another device opens a link.
    pub address: Option<Address>,
    /// What the door knows of the devices and links. It changes, and only a commit changes it.
    pub roll: Arc<Roll>,
    /// The space's age when it was opened, and the steady clock's reading then.
    opened: (i64, i64),
}

impl Facts {
    /// How long the space has been served, in milliseconds, over every run of the service. It
    /// never goes back but for what a crash did not record, and never jumps: what is measured by
    /// it may last longer than it should by the wall clock, never less.
    pub fn age(&self, store: &Store) -> i64 {
        let (age, reading) = self.opened;
        age.saturating_add(store.clock.steady().saturating_sub(reading).max(0))
    }
}

/// One unit of work on the space.
pub(crate) struct Tx<'a> {
    pub sql: Transaction<'a>,
    pub facts: &'a Facts,
    pub now: Now,
    /// The space's [age](Facts::age).
    pub age: i64,
    /// The steady clock's reading.
    steady: i64,
    /// The events caused so far, in order.
    pub events: Vec<EventEnvelope>,
    /// The bots that have a new delivery waiting.
    pub wake: BTreeSet<BotId>,
    /// Whether the clients know the space as full.
    pub full: bool,
    /// The links, when this unit of work read or changed them: see [`Tx::links`].
    links: Option<Links>,
    /// Every credential, when one changed.
    pub credentials: Option<Credentials>,
    /// What to ask the computer once this is on the disk.
    pub errands: Vec<Errand>,
    /// What the engine is to hear of the bots.
    pub news: Vec<News>,
    /// What is known of the updater, when this unit of work changed it: see [`Tx::watch`].
    watch: Option<Watch>,
    /// A bot showed a file, which is to be fetched.
    pub fetch: bool,
}

/// What a commit lets out.
#[derive(Default)]
pub(crate) struct Done {
    pub events: Vec<EventEnvelope>,
    pub wake: BTreeSet<BotId>,
    pub full: bool,
    pub links: Option<Links>,
    pub credentials: Option<Credentials>,
    pub errands: Vec<Errand>,
    pub news: Vec<News>,
    pub watch: Option<Watch>,
    pub fetch: bool,
}

/// The part of the space's bound that must be free again before a full space has room: 1/64 of
/// it, 64 MiB of the 4 GiB it has by default. The store frees and fills pages all the time on its
/// own, as the event log lets its oldest go and deliveries leave, so without a margin the space
/// would be full and have room by turns, at each message. One report or message writes a few MiB
/// at the very most: a request of 2 MiB, or a piece of text of 256 KiB and its events. So the
/// margin is more than a dozen of the largest writes, and still a small part of the space.
const ROOM: u64 = 64;

/// Whether the store holds as many bytes as it may, or, when it did, too many still. SQLite keeps
/// these counts in the file's header, so asking costs the same however much is stored. Pages that
/// are free again do not count: the store fills them first.
pub(crate) fn is_full(sql: &rusqlite::Connection, most: u64, was: bool) -> Sql<bool> {
    let count = |name| -> Sql<i64> { sql.pragma_query_value(None, name, |r| r.get(0)) };
    let pages = count("page_count")? - count("freelist_count")?;
    let held = pages.unsigned_abs() * count("page_size")?.unsigned_abs();
    Ok(held >= if was { most - most / ROOM } else { most })
}

impl<'a> Tx<'a> {
    pub fn begin(store: &'a mut Store, facts: &'a Facts, full: bool) -> Sql<Self> {
        let (Moment { wall: now, steady }, age) = (store.clock.moment(), facts.age(store));
        Ok(Self {
            sql: store.begin()?,
            facts,
            now,
            age,
            steady,
            events: Vec::new(),
            wake: BTreeSet::new(),
            full,
            links: None,
            credentials: None,
            errands: Vec::new(),
            news: Vec::new(),
            watch: None,
            fetch: false,
        })
    }

    pub fn commit(self) -> Sql<Done> {
        self.sql.commit()?;
        Ok(Done {
            events: self.events,
            wake: self.wake,
            full: self.full,
            links: self.links,
            credentials: self.credentials,
            errands: self.errands,
            news: self.news,
            watch: self.watch,
            fetch: self.fetch,
        })
    }

    pub fn moment(&self) -> Moment {
        Moment {
            wall: self.now,
            steady: self.steady,
        }
    }

    /// The links, as this unit of work has them so far.
    pub fn links(&mut self) -> &mut Links {
        let roll = &self.facts.roll;
        self.links.get_or_insert_with(|| roll.links())
    }

    /// What is known of the updater, as this unit of work has it so far. None for a service without one.
    pub fn watch(&self) -> Option<&Watch> {
        self.watch.as_ref().or(self.facts.updater.as_ref())
    }

    pub fn watch_mut(&mut self) -> Option<&mut Watch> {
        if self.watch.is_none() {
            self.watch.clone_from(&self.facts.updater);
        }
        self.watch.as_mut()
    }

    /// Records an event under the next `seq`.
    pub fn emit(&mut self, event: Event) -> Sql<u64> {
        let seq: i64 = self.sql.query_row(
            "UPDATE space SET seq = seq + 1, age = ?1 RETURNING seq",
            [self.age],
            |r| r.get(0),
        )?;
        let at = self.now.timestamp();
        self.sql.execute(
            "INSERT INTO events (seq, at, event) VALUES (?1, ?2, ?3)",
            params![seq, at.0, json(&event)?],
        )?;
        self.sql
            .execute("DELETE FROM events WHERE seq <= ?1", [seq - EVENTS_KEPT])?;
        let seq = seq.unsigned_abs();
        self.events.push(EventEnvelope {
            seq: Uint64(seq),
            at,
            event,
        });
        Ok(seq)
    }

    pub fn deliver(&mut self, bot: &BotId, body: &crate::engine::Body) -> Sql<()> {
        self.sql.execute(
            "INSERT INTO deliveries (bot_id, body) VALUES (?1, ?2)",
            params![bot.0, json(body)?],
        )?;
        self.wake.insert(bot.clone());
        Ok(())
    }

    /// Records the space's age, for the next run.
    pub fn grow(&self) -> Sql<()> {
        self.sql
            .execute("UPDATE space SET age = ?1", [self.age])
            .map(drop)
    }

    /// Tells the clients that the space filled up, or has room again, when that is news. From
    /// then on `full` says so to every report and every message too: what the clients were told
    /// and what the service takes never differ.
    pub fn tell_full(&mut self, most: u64) -> Sql<()> {
        let full = is_full(&self.sql, most, self.full)?;
        if full != self.full {
            self.full = full;
            self.emit(Event::SpaceFullChanged(SpaceFullChanged { full }))?;
        }
        Ok(())
    }

    /// The last `seq` given.
    pub fn position(&self) -> Sql<i64> {
        self.sql
            .query_row("SELECT seq FROM space", [], |r| r.get(0))
    }

    /// Whether the channel is one of the space, where the owner writes.
    pub fn is_open(&self, channel: &ChannelId) -> Sql<bool> {
        self.sql.query_row(
            "SELECT EXISTS (SELECT 1 FROM live_channels WHERE channel_id = ?1)",
            [&channel.0],
            |r| r.get(0),
        )
    }

    /// Whether there is something to read there: in a channel of the space, or in the conversation of a bot
    /// that was removed.
    pub fn has_channel(&self, channel: &ChannelId) -> Sql<bool> {
        self.sql.query_row(
            "SELECT EXISTS (SELECT 1 FROM channels WHERE channel_id = ?1 AND NOT gone)",
            [&channel.0],
            |r| r.get(0),
        )
    }

    /// A message's place in its channel, when the channel holds it.
    pub fn place(&self, channel: &ChannelId, message: &MessageId) -> Sql<Option<i64>> {
        self.sql
            .query_row(
                "SELECT ord FROM messages WHERE message_id = ?1 AND channel_id = ?2",
                [&message.0, &channel.0],
                |r| r.get(0),
            )
            .optional()
    }

    /// A request's place among those of its channel, when the channel has it.
    pub fn request_place(&self, channel: &ChannelId, request: &BotRequestId) -> Sql<Option<i64>> {
        self.sql
            .query_row(
                "SELECT ord FROM requests WHERE request_id = ?1 AND channel_id = ?2",
                [&request.0, &channel.0],
                |r| r.get(0),
            )
            .optional()
    }

    /// Ends a message a bot was writing, tells the home screen, and counts it as unread unless
    /// the owner's marker is past it. It is whole, or it failed for a reason.
    pub fn end_message(&mut self, ord: i64, failure: Option<FailureReason>) -> Sql<()> {
        let (message_id, channel_id, length) = self.sql.query_row(
            "SELECT message_id, channel_id, length FROM messages WHERE ord = ?1",
            [ord],
            |r| {
                Ok((
                    MessageId(r.get(0)?),
                    ChannelId(r.get(1)?),
                    r.get::<_, u32>(2)?,
                ))
            },
        )?;
        let (state, reason) = match &failure {
            None => ("complete", None),
            Some(reason) => ("failed", Some(word(reason)?)),
        };
        let ended = match failure {
            None => Event::MessageFinished(MessageFinished {
                message_id,
                channel_id: channel_id.clone(),
                length,
            }),
            reason => Event::MessageFailed(MessageFailed {
                message_id,
                channel_id: channel_id.clone(),
                length,
                reason,
            }),
        };
        let seq = self.emit(ended)?;
        self.sql.execute(
            "UPDATE messages SET state = ?2, failure = ?3, ended_seq = ?4 WHERE ord = ?1",
            params![ord, state, reason, signed(seq)],
        )?;
        self.preview_changed(&channel_id, ord)?;
        let counted = self.sql.execute(
            "UPDATE channels SET unread = min(unread + 1, 4294967295)
             WHERE channel_id = ?1 AND read_ord < ?2",
            params![channel_id.0, ord],
        )?;
        if counted > 0 {
            self.unread_changed(&channel_id)?;
        }
        Ok(())
    }

    /// Says that the message at `ord` is now the channel's newest one that is not being written,
    /// when it is.
    pub fn preview_changed(&mut self, channel: &ChannelId, ord: i64) -> Sql<()> {
        match self.newest_whole(channel)? {
            Some((newest, preview)) if newest == ord => self
                .emit(Event::ChannelPreviewChanged(ChannelPreviewChanged {
                    channel_id: channel.clone(),
                    preview,
                }))
                .map(drop),
            _ => Ok(()),
        }
    }

    pub fn unread_changed(&mut self, channel: &ChannelId) -> Sql<()> {
        let (unread, read_up_to) = self.sql.query_row(
            "SELECT unread, (SELECT message_id FROM messages WHERE ord = read_ord)
             FROM channels WHERE channel_id = ?1",
            [&channel.0],
            |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.map(MessageId))),
        )?;
        self.emit(Event::UnreadChanged(UnreadChanged {
            channel_id: channel.clone(),
            unread,
            read_up_to,
        }))
        .map(drop)
    }

    /// The newest message that is not being written.
    pub fn newest(&self, channel: &ChannelId) -> Sql<Option<MessagePreview>> {
        Ok(self.newest_whole(channel)?.map(|(_, preview)| preview))
    }

    fn newest_whole(&self, channel: &ChannelId) -> Sql<Option<(i64, MessagePreview)>> {
        self.sql
            .query_row(
                "SELECT * FROM messages WHERE channel_id = ?1 AND state <> 'writing'
                 ORDER BY ord DESC LIMIT 1",
                [&channel.0],
                |r| {
                    let message = self.message(r)?;
                    let start: String = message.text.chars().take(PREVIEW_MAX).collect();
                    Ok((
                        r.get("ord")?,
                        MessagePreview {
                            message_id: message.message_id,
                            author: message.author,
                            sent_at: message.sent_at,
                            text: fits(Text::new(start))?,
                        },
                    ))
                },
            )
            .optional()
    }

    pub fn message(&self, r: &Row<'_>) -> Sql<Message> {
        let routine: Option<String> = r.get("routine")?;
        let routine: Option<(RoutineId, RoutineMark)> =
            routine.map(|routine| parse(&routine)).transpose()?;
        let (routine_id, routine) = routine.unzip();
        let author = match (r.get::<_, Option<String>>("bot_id")?, routine_id) {
            (Some(bot_id), _) => Author::Bot(BotAuthor {
                bot_id: BotId(bot_id),
            }),
            (None, Some(routine_id)) => Author::Routine(RoutineAuthor { routine_id }),
            (None, None) => Author::Person(PersonAuthor {
                person_id: self.facts.owner.clone(),
            }),
        };
        let files = files::count(self, r.get("ord")?)?;
        Ok(Message {
            file_count: (files > 0).then_some(files as u32),
            message_id: MessageId(r.get("message_id")?),
            channel_id: ChannelId(r.get("channel_id")?),
            author,
            sent_at: Timestamp(r.get("sent_at")?),
            text: fits(Text::new(r.get::<_, String>("text")?))?,
            attachments: List::default(),
            reply_to: None,
            command_id: r.get::<_, Option<String>>("command_id")?.map(CommandId),
            state: match r.get::<_, String>("state")?.as_str() {
                "writing" => MessageState::Writing,
                "complete" => MessageState::Complete,
                _ => MessageState::Failed,
            },
            routine,
            failure: r
                .get::<_, Option<String>>("failure")?
                .map(|reason| named(&reason))
                .transpose()?,
        })
    }

    /// A bot of the space. One that was removed is none.
    pub fn bot(&self, bot: &BotId) -> Sql<Option<Bot>> {
        let held = self
            .sql
            .query_row(
                "SELECT * FROM live_bots WHERE bot_id = ?1",
                [&bot.0],
                read_bot,
            )
            .optional()?;
        let Some(held) = held else {
            return Ok(None);
        };
        Ok(Some(Bot {
            made_in_file: Some(!making::is_app_bot(self, bot)?),
            folder_notice: notices::shown(self, bot)?,
            ..held
        }))
    }

    /// Every bot of the owner that was not removed, in the order they came.
    pub fn bot_ids(&self) -> Sql<Vec<BotId>> {
        self.sql
            .prepare("SELECT bot_id FROM live_bots ORDER BY ord")?
            .query_map([], |r| Ok(BotId(r.get(0)?)))?
            .collect()
    }

    /// The channels a bot is in, in the order they came.
    pub fn channels_of(&self, bot: &BotId) -> Sql<Vec<ChannelId>> {
        self.sql
            .prepare(
                "SELECT channel_id FROM channels JOIN channel_bots USING (channel_id)
                 WHERE bot_id = ?1 ORDER BY channels.ord",
            )?
            .query_map([&bot.0], |r| Ok(ChannelId(r.get(0)?)))?
            .collect()
    }

    // ---------- the reads ----------

    pub fn state(&self) -> Sql<StateRead> {
        let (position, away) = self.sql.query_row("SELECT seq, away FROM space", [], |r| {
            let away: Option<String> = r.get(1)?;
            Ok((
                r.get::<_, i64>(0)?.unsigned_abs(),
                away.map(|a| parse(&a)).transpose()?,
            ))
        })?;
        let spaces = spaces::all(self)?;
        let first = spaces.first().ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let bots = self
            .bot_ids()?
            .iter()
            .filter_map(|bot| self.bot(bot).transpose())
            .collect::<Sql<Vec<_>>>()?;
        let ids: Vec<ChannelId> = self
            .sql
            .prepare("SELECT channel_id FROM live_channels ORDER BY ord")?
            .query_map([], |r| Ok(ChannelId(r.get(0)?)))?
            .collect::<Sql<_>>()?;
        let channels = ids
            .iter()
            .map(|id| self.channel(id))
            .collect::<Sql<Vec<_>>>()?;
        let requests: Vec<RequestSummary> = self
            .sql
            .prepare("SELECT summary FROM requests WHERE resolution IS NULL ORDER BY ord")?
            .query_map([], |r| parse(&r.get::<_, String>(0)?))?
            .collect::<Sql<_>>()?;
        let computer = if self.facts.near {
            ComputerState::Reachable
        } else {
            ComputerState::Unreachable
        };
        // One that was removed counts too.
        let had_bots = self
            .sql
            .query_row("SELECT EXISTS (SELECT 1 FROM bots)", [], |r| r.get(0))?;
        let mut abilities = self.facts.abilities.clone();
        // A service with no computer to ask has nothing to say of one.
        let computer = (!abilities.is_empty()).then_some(computer);
        if self.watch().is_some_and(|updater| updater.there) {
            abilities.push(Ability::Updates);
        }
        if self.facts.tasks {
            abilities.push(Ability::Tasks);
        }
        if self.facts.routines {
            abilities.push(Ability::Routines);
        }
        abilities.push(Ability::Attachments);
        let state = StateRead {
            position: Uint64(position),
            space: SpaceProfile {
                name: first.name.clone(),
            },
            owner: self.facts.owner.clone(),
            had_bots: Some(had_bots),
            bots: fits(List::new(bots))?,
            channels: fits(List::new(channels))?,
            requests: fits(List::new(requests))?,
            away,
            space_full: Some(self.full),
            // For a device alone, whose connection the caller knows.
            devices: None,
            open_link_id: None,
            spaces: Some(fits(List::new(spaces))?),
            removed_bots: None,
            older_removed_bots: None,
            removed_bot_notices: None,
            older_removed_bot_notices: None,
            computer,
            abilities: Some(fits(List::new(abilities))?),
            update: updates::update(self)?.map(Box::new),
        };
        removed::in_state(self, state)
    }

    /// The bots of a channel, in the order they came to it.
    pub fn bots_of(&self, channel: &ChannelId) -> Sql<Vec<BotId>> {
        self.sql
            .prepare("SELECT bot_id FROM channel_bots WHERE channel_id = ?1 ORDER BY ord")?
            .query_map([&channel.0], |r| Ok(BotId(r.get(0)?)))?
            .collect()
    }

    pub fn channel(&self, id: &ChannelId) -> Sql<Channel> {
        let bot_ids = self.bots_of(id)?;
        let last_message = self.newest_whole(id)?.map(|(_, preview)| preview);
        self.sql.query_row(
            "SELECT name, unread, (SELECT message_id FROM messages WHERE ord = read_ord), space_id
             FROM channels WHERE channel_id = ?1",
            [&id.0],
            |r| {
                let name: Option<String> = r.get(0)?;
                Ok(Channel {
                    channel_id: id.clone(),
                    name: name.map(|n| fits(Text::new(n))).transpose()?,
                    bot_ids: fits(List::new(bot_ids))?,
                    unread: r.get(1)?,
                    read_up_to: r.get::<_, Option<String>>(2)?.map(MessageId),
                    last_message,
                    space_id: Some(SpaceId(r.get(3)?)),
                })
            },
        )
    }

    /// The messages just before the one at `before`, or the newest ones. A message keeps its
    /// place for good, so the same cursor names the same older messages whatever arrives.
    pub fn page(&self, channel: &ChannelId, before: Option<i64>, most: usize) -> Sql<MessagesRead> {
        let most = most.clamp(1, PAGE_MAX);
        let mut messages = self
            .sql
            .prepare(
                "SELECT * FROM messages WHERE channel_id = ?1 AND ord < ?2
                 ORDER BY ord DESC LIMIT ?3",
            )?
            .query_map(
                params![channel.0, before.unwrap_or(i64::MAX), most as i64 + 1],
                |r| self.message(r),
            )?
            .collect::<Sql<Vec<_>>>()?;
        let mut faces = Faces::default();
        let mut fit = 0;
        for message in messages.iter().take(most) {
            let author = match &message.author {
                Author::Bot(bot) => Some(&bot.bot_id),
                _ => None,
            };
            if !faces.take(self, author)? {
                break;
            }
            fit += 1;
        }
        let has_older = messages.len() > fit;
        messages.truncate(fit);
        messages.reverse();
        Ok(MessagesRead {
            position: Uint64(self.position()?.unsigned_abs()),
            channel_id: channel.clone(),
            messages: fits(List::new(messages))?,
            has_older,
            removed_bots: faces.list()?,
        })
    }

    /// The requests of a channel that ended, opened just before the one at `before`, or last.
    /// They keep the order they were opened in, which is the order of their places too.
    pub fn ended_requests(
        &self,
        channel: &ChannelId,
        before: Option<i64>,
        most: usize,
    ) -> Sql<EndedRequestsRead> {
        let most = most.clamp(1, ENDED_REQUESTS_MAX);
        let mut requests = self
            .sql
            .prepare(
                "SELECT summary, resolution FROM requests
                 WHERE channel_id = ?1 AND ord < ?2
                   AND resolution IS NOT NULL AND summary IS NOT NULL
                 ORDER BY ord DESC LIMIT ?3",
            )?
            .query_map(
                params![channel.0, before.unwrap_or(i64::MAX), most as i64 + 1],
                |r| {
                    Ok(EndedRequest {
                        request: parse(&r.get::<_, String>(0)?)?,
                        resolution: parse(&r.get::<_, String>(1)?)?,
                    })
                },
            )?
            .collect::<Sql<Vec<_>>>()?;
        let mut faces = Faces::default();
        let mut fit = 0;
        for ended in requests.iter().take(most) {
            if !faces.take(self, Some(&ended.request.bot_id))? {
                break;
            }
            fit += 1;
        }
        let has_older = requests.len() > fit;
        requests.truncate(fit);
        requests.reverse();
        Ok(EndedRequestsRead {
            position: Uint64(self.position()?.unsigned_abs()),
            channel_id: channel.clone(),
            requests: fits(List::new(requests))?,
            has_older,
            removed_bots: faces.list()?,
        })
    }

    /// The place a request opened now has: after the channel's newest message.
    pub fn newest_place(&self, channel: &ChannelId) -> Sql<RequestPlace> {
        let after = self
            .sql
            .query_row(
                "SELECT message_id FROM messages WHERE channel_id = ?1 ORDER BY ord DESC LIMIT 1",
                [&channel.0],
                |r| Ok(MessageId(r.get(0)?)),
            )
            .optional()?;
        Ok(RequestPlace { after })
    }

    // ---------- the owner's presence ----------

    /// Notes that a client is connected now.
    pub fn here(&self) -> Sql<()> {
        self.sql
            .execute(
                "UPDATE space SET last_here = ?1, last_here_seq = seq",
                [self.now.0],
            )
            .map(drop)
    }

    /// The first client came back. When it was away for `least` milliseconds and something
    /// happened meanwhile, a notice says what, in place of any older one.
    pub fn came_back(&self, least: i64) -> Sql<()> {
        let (last, seq): (Option<i64>, i64) =
            self.sql
                .query_row("SELECT last_here, last_here_seq FROM space", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        let Some(last) = last.filter(|last| self.now.0.saturating_sub(*last) >= least) else {
            return Ok(());
        };
        let count = |sql: &str| self.sql.query_row(sql, [seq], |r| r.get::<_, u32>(0));
        let ended = "SELECT count(*) FROM messages WHERE bot_id IS NOT NULL AND ended_seq > ?1";
        let tasks =
            "SELECT count(*) FROM tasks WHERE ended_seq > ?1 AND json_extract(outcome, '$.how')";
        let counts = [
            (
                AwayKind::Messages,
                count(&format!("{ended} AND state = 'complete'"))?,
            ),
            (
                AwayKind::TasksFinished,
                count(&format!("{tasks} = 'done'"))?,
            ),
            (
                AwayKind::Requests,
                count("SELECT count(*) FROM requests WHERE opened_seq > ?1")?,
            ),
            (
                AwayKind::Failures,
                count(&format!("{ended} AND state = 'failed'"))?
                    .saturating_add(count(&format!("{tasks} = 'failed'"))?),
            ),
        ];
        let counts: Vec<AwayCount> = counts
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(kind, count)| AwayCount { kind, count })
            .collect();
        if counts.is_empty() {
            return Ok(());
        }
        let notice = AwayNotice {
            since: Now(last).timestamp(),
            counts: fits(List::new(counts))?,
            dismissed: false,
        };
        self.sql
            .execute("UPDATE space SET away = ?1", [json(&notice)?])
            .map(drop)
    }

    // ---------- approval tokens ----------

    /// A token for one read of one request by one client: a random nonce, and a MAC over the
    /// nonce and both ids that only this store's key makes. So the service knows its own tokens
    /// without keeping them, however many reads a client makes, across restarts too.
    pub fn token(&self, request: &BotRequestId, client: &ClientId) -> Sql<ApprovalToken> {
        let mut bytes = [0; NONCE + MAC];
        random(&mut bytes[..NONCE])?;
        let mac = self
            .mac(&bytes[..NONCE], request, client)?
            .finalize()
            .into_bytes();
        bytes[NONCE..].copy_from_slice(&mac);
        Ok(ApprovalToken(base64url(&bytes)))
    }

    pub fn made(
        &self,
        token: &ApprovalToken,
        request: &BotRequestId,
        client: &ClientId,
    ) -> Sql<bool> {
        use base64::Engine as _;
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&token.0);
        let Some((nonce, mac)) = decoded
            .as_deref()
            .ok()
            .filter(|bytes| bytes.len() == NONCE + MAC)
            .map(|bytes| bytes.split_at(NONCE))
        else {
            return Ok(false);
        };
        Ok(self.mac(nonce, request, client)?.verify_slice(mac).is_ok())
    }

    /// A MAC over `what` that only this store's key makes, the same in every copy of the store. It is never
    /// one of [`Tx::mac`]: there a length follows the first 16 bytes, and here a word.
    pub fn seal(&self, what: &str) -> Sql<[u8; MAC]> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.facts.secret)
            .map_err(|_| broken("the store's key"))?;
        mac.update(b"foldbots update\0");
        mac.update(what.as_bytes());
        Ok(mac.finalize().into_bytes().into())
    }

    fn mac(&self, nonce: &[u8], request: &BotRequestId, client: &ClientId) -> Sql<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.facts.secret)
            .map_err(|_| broken("the store's key"))?;
        mac.update(nonce);
        // Each id under its length, so no two pairs of ids read as the same bytes.
        for id in [&request.0, &client.0] {
            mac.update(&(id.len() as u64).to_be_bytes());
            mac.update(id.as_bytes());
        }
        Ok(mac)
    }
}

const NONCE: usize = 16;
const MAC: usize = 32;

/// What the row of a bot says. [`Tx::bot`] adds the rest.
fn read_bot(r: &Row<'_>) -> Sql<Bot> {
    let paused = r.get("paused")?;
    Ok(Bot {
        bot_id: BotId(r.get("bot_id")?),
        name: fits(Text::new(r.get::<_, String>("name")?))?,
        role: fits(Text::new(r.get::<_, String>("role")?))?,
        job: r
            .get::<_, Option<String>>("job")?
            .map(|job| fits(Text::new(job)))
            .transpose()?,
        look: parse(&r.get::<_, String>("look")?)?,
        pinned: r.get("pinned")?,
        // Whatever its engine still says of one the owner paused.
        activity: if paused {
            BotActivity::Paused
        } else {
            parse(&r.get::<_, String>("activity")?)?
        },
        space_id: Some(SpaceId(r.get("space_id")?)),
        paused: Some(paused),
        made_in_file: None,
        trouble: None,
        folder_notice: None,
    })
}

pub(crate) fn summary(request: &BotRequest, place: RequestPlace) -> RequestSummary {
    RequestSummary {
        request_id: request.request_id.clone(),
        bot_id: request.bot_id.clone(),
        channel_id: request.channel_id.clone(),
        opened_at: request.opened_at.clone(),
        title: request.title.clone(),
        summary: request.summary.clone(),
        kind: request.detail.kind(),
        place: Some(place),
    }
}

pub(crate) use client_contract::is_one_line;

// ---------- values in the store ----------

pub(crate) fn json<T: Serialize>(value: &T) -> Sql<String> {
    serde_json::to_string(value).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
}

/// The word the contract writes a member of a closed set as.
pub(crate) fn word<T: Serialize>(member: &T) -> Sql<String> {
    parse(&json(member)?)
}

/// The member of a closed set that a word names.
pub(crate) fn named<T: DeserializeOwned>(word: &str) -> Sql<T> {
    parse(&json(&word)?)
}

pub(crate) fn parse<T: DeserializeOwned>(text: &str) -> Sql<T> {
    serde_json::from_str(text)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, e.into()))
}

/// A value from the store in its contract type. The store holds nothing past a bound, so an
/// error here is a damaged file.
pub(crate) fn fits<T>(value: Result<T, OverBound>) -> Sql<T> {
    value.map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, e.into()))
}

pub(crate) fn broken(what: &'static str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, Type::Blob, what.into())
}

/// A `seq` as SQLite holds it. The service gives them from 1 up, one at a time, so none comes
/// near `i64::MAX`.
pub(crate) fn signed(seq: u64) -> i64 {
    i64::try_from(seq).unwrap_or(i64::MAX)
}

pub(crate) fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(crate) fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

pub(crate) fn random(bytes: &mut [u8]) -> Sql<()> {
    getrandom::fill(bytes).map_err(|_| broken("no randomness"))
}

pub(crate) fn base64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

// ---------- the first content of a store ----------

/// What a new store starts with. No command makes the first space, so it comes from here, and so do bots
/// that are there from the start, which are in it.
#[derive(Clone, Debug)]
pub struct Seed {
    pub space: Text<{ client_contract::bounds::SPACE_NAME_MAX }>,
    pub owner: PersonId,
    /// The name of the machine the bots work on, as requests show it.
    pub machine: Text<{ client_contract::bounds::NAME_MAX }>,
    /// The `seq` the space's history starts after.
    pub seq: u64,
    pub bots: Vec<Bot>,
    pub channels: Vec<SeedChannel>,
}

#[derive(Clone, Debug)]
pub struct SeedChannel {
    pub channel_id: ChannelId,
    pub name: Option<Text<{ client_contract::bounds::NAME_MAX }>>,
    pub bots: Vec<BotId>,
    /// Oldest first, none being written. Each one's own `channelId` is not read.
    pub history: Vec<Message>,
    /// The last message the owner read, one of `history`.
    pub read_up_to: Option<MessageId>,
}

impl Seed {
    /// A space with no bots yet.
    pub fn empty(
        space: Text<{ client_contract::bounds::SPACE_NAME_MAX }>,
        machine: Text<{ client_contract::bounds::NAME_MAX }>,
    ) -> Self {
        Self {
            space,
            owner: PersonId(new_id("person")),
            machine,
            seq: 0,
            bots: vec![],
            channels: vec![],
        }
    }
}

impl Store {
    /// Fills a store that holds no space yet.
    pub fn seed(&mut self, seed: &Seed) -> Result<(), StoreError> {
        if self.has_space()? {
            return Err(StoreError::AlreadySeeded);
        }
        if seed.bots.len() > BOTS_MAX || seed.channels.len() > CHANNELS_MAX {
            return Err(StoreError::BadSeed("too many bots or channels"));
        }
        let mut secret = [0; 32];
        random(&mut secret)?;
        let tx = self.begin()?;
        tx.execute(
            "INSERT INTO space (id, owner, machine, secret, seq) VALUES (1, ?1, ?2, ?3, ?4)",
            params![
                seed.owner.0,
                seed.machine.as_str(),
                secret,
                signed(seed.seq),
            ],
        )?;
        let space = new_id("sp");
        tx.execute(
            "INSERT INTO spaces (space_id, name) VALUES (?1, ?2)",
            [&space[..], seed.space.as_str()],
        )?;
        for bot in &seed.bots {
            if bot.job.as_ref().is_some_and(|job| !is_one_line(job)) {
                return Err(StoreError::BadSeed(
                    "a bot's job that is not one line of text",
                ));
            }
            tx.execute(
                "INSERT INTO bots (bot_id, name, role, look, pinned, activity, job, space_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    bot.bot_id.0,
                    bot.name.as_str(),
                    bot.role.as_str(),
                    json(&bot.look)?,
                    bot.pinned,
                    json(&bot.activity)?,
                    bot.job.as_ref().map(|job| job.as_str()),
                    space
                ],
            )?;
        }
        for channel in &seed.channels {
            if channel.bots.is_empty() || channel.bots.len() > CHANNEL_BOTS_MAX {
                return Err(StoreError::BadSeed(
                    "a channel without bots, or with too many",
                ));
            }
            tx.execute(
                "INSERT INTO channels (channel_id, name, space_id) VALUES (?1, ?2, ?3)",
                params![
                    channel.channel_id.0,
                    channel.name.as_ref().map(|n| n.as_str()),
                    space
                ],
            )?;
            for (ord, bot) in (0i64..).zip(&channel.bots) {
                tx.execute(
                    "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES (?1, ?2, ?3)",
                    params![channel.channel_id.0, ord, bot.0],
                )?;
            }
            for message in &channel.history {
                let state = match message.state {
                    MessageState::Complete => "complete",
                    MessageState::Failed => "failed",
                    _ => return Err(StoreError::BadSeed("a message being written")),
                };
                let bot = match &message.author {
                    Author::Bot(bot) => Some(&bot.bot_id.0),
                    Author::Person(p) if p.person_id == seed.owner => None,
                    _ => return Err(StoreError::BadSeed("a message of no one known")),
                };
                tx.execute(
                    "INSERT INTO messages
                       (message_id, channel_id, bot_id, sent_at, text, length, state, command_id, ended_seq, failure)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        message.message_id.0,
                        channel.channel_id.0,
                        bot,
                        message.sent_at.0,
                        message.text.as_str(),
                        message.text.chars().count() as i64,
                        state,
                        message.command_id.as_ref().map(|c| &c.0),
                        signed(seed.seq),
                        message.failure.as_ref().map(word).transpose()?
                    ],
                )?;
            }
            if let Some(read) = &channel.read_up_to {
                tx.execute(
                    "UPDATE channels SET read_ord =
                       (SELECT ord FROM messages WHERE message_id = ?2 AND channel_id = ?1)
                     WHERE channel_id = ?1",
                    [&channel.channel_id.0, &read.0],
                )?;
            }
            tx.execute(
                "UPDATE channels SET unread =
                   (SELECT count(*) FROM messages
                    WHERE channel_id = ?1 AND bot_id IS NOT NULL AND ord > read_ord)
                 WHERE channel_id = ?1",
                [&channel.channel_id.0],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn facts(&self) -> Result<Facts, StoreError> {
        self.sql
            .query_row("SELECT owner, machine, secret, age FROM space", [], |r| {
                Ok(Facts {
                    opened: (r.get(3)?, self.clock.steady()),
                    abilities: vec![],
                    updater: None,
                    tasks: false,
                    routines: false,
                    heard: 0,
                    near: false,
                    owner: PersonId(r.get(0)?),
                    machine: r.get(1)?,
                    secret: r.get(2)?,
                    address: None,
                    roll: Arc::default(),
                })
            })
            .optional()?
            .ok_or(StoreError::Empty)
    }
}
