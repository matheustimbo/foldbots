//! What each command does, and the memory of the commands a client sent.

use crate::changing::{self, Goes};
use crate::channels;
use crate::core::News;
use crate::devices::{self, NoLink, Removal};
use crate::engine::{self, Body, Key, Turn};
use crate::files;
use crate::limits::{Limits, Timing};
use crate::making;
use crate::notices;
use crate::removed;
use crate::roll::Authorised;
use crate::routines;
use crate::space::{Tx, digest, fits, json, named, new_id, parse, signed, word};
use crate::spaces;
use crate::tasks;
use crate::updates::{self, Heeded};
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// The oldest contract version the service serves.
pub const OLDEST_VERSION: u32 = 2;
/// The contract version a service without an updater speaks, which `welcome` tells.
pub const SERVED_VERSION: u32 = 5;
/// The one a service with an updater speaks, whether or not the updater is there now.
pub const UPDATES_VERSION: u32 = 6;
/// The one a service speaks that keeps tasks, with an updater or without.
pub const TASKS_VERSION: u32 = 7;
/// The one a service speaks that keeps routines too.
pub const ROUTINES_VERSION: u32 = 8;
/// The version in which bots show files.
pub const FILES_VERSION: u32 = 9;
/// The version in which the owner sends pictures. A service that keeps routines speaks it.
pub const UPLOADS_VERSION: u32 = 10;
/// The least characters of a command id. The contract leaves this check to the service.
const COMMAND_ID_MIN: usize = 22;

/// Who sent a command, and where its connection stands.
pub(crate) struct Sender {
    /// The device its connection belongs to. It is authorised still.
    pub device: Authorised,
    /// The connection said `hello`, and was welcomed.
    pub greeted: bool,
}

pub(crate) struct Answered {
    pub reply: Answer,
    /// The command was a `hello` the service welcomed.
    pub welcomed: bool,
}

/// When the client hears the answer.
#[derive(PartialEq)]
pub(crate) enum Answer {
    Now(Box<Reply>),
    /// Once the computer answered for this bot, or its time was over.
    WithBot(BotId),
    /// Once the computer answered this read.
    WithFolders(ReadFolders),
    /// Once the updater said whether this update can still be left. What the client then hears is
    /// remembered by [`keep`].
    WithRun(UpdateRunId),
}

pub(crate) fn rejected(reason: CommandRejection) -> Reply {
    refused(reason, None, None)
}

pub(crate) fn refused(
    reason: CommandRejection,
    folder_problem: Option<FolderProblem>,
    bot_id: Option<BotId>,
) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem,
        bot_id,
    })
}

pub(crate) fn accepted(already_applied: bool) -> Reply {
    Reply::CommandAccepted(CommandAccepted { already_applied })
}

/// Answers one command. The caller commits, unless the reply is `busy`: then nothing may stay.
pub(crate) fn answer(
    tx: &mut Tx<'_>,
    sender: &Sender,
    (limits, timing): (&Limits, &Timing),
    envelope: &CommandEnvelope,
) -> Sql<Answered> {
    let CommandEnvelope {
        command_id,
        command,
    } = envelope;
    let hello = matches!(command, Command::Hello(_));
    let done = |reply| {
        Ok(Answered {
            welcomed: hello && matches!(reply, Reply::Welcome(_)),
            reply: Answer::Now(Box::new(reply)),
        })
    };
    let later = |reply| {
        Ok(Answered {
            welcomed: false,
            reply,
        })
    };
    // A command before `hello` hears `helloFirst` whatever else is wrong with it.
    let early = !hello && !sender.greeted;
    let short = command_id.0.chars().count() < COMMAND_ID_MIN;
    if short {
        let reason = if early {
            CommandRejection::HelloFirst
        } else {
            CommandRejection::Invalid
        };
        return done(rejected(reason));
    }
    let client = &sender.device.client;
    devices::seen(tx, &sender.device, limits)?;
    let content = content(command)?;
    let before: Option<([u8; 32], String, Option<String>)> = tx
        .sql
        .query_row(
            "SELECT digest, outcome, reply FROM commands LEFT JOIN answers USING (client_id, command_id)
             WHERE client_id = ?1 AND command_id = ?2",
            [&client.0, &command_id.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    // A read changes nothing, so there is nothing to remember it by: it takes no place in the
    // memory, and a client whose memory is full still reads.
    let known = before.is_some();
    let read = matches!(
        command,
        Command::Hello(_)
            | Command::Ping
            | Command::ReadState
            | Command::ReadMessages(_)
            | Command::ReadRequest(_)
            | Command::ReadEndedRequests(_)
            | Command::ReadFolders(_)
            | Command::ReadBotSettings(_)
            | Command::ReadRemovedBots(_)
            | Command::ReadFolderNotices(_)
            | Command::ReadRemovedBotNotices(_)
            | Command::ReadTasks(_)
            | Command::ReadTask(_)
            | Command::ReadRoutines(_)
            | Command::ReadRoutineRuns(_)
            | Command::ReadMessageFiles(_)
    );
    let of_the_update = matches!(
        command,
        Command::LookForUpdate | Command::StartUpdate(_) | Command::LeaveUpdate(_)
    );
    let reply = match (before, command) {
        _ if early => rejected(CommandRejection::HelloFirst),
        (Some((digest, ..)), _) if digest != content => rejected(CommandRejection::IdReused),
        (Some((.., Some(whole))), _) => parse(&whole)?,
        (Some((_, outcome, _)), _) if outcome == ACCEPTED => accepted(true),
        (Some((_, outcome, _)), _) if outcome == MAKING => {
            match making::of(tx, client, command_id)? {
                Some(bot) => return later(Answer::WithBot(bot)),
                None => rejected(CommandRejection::ComputerUnreachable),
            }
        }
        (Some((_, outcome, _)), _) if outcome == CHANGING => {
            match changing::of(tx, client, command_id)? {
                Some(bot) => return later(Answer::WithBot(bot)),
                None => rejected(CommandRejection::ComputerUnreachable),
            }
        }
        (Some((_, reason, _)), _) => rejected(named(&reason)?),
        // If the new version goes back, its store goes, and with it everything it took. The client sends it again
        // once the version stays or the one before runs. What is asked of the update itself has its own answer.
        (None, _) if !read && !of_the_update && updates::is_changing(tx) => {
            rejected(CommandRejection::Busy)
        }
        (None, Command::ReadFolders(read)) if tx.facts.abilities.contains(&Ability::MakeBots) => {
            return later(Answer::WithFolders(read.clone()));
        }
        (None, Command::MakeBot(make)) => match making::wrong_with(tx, make)? {
            Some(refused) => refused,
            // Its place in the memory comes first: a bot made twice is what the memory is there against.
            None if !remember(tx, limits, client, command_id, &content, MAKING)? => {
                rejected(CommandRejection::Busy)
            }
            None => {
                let bot = making::wish(tx, &sender.device, command_id, make)?;
                return later(Answer::WithBot(bot));
            }
        },
        (None, Command::EditBot(_) | Command::RemoveBot(_)) => match changing::goes(tx, command)? {
            Goes::Now => apply(tx, &sender.device, (limits, timing), command_id, command)?,
            Goes::Not(why) => rejected(why),
            Goes::Asks(_) if !remember(tx, limits, client, command_id, &content, CHANGING)? => {
                rejected(CommandRejection::Busy)
            }
            Goes::Asks(bot) => {
                changing::ask(tx, &sender.device, command_id, &bot, command)?;
                return later(Answer::WithBot(bot));
            }
        },
        (None, Command::LeaveUpdate(leave)) if tx.facts.updater.is_some() => {
            match updates::leave(tx, &sender.device, leave)? {
                Heeded::Now(reply) => *reply,
                Heeded::WithRun(run) => return later(Answer::WithRun(run)),
            }
        }
        (None, _) => apply(tx, &sender.device, (limits, timing), command_id, command)?,
    };
    if read || known || reply == rejected(CommandRejection::Busy) {
        return done(reply);
    }
    let outcome = outcome(&reply)?;
    let remembered = remember(tx, limits, client, command_id, &content, &outcome)?;
    if remembered {
        keep_whole(tx, client, command_id, &reply)?;
    }
    // Past the memory's bound, what could take effect a second time does not take it once.
    let twice = matches!(
        command,
        Command::PostMessage(_)
            | Command::RenameBot(_)
            | Command::EditBot(_)
            | Command::PauseBot(_)
            | Command::ResumeBot(_)
            | Command::MakeDeviceLink
            | Command::MakeChannel(_)
            | Command::EditChannel(_)
            | Command::MakeSpace(_)
            | Command::RenameSpace(_)
            | Command::StartUpdate(_)
            | Command::CreateRoutine(_)
            | Command::ChangeRoutine(_)
            | Command::PauseRoutine(_)
            | Command::ResumeRoutine(_)
            | Command::RunRoutine(_)
    );
    let made = matches!(
        reply,
        Reply::DeviceLinkMade(_)
            | Reply::ChannelMade(_)
            | Reply::SpaceMade(_)
            | Reply::RoutineCreated(_)
    );
    let applied = made || reply == accepted(false);
    done(if remembered || !twice || !applied {
        reply
    } else {
        rejected(CommandRejection::Busy)
    })
}

/// Remembers the answer to a command that waited, for a resend. A client whose memory is full, or that sent
/// the same twice while it waited, loses nothing: to leave an update twice does no more than once.
pub(crate) fn keep(
    tx: &Tx<'_>,
    client: &ClientId,
    limits: &Limits,
    envelope: &CommandEnvelope,
    reply: &Reply,
) -> Sql<()> {
    let id = &envelope.command_id;
    let known: bool = tx.sql.query_row(
        "SELECT EXISTS (SELECT 1 FROM commands WHERE client_id = ?1 AND command_id = ?2)",
        [&client.0, &id.0],
        |r| r.get(0),
    )?;
    if !known {
        let content = content(&envelope.command)?;
        remember(tx, limits, client, id, &content, &outcome(reply)?)?;
    }
    Ok(())
}

/// What tells a command from another under the same id: the SHA-256 of the command written as
/// JSON, members in the contract's order, and those of an unknown command as they came. The
/// contract defines no canonical form. The store keeps this across versions of the service, so how
/// it is made must not change.
fn content(command: &Command) -> Sql<[u8; 32]> {
    Ok(digest(json(command)?.as_bytes()))
}

/// Records how the command was answered, for a resend. Says whether it did: a client's memory
/// holds so many.
fn remember(
    tx: &Tx<'_>,
    limits: &Limits,
    client: &ClientId,
    command: &CommandId,
    content: &[u8; 32],
    outcome: &str,
) -> Sql<bool> {
    let room = tx.sql.execute(
        "UPDATE clients SET remembered = remembered + 1 WHERE client_id = ?1 AND remembered < ?2",
        params![client.0, limits.commands_remembered as i64],
    )?;
    if room > 0 {
        tx.sql.execute(
            "INSERT INTO commands (client_id, command_id, digest, outcome, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![client.0, command.0, content, outcome, tx.age],
        )?;
    }
    Ok(room > 0)
}

/// How the store writes that a command was applied, and that the computer is asked for its bot, to make it or
/// to change it. Any other outcome is the contract's word for a refusal.
const ACCEPTED: &str = "accepted";
const MAKING: &str = "making";
const CHANGING: &str = "changing";

fn outcome(reply: &Reply) -> Sql<String> {
    match reply {
        Reply::CommandRejected(r) => word(&r.reason),
        _ => Ok(ACCEPTED.to_owned()),
    }
}

/// Keeps an answer that its outcome does not say all of: what was made, or what was in the way.
fn keep_whole(tx: &Tx<'_>, client: &ClientId, command: &CommandId, reply: &Reply) -> Sql<()> {
    let says_more = match reply {
        Reply::BotMade(_)
        | Reply::ChannelMade(_)
        | Reply::SpaceMade(_)
        | Reply::RoutineCreated(_) => true,
        Reply::CommandRejected(r) => r.folder_problem.is_some() || r.bot_id.is_some(),
        _ => false,
    };
    if says_more {
        tx.sql.execute(
            "INSERT INTO answers (client_id, command_id, reply) VALUES (?1, ?2, ?3)",
            params![client.0, command.0, json(reply)?],
        )?;
    }
    Ok(())
}

/// Records how a command that waited for the computer was answered. One the service forgot meanwhile, with
/// its device, stays forgotten.
pub(crate) fn settle(
    tx: &Tx<'_>,
    client: &ClientId,
    command: &CommandId,
    reply: &Reply,
) -> Sql<()> {
    let known = tx.sql.execute(
        "UPDATE commands SET outcome = ?3 WHERE client_id = ?1 AND command_id = ?2",
        params![client.0, command.0, outcome(reply)?],
    )?;
    if known > 0 {
        keep_whole(tx, client, command, reply)?;
    }
    Ok(())
}

/// Forgets the commands older than `limit`, by the space's age.
pub(crate) fn forget(tx: &Tx<'_>, limit: i64) -> Sql<()> {
    let forgotten: Vec<(String, i64)> = tx
        .sql
        .prepare("SELECT client_id, count(*) FROM commands WHERE at < ?1 GROUP BY client_id")?
        .query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Sql<_>>()?;
    for (client, count) in &forgotten {
        tx.sql.execute(
            "UPDATE clients SET remembered = remembered - ?2 WHERE client_id = ?1",
            params![client, count],
        )?;
    }
    if !forgotten.is_empty() {
        tx.sql
            .execute("DELETE FROM commands WHERE at < ?1", [limit])?;
    }
    Ok(())
}

fn apply(
    tx: &mut Tx<'_>,
    device: &Authorised,
    (limits, timing): (&Limits, &Timing),
    id: &CommandId,
    command: &Command,
) -> Sql<Reply> {
    let client = &device.client;
    let offers_channels = tx.facts.abilities.contains(&Ability::Channels);
    let offers_spaces = tx.facts.abilities.contains(&Ability::Spaces);
    match command {
        Command::Hello(hello) => Ok(if hello.contract_version < OLDEST_VERSION {
            rejected(CommandRejection::UnsupportedVersion)
        } else {
            Reply::Welcome(Welcome {
                contract_version: match tx.facts.updater {
                    _ if tx.facts.routines => UPLOADS_VERSION,
                    _ if tx.facts.tasks => TASKS_VERSION,
                    None => SERVED_VERSION,
                    Some(_) => UPDATES_VERSION,
                },
                oldest_contract_version: OLDEST_VERSION,
                client_id: client.clone(),
            })
        }),
        Command::Ping => Ok(accepted(false)),
        Command::ReadState => {
            let now = tx.moment();
            Ok(Reply::StateRead(StateRead {
                devices: Some(devices::list(tx)?),
                open_link_id: tx.links().open_of(client, now, limits),
                ..tx.state()?
            }))
        }
        Command::ReadMessages(read) => read_messages(tx, limits, read),
        Command::ReadMessageFiles(read) => files::read(tx, read),
        Command::ReadRequest(read) => read_request(tx, client, read),
        Command::ReadEndedRequests(read) => read_ended_requests(tx, limits, read),
        Command::PostMessage(post) => post_message(tx, limits, id, post, device.ord),
        Command::MarkRead(mark) => mark_read(tx, mark),
        Command::RenameBot(rename) => rename_bot(tx, rename),
        Command::AnswerBotRequest(answer) => answer_request(tx, client, answer),
        Command::DismissAway(dismiss) => dismiss_away(tx, dismiss),
        // Version 1. No bot of this service opens an authorization, so none is found.
        Command::AnswerAuthorization(answer) => Ok(rejected(match answer.decision {
            Decision::Unknown(_) => CommandRejection::UnknownCommand,
            _ => CommandRejection::NotFound,
        })),
        Command::MakeDeviceLink => Ok(match devices::make_link(tx, Some(client), limits)? {
            Ok(link) => Reply::DeviceLinkMade(DeviceLinkMade {
                link_id: link.id,
                code: link.code,
                ends_at: link.ends_at,
                address: tx.facts.address.as_ref().map(|a| a.text().clone()),
            }),
            Err(NoLink::TooManyDevices) => rejected(CommandRejection::TooManyDevices),
            Err(NoLink::Busy) => rejected(CommandRejection::Busy),
        }),
        Command::EndDeviceLink(end) => {
            devices::end_link(tx, client, &end.link_id, limits).map(or_not_found)
        }
        Command::RemoveDevice(remove) => {
            Ok(match devices::remove(tx, &remove.client_id, limits)? {
                Removal::Done => Reply::DevicesRemoved(DevicesRemoved {
                    client_ids: fits(List::new(vec![remove.client_id.clone()]))?,
                }),
                Removal::Already => accepted(true),
                Removal::NotFound => rejected(CommandRejection::NotFound),
            })
        }
        Command::NoticeDevice(notice) if notice.client_id == *client => {
            Ok(rejected(CommandRejection::Invalid))
        }
        Command::NoticeDevice(notice) => devices::notice(tx, &notice.client_id).map(or_not_found),
        Command::ReadBotSettings(read) if tx.facts.abilities.contains(&Ability::MakeBots) => {
            making::settings(tx, read)
        }
        Command::NoticeBots(seen) => Ok(match notices::dismiss(tx, client, seen)? {
            Ok(gone) => accepted(gone == 0),
            Err(why) => rejected(why),
        }),
        Command::ReadFolderNotices(read) => notices::read(tx, read),
        Command::ReadRemovedBots(read) => removed::read(tx, read),
        Command::ReadRemovedBotNotices(read) => removed::read_notices(tx, read),
        Command::EditBot(edit) => changing::edit(tx, edit),
        Command::PauseBot(pause) => changing::pause(tx, &pause.bot_id, true),
        Command::ResumeBot(resume) => changing::pause(tx, &resume.bot_id, false),
        Command::RemoveBot(remove) => changing::remove(tx, remove),
        Command::MakeChannel(make) if offers_channels => channels::make(tx, make),
        Command::EditChannel(edit) if offers_channels => channels::edit(tx, edit),
        Command::RemoveChannel(remove) if offers_channels => channels::remove(tx, remove),
        Command::MakeSpace(make) if offers_spaces => spaces::make(tx, make),
        Command::RenameSpace(rename) if offers_spaces => spaces::rename(tx, rename),
        Command::RemoveSpace(remove) if offers_spaces => spaces::remove(tx, remove),
        Command::ReadTasks(read) if tx.facts.tasks => tasks::read_page(tx, read),
        Command::ReadTask(read) if tx.facts.tasks => tasks::read_one(tx, read),
        Command::CancelTask(cancel) if tx.facts.tasks => tasks::cancel(tx, cancel),
        Command::ReadRoutines(read) if tx.facts.routines => routines::read_page(tx, read),
        Command::ReadRoutineRuns(read) if tx.facts.routines => routines::read_runs(tx, read),
        Command::CreateRoutine(create) if tx.facts.routines => routines::create(tx, device, create),
        Command::ChangeRoutine(change) if tx.facts.routines => {
            routines::change(tx, limits, device, change)
        }
        Command::PauseRoutine(pause) if tx.facts.routines => routines::pause(tx, pause),
        Command::ResumeRoutine(resume) if tx.facts.routines => routines::resume(tx, resume),
        Command::RunRoutine(run) if tx.facts.routines => routines::run(tx, limits, run),
        Command::RemoveRoutine(remove) if tx.facts.routines => routines::remove(tx, remove),
        Command::DismissRoutineNotice(seen) if tx.facts.routines => {
            routines::dismiss(tx, client, seen)
        }
        // Each takes an ability that no state of this service lists, or not now.
        Command::ReadFolders(_)
        | Command::MakeBot(_)
        | Command::ReadBotSettings(_)
        | Command::MakeChannel(_)
        | Command::EditChannel(_)
        | Command::RemoveChannel(_)
        | Command::MakeSpace(_)
        | Command::RenameSpace(_)
        | Command::RemoveSpace(_)
        | Command::ReadTasks(_)
        | Command::ReadTask(_)
        | Command::CancelTask(_)
        | Command::ReadRoutines(_)
        | Command::ReadRoutineRuns(_)
        | Command::CreateRoutine(_)
        | Command::ChangeRoutine(_)
        | Command::PauseRoutine(_)
        | Command::ResumeRoutine(_)
        | Command::RunRoutine(_)
        | Command::RemoveRoutine(_)
        | Command::DismissRoutineNotice(_) => Ok(rejected(CommandRejection::NotOffered)),
        Command::LookForUpdate if tx.facts.updater.is_some() => updates::look(tx, timing),
        Command::StartUpdate(start) if tx.facts.updater.is_some() => {
            updates::start(tx, device, limits, start)
        }
        Command::DismissUpdateNotice(seen) if tx.facts.updater.is_some() => {
            updates::dismiss(tx, client, seen)
        }
        // A service that keeps tasks knows version 6 also without an updater, and has no notice to dismiss.
        Command::LookForUpdate | Command::StartUpdate(_) | Command::LeaveUpdate(_)
            if tx.facts.tasks =>
        {
            Ok(rejected(CommandRejection::NotOffered))
        }
        Command::DismissUpdateNotice(_) if tx.facts.tasks => Ok(accepted(true)),
        // Version 6, which another service serves only with an updater. `answer` has its `leaveUpdate`.
        Command::LookForUpdate
        | Command::StartUpdate(_)
        | Command::LeaveUpdate(_)
        | Command::DismissUpdateNotice(_)
        | Command::Unknown(_) => Ok(rejected(CommandRejection::UnknownCommand)),
    }
}

fn or_not_found(already: Option<bool>) -> Reply {
    already.map_or_else(|| rejected(CommandRejection::NotFound), accepted)
}

fn read_messages(tx: &Tx<'_>, limits: &Limits, read: &ReadMessages) -> Sql<Reply> {
    if !tx.has_channel(&read.channel_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    let before = match &read.before {
        None => None,
        Some(message) => match tx.place(&read.channel_id, message)? {
            None => return Ok(rejected(CommandRejection::NotFound)),
            found => found,
        },
    };
    tx.page(&read.channel_id, before, limits.page_messages)
        .map(Reply::MessagesRead)
}

fn read_ended_requests(tx: &Tx<'_>, limits: &Limits, read: &ReadEndedRequests) -> Sql<Reply> {
    if !tx.has_channel(&read.channel_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    let before = match &read.before {
        None => None,
        Some(request) => match tx.request_place(&read.channel_id, request)? {
            None => return Ok(rejected(CommandRejection::NotFound)),
            found => found,
        },
    };
    tx.ended_requests(&read.channel_id, before, limits.page_ended_requests)
        .map(Reply::EndedRequestsRead)
}

fn post_message(
    tx: &mut Tx<'_>,
    limits: &Limits,
    id: &CommandId,
    post: &PostMessage,
    device: i64,
) -> Sql<Reply> {
    if !tx.is_open(&post.channel_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    if let Some(why) = crate::uploads::check(tx, limits, device, &post.attachments)? {
        return Ok(rejected(why));
    }
    if post.attachments.is_empty() && is_blank(&post.text) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if tx.full {
        return Ok(rejected(CommandRejection::SpaceFull));
    }
    let mut bots = tx.bots_of(&post.channel_id)?;
    if bots.is_empty() {
        // Every bot of the channel was removed: there is nobody to write to.
        return Ok(rejected(CommandRejection::NotFound));
    }
    if let Some(to) = post.to.as_deref().filter(|to| !to.is_empty()) {
        let twice = (1..).zip(to).any(|(next, bot)| to[next..].contains(bot));
        if twice || to.iter().any(|bot| !bots.contains(bot)) {
            return Ok(rejected(CommandRejection::Invalid));
        }
        bots.retain(|bot| to.contains(bot));
    }
    for bot in &bots {
        let waiting: i64 = tx.sql.query_row(
            "SELECT count(*) FROM deliveries WHERE bot_id = ?1",
            [&bot.0],
            |r| r.get(0),
        )?;
        if waiting >= limits.deliveries_waiting as i64 {
            let paused = tx
                .bot(bot)?
                .is_some_and(|bot| bot.activity == BotActivity::Paused);
            return Ok(rejected(if paused {
                CommandRejection::WaitingFull
            } else {
                CommandRejection::Busy
            }));
        }
    }
    let count = post.attachments.len();
    let mut text = post.text.as_str().to_owned();
    if count > 0 {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&"📷".repeat(count));
    }
    let Ok(text) = Text::new(text) else {
        return Ok(rejected(CommandRejection::Invalid));
    };
    let message = Message {
        message_id: MessageId(new_id("msg")),
        channel_id: post.channel_id.clone(),
        author: Author::Person(PersonAuthor {
            person_id: tx.facts.owner.clone(),
        }),
        sent_at: tx.now.timestamp(),
        text,
        attachments: List::default(),
        reply_to: None,
        command_id: Some(id.clone()),
        state: MessageState::Complete,
        failure: None,
        routine: None,
        file_count: (count > 0).then_some(count as u32),
    };
    let start = message.text.chars().count() - count;
    let message_id = message.message_id.clone();
    put(tx, message, &bots)?;
    if count > 0 {
        let ord = tx
            .place(&post.channel_id, &message_id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        crate::uploads::attach(tx, ord, &post.attachments, start)?;
    }
    tx.tell_full(limits.stored_bytes)?;
    Ok(accepted(false))
}

/// Writes a message of the owner's or of a routine, and hands it to these bots of its channel.
pub(crate) fn put(tx: &mut Tx<'_>, message: Message, bots: &[BotId]) -> Sql<()> {
    let routine = match (&message.author, &message.routine) {
        (Author::Routine(author), Some(mark)) => Some(json(&(&author.routine_id, mark))?),
        _ => None,
    };
    tx.sql.execute(
        "INSERT INTO messages (message_id, channel_id, sent_at, text, length, state, command_id, routine)
         VALUES (?1, ?2, ?3, ?4, ?5, 'complete', ?6, ?7)",
        params![
            message.message_id.0,
            message.channel_id.0,
            message.sent_at.0,
            message.text.as_str(),
            message.text.chars().count() as i64,
            message.command_id.as_ref().map(|id| &id.0),
            routine
        ],
    )?;
    let channel = message.channel_id.clone();
    let ord = tx.sql.last_insert_rowid();
    let turn = Turn::first(message.message_id.clone());
    for bot in bots {
        tasks::expect(tx, bot, &channel, &turn)?;
        let shared = channels::hears(tx, bot, &channel)?;
        tx.deliver(
            bot,
            &Body::Message {
                channel: message.channel_id.clone(),
                message: message.message_id.clone(),
                text: message.text.as_str().to_owned(),
                shared,
            },
        )?;
    }
    let seq = signed(tx.emit(Event::MessageCreated(MessageCreated { message }))?);
    let whole = "UPDATE messages SET ended_seq = ?2 WHERE ord = ?1";
    tx.sql.execute(whole, [ord, seq])?;
    for bot in bots {
        channels::heard(tx, bot, &channel, seq)?;
    }
    tx.preview_changed(&channel, ord)
}

fn mark_read(tx: &mut Tx<'_>, mark: &MarkRead) -> Sql<Reply> {
    if !tx.is_open(&mark.channel_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    let Some(ord) = tx.place(&mark.channel_id, &mark.up_to)? else {
        return Ok(rejected(CommandRejection::NotFound));
    };
    // Only forward: at or behind the marker, nothing moves and no client is told.
    let moved = tx.sql.execute(
        "UPDATE channels SET
           read_ord = ?2,
           unread = max(0, unread -
             (SELECT count(*) FROM messages
              WHERE channel_id = ?1 AND bot_id IS NOT NULL AND state <> 'writing'
                AND ord > read_ord AND ord <= ?2))
         WHERE channel_id = ?1 AND read_ord < ?2",
        params![mark.channel_id.0, ord],
    )?;
    if moved > 0 {
        tx.unread_changed(&mark.channel_id)?;
    }
    Ok(accepted(false))
}

fn rename_bot(tx: &mut Tx<'_>, rename: &RenameBot) -> Sql<Reply> {
    let Some(bot) = tx.bot(&rename.bot_id)? else {
        return Ok(rejected(CommandRejection::NotFound));
    };
    if is_blank(&rename.name) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if bot.name != rename.name {
        if let Some(by) = making::has_name(tx, &rename.name, Some(&rename.bot_id))? {
            return Ok(refused(CommandRejection::NameTaken, None, Some(by)));
        }
        tx.sql.execute(
            "UPDATE bots SET name = ?2 WHERE bot_id = ?1",
            [&rename.bot_id.0, rename.name.as_str()],
        )?;
        tx.emit(Event::BotChanged(BotChanged {
            bot: Bot {
                name: rename.name.clone(),
                ..bot
            },
        }))?;
        let app = making::app_bot(tx, &rename.bot_id)?;
        tx.news.extend(app.map(News::Runs));
    }
    Ok(accepted(false))
}

fn dismiss_away(tx: &mut Tx<'_>, dismiss: &DismissAway) -> Sql<Reply> {
    let away: Option<String> = tx
        .sql
        .query_row("SELECT away FROM space", [], |r| r.get(0))?;
    let away: Option<AwayNotice> = away.map(|a| parse(&a)).transpose()?;
    match away {
        Some(notice) if notice.since == dismiss.since && !notice.dismissed => {
            let dismissed = AwayNotice {
                dismissed: true,
                ..notice
            };
            tx.sql
                .execute("UPDATE space SET away = ?1", [json(&dismissed)?])?;
            tx.emit(Event::AwayDismissed(AwayDismissed {
                since: dismiss.since.clone(),
            }))?;
            Ok(accepted(false))
        }
        _ => Ok(accepted(true)),
    }
}

/// A request as the store holds it: `None` once it ended.
fn request(tx: &Tx<'_>, id: &BotRequestId) -> Sql<Option<Option<BotRequest>>> {
    tx.sql
        .query_row(
            "SELECT request FROM requests WHERE request_id = ?1",
            [&id.0],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .map(|held| held.map(|text| parse(&text)).transpose())
        .transpose()
}

fn read_request(tx: &Tx<'_>, client: &ClientId, read: &ReadRequest) -> Sql<Reply> {
    Ok(match request(tx, &read.request_id)? {
        None => rejected(CommandRejection::NotFound),
        Some(None) => rejected(CommandRejection::RequestEnded),
        Some(Some(request)) => Reply::RequestRead(RequestRead {
            approval_token: tx.token(&request.request_id, client)?,
            request,
        }),
    })
}

fn answer_request(tx: &mut Tx<'_>, client: &ClientId, sent: &AnswerBotRequest) -> Sql<Reply> {
    // The contract's order: ended, then not offered, then not shown.
    let request = match request(tx, &sent.request_id)? {
        None => return Ok(rejected(CommandRejection::NotFound)),
        Some(None) => return Ok(rejected(CommandRejection::RequestEnded)),
        Some(Some(request)) => request,
    };
    let approves = |a: Approval| request.approvals.contains(&a);
    let refuses = |r: Refusal| request.refusals.contains(&r);
    let (offered, token, name, answer) = match &sent.reply {
        RequestReply::ApproveOnce(a) => (
            approves(Approval::ApproveOnce),
            Some(&a.approval_token),
            RequestAnswer::ApproveOnce,
            engine::Answer::ApproveOnce,
        ),
        RequestReply::ApproveForSession(a) => (
            approves(Approval::ApproveForSession),
            Some(&a.approval_token),
            RequestAnswer::ApproveForSession,
            engine::Answer::ApproveForSession,
        ),
        RequestReply::Reply(r) => (
            approves(Approval::Reply),
            Some(&r.approval_token),
            RequestAnswer::Reply,
            engine::Answer::Reply(r.replies.to_vec()),
        ),
        RequestReply::Deny => (
            refuses(Refusal::Deny),
            None,
            RequestAnswer::Deny,
            engine::Answer::Deny,
        ),
        RequestReply::DenyWithNote(n) => (
            refuses(Refusal::DenyWithNote),
            None,
            RequestAnswer::DenyWithNote,
            engine::Answer::DenyWithNote(n.note.as_str().to_owned()),
        ),
        RequestReply::CancelTask => (
            refuses(Refusal::CancelTask),
            None,
            RequestAnswer::CancelTask,
            engine::Answer::CancelTask,
        ),
        RequestReply::Dismiss => (
            refuses(Refusal::Dismiss),
            None,
            RequestAnswer::Dismiss,
            engine::Answer::Dismiss,
        ),
        RequestReply::Unknown(_) => return Ok(rejected(CommandRejection::UnknownCommand)),
    };
    if !offered {
        return Ok(rejected(CommandRejection::NotOffered));
    }
    if let Some(token) = token
        && !tx.made(token, &request.request_id, client)?
    {
        return Ok(rejected(CommandRejection::NotShown));
    }
    if let engine::Answer::Reply(replies) = &answer
        && !replies_fit(&request.detail, replies)
    {
        return Ok(rejected(CommandRejection::Invalid));
    }
    let key: String = tx.sql.query_row(
        "SELECT key FROM requests WHERE request_id = ?1",
        [&request.request_id.0],
        |r| r.get(0),
    )?;
    let key: Key = named(&key)?;
    if answer == engine::Answer::CancelTask {
        tasks::stopped(tx, &request.bot_id, &request.channel_id)?;
    }
    end_request(
        tx,
        &request.request_id,
        &request.channel_id,
        Resolution::Client(ClientAnswer {
            client_id: client.clone(),
            answer: name,
        }),
    )?;
    tx.deliver(
        &request.bot_id,
        &Body::Answer {
            channel: request.channel_id.clone(),
            request: key,
            answer,
        },
    )?;
    Ok(accepted(false))
}

/// Ends a request that waits, and tells every client. Its summary stays, for the pages of ended
/// requests.
pub(crate) fn end_request(
    tx: &mut Tx<'_>,
    request_id: &BotRequestId,
    channel_id: &ChannelId,
    resolution: Resolution,
) -> Sql<()> {
    let bot = tx.sql.query_row(
        "UPDATE requests SET request = NULL, resolution = ?2 WHERE request_id = ?1 RETURNING bot_id",
        [&request_id.0, &json(&resolution)?],
        |r| Ok(BotId(r.get(0)?)),
    )?;
    tx.emit(Event::BotRequestResolved(BotRequestResolved {
        request_id: request_id.clone(),
        channel_id: channel_id.clone(),
        resolution,
    }))?;
    tasks::settle(tx, &bot, Some(channel_id))
}

/// Whether there is one reply per question, and each fits its question: options it has, no more
/// than it takes and none twice, words only where it takes them, and something where it must be
/// answered.
fn replies_fit(detail: &RequestDetail, replies: &[QuestionReply]) -> bool {
    let RequestDetail::Questions(Questions { questions }) = detail else {
        return false;
    };
    let fits = |(question, reply): (&Question, &QuestionReply)| {
        let chosen = &reply.chosen;
        let words = reply.own_words.as_ref().is_some_and(|w| !is_blank(w));
        chosen
            .iter()
            .all(|label| question.options.iter().any(|o| o.label == *label))
            && chosen
                .iter()
                .enumerate()
                .all(|(i, l)| !chosen[..i].contains(l))
            && (question.multiple || chosen.len() <= 1)
            && (question.own_words || reply.own_words.is_none())
            && (!question.required || words || !chosen.is_empty())
    };
    replies.len() == questions.len() && questions.iter().zip(replies).all(fits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clock, Seed, Store};

    #[test]
    fn what_a_command_is_known_by_never_changes() {
        let read = |command: &str| {
            let text = format!(
                r#"{{"commandId":"{}","command":{command}}}"#,
                "x".repeat(22)
            );
            CommandEnvelope::from_text(&text)
                .expect("a command")
                .command
        };
        // Written with its members out of order: what is digested has them in the contract's.
        for (sent, digested) in [
            (
                r#"{"text":"Olá \u0001/\u00e9","channelId":"ch_1","attachments":[],"type":"postMessage"}"#,
                r#"{"type":"postMessage","channelId":"ch_1","text":"Olá \u0001/é","attachments":[]}"#,
            ),
            (
                r#"{"upTo":"m_1","type":"markRead","channelId":"ch_1"}"#,
                r#"{"type":"markRead","channelId":"ch_1","upTo":"m_1"}"#,
            ),
            (
                r#"{"name":"Benny","botId":"b","type":"renameBot"}"#,
                r#"{"type":"renameBot","botId":"b","name":"Benny"}"#,
            ),
            (
                r#"{"type":"answerBotRequest","reply":{"note":"no","answer":"denyWithNote"},"requestId":"r"}"#,
                r#"{"type":"answerBotRequest","requestId":"r","reply":{"answer":"denyWithNote","note":"no"}}"#,
            ),
            (
                r#"{"since":"2026-12-21T07:30:00Z","type":"dismissAway"}"#,
                r#"{"type":"dismissAway","since":"2026-12-21T07:30:00Z"}"#,
            ),
            (
                r#"{"z":{"b":1,"a":[2,1]},"type":"x-later","a":null}"#,
                r#"{"z":{"b":1,"a":[2,1]},"type":"x-later","a":null}"#,
            ),
        ] {
            let command = read(sent);
            assert_eq!(json(&command).expect("json"), digested);
            assert_eq!(
                content(&command).expect("json"),
                digest(digested.as_bytes())
            );
        }
    }

    /// A ping every few seconds and a read cost no write, and a device that is there all along is not
    /// taken for one that left.
    #[test]
    fn a_device_that_only_asks_costs_one_write_in_a_long_while() {
        let dir = tempfile::tempdir().expect("a folder");
        let mut store = Store::open(&dir.path().join("s/c.db"), Clock::system()).expect("a store");
        let name = |s| Text::new(s).expect("short");
        store
            .seed(&Seed::empty(name("s"), Text::new("m").expect("short")))
            .expect("seeded");
        let facts = store.facts().expect("a space");
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        const HOUR: i64 = 3_600_000;
        let start = tx.age;
        let device = Authorised {
            ord: 1,
            client: ClientId("c".into()),
            token: [7; 32],
        };
        tx.sql
            .execute_batch(&format!(
                "INSERT INTO clients (client_id, key_hash) VALUES ('c', x'01');
                 INSERT INTO devices (ord, client_id, name, token, added_at, seen_at, seen, way, noticed)
                 VALUES (1, 'c', 'd', x'02', '', '', {start}, 'thisComputer', 1)"
            ))
            .expect("a device");
        let sender = Sender {
            device,
            greeted: true,
        };
        let mut asks = |after: i64, command: Command| {
            tx.age = start + after;
            let before = tx.sql.total_changes();
            let envelope = CommandEnvelope {
                command_id: CommandId("x".repeat(22)),
                command,
            };
            answer(
                &mut tx,
                &sender,
                (&Limits::default(), &Timing::default()),
                &envelope,
            )
            .expect("answered");
            tx.sql.total_changes() - before
        };
        assert_eq!(asks(10_000, Command::Ping), 0);
        assert_eq!(asks(HOUR - 1, Command::ReadState), 0);
        // When it was seen, and the news of it for the devices.
        let once = asks(HOUR, Command::Ping);
        assert!(once > 0);
        assert_eq!(asks(HOUR + 10_000, Command::Ping), 0);
        assert_eq!(asks(2 * HOUR, Command::Ping), once);
    }

    #[test]
    fn forgetting_counts_only_the_clients_it_forgot_a_command_of() {
        let dir = tempfile::tempdir().expect("a folder");
        let mut store = Store::open(&dir.path().join("s/c.db"), Clock::system()).expect("a store");
        let name = |s| Text::new(s).expect("short");
        store
            .seed(&Seed::empty(name("s"), Text::new("m").expect("short")))
            .expect("seeded");
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(&mut store, &facts, false).expect("begun");
        for client in 0..50 {
            tx.sql
                .execute(
                    "INSERT INTO clients VALUES (?1, CAST(?1 AS BLOB), 3)",
                    params![format!("c{client}")],
                )
                .expect("a client");
            for at in [10, 20, 30] {
                // Only the first client has one old enough.
                let at = if client == 0 { at } else { at + 100 };
                tx.sql
                    .execute(
                        "INSERT INTO commands VALUES (?1, CAST(?2 AS TEXT), x'00', 'accepted', ?2)",
                        params![format!("c{client}"), at],
                    )
                    .expect("a command");
            }
        }
        let before = tx.sql.total_changes();
        forget(&tx, 20).expect("forgotten");
        // One command, and its client. The 49 others cost nothing.
        assert_eq!(tx.sql.total_changes() - before, 2);
        let wrong: i64 = tx
            .sql
            .query_row(
                "SELECT count(*) FROM clients WHERE remembered <>
                   (SELECT count(*) FROM commands WHERE client_id = clients.client_id)",
                [],
                |r| r.get(0),
            )
            .expect("a count");
        assert_eq!(wrong, 0);
        let left: i64 = tx
            .sql
            .query_row(
                "SELECT remembered FROM clients WHERE client_id = 'c0'",
                [],
                |r| r.get(0),
            )
            .expect("a count");
        assert_eq!(left, 2);
    }
}
