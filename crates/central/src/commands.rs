//! What each command does, and the memory of the commands a client sent.

use crate::devices::{self, NoLink, Removal};
use crate::engine::{Answer, Body, Key};
use crate::limits::Limits;
use crate::roll::Authorised;
use crate::space::{Tx, digest, fits, json, named, new_id, parse, word};
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// The oldest contract version the service serves.
pub const OLDEST_VERSION: u32 = 2;
/// The contract version the service speaks with a client that brought no credential, which `welcome`
/// tells. Version 4 adds the devices and their links, which are for a device alone: such a client reads
/// here that it must not ask for them.
pub const SERVED_VERSION: u32 = 3;
/// The version it speaks with an authorised device.
pub const DEVICE_VERSION: u32 = 4;
/// The least characters of a command id. The contract leaves this check to the service.
const COMMAND_ID_MIN: usize = 22;

/// Who sent a command, and where its connection stands.
pub(crate) struct Sender {
    pub key_hash: [u8; 32],
    /// The connection said `hello`, and was welcomed.
    pub greeted: bool,
    /// The device its connection belongs to, when it brought a credential. It is authorised still.
    pub device: Option<Authorised>,
    /// How long its commands are remembered, in milliseconds.
    pub remember: i64,
}

pub(crate) struct Answered {
    pub reply: Reply,
    /// The command was a `hello` the service welcomed.
    pub welcomed: bool,
}

fn rejected(reason: CommandRejection) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem: None,
        bot_id: None,
    })
}

fn accepted(already_applied: bool) -> Reply {
    Reply::CommandAccepted(CommandAccepted { already_applied })
}

/// Answers one command. The caller commits, unless the reply is `busy`: then nothing may stay.
pub(crate) fn answer(
    tx: &mut Tx<'_>,
    sender: &Sender,
    limits: &Limits,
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
    let Some(client) = client(tx, sender, limits)? else {
        return done(rejected(CommandRejection::Busy));
    };
    if let Some(device) = &sender.device {
        devices::seen(tx, device, limits)?;
    }
    let content = content(command)?;
    let before: Option<([u8; 32], String)> = tx
        .sql
        .query_row(
            "SELECT digest, outcome FROM commands WHERE client_id = ?1 AND command_id = ?2",
            [&client.0, &command_id.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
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
    );
    let reply = match before {
        _ if early => rejected(CommandRejection::HelloFirst),
        Some((digest, _)) if digest != content => rejected(CommandRejection::IdReused),
        Some((_, outcome)) if outcome == "accepted" => accepted(true),
        Some((_, reason)) => rejected(named(&reason)?),
        None => match (command, &sender.device) {
            (Command::Hello(_), Some(_)) => {
                match apply(tx, &client, limits, command_id, command)? {
                    Reply::Welcome(welcome) => Reply::Welcome(Welcome {
                        contract_version: DEVICE_VERSION,
                        ..welcome
                    }),
                    refused => refused,
                }
            }
            (command, Some(device)) => match of_device(tx, device, limits, command)? {
                Some(reply) => reply,
                None => apply(tx, &client, limits, command_id, command)?,
            },
            (command, None) => apply(tx, &client, limits, command_id, command)?,
        },
    };
    if read || known {
        return done(reply);
    }
    let remembered = remember(tx, limits, &client, command_id, &content, &reply)?;
    // Past the memory's bound, what could take effect a second time does not take it once.
    let twice = matches!(
        command,
        Command::PostMessage(_) | Command::RenameBot(_) | Command::MakeDeviceLink
    );
    let applied = reply == accepted(false) || matches!(reply, Reply::DeviceLinkMade(_));
    done(if remembered || !twice || !applied {
        reply
    } else {
        rejected(CommandRejection::Busy)
    })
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
    reply: &Reply,
) -> Sql<bool> {
    let outcome = match reply {
        Reply::CommandRejected(r) => word(&r.reason)?,
        _ => "accepted".to_owned(),
    };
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

/// The id of the client with this key, a new one when the key is new. `None` when the service
/// knows as many clients as it may and has none to forget.
///
/// When a client was last seen only says which one to forget, and none is until it was gone for as
/// long as a command is remembered. So it is written down once in a 48th of that, each hour by
/// default, and a command that changes nothing else, a ping or a read, costs the disk nothing.
fn client(tx: &Tx<'_>, sender: &Sender, limits: &Limits) -> Sql<Option<ClientId>> {
    let known: Option<(String, i64)> = tx
        .sql
        .query_row(
            "SELECT client_id, last_seen FROM clients WHERE key_hash = ?1",
            [sender.key_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, seen)) = known {
        if tx.age.saturating_sub(seen) >= sender.remember / 48 {
            tx.sql.execute(
                "UPDATE clients SET last_seen = ?2 WHERE client_id = ?1",
                params![id, tx.age],
            )?;
        }
        return Ok(Some(ClientId(id)));
    }
    let count: i64 = tx
        .sql
        // The devices have a bound of their own, and strangers push none of them out.
        .query_row(
            "SELECT count(*) FROM clients
             WHERE client_id NOT IN (SELECT client_id FROM devices)",
            [],
            |r| r.get(0),
        )?;
    if count >= limits.clients_known as i64 {
        // The one seen longest ago, when that is longer than a command is remembered. It gets a
        // new id if it comes back, and loses nothing else but its approval tokens.
        let forgotten = tx.sql.execute(
            "DELETE FROM clients WHERE client_id =
               (SELECT client_id FROM clients WHERE remembered = 0 AND last_seen < ?1
                  AND client_id NOT IN (SELECT client_id FROM devices)
                ORDER BY last_seen LIMIT 1)",
            [tx.age.saturating_sub(sender.remember)],
        )?;
        if forgotten == 0 {
            return Ok(None);
        }
    }
    let id = ClientId(new_id("client"));
    tx.sql.execute(
        "INSERT INTO clients (client_id, key_hash, last_seen) VALUES (?1, ?2, ?3)",
        params![id.0, sender.key_hash, tx.age],
    )?;
    Ok(Some(id))
}

fn apply(
    tx: &mut Tx<'_>,
    client: &ClientId,
    limits: &Limits,
    id: &CommandId,
    command: &Command,
) -> Sql<Reply> {
    match command {
        Command::Hello(hello) => Ok(if hello.contract_version < OLDEST_VERSION {
            rejected(CommandRejection::UnsupportedVersion)
        } else {
            Reply::Welcome(Welcome {
                contract_version: SERVED_VERSION,
                oldest_contract_version: OLDEST_VERSION,
                client_id: client.clone(),
            })
        }),
        Command::Ping => Ok(accepted(false)),
        Command::ReadState => tx.state().map(Reply::StateRead),
        Command::ReadMessages(read) => read_messages(tx, limits, read),
        Command::ReadRequest(read) => read_request(tx, client, read),
        Command::ReadEndedRequests(read) => read_ended_requests(tx, limits, read),
        Command::PostMessage(post) => post_message(tx, limits, id, post),
        Command::MarkRead(mark) => mark_read(tx, mark),
        Command::RenameBot(rename) => rename_bot(tx, rename),
        Command::AnswerBotRequest(answer) => answer_request(tx, client, answer),
        Command::DismissAway(dismiss) => dismiss_away(tx, dismiss),
        // Version 1. No bot of this service opens an authorization, so none is found.
        Command::AnswerAuthorization(answer) => Ok(rejected(match answer.decision {
            Decision::Unknown(_) => CommandRejection::UnknownCommand,
            _ => CommandRejection::NotFound,
        })),
        // Version 4, from a client that is no device: answered as a service of version 3 answers a kind it
        // does not know. `of_device` answers one that is.
        Command::RemoveDevice(_)
        | Command::NoticeDevice(_)
        | Command::MakeDeviceLink
        | Command::EndDeviceLink(_)
        // Version 5, which this service does not serve to anyone yet.
        | Command::ReadFolders(_)
        | Command::MakeBot(_)
        | Command::ReadBotSettings(_)
        | Command::EditBot(_)
        | Command::NoticeBots(_)
        | Command::PauseBot(_)
        | Command::ResumeBot(_)
        | Command::RemoveBot(_)
        | Command::ReadRemovedBots(_)
        | Command::MakeChannel(_)
        | Command::EditChannel(_)
        | Command::RemoveChannel(_)
        | Command::MakeSpace(_)
        | Command::RenameSpace(_)
        | Command::RemoveSpace(_)
        | Command::Unknown(_) => Ok(rejected(CommandRejection::UnknownCommand)),
    }
}

/// Answers what only an authorised device may ask, or what one is told more about. None for the rest.
fn of_device(
    tx: &mut Tx<'_>,
    device: &Authorised,
    limits: &Limits,
    command: &Command,
) -> Sql<Option<Reply>> {
    let or_not_found = |already: Option<bool>| match already {
        Some(already) => accepted(already),
        None => rejected(CommandRejection::NotFound),
    };
    Ok(Some(match command {
        Command::ReadState => {
            let now = tx.moment();
            Reply::StateRead(StateRead {
                devices: Some(devices::list(tx)?),
                open_link_id: tx.links().open_of(&device.client, now, limits),
                ..tx.state()?
            })
        }
        Command::MakeDeviceLink => {
            match devices::make_link(tx, Some(&device.client), limits)? {
                Ok(link) => Reply::DeviceLinkMade(DeviceLinkMade {
                    link_id: link.id,
                    code: link.code,
                    ends_at: link.ends_at,
                    // The service has no outside address yet.
                    address: None,
                }),
                Err(NoLink::TooManyDevices) => rejected(CommandRejection::TooManyDevices),
                Err(NoLink::Busy) => rejected(CommandRejection::Busy),
            }
        }
        Command::EndDeviceLink(end) => {
            or_not_found(devices::end_link(tx, &device.client, &end.link_id, limits)?)
        }
        Command::RemoveDevice(remove) => match devices::remove(tx, &remove.client_id, limits)? {
            Removal::Done => Reply::DevicesRemoved(DevicesRemoved {
                client_ids: fits(List::new(vec![remove.client_id.clone()]))?,
            }),
            Removal::Already => accepted(true),
            Removal::NotFound => rejected(CommandRejection::NotFound),
        },
        Command::NoticeDevice(notice) if notice.client_id == device.client => {
            rejected(CommandRejection::Invalid)
        }
        Command::NoticeDevice(notice) => or_not_found(devices::notice(tx, &notice.client_id)?),
        _ => return Ok(None),
    }))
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
) -> Sql<Reply> {
    if !tx.has_channel(&post.channel_id)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    // Nothing was ever uploaded to this service, so an attachment names nothing it holds.
    if !post.attachments.is_empty() {
        return Ok(rejected(CommandRejection::NotFound));
    }
    if is_blank(&post.text) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if tx.full {
        return Ok(rejected(CommandRejection::SpaceFull));
    }
    let bots: Vec<BotId> = tx
        .sql
        .prepare("SELECT bot_id FROM channel_bots WHERE channel_id = ?1 ORDER BY ord")?
        .query_map([&post.channel_id.0], |r| Ok(BotId(r.get(0)?)))?
        .collect::<Sql<_>>()?;
    for bot in &bots {
        let waiting: i64 = tx.sql.query_row(
            "SELECT count(*) FROM deliveries WHERE bot_id = ?1",
            [&bot.0],
            |r| r.get(0),
        )?;
        if waiting >= limits.deliveries_waiting as i64 {
            return Ok(rejected(CommandRejection::Busy));
        }
    }
    let message = Message {
        message_id: MessageId(new_id("msg")),
        channel_id: post.channel_id.clone(),
        author: Author::Person(PersonAuthor {
            person_id: tx.facts.owner.clone(),
        }),
        sent_at: tx.now.timestamp(),
        text: post.text.clone(),
        attachments: List::default(),
        reply_to: None,
        command_id: Some(id.clone()),
        state: MessageState::Complete,
        failure: None,
    };
    tx.sql.execute(
        "INSERT INTO messages (message_id, channel_id, sent_at, text, length, state, command_id)
         VALUES (?1, ?2, ?3, ?4, ?5, 'complete', ?6)",
        params![
            message.message_id.0,
            message.channel_id.0,
            message.sent_at.0,
            message.text.as_str(),
            message.text.chars().count() as i64,
            id.0
        ],
    )?;
    let ord = tx.sql.last_insert_rowid();
    for bot in &bots {
        tx.deliver(
            bot,
            &Body::Message {
                channel: message.channel_id.clone(),
                message: message.message_id.clone(),
                text: message.text.as_str().to_owned(),
            },
        )?;
    }
    tx.emit(Event::MessageCreated(MessageCreated { message }))?;
    tx.preview_changed(&post.channel_id, ord)?;
    tx.tell_full(limits.stored_bytes)?;
    Ok(accepted(false))
}

fn mark_read(tx: &mut Tx<'_>, mark: &MarkRead) -> Sql<Reply> {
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
            Answer::ApproveOnce,
        ),
        RequestReply::ApproveForSession(a) => (
            approves(Approval::ApproveForSession),
            Some(&a.approval_token),
            RequestAnswer::ApproveForSession,
            Answer::ApproveForSession,
        ),
        RequestReply::Reply(r) => (
            approves(Approval::Reply),
            Some(&r.approval_token),
            RequestAnswer::Reply,
            Answer::Reply(r.replies.to_vec()),
        ),
        RequestReply::Deny => (
            refuses(Refusal::Deny),
            None,
            RequestAnswer::Deny,
            Answer::Deny,
        ),
        RequestReply::DenyWithNote(n) => (
            refuses(Refusal::DenyWithNote),
            None,
            RequestAnswer::DenyWithNote,
            Answer::DenyWithNote(n.note.as_str().to_owned()),
        ),
        RequestReply::CancelTask => (
            refuses(Refusal::CancelTask),
            None,
            RequestAnswer::CancelTask,
            Answer::CancelTask,
        ),
        RequestReply::Dismiss => (
            refuses(Refusal::Dismiss),
            None,
            RequestAnswer::Dismiss,
            Answer::Dismiss,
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
    if let Answer::Reply(replies) = &answer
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
    tx.sql.execute(
        "UPDATE requests SET request = NULL, resolution = ?2 WHERE request_id = ?1",
        [&request_id.0, &json(&resolution)?],
    )?;
    tx.emit(Event::BotRequestResolved(BotRequestResolved {
        request_id: request_id.clone(),
        channel_id: channel_id.clone(),
        resolution,
    }))
    .map(drop)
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

    /// A ping every few seconds and a read cost no write, and a client that is there all along is
    /// not taken for one that left.
    #[test]
    fn a_client_that_only_asks_costs_one_write_in_a_long_while() {
        let dir = tempfile::tempdir().expect("a folder");
        let mut store = Store::open(&dir.path().join("s/c.db"), Clock::system()).expect("a store");
        let name = |s| Text::new(s).expect("short");
        store
            .seed(&Seed::empty(name("s"), Text::new("m").expect("short")))
            .expect("seeded");
        let facts = store.facts().expect("a space");
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        const HOUR: i64 = 3_600_000;
        let sender = Sender {
            key_hash: [7; 32],
            greeted: true,
            device: None,
            remember: 48 * HOUR,
        };
        let start = tx.age;
        let mut asks = |after: i64, command: Command| {
            tx.age = start + after;
            let before = tx.sql.total_changes();
            let envelope = CommandEnvelope {
                command_id: CommandId("x".repeat(22)),
                command,
            };
            answer(&mut tx, &sender, &Limits::default(), &envelope).expect("answered");
            tx.sql.total_changes() - before
        };
        assert_eq!(asks(0, Command::Ping), 1, "a new client is recorded");
        assert_eq!(asks(10_000, Command::Ping), 0);
        assert_eq!(asks(HOUR - 1, Command::ReadState), 0);
        assert_eq!(asks(HOUR, Command::Ping), 1);
        assert_eq!(asks(HOUR + 10_000, Command::Ping), 0);
        assert_eq!(asks(2 * HOUR, Command::Ping), 1);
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
                    "INSERT INTO clients VALUES (?1, CAST(?1 AS BLOB), 0, 3)",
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
