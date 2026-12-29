//! What the service answers to one command, on the connection that sent it.

use crate::bot::{
    Ability, Bot, BotFace, BotSettings, ComputerState, RemovedBot, Space, SpaceProfile,
};
use crate::bounded::{List, Text};
use crate::bounds::{
    ABILITIES_MAX, BOTS_MAX, CHANNELS_MAX, DEVICES_MAX, ENDED_REQUESTS_MAX, FOLDER_NOTICES_MAX,
    FOLDERS_MAX, MESSAGE_FILES_MAX, MESSAGE_TEXT_MAX, OPEN_REQUESTS_MAX, PAGE_MAX,
    PAGE_REMOVED_BOTS_MAX, REMOVED_BOT_NOTICES_MAX, REMOVED_BOT_NOTICES_PAGE_MAX, REMOVED_BOTS_MAX,
    REMOVED_BOTS_PAGE_MAX, ROUTINE_RUNS_PAGE_MAX, ROUTINES_PAGE_MAX, SERVICE_ADDRESS_MAX,
    SPACES_MAX, TASKS_PAGE_MAX,
};
use crate::device::Device;
use crate::event::{AwayNotice, EventEnvelope};
use crate::file::MessageFile;
use crate::folder::{FolderEntry, FolderNotice, FolderProblem, RemovedBotNotice};
use crate::message::{Channel, Message};
use crate::open::{Member, UnknownMember, open_enum};
use crate::request::{BotRequest, EndedRequest, RequestSummary};
use crate::routine::{Routine, RoutineRun};
use crate::scalar::{
    ApprovalToken, BotId, ChannelId, ClientId, CommandId, DeviceLinkCode, DeviceLinkId, FolderPath,
    MessageId, PersonId, RoutineId, SpaceId, Timestamp, Uint64, ZoneName,
};
use crate::task::Task;
use crate::update::Update;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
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
    DevicesRemoved(DevicesRemoved),
    DeviceLinkMade(DeviceLinkMade),
    FoldersRead(FoldersRead),
    BotMade(BotMade),
    BotSettingsRead(BotSettingsRead),
    FolderNoticesRead(FolderNoticesRead),
    RemovedBotsRead(RemovedBotsRead),
    RemovedBotNoticesRead(RemovedBotNoticesRead),
    ChannelMade(ChannelMade),
    SpaceMade(SpaceMade),
    TasksRead(TasksRead),
    TaskRead(TaskRead),
    RoutinesRead(RoutinesRead),
    RoutineRunsRead(RoutineRunsRead),
    MessageFilesRead(MessageFilesRead),
    RoutineCreated(RoutineCreated),
    /// A kind this build does not know, sent by a newer service. Keeps every field that arrived.
    /// The command it answers is answered, and was not rejected.
    #[serde(untagged)]
    Unknown(UnknownMember),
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
    /// The owner's devices, the one added first first, this client's own among them. Absent from
    /// a service older than version 4, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<List<Device, DEVICES_MAX>>,
    /// The link this client made, while it is open. Absent when it has none, and from a service
    /// older than version 4. So a client that shows a link and reads a state without it knows that
    /// the link ended while it was away.
    ///
    /// It was used if the list has a device with this client as its `addedBy` that was not in the
    /// list when the link was made, and every device that had this client as its `addedBy` then
    /// still has it. The list to compare with is the one the client holds when `deviceLinkMade`
    /// arrives, after it has read the state on that connection. It is not the list the client read
    /// last: it may have heard of the device, and lost the connection before `deviceLinkEnded`.
    ///
    /// The second condition is there because `addedBy` moves up. A device this client authorised
    /// earlier can make a link, which ends this one, let another in, and be removed or forgotten.
    /// The new device then has this client as its `addedBy` and did not use its link. Nothing in the
    /// list tells it from one that did, so the client does not say that the link was used.
    ///
    /// Tabs that share a `ClientId` are one client here, and a device let in by another tab's link
    /// meets both conditions: a client that cannot rule that out says only that the link is over.
    ///
    /// Unless both hold, the client says only that the link is over, and not that nobody used it: a
    /// device the list had all along may have used it to be authorised again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_link_id: Option<DeviceLinkId>,
    /// The owner's spaces, the one made first first. `space` is the first of them. Absent from a
    /// service older than version 5, which has that one alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<List<Space, SPACES_MAX>>,
    /// The bots removed last, the one removed first first. `readRemovedBots` reads the ones before.
    /// Absent from a service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<RemovedBot, REMOVED_BOTS_MAX>>,
    /// Others were removed before the first of `removedBots`. Absent from a service older than
    /// version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_removed_bots: Option<bool>,
    /// The notices that were not dismissed of bots removed before the first of `removedBots`: the last
    /// of those, the one removed first first. A client shows them beside the ones its `bots` and
    /// `removedBots` have. Absent from a service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bot_notices: Option<List<RemovedBotNotice, REMOVED_BOT_NOTICES_MAX>>,
    /// There are more, of bots removed earlier, and `removedBotNotices` is then not empty. The client
    /// reads them all at once, with `readRemovedBotNotices`, so that the owner sees each. Absent from a service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_removed_bot_notices: Option<bool>,
    /// The owner had a bot once, one written by hand included. Once true it stays true. A client
    /// guides the owner through the first bot while it is false. Absent from a service older than
    /// version 5, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub had_bots: Option<bool>,
    /// Whether the service reaches the computer the bots run on. Absent from a service older than
    /// version 5, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<ComputerState>,
    /// The parts of the contract from version 5 on that the service does, each once. Absent from an older service, which
    /// does none: a client offers what takes an [`Ability`] only when it is here. No event changes
    /// it: a service that comes to do more starts again, and the client reads the state again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abilities: Option<List<Ability, ABILITIES_MAX>>,
    /// The version that runs, and a newer one. A client offers to update only when `abilities` has
    /// `updates` too. Without it, this still tells a page that it is of another version, and still
    /// brings a notice. Absent from a service older than version 6, and from one that does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<Box<Update>>,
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
    /// Each removed bot that wrote a message of this page, once, so that the message keeps a name and
    /// a face. A page has messages of no more of them than this holds: the service ends it sooner, with
    /// fewer messages and `hasOlder`. Absent when there is none, and from a service older than
    /// version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
}

/// The files of a message, in answer to `readMessageFiles`, as they are at `position`. They take the place of those
/// the client held, as in [`MessageFilesChanged`](crate::MessageFilesChanged), and later events apply on top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFilesRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    /// In the order of the text.
    pub files: List<MessageFile, MESSAGE_FILES_MAX>,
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
    /// Each removed bot that asked one of these, once, as in [`MessagesRead`]. The page of messages
    /// around a request need not name its bot: it can have asked and written nothing there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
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

/// The device that `removeDevice` removed.
///
/// Two frames of `golden/v4` hold more than one id: `rpl_devices_removed.json` and
/// `rpl_devices_removed_bounds.json`. They date from the rule version 4 was first published with, by
/// which a removal also took what the device had authorised. That rule was withdrawn, and they
/// stand for the shape only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevicesRemoved {
    /// Exactly the one the command names. A reader still takes a list of up to 32, and concludes
    /// nothing from a longer one but that these devices are gone.
    pub client_ids: List<ClientId, DEVICES_MAX>,
}

/// The link that `makeDeviceLink` made. It opens at `<address>/pair#<code>`.
///
/// This reply is the only frame that ever holds a code, and only the connection that asked gets
/// it: no event holds one, no other client's reply, no resend. A client keeps it only while it
/// shows it. `deviceLinkEnded` says when the link is over, and never comes before this reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLinkMade {
    pub link_id: DeviceLinkId,
    pub code: DeviceLinkCode,
    /// When the link's time is over, by the service's clock. A client counts what is left from
    /// the `at` of this reply, not from its own clock.
    pub ends_at: Timestamp,
    /// The outside address of the service, where a new device opens the link: an `https` origin,
    /// with neither path nor final slash. Absent when none is configured. The client then uses the
    /// origin it reaches the service by itself, and says so when that is a name of the computer
    /// alone, which no other device can open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Text<SERVICE_ADDRESS_MAX>>,
}

/// A page of the folders inside one, in answer to `readFolders`, by name. It is what the computer
/// had when it looked: no event says that a folder came or went, so a client reads again when the
/// owner comes back to the list. A client shows the folders in the order they come, `FoldBots` first in
/// the home.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FoldersRead {
    pub folders: List<FolderEntry, FOLDERS_MAX>,
    /// There are more, after the last one here: the client sends its name as `after`.
    pub more: bool,
}

/// The bot that `makeBot` made. Its `botChanged` and the `channelChanged` of its conversation came
/// before. A resend of the command gets this again, as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotMade {
    pub bot_id: BotId,
    /// Its own conversation, for the client to open.
    pub channel_id: ChannelId,
    /// The folder it has. For a `fresh` one, the name can differ from the one asked: see
    /// [`FreshFolder`](crate::FreshFolder).
    pub folder: FolderPath,
}

/// How a bot works, in answer to `readBotSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotSettingsRead {
    pub bot_id: BotId,
    pub settings: BotSettings,
}

/// A page of the bots that were removed, in answer to `readRemovedBots`. It holds them as they are at
/// `position`, and `botRemoved` applies on top. The newest page replaces the removed bots the client
/// holds. An older page goes in front of the one it was read with, and is dropped when the client no
/// longer holds that one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemovedBotsRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    /// The one removed first comes first.
    pub removed_bots: List<RemovedBot, REMOVED_BOTS_PAGE_MAX>,
    /// Others were removed before the first one here.
    pub has_older: bool,
}

/// Every notice of one bot that was not dismissed, in answer to `readFolderNotices`. A client may show
/// them while the notice the bot carries is the first one here, with the same `waiting`. After that
/// one was dismissed, or one more came, it reads them again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderNoticesRead {
    pub bot_id: BotId,
    /// The oldest first, which is the one shown. Each says how many wait behind it, so the last says 0.
    /// Empty when the bot has none.
    pub notices: List<FolderNotice, FOLDER_NOTICES_MAX>,
}

/// A page of the notices of removed bots, in answer to `readRemovedBotNotices`. It holds them as they are
/// at `position`, and `botRemoved` applies on top. A client adds them to those it holds, one for each
/// bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemovedBotNoticesRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    /// The one of the bot removed first comes first.
    pub notices: List<RemovedBotNotice, REMOVED_BOT_NOTICES_PAGE_MAX>,
    /// There are more, of bots removed before the first one here. A page that says so is not empty.
    pub has_older: bool,
}

/// The channel that `makeChannel` made. Its `channelChanged` came before. A resend gets this again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelMade {
    pub channel_id: ChannelId,
}

/// The space that `makeSpace` made. Its `spacesChanged` came before. A resend gets this again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpaceMade {
    pub space_id: SpaceId,
}

/// A page of tasks, in answer to `readTasks`. It holds them as they are at `position`, and `taskChanged`
/// applies on top. A client takes them in place of those it holds with the same ids.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TasksRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    /// The one created first comes first, or among those that ended the one that ended first.
    pub tasks: List<Task, TASKS_PAGE_MAX>,
    /// There are more before the first one here. A page that says so is not empty.
    pub has_older: bool,
    /// Each removed bot that has a task of this page, once, so that the task keeps a name and a face. A page
    /// has tasks of no more of them than this holds: the service ends it sooner, with fewer tasks and
    /// `hasOlder`. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
}

/// One task, in answer to `readTask`, as it is at `position`. `taskChanged` applies on top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    pub task: Task,
    /// The whole text of the message that began it, which never changes. The client may hold no page with
    /// that message.
    pub request: Text<MESSAGE_TEXT_MAX>,
    /// The bot of the task, when it was removed, as in [`TasksRead`]. Absent when it was not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
}

/// A page of routines, in answer to `readRoutines`. It holds them as they are at `position`, and the events of
/// routines apply on top. A client takes them in place of those it holds with the same ids.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutinesRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    /// The one created first comes first.
    pub routines: List<Routine, ROUTINES_PAGE_MAX>,
    /// There are more before the first one here. A page that says so is not empty.
    pub has_older: bool,
    /// The time zone of the computer that runs FoldBots, which a client offers first for a new routine.
    pub zone: ZoneName,
    /// Each removed bot that a `lastRun` of this page was for, once, as in [`TasksRead`]. Neither a routine nor its
    /// `openRun` ever has a removed bot: the one goes with it, and the other ends. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
}

/// A page of the runs of a routine, in answer to `readRoutineRuns`. It holds them as they are at `position`,
/// and `routineRunChanged` applies on top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRunsRead {
    /// As in [`MessagesRead`]: it does not set the last `seq` applied.
    pub position: Uint64,
    pub routine_id: RoutineId,
    /// The one due first comes first.
    pub runs: List<RoutineRun, ROUTINE_RUNS_PAGE_MAX>,
    /// There are more before the first one here. A page that says so is not empty.
    pub has_older: bool,
    /// Each removed bot that a run of this page was for, once, as in [`TasksRead`]: the owner can have given
    /// the routine to another one. The service ends a page sooner that would have more of them than this
    /// holds. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bots: Option<List<BotFace, PAGE_REMOVED_BOTS_MAX>>,
}

/// The routine that `createRoutine` created. Its `routineChanged` came before. A resend gets this again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineCreated {
    pub routine_id: RoutineId,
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
    /// Why the computer does not take the folder. There with `folderRefused`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_problem: Option<FolderProblem>,
    /// The bot in the way: the one that has the folder, with the problem `takenByBot`, or the name,
    /// with `nameTaken`. Absent otherwise, and when no bot has the name but a channel or a space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<BotId>,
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
        /// An answer the request does not offer, to a request that still waits. From version 5 also a
        /// command, or a value in one, whose [`Ability`](crate::Ability) the service does not list.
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
        /// The space has as many devices as it takes, and the command would let one more in. The
        /// owner removes one first.
        TooManyDevices = "tooManyDevices",
        /// A bot has the name, among all the owner's; or a channel has it, in the same space; or a
        /// space has it. Capitals, accents, and extra spaces make no other name. The name of a
        /// removed bot is free.
        NameTaken = "nameTaken",
        /// The computer does not take the folder for a bot. `folderProblem` says why.
        FolderRefused = "folderRefused",
        /// The computer did not answer. Nothing changed. To try again is a new command.
        ComputerUnreachable = "computerUnreachable",
        /// The computer has no memory, or no open files, for one bot more.
        ComputerFull = "computerFull",
        /// The bot is working, and what the command changes waits until it stops.
        BotWorking = "botWorking",
        /// A bot on the owner's own login may not send things out by itself: it could read that login
        /// and write it into what it sends.
        LoginMayNotPublish = "loginMayNotPublish",
        /// The owner wrote the bot in a file on the computer, and only there is it changed.
        MadeInFile = "madeInFile",
        /// There are as many bots ([`BOTS_MAX`](crate::bounds::BOTS_MAX)), channels
        /// ([`CHANNELS_MAX`](crate::bounds::CHANNELS_MAX)), or spaces
        /// ([`SPACES_MAX`](crate::bounds::SPACES_MAX)) as the owner may have. A bot's own
        /// conversation is one of the channels. Removed bots do not count.
        TooMany = "tooMany",
        /// A bot that is paused or out of reach has as many messages waiting as the service keeps. The
        /// same id stays refused. The text goes again, as a new command, once the bot is back.
        WaitingFull = "waitingFull",
        /// The bot has as many [notices](crate::FolderNotice) that wait as the service keeps
        /// ([`FOLDER_NOTICES_MAX`](crate::bounds::FOLDER_NOTICES_MAX)), or the routine as many of
        /// [its own](crate::RoutineNotice) ([`ROUTINE_NOTICES_MAX`](crate::bounds::ROUTINE_NOTICES_MAX)). Another device dismisses some
        /// first.
        NoticesFull = "noticesFull",
        /// The space has a bot or a channel, or is the last one.
        SpaceNotEmpty = "spaceNotEmpty",
        /// The offer named is not the one the service shows now. A newer one came, or it runs already.
        OfferGone = "offerGone",
        /// An update is under way, from this device or another.
        UpdateOpen = "updateOpen",
        /// The change to the new version began, and it cannot be left any more.
        UpdateChanging = "updateChanging",
        /// This version is brought at the computer, and not from a client.
        NeedsComputer = "needsComputer",
        /// The service has no such task: there never was one, or it went with its channel.
        TaskNotFound = "taskNotFound",
        /// The task ended before it could be cancelled.
        TaskEnded = "taskEnded",
        /// The service has no such routine: there never was one, or it was removed.
        RoutineNotFound = "routineNotFound",
        /// Another device changed the routine since the owner saw it. The newer one came in a `routineChanged`.
        RoutineChangedMeanwhile = "routineChangedMeanwhile",
        /// A run of the routine waits to begin, or did not end.
        RoutineRunOpen = "routineRunOpen",
        /// There are as many routines as the owner may have
        /// ([`ROUTINES_MAX`](crate::bounds::ROUTINES_MAX)).
        TooManyRoutines = "tooManyRoutines",
        /// The service does not know the time zone.
        UnknownZone = "unknownZone",
        /// The schedule has no day.
        NoDays = "noDays",
        /// The bot of the routine is not in the channel, or the channel is not there any more.
        BotNotInChannel = "botNotInChannel",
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
            "devicesRemoved" => Self::DevicesRemoved(member.known()?),
            "deviceLinkMade" => Self::DeviceLinkMade(member.known()?),
            "foldersRead" => Self::FoldersRead(member.known()?),
            "botMade" => Self::BotMade(member.known()?),
            "botSettingsRead" => Self::BotSettingsRead(member.known()?),
            "folderNoticesRead" => Self::FolderNoticesRead(member.known()?),
            "removedBotsRead" => Self::RemovedBotsRead(member.known()?),
            "removedBotNoticesRead" => Self::RemovedBotNoticesRead(member.known()?),
            "channelMade" => Self::ChannelMade(member.known()?),
            "spaceMade" => Self::SpaceMade(member.known()?),
            "tasksRead" => Self::TasksRead(member.known()?),
            "taskRead" => Self::TaskRead(member.known()?),
            "routinesRead" => Self::RoutinesRead(member.known()?),
            "routineRunsRead" => Self::RoutineRunsRead(member.known()?),
            "messageFilesRead" => Self::MessageFilesRead(member.known()?),
            "routineCreated" => Self::RoutineCreated(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_REPLY)?),
        })
    }
}
