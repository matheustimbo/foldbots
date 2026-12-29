//! What a client asks the service to do.

use crate::bot::{Acts, Look, Publishes, Strength};
use crate::bounded::{List, Text};
use crate::bounds::{
    ATTACHMENTS_MAX, BOT_JOB_MAX, BOT_NAME_MAX, BOT_ROLE_MAX, BOTS_MAX, CHANNEL_BOTS_MAX,
    MEDIA_TYPE_MAX, MESSAGE_TEXT_MAX, NAME_MAX, SHA256_HEX_MAX, SPACE_NAME_MAX,
};
use crate::folder::{FolderChoice, SeenNotice};
use crate::open::{Member, UnknownMember, open_enum};
use crate::request::RequestReply;
use crate::routine::RoutinePlan;
use crate::scalar::{
    AttachmentId, AuthorizationId, BotId, BotRequestId, ChannelId, ClientId, CommandId,
    DeviceLinkId, FolderName, FolderPath, MessageId, RoutineId, RoutineNoticeId, RoutineRunId,
    SpaceId, TaskId, Timestamp, Uint64, UpdateNoticeId, UpdateOfferId, UpdateRunId,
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
///   the id and answers `commandAccepted` with `alreadyApplied`, or the read again. `makeBot`,
///   `makeChannel`, `makeSpace`, and `createRoutine` are answered whole again, with the id of what they made: without
///   it, a client that lost the answer could not open it.
/// - Some commands ask the [Computer](crate#glossary): `readFolders`, `makeBot`, `removeBot`, and an
///   `editBot` with `folder` or `publishes`. The service answers each within 20 seconds, and other
///   commands meanwhile. The same id sent again while the first is under way gets the same answer,
///   once there is one. When the computer does not answer, the client hears `computerUnreachable`, and
///   then nothing changed.
/// - A client sends a command of version 5 or later, from `readFolders` on in [`Command`], or a value or
///   a field one of them brought, only to a service whose `welcome` says that version or a later one and
///   whose state lists the [`Ability`](crate::Ability) it takes. Version 6 begins at `lookForUpdate`.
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
    ReadFolders(ReadFolders),
    MakeBot(MakeBot),
    ReadBotSettings(ReadBotSettings),
    EditBot(EditBot),
    NoticeBots(NoticeBots),
    ReadFolderNotices(ReadFolderNotices),
    PauseBot(PauseBot),
    ResumeBot(ResumeBot),
    RemoveBot(RemoveBot),
    ReadRemovedBots(ReadRemovedBots),
    ReadRemovedBotNotices(ReadRemovedBotNotices),
    MakeChannel(MakeChannel),
    EditChannel(EditChannel),
    RemoveChannel(RemoveChannel),
    MakeSpace(MakeSpace),
    RenameSpace(RenameSpace),
    RemoveSpace(RemoveSpace),
    /// Look for a newer version. The owner opened the page of updates, or asked there: a client never
    /// sends it by itself. The service answers `commandAccepted` once the look began, and `updateChanged`
    /// brings its end.
    ///
    /// While a look is under way, or when the last one ended less than a minute ago, the answer is
    /// `commandAccepted` with `alreadyApplied`, and the state has what it found. While an update is under
    /// way it is `updateOpen`. When the updater does not answer it is `computerUnreachable`.
    LookForUpdate,
    StartUpdate(StartUpdate),
    LeaveUpdate(LeaveUpdate),
    DismissUpdateNotice(DismissUpdateNotice),
    ReadTasks(ReadTasks),
    ReadTask(ReadTask),
    CancelTask(CancelTask),
    ReadRoutines(ReadRoutines),
    ReadRoutineRuns(ReadRoutineRuns),
    ReadMessageFiles(ReadMessageFiles),
    CreateRoutine(CreateRoutine),
    ChangeRoutine(ChangeRoutine),
    PauseRoutine(PauseRoutine),
    ResumeRoutine(ResumeRoutine),
    RunRoutine(RunRoutine),
    RemoveRoutine(RemoveRoutine),
    DismissRoutineNotice(DismissRoutineNotice),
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
    /// Pictures, each sent before with `POST /upload` by this same device, whose answer is the reference to put here
    /// as it came. Each goes in one message only. One that the service does not have for this device, or no longer, is
    /// `notFound`, and one named twice is `invalid`. Then nothing is written, and none of them is spent. With one, `text`
    /// may be blank. Takes the ability `attachments`; a service without it answers `notFound`.
    ///
    /// The message shows them as files (see [`MessageFile`](crate::MessageFile)): the service ends its text with a
    /// character of its own for each, which leaves that much less room in `text`, and one more for a line break.
    pub attachments: List<AttachmentRef, ATTACHMENTS_MAX>,
    /// The bots the message is for, among those of the channel. Only they answer: the others learn
    /// what was said before their own next turn. Absent or empty, all of them answer. One that is not
    /// in the channel, or is named twice, makes the command `invalid`.
    ///
    /// The client fills it from the bots the owner picked while writing. The service never looks for
    /// a name in the text. A service older than version 5 ignores it, and every bot answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<List<BotId, CHANNEL_BOTS_MAX>>,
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

/// Give a bot a new display name. From version 5 a name another bot has gets `nameTaken`.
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

/// Read the files that stand in one message. The service answers with `messageFilesRead`, or `notFound` for a message
/// it does not hold in this channel. From version 9.
///
/// A client sends it for a message whose `fileCount` says that it has some, so a service that does not know this
/// command is never asked. It takes no ability.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadMessageFiles {
    pub channel_id: ChannelId,
    pub message_id: MessageId,
}

/// Mark a channel read up to a message, and every message before it. The service moves the
/// marker only forward, and sends `unreadChanged` to every client. The conversation of a removed bot has
/// no marker, and gets `notFound`: a client sends none for it.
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

/// Read the folders inside one, for the owner to choose where a bot works. The service asks the
/// computer, and answers with `foldersRead`, a page of at most
/// [`FOLDERS_MAX`](crate::bounds::FOLDERS_MAX) of them.
///
/// The list holds only what the owner may see there: no hidden folder, no link, no file, and not
/// that something was left out. A path that cannot be opened gets `folderRefused`, one with a hidden
/// name `notAllowed` whether it exists or not.
///
/// The folders come in the order of their names, but for one: `FoldBots` is the first of the home's,
/// also before it exists. It does not come again at the place of its name, and as a page that has more
/// after it is full, no client sends it as `after`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadFolders {
    /// The folder to look in. Absent for the owner's home.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<FolderPath>,
    /// The last name of the page before. Absent for the first page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<FolderName>,
}

/// Make a bot, with its conversation and, when the choice says so, its folder. The service asks the
/// computer, and answers with [`BotMade`](crate::BotMade), whole again to a resend. When it refuses,
/// no bot was made and no folder is left behind.
///
/// It refuses with `nameTaken`, `tooMany`, `notFound` (the space), `folderRefused`,
/// `loginMayNotPublish`, `computerFull`, or `computerUnreachable`, and with `invalid` a name or a
/// job that is [blank](crate::is_blank).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MakeBot {
    pub space_id: SpaceId,
    pub name: Text<BOT_NAME_MAX>,
    pub job: Text<BOT_JOB_MAX>,
    pub look: Look,
    pub folder: FolderChoice,
    pub acts: Acts,
    pub publishes: Publishes,
    pub strength: Strength,
    /// What the bot is for, in its owner's words. Absent when the owner gave none: the service then
    /// writes the job as the bot's `role`, which every [`Bot`](crate::Bot) has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Text<BOT_ROLE_MAX>>,
}

/// Read how a bot works, to edit it. The service answers with `botSettingsRead`, without asking the
/// computer. It answers `madeInFile` for a bot written by hand, whose folder may be one that no
/// [`FolderPath`] names, and `notFound` for one that was removed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadBotSettings {
    pub bot_id: BotId,
}

/// Change a bot. What the owner did not change stays absent, and stays as it is. All of it applies
/// or none does: a name that is taken leaves the folder as it was.
///
/// With `folder` the bot starts over in the new one: it forgets the talk so far, which the owner
/// still reads, and no file is copied. One that already existed leaves one more
/// [`FolderNotice`](crate::FolderNotice), or gets `noticesFull` when the bot has as many as the service
/// keeps.
///
/// While the bot works, one that gives `folder`, `acts`, or `strength` gets `botWorking`: its
/// activity is `thinking`, `working`, `writing`, `awaitingApproval`, or `asking`. The service also
/// refuses with `madeInFile` a bot written by hand, whatever changes (`renameBot` still names one),
/// with `invalid` a command that gives nothing to change or a text that is
/// [blank](crate::is_blank), and with what [`MakeBot`] is refused with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditBot {
    pub bot_id: BotId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Text<BOT_NAME_MAX>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Text<BOT_JOB_MAX>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acts: Option<Acts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publishes: Option<Publishes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<Strength>,
}

/// The owner saw these [notices](crate::FolderNotice) of bots put in a folder that already existed. The
/// service dismisses each for every client. The bot then comes in a `botChanged`, or in a `botRemoved`
/// when it was removed, with the next notice that waited, or with none.
///
/// It names the notice and not the bot alone, because by the time it arrives another can be there. The
/// service dismisses one only while it is the one shown of its bot, and ignores the others: they were
/// dismissed already. When it dismisses none, the answer is `commandAccepted` with `alreadyApplied`. So
/// one sent again, hours later too, never dismisses what the owner did not see.
///
/// It gets `invalid`, and dismisses none, when this device left one of those that are shown: a device
/// cannot dismiss its own notice, and the client says to do it on another. So does an empty list, or
/// one that names a bot twice. A bot that never was gets `notFound`. A client with more notices to
/// dismiss than one command takes sends several commands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticeBots {
    pub notices: List<SeenNotice, BOTS_MAX>,
}

/// Read every [notice](crate::FolderNotice) of one bot that was not dismissed, the one shown and those
/// that wait behind it. The service answers with `folderNoticesRead`.
///
/// Every device may read them, the one that left a notice too: it cannot dismiss its own, and would not
/// learn of what another device did after it. To read dismisses nothing, and `noticeBots` still
/// dismisses the one shown alone. A bot that was removed has them as one that was not. A bot that never
/// was gets `notFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadFolderNotices {
    pub bot_id: BotId,
}

/// Pause a bot. What it was doing stops now, its open request ends with `taskCancelled`, and what it
/// is sent waits, in order, until it is resumed. The computer need not be in reach. One already
/// paused gets `commandAccepted` with `alreadyApplied`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PauseBot {
    pub bot_id: BotId,
}

/// Resume a bot the owner paused. What waited goes to it, in order. One that is not paused gets
/// `commandAccepted` with `alreadyApplied`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResumeBot {
    pub bot_id: BotId,
}

/// Remove a bot, for good. What it was doing stops now, what waited for it is dropped, and it leaves
/// its channels. Its conversation and its files stay: see [`RemovedBot`](crate::RemovedBot). The
/// service sends `botRemoved`. Its [routines](crate::Routine) go too, each with a `routineRemoved` before that
/// and with its run that waits to begin. One already removed gets `commandAccepted` with `alreadyApplied`, one
/// written by hand `madeInFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveBot {
    pub bot_id: BotId,
}

/// Read a page of the bots that were removed, older than those the state holds. The service answers
/// with `removedBotsRead`, at most [`REMOVED_BOTS_PAGE_MAX`](crate::bounds::REMOVED_BOTS_PAGE_MAX) of
/// them.
///
/// Without `before`, it is the newest page. With `before`, it holds those removed just before that
/// one. A client sends the first one it holds as `before`, until a page says `hasOlder: false`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadRemovedBots {
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<BotId>,
}

/// Read a page of the [notices of removed bots](crate::RemovedBotNotice). The service answers with
/// `removedBotNoticesRead`, at most
/// [`REMOVED_BOT_NOTICES_PAGE_MAX`](crate::bounds::REMOVED_BOT_NOTICES_PAGE_MAX) of them.
///
/// Without `before`, it is of the bots removed last. With `before`, of those removed just before that
/// one: every removed bot serves, with a notice or without. One that is not a removed bot gets
/// `notFound`.
///
/// A client reads them each time a state says `olderRemovedBotNotices`, one page after another, until
/// one says `hasOlder: false`. For the first page after a state, `before` is the bot of the first notice
/// in the `removedBotNotices` of that state. For each page after it, `before` is the bot of the first
/// notice in the page before. It is that bot also when its notice was dismissed since. A page asked for
/// before the state counts for neither.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadRemovedBotNotices {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<BotId>,
}

/// Make a channel with 2 to [`CHANNEL_BOTS_MAX`](crate::bounds::CHANNEL_BOTS_MAX) bots, all of its
/// own space. The service answers with [`ChannelMade`](crate::ChannelMade), whole again to a resend,
/// and sends `channelChanged`.
///
/// It refuses with `nameTaken` when the space has a channel of that name, with `tooMany`, with
/// `notFound` a space or a bot that is not there, and with `invalid` a [blank](crate::is_blank)
/// name, fewer than 2 bots, one named twice, or one of another space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MakeChannel {
    pub space_id: SpaceId,
    pub name: Text<NAME_MAX>,
    pub bot_ids: List<BotId, CHANNEL_BOTS_MAX>,
}

/// Change a channel's name, its bots, or both: what is absent stays as it is. It takes what
/// [`MakeChannel`] takes and is refused as it is, and with `invalid` also when it gives neither, or
/// names a bot's own conversation.
///
/// What a bot that leaves was doing there stops now, and what waited for it there is dropped. Before the
/// `channelChanged`, a `botRequestResolved` with `taskCancelled` ends each request it had open there, and
/// a `messageFailed` with `stopped` each message it was writing there. The bots that stay go on.
///
/// A [routine](crate::Routine) of that bot there is paused with `botLeftChannel`, and its run that waits to
/// begin ends as `didNotRun` with the same reason, both before the `channelChanged`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditChannel {
    pub channel_id: ChannelId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Text<NAME_MAX>>,
    /// All the bots of the channel from now on, not only the new ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_ids: Option<List<BotId, CHANNEL_BOTS_MAX>>,
}

/// Remove a channel with its history, for good. What the bots were doing there stops now, and what waited
/// for them there is dropped. The service ends each request open there and each message being written
/// there, and then sends [`ChannelRemoved`](crate::ChannelRemoved). A bot's own conversation gets
/// `invalid`: it goes with the bot. One that is not there gets `notFound`.
///
/// A [routine](crate::Routine) that runs there is paused with `channelRemoved`, and its run that waits to begin
/// ends as `didNotRun` with the same reason, both before the `channelRemoved`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveChannel {
    pub channel_id: ChannelId,
}

/// Make a space. The service answers with [`SpaceMade`](crate::SpaceMade), whole again to a resend,
/// and sends `spacesChanged`. It refuses with `nameTaken`, with `tooMany`, and with `invalid` a
/// [blank](crate::is_blank) name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MakeSpace {
    pub name: Text<SPACE_NAME_MAX>,
}

/// Give a space another name. The service sends `spacesChanged`. It refuses as [`MakeSpace`] is
/// refused, and with `notFound` a space that is not there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenameSpace {
    pub space_id: SpaceId,
    pub name: Text<SPACE_NAME_MAX>,
}

/// Remove a space. The service sends `spacesChanged`. One with a bot or a channel, or the last one,
/// gets `spaceNotEmpty`, and one that is not there `notFound`. The conversations of its removed bots
/// move to the first space, with no event of their own: see `spaceId` in
/// [`RemovedBot`](crate::RemovedBot).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveSpace {
    pub space_id: SpaceId,
}

/// Bring the newer version the owner saw, all the way: the computer fetches it, builds it, and changes to
/// it as soon as it is whole, whatever the bots are doing. No other command says when to change, because
/// nothing waits for one. The owner said yes to all of it, and until `changing` they can leave it with
/// [`LeaveUpdate`].
///
/// It names an offer, not a version: see [`UpdateOfferId`]. Any device may send it. The service writes
/// the [notice](crate::UpdateNotice) for the others, sends `updateChanged`, and answers
/// `commandAccepted`. Otherwise it answers with the first of these that holds: `updateOpen`,
/// `offerGone`, `needsComputer`, `computerUnreachable`.
///
/// Sent again after the service came back, by a client that lost the answer, it gets `alreadyApplied` as
/// every command does, and starts nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartUpdate {
    pub offer_id: UpdateOfferId,
}

/// Leave an update that is being fetched or built. Nothing changed, and the offer stays. Any device may.
/// The service answers `commandAccepted` once the phase is `leaving`, and the `idle` that follows says in
/// `left` which device did.
///
/// It names the [run](crate::UpdateRun), so one that arrives late never leaves a later try of the same
/// offer. Once the phase is `changing` it gets `updateChanging`. A run that is being left, or that `left`
/// names, gets `commandAccepted` with `alreadyApplied`, and every other run `notFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaveUpdate {
    pub run_id: UpdateRunId,
}

/// The owner saw this [notice](crate::UpdateNotice) of an update. The service dismisses it for every
/// client, and `updateChanged` brings the next that waits, or none.
///
/// The service dismisses it only while it is the one this device is shown: the oldest that another device
/// left. Any other gets `commandAccepted` with `alreadyApplied`, so one sent again late never dismisses what
/// the owner did not see. A device that names one it left gets `invalid`: a client never shows it, and so
/// never sends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DismissUpdateNotice {
    pub notice_id: UpdateNoticeId,
}

/// Read a page of the [tasks](crate::Task) that did not end, or of those that did. The service answers with
/// `tasksRead`, at most [`TASKS_PAGE_MAX`](crate::bounds::TASKS_PAGE_MAX) of them.
///
/// Those that did not end come in the order they were created, and those that did in the order they ended. Without
/// `before`, it is the newest page. With `before`, it holds the ones just before that task, which is
/// the first of the page the client read last, also when that task has ended since. A task the service does not have
/// gets `taskNotFound`, and a bot that never was `notFound`. A removed bot keeps its tasks.
///
/// A client holds each task once, by its `taskId`, and `taskChanged` applies on top of the pages, so a
/// task that ends moves from one list to the other by itself. It orders each list by itself too. It drops
/// them all at a `stateRead`, reads the newest pages again, and drops a page it asked for before that state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadTasks {
    /// Only the tasks of this bot. Absent for those of all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<BotId>,
    /// Those that ended, or those that did not.
    pub ended: bool,
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<TaskId>,
}

/// Read one [task](crate::Task), with the text of the message that began it. The service answers with
/// `taskRead`, or `taskNotFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadTask {
    pub task_id: TaskId,
}

/// Cancel a [task](crate::Task). What the bot was doing for it stops now, what waited for it is dropped,
/// and a request it had open ends with `taskCancelled`. What it did in its folder stays. The computer
/// need not be in reach.
///
/// The service sends `taskChanged`, and answers `commandAccepted`. A task that was cancelled already gets
/// `commandAccepted` with `alreadyApplied`, one that ended another way `taskEnded`, and one the service
/// does not have `taskNotFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CancelTask {
    pub task_id: TaskId,
}

/// Read a page of the [routines](crate::Routine). The service answers with `routinesRead`, at most
/// [`ROUTINES_PAGE_MAX`](crate::bounds::ROUTINES_PAGE_MAX) of them.
///
/// They come in the order they were created. Without `before`, it is the newest page. With `before`, it holds the
/// ones created just before that routine, which is the first of the page the client read last. One that was
/// removed gets `routineNotFound`, and the client reads the newest page again. A bot that never was gets
/// `notFound`. There are at most [`ROUTINES_MAX`](crate::bounds::ROUTINES_MAX), so a client that shows them reads
/// every page.
///
/// A client holds each once, by its `routineId`, and the events apply on top of the pages. It drops them all at
/// a `stateRead`, reads them again, and drops a page it asked for before that state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadRoutines {
    /// Only the routines of this bot. Absent for those of all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<BotId>,
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<RoutineId>,
}

/// Read a page of the [runs](crate::RoutineRun) of a routine, those that did not happen among them. The
/// service answers with `routineRunsRead`, at most
/// [`ROUTINE_RUNS_PAGE_MAX`](crate::bounds::ROUTINE_RUNS_PAGE_MAX) of them, or `routineNotFound`.
///
/// They come in the order of their `dueAt`. Without `before`, it is the newest page. With `before`, it holds the
/// ones just before that run. The service keeps the last
/// [`ROUTINE_RUNS_MAX`](crate::bounds::ROUTINE_RUNS_MAX): a `before` that it dropped since gets an empty page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadRoutineRuns {
    pub routine_id: RoutineId,
    /// Absent for the newest page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<RoutineRunId>,
}

/// Create a routine, `active` from the start. The service sends `routineChanged`, and answers with
/// [`RoutineCreated`](crate::RoutineCreated), whole again to a resend.
///
/// It refuses with `tooManyRoutines`, with `notFound` a bot or a channel that is not there, with
/// `botNotInChannel`, with `noDays`, with `unknownZone`, and with `invalid` a [blank](crate::is_blank) name or
/// text, a day that comes twice, or a time that no clock shows. A schedule of a kind the service does not know
/// gets `unknownCommand`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoutine {
    pub plan: RoutinePlan,
}

/// Put another plan in the place of the one a routine has. It holds from the next time on: a run that began
/// keeps the text it began with. The service sends `routineChanged`, with the next `revision`.
///
/// A run that waits to begin ends as `didNotRun` with `planChanged` when the plan has another bot or
/// another channel, or, for a run of the schedule, another schedule. Else it waits on, and begins with the new
/// name and text. A routine that began by its schedule today does not again,
/// whatever the new time: see [`Routine`](crate::Routine).
///
/// It gets `routineChangedMeanwhile` when the `revision` is not the one the routine has: the client shows the
/// newer one and sends nothing by itself. It is refused as [`CreateRoutine`] is too, but for `tooManyRoutines`,
/// with `routineNotFound`, and with `noticesFull` when as many devices wrote the routine as it holds
/// [notices](crate::RoutineNotice) of.
///
/// A routine that was paused for its place, `botLeftChannel` or `channelRemoved`, is `active` again. One the
/// owner or its failures paused stays so.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRoutine {
    pub routine_id: RoutineId,
    /// The one of the routine the owner saw.
    pub revision: u32,
    pub plan: RoutinePlan,
}

/// Pause a routine. A run that began goes on. One that waits to begin, the owner's own too, ends as `didNotRun`
/// with `routinePaused`: its `routineRunChanged` comes before the `routineChanged`. A routine that is paused
/// already, for whatever reason, gets `commandAccepted` with `alreadyApplied`, keeps its reason, and a run the
/// owner asked for since waits on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PauseRoutine {
    pub routine_id: RoutineId,
}

/// Have a paused routine run by itself again, from its next time on. Its failures count from zero. One that is
/// active gets `commandAccepted` with `alreadyApplied`. One paused for its place gets `botNotInChannel`, and
/// takes a [`ChangeRoutine`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResumeRoutine {
    pub routine_id: RoutineId,
}

/// Run a routine once, now, whether it is active or paused. The service writes a run whose `cause` is `owner`,
/// sends `routineRunChanged`, and answers `commandAccepted`.
///
/// The run moves neither the `nextAt` nor the state, and counts neither as the one run of its day nor among the
/// failures that pause a routine. What keeps a run from beginning keeps this one too, and the run then says so:
/// it waits, or it did not run.
///
/// While a run of the routine is open, waiting or begun, it gets `routineRunOpen`. A routine that lost its place
/// gets `botNotInChannel`, and a full space `spaceFull`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunRoutine {
    pub routine_id: RoutineId,
}

/// Remove a routine, with its history, for good. The service sends [`RoutineRemoved`](crate::RoutineRemoved). A
/// run that waits to begin does not run, and goes with the history, with no event of its own. One already removed gets `commandAccepted` with `alreadyApplied`, one
/// that never was `routineNotFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveRoutine {
    pub routine_id: RoutineId,
}

/// The owner saw this [notice](crate::RoutineNotice) of a routine. The service dismisses it for every client, and
/// sends `routineChanged` without it.
///
/// The device that left it gets `invalid`: a device cannot dismiss its own notice. One the routine does not have
/// gets `commandAccepted` with `alreadyApplied`, so one sent again late never dismisses what the owner did not
/// see. So does one of a routine that was removed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DismissRoutineNotice {
    pub routine_id: RoutineId,
    pub notice_id: RoutineNoticeId,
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
            "readFolders" => Self::ReadFolders(member.known()?),
            "makeBot" => Self::MakeBot(member.known()?),
            "readBotSettings" => Self::ReadBotSettings(member.known()?),
            "editBot" => Self::EditBot(member.known()?),
            "noticeBots" => Self::NoticeBots(member.known()?),
            "readFolderNotices" => Self::ReadFolderNotices(member.known()?),
            "pauseBot" => Self::PauseBot(member.known()?),
            "resumeBot" => Self::ResumeBot(member.known()?),
            "removeBot" => Self::RemoveBot(member.known()?),
            "readRemovedBots" => Self::ReadRemovedBots(member.known()?),
            "readRemovedBotNotices" => Self::ReadRemovedBotNotices(member.known()?),
            "makeChannel" => Self::MakeChannel(member.known()?),
            "editChannel" => Self::EditChannel(member.known()?),
            "removeChannel" => Self::RemoveChannel(member.known()?),
            "makeSpace" => Self::MakeSpace(member.known()?),
            "renameSpace" => Self::RenameSpace(member.known()?),
            "removeSpace" => Self::RemoveSpace(member.known()?),
            "lookForUpdate" => Self::LookForUpdate,
            "startUpdate" => Self::StartUpdate(member.known()?),
            "leaveUpdate" => Self::LeaveUpdate(member.known()?),
            "dismissUpdateNotice" => Self::DismissUpdateNotice(member.known()?),
            "readTasks" => Self::ReadTasks(member.known()?),
            "readTask" => Self::ReadTask(member.known()?),
            "cancelTask" => Self::CancelTask(member.known()?),
            "readRoutines" => Self::ReadRoutines(member.known()?),
            "readRoutineRuns" => Self::ReadRoutineRuns(member.known()?),
            "readMessageFiles" => Self::ReadMessageFiles(member.known()?),
            "createRoutine" => Self::CreateRoutine(member.known()?),
            "changeRoutine" => Self::ChangeRoutine(member.known()?),
            "pauseRoutine" => Self::PauseRoutine(member.known()?),
            "resumeRoutine" => Self::ResumeRoutine(member.known()?),
            "runRoutine" => Self::RunRoutine(member.known()?),
            "removeRoutine" => Self::RemoveRoutine(member.known()?),
            "dismissRoutineNotice" => Self::DismissRoutineNotice(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_COMMAND)?),
        })
    }
}
