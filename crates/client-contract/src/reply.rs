//! What the service answers to one command, on the connection that sent it.

use crate::bot::{Bot, SpaceProfile};
use crate::bounded::List;
use crate::bounds::{BOTS_MAX, CHANNELS_MAX, ENDED_REQUESTS_MAX, OPEN_REQUESTS_MAX, PAGE_MAX};
use crate::event::{AwayNotice, EventEnvelope};
use crate::message::{Channel, Message};
use crate::open::{Member, open_enum};
use crate::request::{BotRequest, EndedRequest, RequestSummary};
use crate::scalar::{ApprovalToken, ChannelId, ClientId, CommandId, PersonId, Timestamp, Uint64};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// One frame from the service: an event of the space's history, which has a `seq`, or the reply
/// to a command, which has a `commandId`. A frame with both or neither is refused.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ServiceFrame {
    Event(EventEnvelope),
    Reply(ReplyEnvelope),
}

/// The keys that tell the members of [`ServiceFrame`] apart, in the order of its members.
const SERVICE_FRAME_KEYS: [&str; 2] = ["seq", "commandId"];

impl JsonSchema for ServiceFrame {
    fn schema_name() -> Cow<'static, str> {
        "ServiceFrame".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "One frame from the service: an event of the space's history, which has a `seq`, or the reply\nto a command, which has a `commandId`. A frame with both or neither is refused.",
            "oneOf": [
                generator.subschema_for::<EventEnvelope>(),
                generator.subschema_for::<ReplyEnvelope>(),
            ],
            "x-keys": SERVICE_FRAME_KEYS,
        })
    }
}

impl ServiceFrame {
    /// Reads a frame from the service from its text, as a client reads one: the scan in `frame.rs`, then the types.
    pub fn from_text(text: &str) -> Result<Self, crate::FrameError> {
        crate::frame::from_text(text)
    }
}

impl<'de> Deserialize<'de> for ServiceFrame {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        let Value::Object(o) = &value else {
            return Err(D::Error::custom("expected an object"));
        };
        let [seq, command_id] = SERVICE_FRAME_KEYS.map(|key| o.contains_key(key));
        match (seq, command_id) {
            (true, false) => serde_json::from_value(value).map(Self::Event),
            (false, true) => serde_json::from_value(value).map(Self::Reply),
            _ => return Err(D::Error::custom("expected exactly one of seq, commandId")),
        }
        .map_err(D::Error::custom)
    }
}

/// The one reply to a command, sent only to the connection that sent it. It has no `seq`: it is
/// not part of the space's history. See [`EventEnvelope`](crate::EventEnvelope) for how a reply
/// that reads the state or a page sits among the events.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplyEnvelope {
    /// The command this answers.
    pub command_id: CommandId,
    pub at: Timestamp,
    pub reply: Reply,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Reply {
    Welcome(Welcome),
    StateRead(StateRead),
    MessagesRead(MessagesRead),
    RequestRead(RequestRead),
    CommandAccepted(CommandAccepted),
    CommandRejected(CommandRejected),
    EndedRequestsRead(EndedRequestsRead),
    /// A kind this build does not know, sent by a newer service. Keeps every field that arrived.
    /// The command it answers is answered, and was not rejected.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// The answer to `hello`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    /// The newest contract version the service speaks. A client older than it gets every new
    /// kind and value as unknown, and the service answers its commands as that client's version
    /// defines them.
    pub contract_version: u32,
    /// The oldest contract version the service still serves. A client older than it gets
    /// `commandRejected` with `unsupportedVersion` instead of `welcome`.
    pub oldest_contract_version: u32,
    /// This client's id, assigned by the service and the same on every connection the client
    /// makes. `botRequestResolved` names the client that answered by it.
    pub client_id: ClientId,
}

/// The state of the space as the owner sees it, in answer to `readState`. It holds no message
/// history: a client reads that in pages with `readMessages`. The client replaces everything it
/// holds with it, drops the pages it held, and takes `position` as the last `seq` it applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StateRead {
    /// The `seq` of the newest event this state holds.
    pub position: Uint64,
    pub space: SpaceProfile,
    /// The person signed in on this connection. A message whose author is this person is the
    /// owner's own.
    pub owner: PersonId,
    pub bots: List<Bot, BOTS_MAX>,
    pub channels: List<Channel, CHANNELS_MAX>,
    /// Every request still open, oldest first.
    pub requests: List<RequestSummary, OPEN_REQUESTS_MAX>,
    /// Always present. What happened while the owner was away. Null when there is nothing to
    /// tell.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<AwayNotice>")]
    pub away: Option<AwayNotice>,
    /// The space is full, as [`SpaceFullChanged`](crate::SpaceFullChanged) says. Absent from a
    /// service older than version 3, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_full: Option<bool>,
}

/// A page of a channel's history, in answer to `readMessages`. It holds the messages as they are
/// at `position`: it replaces what the client held of them, and the events after it apply on
/// top.
///
/// The newest page replaces the history the client holds. An older page, the answer to a read
/// with `before`, goes in front of that message, in place of anything the client held before
/// it. A client that no longer holds the `before` message when the reply arrives, because a
/// `stateRead` dropped its pages or a newest page replaced them without it, drops the reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessagesRead {
    /// The `seq` of the newest event this page holds. Every event sent before this reply on the
    /// connection is at or below it, every event after it above. The client does not take it as
    /// the last `seq` applied: only `stateRead` sets that.
    pub position: Uint64,
    pub channel_id: ChannelId,
    /// Oldest first.
    pub messages: List<Message, PAGE_MAX>,
    /// Older messages exist before the first one here.
    pub has_older: bool,
}

/// A page of a channel's requests that no longer wait, in answer to `readEndedRequests`. It holds
/// them as they are at `position`, and events apply on top as they do for a page of messages:
/// `botRequestResolved` adds one, in the order they were opened. While `hasOlder` is true, one that
/// was opened before the first one held is not added: it comes with the older page, in its place.
/// In front, it would be the `before` of the next read, which skips what lies between.
///
/// The newest page replaces the ended requests the client holds of the channel. An older page
/// goes in front of the request it was read with, and is dropped when the client no longer holds
/// that one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndedRequestsRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    pub channel_id: ChannelId,
    /// The one opened first comes first.
    pub requests: List<EndedRequest, ENDED_REQUESTS_MAX>,
    /// Requests opened before the first one here ended too.
    pub has_older: bool,
}

/// An open request, whole, in answer to `readRequest`. A request never changes, so it needs no
/// position: the client holds it until `botRequestResolved`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestRead {
    pub request: BotRequest,
    /// Made by the service for this request, this client, and this read. An answer that approves
    /// returns it. A token from each read of the request by this client stays good until the
    /// request ends; one made for another request or another client is not.
    pub approval_token: ApprovalToken,
}

/// The service applied the command, or had applied it already.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandAccepted {
    /// The service had applied a command with this id before: this is a repeat, and nothing
    /// happened again.
    pub already_applied: bool,
}

/// The service did not apply the command, and never will under this id, except when the reason
/// is `busy`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandRejected {
    pub reason: CommandRejection,
}

open_enum!(
    /// Why the service did not apply a command. A client treats a reason it does not know as a
    /// refusal it must not retry.
    CommandRejection {
        /// The service does not know the command's kind, or a kind or value inside it.
        UnknownCommand = "unknownCommand",
        /// The client's contract version is older than the oldest the service serves. The
        /// service closes the connection.
        UnsupportedVersion = "unsupportedVersion",
        /// The connection has not said `hello` yet.
        HelloFirst = "helloFirst",
        /// It names something that does not exist, or that this client cannot see.
        NotFound = "notFound",
        /// An answer the request does not offer, to a request that still waits.
        NotOffered = "notOffered",
        /// The request no longer waits: another client, the engine's app, or time ended it. The
        /// service says this first: an answer to an ended request gets `requestEnded`, whether
        /// the request offered that answer or not.
        RequestEnded = "requestEnded",
        /// An approval the service cannot tie to the request shown whole to this client: it
        /// carries no approval token the service made for this request and this client, or this
        /// client's contract version cannot show the request's detail. Said after
        /// `requestEnded` and `notOffered`.
        NotShown = "notShown",
        /// This client used the id before, for another command. A service may answer a read
        /// (`readState`, `readMessages`, `readRequest`, `readEndedRequests`), a `ping`, or a
        /// `hello` whose id it saw before without saying so: it changes nothing, so there is
        /// nothing a repeat could do twice.
        IdReused = "idReused",
        /// Anything else the command breaks: a command id that is too short, a text that is
        /// [blank](crate::is_blank), or a reply that misses a required question.
        Invalid = "invalid",
        /// The space is full, and the command is a message, which takes room. The owner's messages
        /// are refused like a bot's: see [`SpaceFullChanged`](crate::SpaceFullChanged). The same
        /// id stays refused. Once there is room, the text goes again as a new command.
        SpaceFull = "spaceFull",
        /// The service cannot take it now, and recorded nothing. Send the same envelope again
        /// later, with the same `commandId`. The only reason to retry.
        Busy = "busy",
    }
);

impl ReplyEnvelope {
    /// Reads a reply from its text, as a client reads one: the scan in `frame.rs`, then the types.
    pub fn from_text(text: &str) -> Result<Self, crate::FrameError> {
        crate::frame::from_text(text)
    }
}

impl<'de> Deserialize<'de> for ReplyEnvelope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            command_id: CommandId,
            at: Timestamp,
            reply: Reply,
        }
        let Fields {
            command_id,
            at,
            reply,
        } = Fields::deserialize(d)?;
        Ok(Self {
            command_id,
            at,
            reply,
        })
    }
}

impl<'de> Deserialize<'de> for Reply {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "type")?;
        Ok(match member.kind.as_str() {
            "welcome" => Self::Welcome(member.known()?),
            "stateRead" => Self::StateRead(member.known()?),
            "messagesRead" => Self::MessagesRead(member.known()?),
            "requestRead" => Self::RequestRead(member.known()?),
            "commandAccepted" => Self::CommandAccepted(member.known()?),
            "commandRejected" => Self::CommandRejected(member.known()?),
            "endedRequestsRead" => Self::EndedRequestsRead(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_REPLY)?),
        })
    }
}
