//! What a client asks the service to do.

use crate::bounded::{List, Text};
use crate::bounds::{
    ATTACHMENTS_MAX, BOT_NAME_MAX, MEDIA_TYPE_MAX, MESSAGE_TEXT_MAX, SHA256_HEX_MAX,
};
use crate::open::Member;
use crate::scalar::{AttachmentId, AuthorizationId, BotId, ChannelId, CommandId, Uint64};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// One command from a client.
///
/// The client picks the command id. Sending the same envelope again, after a lost connection or
/// a timeout, has the effect of sending it once: the service recognizes the id and does not
/// apply the command a second time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnswerAuthorization {
    pub authorization_id: AuthorizationId,
    pub decision: Decision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    Approve,
    Deny,
    /// A value this build does not know, sent by a newer client.
    #[serde(untagged)]
    Unknown(String),
}

/// Give a bot a new display name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenameBot {
    pub bot_id: BotId,
    pub name: Text<BOT_NAME_MAX>,
}

impl<'de> Deserialize<'de> for Command {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "type")?;
        Ok(match member.kind.as_str() {
            "postMessage" => Self::PostMessage(member.known()?),
            "answerAuthorization" => Self::AnswerAuthorization(member.known()?),
            "renameBot" => Self::RenameBot(member.known()?),
            _ => Self::Unknown(member.fields),
        })
    }
}

impl<'de> Deserialize<'de> for Decision {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        Ok(match value.as_str() {
            "approve" => Self::Approve,
            "deny" => Self::Deny,
            _ => Self::Unknown(value),
        })
    }
}
