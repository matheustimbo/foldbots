//! What a client asks the service to do.

use crate::bounded::{List, Text};
use crate::bounds::{
    ATTACHMENTS_MAX, BOT_NAME_MAX, MEDIA_TYPE_MAX, MESSAGE_TEXT_MAX, SHA256_HEX_MAX,
};
use crate::open::{Member, UnknownMember, open_enum};
use crate::request::RequestReply;
use crate::scalar::{
    AttachmentId, AuthorizationId, BotId, BotRequestId, ChannelId, ClientId, CommandId,
    DeviceLinkId, MessageId, Timestamp, Uint64,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// One command from a client.
///
/// - A connection starts with `hello`. The service answers every other command sent before it
///   with `commandRejected` and `helloFirst`.
/// - Every command gets exactly one reply on the connection that sent it, a
///   [`ReplyEnvelope`](crate::ReplyEnvelope) with the same `commandId`: the reply its kind names,
///   `commandAccepted`, or `commandRejected`.
/// - The client picks the command id (see [`CommandId`]). Sending the same envelope again, after
///   a lost connection or a timeout, has the effect of sending it once: the service recognizes
///   the id and answers `commandAccepted` with `alreadyApplied`, or the read again.
/// - A frame the service cannot decode, by the scan or by the types, gets no reply: the service
///   never answers by a command id it read from a frame it refused. It closes the connection,
///   with the reason `undecodableFrame`. The client must not send the same bytes again, on that
///   connection or a later one: they are refused the same way.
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
    Hello(Hello),
    /// Read the state of the space. The service answers with `stateRead`. A client sends it
    /// after `welcome`, and again whenever it finds it lost an event.
    ReadState,
    ReadRequest(ReadRequest),
    DismissAway(DismissAway),
    /// Ask whether the service is still there. It answers `commandAccepted`, and does nothing
    /// else. When a client sends one, and when it gives up, is on
    /// [`PING_AFTER_MS`](crate::PING_AFTER_MS). A service older than version 3 answers
    /// `unknownCommand`, which says as much: it is there.
    Ping,
    ReadEndedRequests(ReadEndedRequests),
    RemoveDevice(RemoveDevice),
    NoticeDevice(NoticeDevice),
    /// Make a link that authorises one more device. The service answers with
    /// [`DeviceLinkMade`](crate::DeviceLinkMade), which alone holds the link's code.
    ///
    /// Any authorised device may. One link is open at a time: a new one ends the one before,
    /// whoever made it, and `deviceLinkEnded` tells its maker. The service refuses with
    /// `tooManyDevices` when the space has [`DEVICES_MAX`](crate::bounds::DEVICES_MAX) of them,
    /// and with `busy` a device that made 10 links in the last minute.
    ///
    /// The service keeps no code, so it cannot tell one twice: a resend is answered
    /// `commandAccepted` with `alreadyApplied`. A client that lost the reply makes another link,
    /// under a new id. It sends this only to a service whose `welcome` says version 4 or later.
    ///
    /// A link that arrives after the owner closed the place where it would stand is ended with
    /// `endDeviceLink`. Once that place is closed, a client also stops sending this again after a
    /// `busy`. If the reply was lost and nobody waits for the link, the client does nothing: that
    /// link stays open until its time, which is harmless, because its code reached no one.
    MakeDeviceLink,
    EndDeviceLink(EndDeviceLink),
    /// A kind this build does not know, sent by a newer client. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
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

/// Read a page of a channel's history. The service answers with `messagesRead`.
///
/// A page holds at most [`PAGE_MAX`](crate::bounds::PAGE_MAX) messages, oldest first, and ends at the newest message the
/// service holds when it reads. Without `before`, it is the newest page. With `before`, it
/// holds the messages just older than that one. A client asks for older history by sending the
/// oldest message it holds as `before`, until a page says `hasOlder: false`. It drops the reply
/// to a read with `before` when it no longer holds that message: see
/// [`MessagesRead`](crate::MessagesRead).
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
/// The first answer wins, from whichever client or app it comes. The service answers the client
/// that won with `commandAccepted`, and sends `botRequestResolved` to every client, which names
/// the winner by its [`ClientId`](crate::ClientId). Otherwise it answers `commandRejected`, with
/// the first reason that holds, in this order:
///
/// 1. `requestEnded`: the request no longer waits, whatever the answer, offered or not.
/// 2. `notOffered`: the request does not offer this answer.
/// 3. `notShown`: an approval without an [`ApprovalToken`](crate::ApprovalToken) the service made
///    for this request and this client, or of a detail this client's version cannot show.
///
/// A client approves only after it read the request with `readRequest`, and returns the token of
/// that read. The token proves the service sent the whole request to this client; it does not
/// prove a person read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnswerBotRequest {
    pub request_id: BotRequestId,
    pub reply: RequestReply,
}

/// The first command on a connection. The service answers with `welcome`, or with
/// `commandRejected` and `unsupportedVersion` and closes the connection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    /// The contract version the client was built from: its `CONTRACT_VERSION`.
    pub contract_version: u32,
}

/// Read one open request whole, with what it asks and the answers it takes. The service answers
/// with `requestRead`, or `commandRejected` and `requestEnded` once it no longer waits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadRequest {
    pub request_id: BotRequestId,
}

/// Read a page of the requests of a channel that no longer wait, each with how it ended and its
/// place among the messages. The service answers with `endedRequestsRead`.
///
/// A page holds at most [`ENDED_REQUESTS_MAX`](crate::bounds::ENDED_REQUESTS_MAX) requests.
/// Without `before`, it holds the ones opened last. With `before`, it holds those opened just
/// before that one. A client reads the newest page with a channel's newest messages, and an older
/// one when it shows messages older than the first request it holds, until a page says
/// `hasOlder: false`. It sends this only to a service whose `welcome` says version 3 or later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadEndedRequests {
    pub channel_id: ChannelId,
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<BotRequestId>,
}

/// The owner saw the notice of what happened while they were away. The service marks it
/// dismissed and sends `awayDismissed` to every client. A notice whose `since` differs is
/// already gone: the service answers `commandAccepted` with `alreadyApplied`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DismissAway {
    /// The `since` of the notice the owner saw.
    pub since: Timestamp,
}

/// Remove the device it names, and no other. It takes effect at once: no later command of that
/// device applies, and the service closes its connections with
/// [`DeviceRemoved`](crate::CloseReason::DeviceRemoved). The devices it authorised stay, and pass
/// to its own author (see `addedBy` in [`Device`](crate::Device)). Before it sends this, a client
/// can show the devices whose `addedBy` is that one: they stay, and after the removal the list no
/// longer tells them apart.
///
/// The service answers with [`DevicesRemoved`](crate::DevicesRemoved), which names that device
/// alone, and sends `devicesChanged`. A device already removed gets `commandAccepted` with
/// `alreadyApplied`, one the service does not know `notFound`. Any device may remove another, its
/// own author included, and may remove itself: it may then hear only the close reason. The last
/// device can remove itself too: the list is then empty, and only the computer's command lets a
/// device in. A client sends this only to a service whose `welcome` says version 4 or later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveDevice {
    pub client_id: ClientId,
}

/// The owner saw the notice that a device was added. The service marks the device `noticed` and
/// sends `devicesChanged`, so the notice leaves every client.
///
/// One already noticed gets `commandAccepted` with `alreadyApplied`, one that is not in the list
/// `notFound`. A device that names itself gets `invalid`: a new device cannot dismiss its own
/// notice. The service may answer `invalid` also to another device that it does not let dismiss
/// this notice. The client then keeps the notice, and says to dismiss it on another device.
///
/// Today every other device may, the one that authorised it included. Almost every device
/// descends from the computer, so barring those a device descends from would leave notices that
/// nobody can dismiss. It follows that a stolen device can authorise another and dismiss its
/// notice. The list shows who authorised whom while both are in it. That is a limit: removing the
/// first leaves the second, which then stands under the first's own author, and the owner has to
/// remove it by itself.
///
/// A client sends this only to a service whose `welcome` says version 4 or later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticeDevice {
    pub client_id: ClientId,
}

/// End a link this client made: the owner ended it, or it arrived after the owner closed the place
/// where it would stand. The service answers `commandAccepted`, and sends `deviceLinkEnded`.
///
/// A link that is over already, however it ended, gets `commandAccepted` with `alreadyApplied`.
/// One this client did not make, or that the service no longer remembers, gets `notFound`. In
/// each case the link is not open. A client sends this only to a service whose `welcome` says
/// version 4 or later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndDeviceLink {
    pub link_id: DeviceLinkId,
}

impl CommandEnvelope {
    /// Reads a command from its text, as the service reads one: the scan in `frame.rs`, then the types.
    pub fn from_text(text: &str) -> Result<Self, crate::FrameError> {
        crate::frame::from_text(text)
    }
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
        } = Fields::deserialize(d)?;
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
            "hello" => Self::Hello(member.known()?),
            "readState" => Self::ReadState,
            "readRequest" => Self::ReadRequest(member.known()?),
            "dismissAway" => Self::DismissAway(member.known()?),
            "ping" => Self::Ping,
            "readEndedRequests" => Self::ReadEndedRequests(member.known()?),
            "removeDevice" => Self::RemoveDevice(member.known()?),
            "noticeDevice" => Self::NoticeDevice(member.known()?),
            "makeDeviceLink" => Self::MakeDeviceLink,
            "endDeviceLink" => Self::EndDeviceLink(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_COMMAND)?),
        })
    }
}
