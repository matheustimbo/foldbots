//! What a client asks the service to do.

use crate::bounded::{List, Text};
use crate::bounds::{
    ATTACHMENTS_MAX, BOT_NAME_MAX, MEDIA_TYPE_MAX, MESSAGE_TEXT_MAX, SHA256_HEX_MAX,
};
use crate::open::{Member, open_enum};
use crate::request::RequestReply;
use crate::scalar::{
    AttachmentId, AuthorizationId, BotId, BotRequestId, ChannelId, CommandId, MessageId, Uint64,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// One command from a client.
///
/// The client picks the command id. Sending the same envelope again, after a lost connection or
/// a timeout, has the effect of sending it once: the service recognizes the id and does not
/// apply the command a second time.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandEnvelope {
    pub command_id: CommandId,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    PostMessage(PostMessage),
    AnswerAuthorization(AnswerAuthorization),
    RenameBot(RenameBot),
    ReadMessages(ReadMessages),
    MarkRead(MarkRead),
    AnswerBotRequest(AnswerBotRequest),
    /// A kind this build does not know, sent by a newer client. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// Post a message to a channel, as the person using the client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PostMessage {
    pub channel_id: ChannelId,
    pub text: Text<MESSAGE_TEXT_MAX>,
    /// Uploaded beforehand. The message carries only references.
    pub attachments: List<AttachmentRef, ATTACHMENTS_MAX>,
}

/// Content stored apart from the message that refers to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRef {
    pub attachment_id: AttachmentId,
    pub media_type: Text<MEDIA_TYPE_MAX>,
    pub size_bytes: Uint64,
    /// Lowercase hex of the SHA-256 of the content.
    pub sha256: Text<SHA256_HEX_MAX>,
}

/// Answer an authorization that a bot is waiting on.
///
/// Version 1. From version 2 a client answers a [`BotRequest`](crate::BotRequest) with
/// [`AnswerBotRequest`] instead.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnswerAuthorization {
    pub authorization_id: AuthorizationId,
    pub decision: Decision,
}

open_enum!(
    Decision {
        Approve = "approve",
        Deny = "deny",
    }
);

/// Give a bot a new display name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenameBot {
    pub bot_id: BotId,
    pub name: Text<BOT_NAME_MAX>,
}

/// Read a page of a channel's history. The service answers on this connection only, with a
/// `messagesRead` that carries this command's id.
///
/// A page holds at most [`PAGE_MAX`](crate::bounds::PAGE_MAX) messages, oldest first, and ends at the newest message the
/// service holds when it reads. Without `before`, it is the newest page. With `before`, it
/// holds the messages just older than that one. A client asks for older history by sending the
/// oldest message it holds as `before`, until a page says `hasOlder: false`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadMessages {
    pub channel_id: ChannelId,
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<MessageId>,
}

/// Mark a channel read up to a message, and every message before it. The service moves the
/// marker only forward, and sends `unreadChanged` to every client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MarkRead {
    pub channel_id: ChannelId,
    pub up_to: MessageId,
}

/// Answer a request a bot waits on, with one of the answers the request offers.
///
/// The first answer wins, from whichever client or app it comes. The service sends
/// `botRequestResolved` to every client, and `commandRejected` to a client whose answer came
/// too late or was not offered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnswerBotRequest {
    pub request_id: BotRequestId,
    pub reply: RequestReply,
}

impl<'de> Deserialize<'de> for CommandEnvelope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            command_id: CommandId,
            command: Command,
        }
        let Fields {
            command_id,
            command,
        } = crate::frame::read_root(d)?;
        Ok(Self {
            command_id,
            command,
        })
    }
}

impl<'de> Deserialize<'de> for Command {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "type")?;
        Ok(match member.kind.as_str() {
            "postMessage" => Self::PostMessage(member.known()?),
            "answerAuthorization" => Self::AnswerAuthorization(member.known()?),
            "renameBot" => Self::RenameBot(member.known()?),
            "readMessages" => Self::ReadMessages(member.known()?),
            "markRead" => Self::MarkRead(member.known()?),
            "answerBotRequest" => Self::AnswerBotRequest(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_COMMAND)?),
        })
    }
}
