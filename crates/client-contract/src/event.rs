//! What the service tells its clients.

use crate::bounded::{List, Text, TextMap};
use crate::bounds::{ATTACHMENTS_MAX, EMOJI_MAX, MESSAGE_TEXT_MAX, REACTIONS_MAX, SUMMARY_MAX};
use crate::command::AttachmentRef;
use crate::open::Member;
use crate::scalar::{
    AuthorizationId, BotId, ChannelId, MessageId, PersonId, TaskId, Timestamp, Uint64,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// One event in the stream the service sends to a client.
///
/// - `seq` grows strictly within one stream. It can skip numbers. A client that sees a `seq`
///   at or below the last one it applied ignores the event.
/// - `at` is when the service recorded the event. Order events by `seq`, never by `at`.
/// - A client does not rely on seeing every event. After a reconnect it reads the current state
///   again and then follows the stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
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
    /// A kind this build does not know, sent by a newer service. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// A message was added to a channel.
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

/// More text for a message that a bot is still writing. Append `delta` to what came before.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SuspendReason {
    /// The task needs an answer to an authorization.
    AwaitingAuthorization,
    RateLimited,
    /// The T3 Code server that runs the task cannot be reached.
    ServerOffline,
    /// A value this build does not know, sent by a newer service.
    #[serde(untagged)]
    Unknown(String),
}

/// A bot waits for an answer to an authorization.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizationPending {
    pub authorization_id: AuthorizationId,
    pub task_id: TaskId,
    pub bot_id: BotId,
    /// What the bot wants to do, written for a person to judge.
    pub summary: Text<SUMMARY_MAX>,
}

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "type")?;
        Ok(match member.kind.as_str() {
            "messageAdded" => Self::MessageAdded(member.known()?),
            "messageDelta" => Self::MessageDelta(member.known()?),
            "taskStateChanged" => Self::TaskStateChanged(member.known()?),
            "authorizationPending" => Self::AuthorizationPending(member.known()?),
            _ => Self::Unknown(member.fields),
        })
    }
}

impl<'de> Deserialize<'de> for Author {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "person" => Self::Person(member.known()?),
            "bot" => Self::Bot(member.known()?),
            _ => Self::Unknown(member.fields),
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
            _ => Self::Unknown(member.fields),
        })
    }
}

impl<'de> Deserialize<'de> for SuspendReason {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        Ok(match value.as_str() {
            "awaitingAuthorization" => Self::AwaitingAuthorization,
            "rateLimited" => Self::RateLimited,
            "serverOffline" => Self::ServerOffline,
            _ => Self::Unknown(value),
        })
    }
}
