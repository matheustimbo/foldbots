//! Channels and their messages.

use crate::bounded::{List, Text, TextMap};
use crate::bounds::{
    ATTACHMENTS_MAX, CHANNEL_BOTS_MAX, EMOJI_MAX, MESSAGE_TEXT_MAX, NAME_MAX, PREVIEW_MAX,
    REACTIONS_MAX,
};
use crate::command::AttachmentRef;
use crate::event::{Author, Reaction};
use crate::open::open_enum;
use crate::scalar::{BotId, ChannelId, CommandId, MessageId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A [Channel](crate#glossary) as the home screen lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub channel_id: ChannelId,
    /// Always present. Null for a channel with one bot, which a client names after that bot.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Text<NAME_MAX>>")]
    pub name: Option<Text<NAME_MAX>>,
    pub bot_ids: List<BotId, CHANNEL_BOTS_MAX>,
    /// Messages the owner has not read, as the service counts them. A client shows this number
    /// and never counts on its own.
    pub unread: u32,
    /// Always present. The last message the owner read. Null when they read none.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessageId>")]
    pub read_up_to: Option<MessageId>,
    /// Always present. Null in a channel with no message yet.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessagePreview>")]
    pub last_message: Option<MessagePreview>,
}

/// The newest message of a channel, cut to its first characters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessagePreview {
    pub message_id: MessageId,
    pub author: Author,
    pub sent_at: Timestamp,
    /// The first characters of the message's text.
    pub text: Text<PREVIEW_MAX>,
}

/// A message in a channel.
///
/// Its text is plain text. A client shows it as it is and never reads markup in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub author: Author,
    /// When the service took the message in. A message being written has the time it started.
    pub sent_at: Timestamp,
    /// The whole text so far. While the message is `writing`, more arrives in `messageDelta`.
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
    /// The `postMessage` command that made this message. Present only on a message the owner
    /// posted from a client, so the client that sent it can replace its own echo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<CommandId>,
    pub state: MessageState,
}

open_enum!(
    /// Whether a message is whole.
    MessageState {
        /// A bot is still writing it.
        Writing = "writing",
        Complete = "complete",
        /// The bot stopped before it finished. The text is what it wrote until then.
        Failed = "failed",
    }
);
