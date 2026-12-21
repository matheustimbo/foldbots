//! What each command does, and the memory of the commands a client sent.

use crate::engine::{Answer, Body, Key};
use crate::limits::Limits;
use crate::space::{Tx, digest, json, new_id, parse};
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

/// The oldest contract version the service serves.
pub const OLDEST_VERSION: u32 = 2;
/// The least characters of a command id. The contract leaves this check to the service.
const COMMAND_ID_MIN: usize = 22;

/// Who sent a command, and where its connection stands.
pub(crate) struct Sender {
    pub key_hash: [u8; 32],
    /// The connection said `hello`, and was welcomed.
    pub greeted: bool,
}

pub(crate) struct Answered {
    pub reply: Reply,
    /// The command was a `hello` the service welcomed.
    pub welcomed: bool,
}

fn rejected(reason: CommandRejection) -> Reply {
    Reply::CommandRejected(CommandRejected { reason })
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
    let content = digest(json(command)?.as_bytes());
    let before: Option<([u8; 32], String)> = tx
        .sql
        .query_row(
            "SELECT digest, outcome FROM commands WHERE client_id = ?1 AND command_id = ?2",
            [&client.0, &command_id.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if early {
        if before.is_none() {
            // Rejected for good under this id, like any other rejection.
            return done(remember(
                tx,
                limits,
                &client,
                command_id,
                &content,
                rejected(CommandRejection::HelloFirst),
            )?);
        }
        return done(rejected(CommandRejection::HelloFirst));
    }
    match before {
        Some((digest, _)) if digest != content => done(rejected(CommandRejection::IdReused)),
        Some((_, outcome)) => match outcome.as_str() {
            "accepted" => done(accepted(true)),
            "read" => done(apply(tx, &client, limits, command_id, command)?),
            reason => done(rejected(parse(&json(&reason)?)?)),
        },
        None => {
            let reply = apply(tx, &client, limits, command_id, command)?;
            done(remember(tx, limits, &client, command_id, &content, reply)?)
        }
    }
}

/// Records how the command was answered, for a resend. `busy` is not recorded, and a client
/// whose memory is full gets it.
fn remember(
    tx: &Tx<'_>,
    limits: &Limits,
    client: &ClientId,
    command: &CommandId,
    content: &[u8; 32],
    reply: Reply,
) -> Sql<Reply> {
    let outcome = match &reply {
        Reply::CommandRejected(r) if r.reason == CommandRejection::Busy => return Ok(reply),
        Reply::CommandRejected(r) => parse(&json(&r.reason)?)?,
        Reply::CommandAccepted(_) => "accepted".to_owned(),
        _ => "read".to_owned(),
    };
    let room = tx.sql.execute(
        "UPDATE clients SET remembered = remembered + 1 WHERE client_id = ?1 AND remembered < ?2",
        params![client.0, limits.commands_remembered as i64],
    )?;
    if room == 0 {
        return Ok(rejected(CommandRejection::Busy));
    }
    tx.sql.execute(
        "INSERT INTO commands (client_id, command_id, digest, outcome, at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![client.0, command.0, content, outcome, tx.now.0],
    )?;
    Ok(reply)
}

/// Forgets the commands sent before `limit`.
pub(crate) fn forget(tx: &Tx<'_>, limit: i64) -> Sql<()> {
    let forgotten = tx
        .sql
        .execute("DELETE FROM commands WHERE at < ?1", [limit])?;
    if forgotten > 0 {
        tx.sql.execute(
            "UPDATE clients SET remembered =
               (SELECT count(*) FROM commands WHERE client_id = clients.client_id)",
            [],
        )?;
    }
    Ok(())
}

/// The id of the client with this key, a new one when the key is new. `None` when the service
/// knows as many clients as it may and has none to forget.
fn client(tx: &Tx<'_>, sender: &Sender, limits: &Limits) -> Sql<Option<ClientId>> {
    let known: Option<String> = tx
        .sql
        .query_row(
            "UPDATE clients SET last_seen = ?2 WHERE key_hash = ?1 RETURNING client_id",
            params![sender.key_hash, tx.now.0],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = known {
        return Ok(Some(ClientId(id)));
    }
    let count: i64 = tx
        .sql
        .query_row("SELECT count(*) FROM clients", [], |r| r.get(0))?;
    if count >= limits.clients_known as i64 {
        // The one seen longest ago with no command left to remember. It gets a new id if it
        // comes back, and loses nothing else but its approval tokens.
        let forgotten = tx.sql.execute(
            "DELETE FROM clients WHERE client_id =
               (SELECT client_id FROM clients WHERE remembered = 0 ORDER BY last_seen LIMIT 1)",
            [],
        )?;
        if forgotten == 0 {
            return Ok(None);
        }
    }
    let id = ClientId(new_id("client"));
    tx.sql.execute(
        "INSERT INTO clients (client_id, key_hash, last_seen) VALUES (?1, ?2, ?3)",
        params![id.0, sender.key_hash, tx.now.0],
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
                contract_version: CONTRACT_VERSION,
                oldest_contract_version: OLDEST_VERSION,
                client_id: client.clone(),
            })
        }),
        Command::ReadState => tx.state().map(Reply::StateRead),
        Command::ReadMessages(read) => read_messages(tx, limits, read),
        Command::ReadRequest(read) => read_request(tx, client, read),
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
        Command::Unknown(_) => Ok(rejected(CommandRejection::UnknownCommand)),
    }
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
    if post.text.trim().is_empty() {
        return Ok(rejected(CommandRejection::Invalid));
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
    if rename.name.trim().is_empty() {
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
    let key: Key = parse(&json(&key)?)?;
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

/// Ends a request that waits, and tells every client.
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
        let words = reply
            .own_words
            .as_ref()
            .is_some_and(|w| !w.trim().is_empty());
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
