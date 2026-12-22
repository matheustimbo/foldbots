//! What a bot asks its owner and waits on: a permission or a question.

use crate::bounded::{List, Text};
use crate::bounds::{
    APPROVALS_MAX, DESTINATION_PARTS_MAX, NAME_MAX, NOTE_MAX, OPTION_DESCRIPTION_MAX,
    OPTION_LABEL_MAX, OPTIONS_MAX, PATHS_MAX, QUESTION_HEADER_MAX, QUESTIONS_MAX, REASON_MAX,
    REFUSALS_MAX, REQUEST_TITLE_MAX,
};
use crate::open::{Member, open_enum};
use crate::scalar::{
    ApprovalToken, BotId, BotRequestId, ChannelId, ClaimedAction, ClaimedName, ClaimedPath,
    ClaimedReason, ClaimedSummary, ClientId, CommandLine, FilePath, MessageId, Timestamp,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// A [Request](crate#glossary) that waits for its owner, as the home list shows it. The client
/// reads the whole request, with what it asks and the answers it takes, with `readRequest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestSummary {
    pub request_id: BotRequestId,
    pub bot_id: BotId,
    /// The channel where the bot asks. The request appears there and in the home list.
    pub channel_id: ChannelId,
    pub opened_at: Timestamp,
    /// Version 2. The heading in English, written by the service from the request's kind, never by
    /// the bot. From version 3 a client writes the heading itself, in its owner's language, from
    /// `kind`, and does not show this one.
    pub title: Text<REQUEST_TITLE_MAX>,
    /// The bot's one line, shown as the bot's: "May I push the HEIC fix?"
    pub summary: ClaimedSummary,
    /// What the bot asks for. It is all a heading needs: no kind has a parameter in it. Absent
    /// from a service older than version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<RequestKind>,
    /// Where the bot asked, among the channel's messages. It never changes, however the request
    /// ends. Absent when the service does not know it: from one older than version 3, or for a
    /// request opened under one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<RequestPlace>,
}

/// A place between the messages of a channel. Requests with the same place come in the order of
/// their `openedAt`, and then as the service lists them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestPlace {
    /// Always present. The channel's newest message when the bot asked, one being written
    /// included. Null when the channel had none.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessageId>")]
    pub after: Option<MessageId>,
}

/// A request that no longer waits, and how it ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndedRequest {
    /// As it was while it waited.
    pub request: RequestSummary,
    pub resolution: Resolution,
}

open_enum!(
    /// What a request asks for: the `kind` of its [`RequestDetail`]. A client heads one it does
    /// not know with words that fit every request, and the bot's own line still says what it wants.
    RequestKind {
        RunCommand = "runCommand",
        ReadFiles = "readFiles",
        ChangeFiles = "changeFiles",
        AppPermission = "appPermission",
        AppAccess = "appAccess",
        Questions = "questions",
    }
);

/// A [Request](crate#glossary) that waits for its owner, whole.
///
/// A request never changes once it is open, and its id is never used again, so an answer always
/// answers the request the owner saw. A bot whose request does not fit the contract's bounds, or
/// holds a path that is not Unicode text, has it denied by the service: the service never cuts
/// what an owner approves. It also denies a question whose options repeat a label.
///
/// The service writes every fact: a [`CommandLine`] and a [`FilePath`]. The bot
/// writes every claim: the types named `Claimed`, which a client shows as the bot's words. A
/// client shows each fact and claim whole, never cut, with every control character (U+0000 to
/// U+001F, U+007F to U+009F), line or paragraph separator (U+2028, U+2029), and bidirectional
/// formatting character (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069) shown
/// escaped, as `\u{202E}`, so none can hide or reorder what the owner approves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequest {
    pub request_id: BotRequestId,
    pub bot_id: BotId,
    pub channel_id: ChannelId,
    pub opened_at: Timestamp,
    /// The name of the machine the bot works on, as the service knows it.
    pub machine: Text<NAME_MAX>,
    /// Version 2, as in [`RequestSummary`]. From version 3 a client heads the request by the kind
    /// of `detail`.
    pub title: Text<REQUEST_TITLE_MAX>,
    /// The bot's one line, shown as the bot's.
    pub summary: ClaimedSummary,
    /// Always present. Why the bot says it asks, shown as the bot's. Null when it gave no reason.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<ClaimedReason>")]
    pub reason: Option<ClaimedReason>,
    /// What the bot asks, by kind.
    pub detail: RequestDetail,
    /// The answers that let the bot go on, in the order a client shows them. A client offers
    /// them only when it knows the kind of `detail` and shows all of it. The service refuses an
    /// approval from a client whose contract version does not know that kind (`notShown`).
    pub approvals: List<Approval, APPROVALS_MAX>,
    /// The answers that stop or skip what the bot asks, in the order a client shows them, after
    /// the approvals. A client offers every one it knows, whatever the kind of `detail`.
    pub refusals: List<Refusal, REFUSALS_MAX>,
    /// The option the bot recommends, for the client to set apart from the others. At most one in
    /// a request, and only where the owner chooses between options: in `questions`. It is a mark
    /// and no more: the client chooses nothing for the owner. A client that does not know this
    /// field shows every option alike, and one that finds no such option shows no mark.
    ///
    /// The service drops the mark, and keeps the request, on every kind whose answer cannot be
    /// undone: `runCommand`, `readFiles`, `changeFiles`, `appPermission`, and `appAccess`. A
    /// command that ran has run, and what a bot has read or reached it has seen. The service keeps
    /// that list, not the bot and not the client, and a new kind is on it until the contract says
    /// otherwise. It also drops a mark that names no option of the request. Absent
    /// when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<Recommendation>,
}

/// One option of one question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    /// The question's place among the request's, from 0.
    pub question: u32,
    /// The option's label, which is unique within its question.
    pub option: Text<OPTION_LABEL_MAX>,
}

/// What a request asks, tagged by `kind`. Each detail is plain data that a client shows as text.
///
/// No version adds a field to a member, required or optional, nested or not: a new need is a new
/// member. A client ignores a field it does not know, so an older client would show the member
/// without the new field, and the owner could approve what it never showed. A new member reaches
/// that client as unknown, and it offers only refusals. A test holds each member's fields to the
/// oldest recorded version that has it (`no_version_adds_a_field_to_a_request_detail`).
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RequestDetail {
    RunCommand(RunCommand),
    ReadFiles(ReadFiles),
    ChangeFiles(ChangeFiles),
    AppPermission(AppPermission),
    AppAccess(AppAccess),
    Questions(Questions),
    /// A kind this build does not know. Keeps every field that arrived, and shows none of them.
    /// A client shows the request's summary and reason, and offers only its refusals:
    /// never an approval of what it cannot show.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

impl RequestDetail {
    /// The kind, as a summary carries it. `None` for one this build does not know.
    pub fn kind(&self) -> Option<RequestKind> {
        Some(match self {
            Self::RunCommand(_) => RequestKind::RunCommand,
            Self::ReadFiles(_) => RequestKind::ReadFiles,
            Self::ChangeFiles(_) => RequestKind::ChangeFiles,
            Self::AppPermission(_) => RequestKind::AppPermission,
            Self::AppAccess(_) => RequestKind::AppAccess,
            Self::Questions(_) => RequestKind::Questions,
            Self::Unknown(_) => return None,
        })
    }
}

/// Run a command line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunCommand {
    /// The command line the service will run: a fact.
    pub command: CommandLine,
    /// Always present. The folder the bot says it runs in: a claim. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<ClaimedPath>")]
    pub directory: Option<ClaimedPath>,
    /// Where the bot says its effect lands, from the nearest part to the farthest: a machine, a
    /// repository, a remote. A claim. Empty when the bot named nothing.
    pub destination: List<ClaimedName, DESTINATION_PARTS_MAX>,
}

/// Read files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadFiles {
    /// The paths the service will read: facts.
    pub paths: List<FilePath, PATHS_MAX>,
}

/// Change files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFiles {
    pub files: List<FileChange, PATHS_MAX>,
}

/// One file the service will change, and the size of the change, as the service counts it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    /// A fact.
    pub path: FilePath,
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
}

/// Let an app or a tool the bot uses do something on the owner's behalf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppPermission {
    /// Always present. The app the bot names: a claim. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<ClaimedName>")]
    pub app: Option<ClaimedName>,
    /// What the bot says it would do: "Read the state of the services". A claim.
    pub action: ClaimedAction,
}

/// Let the bot reach an app the owner connected, or something the app holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppAccess {
    /// Always present. The app the bot names: a claim. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<ClaimedName>")]
    pub app: Option<ClaimedName>,
    /// What the bot says it would reach: "Read the availability alerts". A claim.
    pub action: ClaimedAction,
}

/// Questions for the owner, in the bot's words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Questions {
    pub questions: List<Question, QUESTIONS_MAX>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// A short heading.
    pub header: Text<QUESTION_HEADER_MAX>,
    /// The question: "Which labels do I use?"
    pub prompt: Text<REASON_MAX>,
    /// The options to choose from. Empty when only the owner's own words answer it.
    pub options: List<QuestionOption, OPTIONS_MAX>,
    /// More than one option can be chosen.
    pub multiple: bool,
    /// An answer in the owner's own words is taken.
    pub own_words: bool,
    /// The question must be answered. A reply that leaves it empty is refused.
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    /// What the option says, and what a reply names to choose it. Unique within its question:
    /// the service denies a request whose question repeats a label.
    pub label: Text<OPTION_LABEL_MAX>,
    /// More about the option. Empty when there is nothing more.
    pub description: Text<OPTION_DESCRIPTION_MAX>,
}

open_enum!(
    /// An answer that lets the bot go on with what it asked. A client offers one only after it
    /// showed the whole request. A value this build does not know is never offered.
    Approval {
        /// Allow this once.
        ApproveOnce = "approveOnce",
        /// Allow this and the same again until the bot's session ends.
        ApproveForSession = "approveForSession",
        /// Reply to the questions.
        Reply = "reply",
    }
);

open_enum!(
    /// An answer that stops or skips what the bot asked. Safe to offer whatever the request
    /// asks. A value this build does not know is never offered.
    Refusal {
        Deny = "deny",
        /// Refuse, with a note the bot reads.
        DenyWithNote = "denyWithNote",
        /// Refuse, and stop the work the bot was doing.
        CancelTask = "cancelTask",
        /// Let the questions go unanswered. The bot goes on without them.
        Dismiss = "dismiss",
    }
);

open_enum!(
    /// An answer a request took, by name: one of [`Approval`] or [`Refusal`].
    RequestAnswer {
        ApproveOnce = "approveOnce",
        ApproveForSession = "approveForSession",
        Reply = "reply",
        Deny = "deny",
        DenyWithNote = "denyWithNote",
        CancelTask = "cancelTask",
        Dismiss = "dismiss",
    }
);

/// What the owner answers to a request, tagged by `answer` with the name of one of the
/// request's approvals or refusals.
///
/// An answer that approves carries the [`ApprovalToken`] of a `requestRead` this client received
/// for the request; a refusal carries none. The service answers `notShown` to an approval whose
/// token it did not make for this request and this client.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "camelCase")]
pub enum RequestReply {
    ApproveOnce(OnceApproval),
    ApproveForSession(SessionApproval),
    Reply(Replies),
    Deny,
    DenyWithNote(DenialNote),
    CancelTask,
    Dismiss,
    /// An answer this build does not know, sent by a newer client. The service refuses it.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DenialNote {
    pub note: Text<NOTE_MAX>,
}

/// Allow this once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnceApproval {
    pub approval_token: ApprovalToken,
}

/// Allow this and the same again until the bot's session ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionApproval {
    pub approval_token: ApprovalToken,
}

/// One reply per question, in the order of the request's questions. Replying approves, so it
/// carries the approval token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Replies {
    pub approval_token: ApprovalToken,
    pub replies: List<QuestionReply, QUESTIONS_MAX>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuestionReply {
    /// The labels of the options chosen. Empty when none is.
    pub chosen: List<Text<OPTION_LABEL_MAX>, OPTIONS_MAX>,
    /// The owner's own words. Absent when they wrote none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_words: Option<Text<NOTE_MAX>>,
}

/// Who or what ended a request, tagged by `by`. However it ended, every client removes the
/// request from every screen, for a way it does not know too.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum Resolution {
    /// The owner answered from a client. A client whose own id is `clientId` answered it;
    /// every other client learns that another one did.
    Client(ClientAnswer),
    /// The owner answered in the engine's own app.
    Engine(EngineAnswer),
    /// Nobody answered in time.
    Expired,
    /// The bot no longer needs an answer: its work moved on.
    Withdrawn,
    /// The work the bot asked for was cancelled, by the owner or by the service, before anyone
    /// answered.
    TaskCancelled,
    /// A way this build does not know. Keeps every field that arrived. The request is removed.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientAnswer {
    pub client_id: ClientId,
    pub answer: RequestAnswer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EngineAnswer {
    pub answer: RequestAnswer,
}

impl<'de> Deserialize<'de> for RequestDetail {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "runCommand" => Self::RunCommand(member.known()?),
            "readFiles" => Self::ReadFiles(member.known()?),
            "changeFiles" => Self::ChangeFiles(member.known()?),
            "appPermission" => Self::AppPermission(member.known()?),
            "appAccess" => Self::AppAccess(member.known()?),
            "questions" => Self::Questions(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_REQUEST_DETAIL)?),
        })
    }
}

impl<'de> Deserialize<'de> for RequestReply {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "answer")?;
        Ok(match member.kind.as_str() {
            "approveOnce" => Self::ApproveOnce(member.known()?),
            "approveForSession" => Self::ApproveForSession(member.known()?),
            "reply" => Self::Reply(member.known()?),
            "deny" => Self::Deny,
            "denyWithNote" => Self::DenyWithNote(member.known()?),
            "cancelTask" => Self::CancelTask,
            "dismiss" => Self::Dismiss,
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_REQUEST_REPLY)?),
        })
    }
}

impl<'de> Deserialize<'de> for Resolution {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "by")?;
        Ok(match member.kind.as_str() {
            "client" => Self::Client(member.known()?),
            "engine" => Self::Engine(member.known()?),
            "expired" => Self::Expired,
            "withdrawn" => Self::Withdrawn,
            "taskCancelled" => Self::TaskCancelled,
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_RESOLUTION)?),
        })
    }
}
