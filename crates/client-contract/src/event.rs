//! The history the service sends every client: what happened in the space, in order.

use crate::bot::{Bot, BotActivity, ComputerState, RemovedBot, Space};
use crate::bounded::{List, Text, TextMap};
use crate::bounds::{
    ATTACHMENTS_MAX, AWAY_COUNTS_MAX, DEVICES_MAX, EMOJI_MAX, MESSAGE_FILES_MAX, MESSAGE_TEXT_MAX,
    REACTIONS_MAX, SPACES_MAX, SUMMARY_MAX,
};
use crate::command::AttachmentRef;
use crate::device::{Device, DeviceLinkEnding};
use crate::file::MessageFile;
use crate::message::{Channel, FailureReason, Message, MessagePreview};
use crate::open::{Member, UnknownMember, open_enum};
use crate::request::{RequestSummary, Resolution};
use crate::routine::{Routine, RoutineRun};
use crate::scalar::{
    AuthorizationId, BotId, BotRequestId, ChannelId, DeviceLinkId, MessageId, PersonId, RoutineId,
    TaskId, Timestamp, Uint64,
};
use crate::task::Task;
use crate::update::Update;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// One event of the space's history, as the service sends it to every connection.
///
/// - `seq` is the event's position in the space's history, the same on every connection. It
///   grows strictly on one connection and can skip numbers: an event this connection is not
///   sent still takes a number. A skip alone never means an event was lost.
/// - A [`ReplyEnvelope`](crate::ReplyEnvelope) that reads the state or a page carries a
///   `position`. On one connection, every event sent before that reply has a `seq` at or below
///   its `position`, and every event after it a `seq` above. The client ignores an event at or
///   below the last `seq` it applied. `stateRead` sets the last `seq` applied to its `position`.
///   `messagesRead` leaves it: the client already received every event at or below the page's
///   `position` before the page, and every event after the page is above it. So a read, and then
///   the events after it, leave no hole and apply nothing twice.
/// - `at` is when the service recorded the event. Order events by `seq`, never by `at`.
/// - The one way a client learns it lost an event: an event that cannot apply to what it holds.
///   That is a `messageAppended` whose `offset` is past the end of the text it holds, a
///   `messageFinished` or `messageFailed` whose `length` differs from it, or an event that names
///   a bot, channel, or request the client should hold and does not. For a message in a page the
///   client holds, it reads that channel's newest page again. For anything else, it sends
///   `readState`. A client that does not hold a message ignores events about it.
/// - After a lost connection the client connects again, says `hello`, reads the state again,
///   and reads again the history pages it shows. A new connection may start with events the
///   old one delivered: the client keeps the last `seq` it applied across connections, and the
///   same rule ignores them.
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
    MessageCreated(MessageCreated),
    MessageAppended(MessageAppended),
    MessageFinished(MessageFinished),
    MessageFailed(MessageFailed),
    ChannelPreviewChanged(ChannelPreviewChanged),
    UnreadChanged(UnreadChanged),
    BotChanged(BotChanged),
    BotActivityChanged(BotActivityChanged),
    BotRequestOpened(BotRequestOpened),
    BotRequestResolved(BotRequestResolved),
    AwayDismissed(AwayDismissed),
    SpaceFullChanged(SpaceFullChanged),
    DevicesChanged(DevicesChanged),
    DeviceLinkEnded(DeviceLinkEnded),
    ChannelChanged(ChannelChanged),
    ChannelRemoved(ChannelRemoved),
    BotRemoved(BotRemoved),
    SpacesChanged(SpacesChanged),
    ComputerChanged(ComputerChanged),
    UpdateChanged(UpdateChanged),
    TaskChanged(TaskChanged),
    RoutineChanged(RoutineChanged),
    RoutineRemoved(RoutineRemoved),
    RoutineRunChanged(RoutineRunChanged),
    MessageFilesChanged(MessageFilesChanged),
    /// A kind this build does not know, sent by a newer service. Keeps every field that arrived.
    /// The client ignores it.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

/// A message was added to a channel.
///
/// Version 1. From version 2 the service sends [`MessageCreated`], which carries the message's
/// own time, its state, and the command that posted it. Nothing from version 2 on edits a message
/// or reacts to one: `editedAt` and [`Reaction`] stay only so version 1 frames decode.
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
    /// A routine, when its time came: the text is what the owner wrote there. The `routine` of the message has
    /// what to show of it. From version 8.
    Routine(RoutineAuthor),
    /// A kind of author this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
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
pub struct RoutineAuthor {
    /// It may have been removed since.
    pub routine_id: RoutineId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub count: u32,
    pub by_me: bool,
}

/// More text for a message that a bot is still writing. Append `delta` to what came before.
///
/// Version 1. From version 2 the service sends [`MessageAppended`], which says where the text
/// goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageDelta {
    pub message_id: MessageId,
    pub delta: Text<MESSAGE_TEXT_MAX>,
}

/// A task moved to another state.
///
/// Version 1. No service sends it: from version 7 [`TaskChanged`] says it, with the rest of the task.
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
    /// The bot did not begin it: it is at work elsewhere, or a new try is about to begin.
    Waiting,
    /// The bot is at it.
    Running,
    /// It cannot go on by itself now, and the reason says what it waits for.
    Suspended(Suspension),
    /// It ended, and never changes again. The `outcome` of the [`Task`] says how.
    Finished,
    /// A state this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suspension {
    pub reason: SuspendReason,
}

open_enum!(
    /// What a task waits for. With `awaitingAuthorization` and `stepsLeft` it is the owner's answer. A client
    /// says of one it does not know only that the task is stopped, and not that it waits for the owner.
    SuspendReason {
        /// The task needs the owner's answer to what the bot asked: an authorization, and from version 2 a
        /// [`BotRequest`](crate::BotRequest), a permission or questions. The request is among the open
        /// ones, with the bot and the channel of the task.
        AwaitingAuthorization = "awaitingAuthorization",
        RateLimited = "rateLimited",
        /// The engine that runs the task cannot be reached.
        ServerOffline = "serverOffline",
        /// The owner paused the bot. The task goes on once they resume it. From version 7.
        BotPaused = "botPaused",
        /// The bot stopped with steps undone, and asked for nothing in a request. It may have asked in
        /// its message: the owner answers in the conversation, and the task goes on. From version 7.
        StepsLeft = "stepsLeft",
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

/// What happened while the owner was away, counted by kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AwayNotice {
    /// When the owner was last here. It names the notice.
    pub since: Timestamp,
    /// One count per kind, each kind at most once. A kind with nothing to count is left out.
    pub counts: List<AwayCount, AWAY_COUNTS_MAX>,
    /// The owner saw it, from some client, with `dismissAway`. A client shows a notice only
    /// while it is not dismissed.
    pub dismissed: bool,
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

/// A message appeared in a channel. When its state is `writing`, a bot started it: its text
/// grows with `messageAppended`, and `messageFinished` or `messageFailed` ends it. A client that
/// holds the channel's newest page adds it there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageCreated {
    pub message: Message,
}

/// More text for a message a bot is writing.
///
/// `offset` is where `text` starts in the message, counted in Unicode code points. A client that
/// holds the message, while it is `writing`:
///
/// - appends `text` when `offset` is the length of the text it holds;
/// - ignores the event when `offset` plus the length of `text` is at most that length: it
///   holds the piece already;
/// - otherwise lost a piece, and reads the channel's newest page again.
///
/// A client that holds the message in another state, or does not hold it, ignores the event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageAppended {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub offset: u32,
    pub text: Text<MESSAGE_TEXT_MAX>,
}

/// A bot finished writing a message. `length` is the length of its whole text, in Unicode code
/// points. A client that holds the message while it is `writing` marks it `complete` when its
/// text has that length, and otherwise lost a piece and reads the channel's newest page again.
/// It ignores the event in every other case: a second finish, or a finish after a failure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFinished {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub length: u32,
}

/// A bot stopped writing a message before it finished. Its text stays as it was, `length` code
/// points long. A client applies it as it applies [`MessageFinished`], and marks the message
/// `failed`, with the reason as its `failure`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFailed {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub length: u32,
    /// Always sent from version 3 on. Absent from an older service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<FailureReason>,
}

/// The files of a message changed: a bot put one more in it, or one came, or cannot be had. `files` is all of them, in
/// place of those the client held. It can come long after the message ended. A client that does not hold the message
/// ignores it. From version 9.
///
/// The words of each are in the text already, so a client whose text ends before those of one lost a piece, and
/// reads the channel's newest page again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFilesChanged {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
    pub files: List<MessageFile, MESSAGE_FILES_MAX>,
}

/// A channel's newest message that is not being written changed: a message was posted whole, or
/// a bot finished or stopped writing one. The home screen replaces the channel's `lastMessage`
/// with `preview`, without holding a page of the channel. A message being written never
/// shows on the home screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPreviewChanged {
    pub channel_id: ChannelId,
    pub preview: MessagePreview,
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

/// A bot was added, or its name, role, look, or pin changed. Replaces what the client held. From
/// version 5 also when anything else [`Bot`] holds changed, but its activity alone: the owner paused
/// or resumed it, it got into trouble or out of it, or its notices changed. When a device dismissed
/// one, this carries the next that waited, or none. When one more came, it carries the same as before,
/// with one more waiting.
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

/// A bot asks its owner something and waits. A client reads what the request asks, and the
/// answers it takes, with `readRequest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequestOpened {
    pub request: RequestSummary,
}

/// A request no longer waits. Every client removes it, whatever the resolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequestResolved {
    pub request_id: BotRequestId,
    pub channel_id: ChannelId,
    pub resolution: Resolution,
}

/// The owner saw the notice of what happened while they were away. Every client stops showing
/// the notice whose `since` this is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AwayDismissed {
    pub since: Timestamp,
}

/// The space filled up, or has room again. While it is full the service takes no text from a bot
/// and no new request, so a bot may go quiet with no message that says why, and it takes no
/// message from the owner either: `postMessage` gets `commandRejected` with `spaceFull`. A client
/// says so before the owner writes, and keeps the text of a message that was refused. Everything
/// else still works: reading, answering the requests that wait, marking as read. Room comes back
/// when the service frees some or is given more, and no message is needed for either. Replaces
/// the `spaceFull` of the state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpaceFullChanged {
    pub full: bool,
}

/// The owner's devices changed: one was added, removed, noticed, or forgotten because it was not
/// used for 90 days, or the service wrote when one was last seen, which it does at most once an
/// hour for each. The list is whole and replaces what the client held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesChanged {
    /// The one added first comes first.
    pub devices: List<Device, DEVICES_MAX>,
}

/// A link that authorises a device is over. Every client gets this event, and it never holds the
/// link's code. A client that made the link closes what it shows of it and says how it ended. Any
/// other client does not know the id, and ignores the event.
///
/// Only a link that a device made has this event. The service keeps links in memory alone, so one
/// that was open when the service stopped ends without it: see
/// [`StateRead::open_link_id`](crate::StateRead).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLinkEnded {
    pub link_id: DeviceLinkId,
    pub ending: DeviceLinkEnding,
}

/// A channel was made, or its name or its bots changed. Replaces what the client held of it but the
/// pages of its history, which stay. One the client does not hold is new, and not an event it lost.
///
/// A bot the owner makes is a `botChanged` and then a `channelChanged`, with its own conversation,
/// before the reply to the command that made it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelChanged {
    pub channel: Channel,
}

/// The owner removed a channel, with its history. The client drops what it holds of it. Before it, a
/// `botRequestResolved` with `taskCancelled` ends each request open there, and a `messageFailed` with
/// `stopped` each message being written there. A bot's own conversation is never removed: see
/// [`BotRemoved`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelRemoved {
    pub channel_id: ChannelId,
}

/// The owner removed a bot. The client takes it out of the bots, takes its own conversation out of
/// the channels, and holds it as a removed one. It keeps the pages it holds of the conversation, and
/// can still read it, but writes nothing there.
///
/// Before it, a `botRequestResolved` with `taskCancelled` ends each request the bot had open, and a
/// `messageFailed` with `stopped` each message it was writing. After it, a `channelChanged` comes for
/// each channel the bot was in, without it.
///
/// It comes again, for a bot removed before, when a device dismisses a notice of its folder, and
/// carries the next that waited, or none. A client that holds the bot as a removed one replaces it. One
/// that does not leaves it out: it was removed before those the client holds, and comes with their
/// page. Either way the notice here takes the place of the one the client holds in a
/// [`RemovedBotNotice`](crate::RemovedBotNotice) of the bot, or takes it away.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRemoved {
    pub bot: RemovedBot,
}

/// The owner made, renamed, or removed a space. Holds the whole list, in the order of the state's,
/// and replaces the one the client held. When the first one changed, so did the name of the state's
/// `space`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpacesChanged {
    pub spaces: List<Space, SPACES_MAX>,
}

/// The computer the bots run on came within reach of the service, or went out of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ComputerChanged {
    pub computer: ComputerState,
}

/// Anything the state says of an [`Update`] changed: a look began or ended, an offer came, an update
/// moved on, was left, or ended, or a notice came or went. Replaces what the client held, whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChanged {
    pub update: Box<Update>,
}

/// A task began, or anything it holds changed. Holds the whole task, and replaces the one the client has
/// with that `taskId`. One the client does not hold is new, or of a page it did not read: never an event it lost.
///
/// When the owner removes a bot, or takes it out of a channel, this ends each task it had open there, as `cancelled`, before
/// `botRemoved` or `channelChanged`. When they remove a channel its tasks go with it, with no event of
/// their own: the client drops them at `channelRemoved`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskChanged {
    pub task: Box<Task>,
}

/// A routine was created, or anything it holds changed but its `lastRun` and `openRun` alone. Holds the whole routine, and
/// replaces the one the client has with that `routineId`. One the client does not hold is new, or of a page
/// it did not read: never an event it lost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineChanged {
    pub routine: Box<Routine>,
}

/// A routine was removed, with its history: by the owner, or because its bot was, before the `botRemoved`. The
/// messages it wrote and their tasks stay, and one that did not end goes on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRemoved {
    pub routine_id: RoutineId,
}

/// A run came due, went on, or ended, or it did not happen. Holds the whole run, and replaces the one the
/// client has with that `runId`. A client that holds the routine also keeps its `lastRun` and its `openRun` from
/// here, by the rule on [`Routine`](crate::Routine). One of a routine the client does not hold it ignores.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRunChanged {
    pub run: Box<RoutineRun>,
}

impl EventEnvelope {
    /// Reads an event from its text, as a client reads one: the scan in `frame.rs`, then the types.
    pub fn from_text(text: &str) -> Result<Self, crate::FrameError> {
        crate::frame::from_text(text)
    }
}

impl<'de> Deserialize<'de> for EventEnvelope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            seq: Uint64,
            at: Timestamp,
            event: Event,
        }
        let Fields { seq, at, event } = Fields::deserialize(d)?;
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
            "messageCreated" => Self::MessageCreated(member.known()?),
            "messageAppended" => Self::MessageAppended(member.known()?),
            "messageFinished" => Self::MessageFinished(member.known()?),
            "messageFailed" => Self::MessageFailed(member.known()?),
            "channelPreviewChanged" => Self::ChannelPreviewChanged(member.known()?),
            "unreadChanged" => Self::UnreadChanged(member.known()?),
            "botChanged" => Self::BotChanged(member.known()?),
            "botActivityChanged" => Self::BotActivityChanged(member.known()?),
            "botRequestOpened" => Self::BotRequestOpened(member.known()?),
            "botRequestResolved" => Self::BotRequestResolved(member.known()?),
            "awayDismissed" => Self::AwayDismissed(member.known()?),
            "spaceFullChanged" => Self::SpaceFullChanged(member.known()?),
            "devicesChanged" => Self::DevicesChanged(member.known()?),
            "deviceLinkEnded" => Self::DeviceLinkEnded(member.known()?),
            "channelChanged" => Self::ChannelChanged(member.known()?),
            "channelRemoved" => Self::ChannelRemoved(member.known()?),
            "botRemoved" => Self::BotRemoved(member.known()?),
            "spacesChanged" => Self::SpacesChanged(member.known()?),
            "computerChanged" => Self::ComputerChanged(member.known()?),
            "updateChanged" => Self::UpdateChanged(member.known()?),
            "taskChanged" => Self::TaskChanged(member.known()?),
            "routineChanged" => Self::RoutineChanged(member.known()?),
            "routineRemoved" => Self::RoutineRemoved(member.known()?),
            "routineRunChanged" => Self::RoutineRunChanged(member.known()?),
            "messageFilesChanged" => Self::MessageFilesChanged(member.known()?),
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
            "routine" => Self::Routine(member.known()?),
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
