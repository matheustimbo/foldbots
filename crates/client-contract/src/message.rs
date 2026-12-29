//! Channels and their messages.

use crate::bounded::{List, Text};
use crate::bounds::{ATTACHMENTS_MAX, CHANNEL_BOTS_MAX, MESSAGE_TEXT_MAX, NAME_MAX, PREVIEW_MAX};
use crate::command::AttachmentRef;
use crate::event::Author;
use crate::open::open_enum;
use crate::routine::RoutineMark;
use crate::scalar::{BotId, ChannelId, CommandId, MessageId, SpaceId, Timestamp};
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
    /// A channel the owner made is left with one bot, or none, when the others are removed. It stays
    /// to be read, and with none it takes no message: `postMessage` gets `notFound`.
    pub bot_ids: List<BotId, CHANNEL_BOTS_MAX>,
    /// Messages the owner has not read, as the service counts them. A client shows this number
    /// and never counts on its own.
    pub unread: u32,
    /// Always present. The last message the owner read. Null when they read none.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessageId>")]
    pub read_up_to: Option<MessageId>,
    /// Always present. The newest message that is not being written, as `channelPreviewChanged`
    /// last set it. Null in a channel with no such message yet.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessagePreview>")]
    pub last_message: Option<MessagePreview>,
    /// The space it is in, which is that of its bots. Absent from a service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<SpaceId>,
}

/// A channel's newest message that is not being written, cut to its first characters.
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
/// Its text is plain text. A client shows it as it is and never reads markup in it. This
/// version has no edits, deletions, or reactions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub author: Author,
    /// When the service took the message in. A message being written has the time it started.
    pub sent_at: Timestamp,
    /// The whole text so far. While the message is `writing`, more arrives in `messageAppended`.
    pub text: Text<MESSAGE_TEXT_MAX>,
    pub attachments: List<AttachmentRef, ATTACHMENTS_MAX>,
    /// Absent when the message answers nothing in particular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MessageId>,
    /// The `postMessage` command that made this message. Present only on a message the owner
    /// posted from a client, so the client that sent it can replace its own echo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<CommandId>,
    pub state: MessageState,
    /// Why the bot stopped, in a `failed` message. Absent in every other state, from a service
    /// older than version 3, and in a message that failed under one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureReason>,
    /// What to show of the routine that wrote it. There when the author is a
    /// [`Routine`](crate::Author::Routine), and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<RoutineMark>,
    /// How many files stand in it, at most [`MESSAGE_FILES_MAX`](crate::bounds::MESSAGE_FILES_MAX). `readMessageFiles`
    /// says which. Absent when there are none, and from a service older than version 9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<u32>,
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

open_enum!(
    /// Why a message a bot was writing ended before it was whole. A client shows a reason it does
    /// not know, and an absent one, as a message that stopped.
    FailureReason {
        /// The bot stopped: it failed, or its work was cut short.
        Stopped = "stopped",
        /// The space is full: the service takes no more text from a bot.
        SpaceFull = "spaceFull",
        /// The bot wrote more in one message than the service takes.
        TooLong = "tooLong",
        /// The bot wrote something that is not text, or a piece larger than the service takes.
        Unreadable = "unreadable",
        /// The bot wrote nothing more for too long.
        Silent = "silent",
        /// The service stopped while the bot was writing, and started again.
        ServiceRestarted = "serviceRestarted",
    }
);
