//! What the service tells its clients.

use crate::bot::{Bot, BotActivity, SpaceProfile};
use crate::bounded::{List, Text, TextMap};
use crate::bounds::{
    ATTACHMENTS_MAX, AWAY_COUNTS_MAX, BOTS_MAX, CHANNELS_MAX, EMOJI_MAX, MESSAGE_TEXT_MAX,
    OPEN_REQUESTS_MAX, PAGE_MAX, REACTIONS_MAX, SUMMARY_MAX,
};
use crate::command::AttachmentRef;
use crate::message::{Channel, Message};
use crate::open::{Member, open_enum};
use crate::request::{BotRequest, Resolution};
use crate::scalar::{
    AuthorizationId, BotId, BotRequestId, ChannelId, CommandId, MessageId, PersonId, TaskId,
    Timestamp, Uint64,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// One event in the stream the service sends to a client.
///
/// - Each connection gets its own stream, and the stream starts with a `stateRead`. Its `seq` is
///   the position of the state it carries. The client replaces everything it holds with that
///   state, drops the history pages it held, and takes that `seq` as the last one applied.
/// - `seq` is a position in the space's history, the same on every connection. It grows
///   strictly within one stream and can skip numbers. A client that sees another event with a
///   `seq` at or below the last one it applied ignores it. So a state read and then the stream
///   after it leave no hole and apply nothing twice.
/// - `at` is when the service recorded the event. Order events by `seq`, never by `at`.
/// - After a lost connection the client connects again, which reads the state again, and asks
///   again for the history pages it shows.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EventEnvelope {
    pub seq: Uint64,
    pub at: Timestamp,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    MessageAdded(MessageAdded),
    MessageDelta(MessageDelta),
    TaskStateChanged(TaskStateChanged),
    AuthorizationPending(AuthorizationPending),
    StateRead(StateRead),
    MessagesRead(MessagesRead),
    MessageCreated(MessageCreated),
    MessageFinished(MessageFinished),
    MessageFailed(MessageFailed),
    UnreadChanged(UnreadChanged),
    BotChanged(BotChanged),
    BotActivityChanged(BotActivityChanged),
    BotRequestOpened(BotRequestOpened),
    BotRequestResolved(BotRequestResolved),
    CommandRejected(CommandRejected),
    /// A kind this build does not know, sent by a newer service. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// A message was added to a channel.
///
/// Version 1. From version 2 the service sends [`MessageCreated`], which carries the message's
/// own time, its state, and the command that posted it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageAdded {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub author: Author,
    pub text: Text<MESSAGE_TEXT_MAX>,
    pub attachments: List<AttachmentRef, ATTACHMENTS_MAX>,
    /// Absent when the message answers nothing in particular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MessageId>,
    /// Always present. Null until the message is edited.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Timestamp>")]
    pub edited_at: Option<Timestamp>,
    /// From an emoji to the reactions made with it.
    pub reactions: TextMap<Reaction, REACTIONS_MAX, EMOJI_MAX>,
}

/// Who wrote a message.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Author {
    Person(PersonAuthor),
    Bot(BotAuthor),
    /// A kind of author this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonAuthor {
    pub person_id: PersonId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotAuthor {
    pub bot_id: BotId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub count: u32,
    pub by_me: bool,
}

/// More text for a message that a bot is still writing. Append `delta` to what came before. A
/// client that does not hold the message ignores it: the next history page holds the text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageDelta {
    pub message_id: MessageId,
    pub delta: Text<MESSAGE_TEXT_MAX>,
}

/// A task moved to another state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskStateChanged {
    pub task_id: TaskId,
    pub bot_id: BotId,
    pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum TaskState {
    Waiting,
    Running,
    Suspended(Suspension),
    Finished,
    /// A state this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suspension {
    pub reason: SuspendReason,
}

open_enum!(
    SuspendReason {
        /// The task needs an answer to an authorization.
        AwaitingAuthorization = "awaitingAuthorization",
        RateLimited = "rateLimited",
        /// The engine that runs the task cannot be reached.
        ServerOffline = "serverOffline",
    }
);

/// A bot waits for an answer to an authorization.
///
/// Version 1. From version 2 the service sends [`BotRequestOpened`] instead.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizationPending {
    pub authorization_id: AuthorizationId,
    pub task_id: TaskId,
    pub bot_id: BotId,
    /// What the bot wants to do, written for a person to judge.
    pub summary: Text<SUMMARY_MAX>,
}

/// The state of the space as the owner sees it, at this event's `seq`. The first event on every
/// connection. It holds no message history: a client reads that in pages with `readMessages`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StateRead {
    pub space: SpaceProfile,
    /// The person signed in on this connection. A message whose author is this person is the
    /// owner's own.
    pub owner: PersonId,
    pub bots: List<Bot, BOTS_MAX>,
    pub channels: List<Channel, CHANNELS_MAX>,
    /// Every request still open, oldest first.
    pub requests: List<BotRequest, OPEN_REQUESTS_MAX>,
    /// Always present. What happened while the owner was away. Null when there is nothing to
    /// tell.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<AwayNotice>")]
    pub away: Option<AwayNotice>,
}

/// What happened while the owner was away, counted by kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AwayNotice {
    /// When the owner was last here.
    pub since: Timestamp,
    /// One count per kind, each kind at most once. A kind with nothing to count is left out.
    pub counts: List<AwayCount, AWAY_COUNTS_MAX>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AwayCount {
    pub kind: AwayKind,
    pub count: u32,
}

open_enum!(
    /// What a notice after time away counts.
    AwayKind {
        /// Messages the bots wrote.
        Messages = "messages",
        /// Requests the bots opened.
        Requests = "requests",
        /// Tasks that finished.
        TasksFinished = "tasksFinished",
        /// Things that failed: a task, a routine, a message.
        Failures = "failures",
    }
);

/// A page of a channel's history, in answer to `readMessages`. Sent only to the connection
/// that asked. It holds the messages as they are at this event's `seq`: it replaces what the
/// client held of them, and events after it apply on top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessagesRead {
    /// The `readMessages` this answers.
    pub command_id: CommandId,
    pub channel_id: ChannelId,
    /// Oldest first.
    pub messages: List<Message, PAGE_MAX>,
    /// Older messages exist before the first one here.
    pub has_older: bool,
}

/// A message appeared in a channel. When its state is `writing`, a bot started it: its text
/// grows with `messageDelta`, and `messageFinished` or `messageFailed` ends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageCreated {
    pub message: Message,
}

/// A bot finished writing a message. Its text is what the client holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFinished {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
}

/// A bot stopped writing a message before it finished. Its text stays as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFailed {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
}

/// A channel's unread count or read marker moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnreadChanged {
    pub channel_id: ChannelId,
    pub unread: u32,
    /// Always present. Null when the owner read nothing in the channel.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessageId>")]
    pub read_up_to: Option<MessageId>,
}

/// A bot was added, or its name, role, look, or pin changed. Replaces what the client held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotChanged {
    pub bot: Bot,
}

/// A bot started doing something else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotActivityChanged {
    pub bot_id: BotId,
    pub activity: BotActivity,
}

/// A bot asks its owner something and waits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequestOpened {
    pub request: BotRequest,
}

/// A request no longer waits. Every client removes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequestResolved {
    pub request_id: BotRequestId,
    pub channel_id: ChannelId,
    pub resolution: Resolution,
}

/// The service did not apply a command. Sent only to the connection that sent it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandRejected {
    pub command_id: CommandId,
    pub reason: CommandRejection,
}

open_enum!(
    /// Why the service did not apply a command.
    CommandRejection {
        /// The service does not know the command's kind, or a kind inside it.
        UnknownCommand = "unknownCommand",
        /// It names something that does not exist, or that this client cannot see.
        NotFound = "notFound",
        /// An answer the request does not offer, or a request that no longer waits.
        NotOffered = "notOffered",
        /// Anything else the command breaks: a reply that misses a required question, for one.
        Invalid = "invalid",
        /// The service cannot take it now. The only reason to send the same command again later,
        /// with the same `commandId`.
        Busy = "busy",
    }
);

impl<'de> Deserialize<'de> for EventEnvelope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            seq: Uint64,
            at: Timestamp,
            event: Event,
        }
        let Fields { seq, at, event } = crate::frame::read_root(d)?;
        Ok(Self { seq, at, event })
    }
}

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "type")?;
        Ok(match member.kind.as_str() {
            "messageAdded" => Self::MessageAdded(member.known()?),
            "messageDelta" => Self::MessageDelta(member.known()?),
            "taskStateChanged" => Self::TaskStateChanged(member.known()?),
            "authorizationPending" => Self::AuthorizationPending(member.known()?),
            "stateRead" => Self::StateRead(member.known()?),
            "messagesRead" => Self::MessagesRead(member.known()?),
            "messageCreated" => Self::MessageCreated(member.known()?),
            "messageFinished" => Self::MessageFinished(member.known()?),
            "messageFailed" => Self::MessageFailed(member.known()?),
            "unreadChanged" => Self::UnreadChanged(member.known()?),
            "botChanged" => Self::BotChanged(member.known()?),
            "botActivityChanged" => Self::BotActivityChanged(member.known()?),
            "botRequestOpened" => Self::BotRequestOpened(member.known()?),
            "botRequestResolved" => Self::BotRequestResolved(member.known()?),
            "commandRejected" => Self::CommandRejected(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_EVENT)?),
        })
    }
}

impl<'de> Deserialize<'de> for Author {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "person" => Self::Person(member.known()?),
            "bot" => Self::Bot(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_AUTHOR)?),
        })
    }
}

impl<'de> Deserialize<'de> for TaskState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "state")?;
        Ok(match member.kind.as_str() {
            "waiting" => Self::Waiting,
            "running" => Self::Running,
            "suspended" => Self::Suspended(member.known()?),
            "finished" => Self::Finished,
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_TASK_STATE)?),
        })
    }
}
