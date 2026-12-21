//! What a bot asks its owner and waits on: a permission or a question.

use crate::bounded::{List, Text};
use crate::bounds::{
    ANSWERS_MAX, COMMAND_LINE_MAX, DESTINATION_PARTS_MAX, NAME_MAX, NOTE_MAX, OPTION_LABEL_MAX,
    OPTIONS_MAX, PATH_MAX, PATHS_MAX, QUESTION_HEADER_MAX, QUESTIONS_MAX, REQUEST_TITLE_MAX,
    SUMMARY_MAX,
};
use crate::open::{Member, open_enum};
use crate::scalar::{BotId, BotRequestId, ChannelId, CommandId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// A [Request](crate#glossary) that waits for its owner.
///
/// Every text in it is plain text, written in the bot's voice. A client shows it as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotRequest {
    pub request_id: BotRequestId,
    pub bot_id: BotId,
    /// The channel where the bot asks. The request appears there and in the home list.
    pub channel_id: ChannelId,
    pub opened_at: Timestamp,
    /// The name of the machine the bot works on.
    pub machine: Text<NAME_MAX>,
    /// The heading: "May I run this command?"
    pub title: Text<REQUEST_TITLE_MAX>,
    /// One line for the home list: "May I push the HEIC fix?"
    pub summary: Text<SUMMARY_MAX>,
    /// Always present. Why the bot asks. Null when it gave no reason.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Text<SUMMARY_MAX>>")]
    pub reason: Option<Text<SUMMARY_MAX>>,
    /// What the bot asks, by kind.
    pub detail: RequestDetail,
    /// The answers this request takes, in the order a client shows them. A client offers only
    /// these, and the service refuses every other one.
    pub answers: List<RequestAnswer, ANSWERS_MAX>,
}

/// What a request asks, tagged by `kind`. Each detail is plain data that a client shows as text.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RequestDetail {
    RunCommand(RunCommand),
    ReadFiles(ReadFiles),
    ChangeFiles(ChangeFiles),
    AppPermission(AppPermission),
    AppAccess(AppAccess),
    Questions(Questions),
    /// A kind this build does not know. Keeps every field that arrived. A client shows the
    /// request's title, summary, and reason, and offers its answers.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// Run a command line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunCommand {
    /// The command line, as it would run.
    pub command: Text<COMMAND_LINE_MAX>,
    /// Always present. The folder it would run in. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Text<PATH_MAX>>")]
    pub directory: Option<Text<PATH_MAX>>,
    /// Where its effect lands, from the nearest part to the farthest: a machine, a repository,
    /// a remote. Empty when it lands nowhere in particular.
    pub destination: List<Text<NAME_MAX>, DESTINATION_PARTS_MAX>,
}

/// Read files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadFiles {
    pub paths: List<Text<PATH_MAX>, PATHS_MAX>,
}

/// Change files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFiles {
    pub files: List<FileChange, PATHS_MAX>,
}

/// One file a bot asks to change, and the size of the change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: Text<PATH_MAX>,
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
}

/// Let an app or a tool the bot uses do something on the owner's behalf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppPermission {
    /// Always present. The app's name. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Text<NAME_MAX>>")]
    pub app: Option<Text<NAME_MAX>>,
    /// What it would do: "Read the state of the services".
    pub action: Text<SUMMARY_MAX>,
}

/// Let the bot reach an app the owner connected, or something the app holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppAccess {
    /// Always present. The app's name. Null when the bot did not say.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<Text<NAME_MAX>>")]
    pub app: Option<Text<NAME_MAX>>,
    /// What it would reach: "Read the availability alerts".
    pub action: Text<SUMMARY_MAX>,
}

/// Questions for the owner.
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
    pub prompt: Text<SUMMARY_MAX>,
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
    /// What the option says, and what a reply names to choose it. Unique within its question.
    pub label: Text<OPTION_LABEL_MAX>,
    /// More about the option. Empty when there is nothing more.
    pub description: Text<SUMMARY_MAX>,
}

open_enum!(
    /// An answer a request takes, by name.
    RequestAnswer {
        /// Allow this once.
        ApproveOnce = "approveOnce",
        /// Allow this and the same again until the bot's session ends.
        ApproveForSession = "approveForSession",
        Deny = "deny",
        /// Refuse, with a note the bot reads.
        DenyWithNote = "denyWithNote",
        /// Refuse, and stop the work the bot was doing.
        CancelTask = "cancelTask",
        /// Reply to the questions.
        Reply = "reply",
        /// Let the questions go unanswered. The bot goes on without them.
        Dismiss = "dismiss",
    }
);

/// What the owner answers to a request, tagged by `answer` with one of [`RequestAnswer`]'s
/// names.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "camelCase")]
pub enum RequestReply {
    ApproveOnce,
    ApproveForSession,
    Deny,
    DenyWithNote(DenialNote),
    CancelTask,
    Reply(Replies),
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

/// One reply per question, in the order of the request's questions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Replies {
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

/// Who or what ended a request, tagged by `by`.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum Resolution {
    /// The owner answered from a client. The client that sent `commandId` is the one that
    /// answered; every other client learns that someone else did.
    Client(ClientAnswer),
    /// The owner answered in the engine's own app.
    Engine(EngineAnswer),
    /// Nobody answered in time.
    Expired,
    /// The bot no longer needs an answer: its work stopped or moved on.
    Withdrawn,
    /// A way this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientAnswer {
    pub command_id: CommandId,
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
            "approveOnce" => Self::ApproveOnce,
            "approveForSession" => Self::ApproveForSession,
            "deny" => Self::Deny,
            "denyWithNote" => Self::DenyWithNote(member.known()?),
            "cancelTask" => Self::CancelTask,
            "reply" => Self::Reply(member.known()?),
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
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_RESOLUTION)?),
        })
    }
}
