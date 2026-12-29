//! Requests a thread waits on: an approval the agent needs, or questions for its owner.
//!
//! T3 Code keeps each one in two places. A runtime request holds its id, kind, and status. A turn
//! item that names the request holds what it asks. The adapter joins the two into a
//! [`PendingRequest`] and carries what T3 Code offers. It does not judge whether an answer is safe.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::T3Error;
use crate::ids::{QuestionId, RunId, RuntimeRequestId, ThreadId};
use crate::model::open_enum;
use crate::rpc::{DismissRequest, Reply, RespondToRequest};
use crate::turn::NativeRef;

mod watch;
pub use watch::{RequestChange, RequestStreamItem, RequestWatch, RequestWatchError};

open_enum!(
    redacted
    /// What a request asks for. T3 Code adds kinds over time, and an unknown one is kept.
    RequestKind {
        Command = "command",
        FileRead = "file-read",
        FileChange = "file-change",
        McpElicitation = "mcp-elicitation",
        Permission = "permission",
        DynamicToolCall = "dynamic_tool_call",
        UserInput = "user_input",
        AuthRefresh = "auth_refresh",
    }
);
open_enum!(
    redacted
    /// Where a request stands. Only `Pending` can be answered.
    RequestStatus {
        Pending = "pending",
        Resolved = "resolved",
        Expired = "expired",
        Cancelled = "cancelled",
    }
);
open_enum!(
    redacted
    /// An answer to an approval.
    ApprovalDecision {
        Accept = "accept",
        AcceptForSession = "acceptForSession",
        AcceptAlways = "acceptAlways",
        Decline = "decline",
        Cancel = "cancel",
    }
    other: "A request that offers one is answered with it as it came, its word unchanged, and the \
        adapter cannot say what it does. A screen must show it as dangerous."
);

open_enum!(
    redacted
    /// Why an approval reached the owner although the thread runs with full access: the owner's
    /// own rule asks for it (`AskRule`), or the provider checks it even when its checks are
    /// bypassed (`ProviderCheck`).
    FullAccessOverride {
        AskRule = "ask_rule",
        ProviderCheck = "provider_check",
    }
);

/// Text from T3 Code, its provider, or the owner: a prompt, a label, an answer. `Debug` does not
/// show it, since a command line can hold a credential and a panic message can reach a public log.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct FreeText(String);

impl FreeText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for FreeText {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl From<String> for FreeText {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl Serialize for FreeText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl std::fmt::Debug for FreeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// How an answer reaches the agent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponseCapability {
    /// The agent waits in a live provider session, and the answer goes straight to it.
    #[serde(rename_all = "camelCase")]
    Live {
        /// A decline can carry a message for the agent.
        #[serde(default)]
        supports_feedback: bool,
    },
    /// The run goes on without the answer, which reaches the thread as a message. Only such a
    /// question can be dismissed.
    Message,
    /// The request can no longer be answered. `reason` is T3 Code's own text.
    NotResumable { reason: FreeText },
    /// A way this adapter does not know.
    #[serde(other)]
    Other,
}

/// A request that waits for an answer.
///
/// The adapter makes one only by decoding T3 Code's answers, and makes an answer only from one,
/// so code that uses these types as meant answers a request T3 Code sent with what that request
/// offered. The fields are private, so such code cannot edit what T3 Code sent by mistake:
///
/// ```compile_fail
/// # use t3_adapter::{ids::ThreadId, requests::PendingRequest};
/// fn forge(request: &PendingRequest) -> PendingRequest {
///     PendingRequest { thread_id: ThreadId::new("another"), ..request.clone() }
/// }
/// ```
///
/// Nor what it asks:
///
/// ```compile_fail
/// # use t3_adapter::requests::Approval;
/// fn forge(approval: &Approval) -> Approval {
///     Approval { options: Vec::new(), ..approval.clone() }
/// }
/// ```
///
/// ```compile_fail
/// # use t3_adapter::requests::{ApprovalDecision, ApprovalOption};
/// fn forge(option: &ApprovalOption) -> ApprovalOption {
///     ApprovalOption { decision: ApprovalDecision::AcceptAlways, ..option.clone() }
/// }
/// ```
///
/// ```compile_fail
/// # use t3_adapter::requests::Question;
/// fn forge(question: &Question) -> Question {
///     Question { multi_select: true, ..question.clone() }
/// }
/// ```
///
/// ```compile_fail
/// # use t3_adapter::requests::QuestionOption;
/// fn forge(option: &QuestionOption) -> QuestionOption {
///     QuestionOption { value: None, ..option.clone() }
/// }
/// ```
///
/// This guards against mistakes in the code that calls the adapter. It is not a security
/// boundary against that code. [`PendingRequests`] and [`RequestStreamItem`] implement
/// `Deserialize`, as an [`Rpc::Response`](crate::rpc::Rpc::Response) and a
/// [`StreamRpc::Item`](crate::rpc::StreamRpc::Item) must, so a caller can decode a request from
/// JSON of its own. [`Rpc`](crate::rpc::Rpc) is a public trait, so a caller can also send a
/// command it wrote by hand. The boundaries are T3 Code itself and, later, the project's broker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRequest {
    id: RuntimeRequestId,
    thread_id: ThreadId,
    kind: RequestKind,
    created_at: CreatedAt,
    response_capability: ResponseCapability,
    native_id: Option<String>,
    run_id: Option<RunId>,
    ask: Ask,
}

/// When T3 Code raised a request, as T3 Code wrote it. `Debug` shows it only when it reads as an
/// ISO 8601 time: anything else there is server text.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub(crate) struct CreatedAt(String);

impl CreatedAt {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for CreatedAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if reads_as_time(&self.0) {
            write!(f, "{:?}", self.0)
        } else {
            f.write_str("<redacted>")
        }
    }
}

/// `YYYY-MM-DDTHH:MM:SS`, an optional fraction, then `Z` or an offset `+HH:MM` or `-HH:MM`.
fn reads_as_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |at: &[usize]| at.iter().all(|&i| bytes[i].is_ascii_digit());
    let date_and_time = bytes.len() >= 20
        && digits(&[0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18])
        && [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')]
            .iter()
            .all(|&(i, mark)| bytes[i] == mark);
    if !date_and_time {
        return false;
    }
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let length = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if length == 0 {
            return false;
        }
        rest = &fraction[length..];
    }
    match rest.as_bytes() {
        [b'Z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => [h1, h2, m1, m2].iter().all(|d| d.is_ascii_digit()),
        _ => false,
    }
}

impl PendingRequest {
    pub fn id(&self) -> &RuntimeRequestId {
        &self.id
    }

    pub fn thread_id(&self) -> &ThreadId {
        &self.thread_id
    }

    pub fn kind(&self) -> &RequestKind {
        &self.kind
    }

    /// When T3 Code raised it, as T3 Code wrote it (ISO 8601, UTC). `Debug` shows it only when it
    /// reads as such a time.
    pub fn created_at(&self) -> &str {
        &self.created_at.0
    }

    pub fn response_capability(&self) -> &ResponseCapability {
        &self.response_capability
    }

    pub fn ask(&self) -> &Ask {
        &self.ask
    }

    /// The run that asks, as the request's own item names it. `None` while the request is
    /// [`Ask::Unread`].
    pub fn run_id(&self) -> Option<&RunId> {
        self.run_id.as_ref()
    }

    /// The provider's own id for what it asks about: its use of a tool, for one.
    pub(crate) fn native_id(&self) -> Option<&str> {
        self.native_id.as_deref()
    }
}

/// What a request asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Approve or refuse what the agent is about to do.
    Approval(Approval),
    /// Questions for the owner.
    Questions(Vec<Question>),
    /// A request the adapter does not answer: a kind it does not show as an approval or as
    /// questions (`auth_refresh`, `dynamic_tool_call`, which T3 Code's own client skips, or one
    /// T3 Code adds later), or one whose turn item has not arrived or is of a type its kind does
    /// not take. Its id, kind, and time can be shown. Every answer and dismiss of it is refused.
    Unread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    prompt: Option<FreeText>,
    reason: Option<FreeText>,
    options: Vec<ApprovalOption>,
    full_access_override: Option<FullAccessOverride>,
    app_name: Option<FreeText>,
    push_hooks: Option<PushHooks>,
}

impl Approval {
    /// What the agent wants to do, in T3 Code's words: a command and its directory, for one.
    pub fn prompt(&self) -> Option<&str> {
        self.prompt.as_ref().map(FreeText::as_str)
    }

    /// Why the agent asks.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_ref().map(FreeText::as_str)
    }

    /// The answers this request accepts. When the item carries no `options`, these are the four
    /// that T3 Code's own client offers then: cancel, decline, accept for the session, and accept.
    /// They are the client's default, not options the provider offered. When it carries an empty
    /// list, there are none, as in T3 Code's client: no decision can be sent, and the owner can
    /// only stop the run.
    pub fn options(&self) -> &[ApprovalOption] {
        &self.options
    }

    /// Set when the approval reached the owner although the thread runs with full access.
    pub fn full_access_override(&self) -> Option<&FullAccessOverride> {
        self.full_access_override.as_ref()
    }

    /// The app that asks, for an approval that names one.
    pub fn app_name(&self) -> Option<&str> {
        self.app_name.as_ref().map(FreeText::as_str)
    }

    /// What a push would run, for an approval to run a repository's push hooks. The prompt is then
    /// one sentence, and the branch, the hook files, and the hook commands are only here.
    pub fn push_hooks(&self) -> Option<&PushHooks> {
        self.push_hooks.as_ref()
    }
}

/// The hooks a push would run, as T3 Code names them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PushHooks {
    branch: FreeText,
    files: Vec<FreeText>,
    commands: Vec<PushHookCommand>,
}

impl PushHooks {
    pub fn branch(&self) -> &str {
        self.branch.as_str()
    }

    /// Hook files, relative to the checkout when they are in it.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(FreeText::as_str)
    }

    /// Hooks Git's configuration defines.
    pub fn commands(&self) -> &[PushHookCommand] {
        &self.commands
    }
}

/// A hook Git's configuration defines.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PushHookCommand {
    name: FreeText,
    command: FreeText,
}

impl PushHookCommand {
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn command(&self) -> &str {
        self.command.as_str()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ApprovalOption {
    decision: ApprovalDecision,
    label: FreeText,
    #[serde(default)]
    warning: Option<FreeText>,
}

impl ApprovalOption {
    pub fn decision(&self) -> &ApprovalDecision {
        &self.decision
    }

    pub fn label(&self) -> &str {
        self.label.as_str()
    }

    /// What choosing it means, when the provider warns about it.
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_ref().map(FreeText::as_str)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    id: QuestionId,
    header: FreeText,
    question: FreeText,
    #[serde(default)]
    options: Vec<QuestionOption>,
    #[serde(default)]
    multi_select: bool,
    #[serde(default)]
    allow_custom_answer: Option<bool>,
    #[serde(default)]
    required: Option<bool>,
    #[serde(default)]
    min_selections: Option<u32>,
}

impl Question {
    pub fn id(&self) -> &QuestionId {
        &self.id
    }

    /// A short title for the question.
    pub fn header(&self) -> &str {
        self.header.as_str()
    }

    pub fn question(&self) -> &str {
        self.question.as_str()
    }

    pub fn options(&self) -> &[QuestionOption] {
        &self.options
    }

    /// More than one option can be chosen.
    pub fn multi_select(&self) -> bool {
        self.multi_select
    }

    /// An answer of the owner's own words is accepted. T3 Code's own client takes them unless the
    /// question says `allowCustomAnswer: false`, or it is a multiple choice that requires a
    /// number of options (see [`Question::min_selections`]), and so does the adapter.
    pub fn allow_custom_answer(&self) -> bool {
        self.allow_custom_answer != Some(false) && !self.selections_required()
    }

    /// The question must be in the answers. Only `required: false` makes it optional.
    pub fn required(&self) -> bool {
        self.required != Some(false)
    }

    /// The fewest different options an answer to a multiple choice names when it names any:
    /// `minSelections`, or one.
    pub fn min_selections(&self) -> u32 {
        self.min_selections.unwrap_or(1).max(1)
    }

    /// A multiple choice answered with no option: "none of these". T3 Code's client sends it as
    /// an empty list unless the question says `required: true`.
    pub fn takes_none(&self) -> bool {
        self.multi_select && self.required != Some(true)
    }

    /// T3 Code's client lets nothing but options answer a multiple choice marked `required: true`
    /// with a `minSelections`.
    fn selections_required(&self) -> bool {
        self.multi_select && self.required == Some(true) && self.min_selections.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct QuestionOption {
    label: FreeText,
    description: FreeText,
    #[serde(default)]
    value: Option<FreeText>,
}

impl QuestionOption {
    pub fn label(&self) -> &str {
        self.label.as_str()
    }

    pub fn description(&self) -> &str {
        self.description.as_str()
    }

    /// What an answer that picks this option carries: its value as sent, or, when it has none,
    /// its label without the blanks around it, as T3 Code's client sends it. An option with no
    /// value and a blank label carries nothing and cannot be picked.
    pub fn answer(&self) -> &str {
        match &self.value {
            Some(value) => value.as_str(),
            None => self.label.as_str().trim(),
        }
    }
}

/// An answer to one question. `Debug` shows its shape and not its words.
///
/// It is sent as T3 Code's own client would send it: an answer to a multiple choice is a list of
/// its options, each once, in the order first given, even when it is one [`Answer::Choice`].
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Answer {
    /// One option, named by [`QuestionOption::answer`].
    Choice(String),
    /// Options of a multiple choice. An empty list is "none of these"
    /// ([`Question::takes_none`]).
    Choices(Vec<String>),
    /// The owner's own words, for a question that takes them, sent without the blanks around
    /// them. Blank words answer only a question
    /// marked `required: false` that has no options, and are sent as `""`, as T3 Code's client
    /// sends that question when it is skipped.
    Text(String),
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Choice(_) => f.write_str("Choice(<redacted>)"),
            Self::Choices(choices) => write!(f, "Choices(<{} redacted>)", choices.len()),
            Self::Text(_) => f.write_str("Text(<redacted>)"),
        }
    }
}

/// Why the adapter did not make an answer or a dismiss. Nothing was sent to T3 Code.
///
/// T3 Code itself takes an answer the request did not offer and passes it to the agent (see
/// `COMPAT.md`), so the adapter checks it against what the request offered.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    /// A decision for questions, or answers for an approval, or a request the adapter does not
    /// read.
    #[error("the request asks something else")]
    WrongAsk,
    #[error("the request does not offer this decision")]
    NotOffered(ApprovalDecision),
    #[error("an answer names a question the request does not ask")]
    UnknownQuestion(QuestionId),
    #[error("an answer is none of its question's options")]
    NotAnOption(QuestionId),
    #[error("a question that takes one option got several")]
    OneOption(QuestionId),
    /// Own words for a question that says `allowCustomAnswer: false`, or for a multiple choice
    /// that requires a number of options.
    #[error("a question that takes only its options got an answer in the owner's words")]
    NoOwnWords(QuestionId),
    /// A question T3 Code did not mark optional (`required: false`) has no answer.
    #[error("a question that needs an answer has none")]
    Unanswered(QuestionId),
    /// A multiple choice got fewer different options than its `minSelections`, or none when it
    /// says `required: true`.
    #[error("a multiple choice got fewer options than it needs")]
    TooFewChoices(QuestionId),
    /// An answer in the owner's words is empty or only blanks, for a question that has options or
    /// is not marked `required: false`.
    #[error("an answer in the owner's words is blank")]
    Blank(QuestionId),
    /// Feedback with a decline is empty or only blanks. T3 Code refuses it with the same words as
    /// feedback the request does not take.
    #[error("the feedback is blank")]
    BlankFeedback,
    /// T3 Code can no longer pass an answer on ([`ResponseCapability::NotResumable`]).
    #[error("the request can no longer be answered")]
    NotResumable,
    /// A dismiss of questions the run waits on: they need an answer.
    #[error("the questions need an answer and cannot be put aside")]
    NotDismissible,
}

impl PendingRequest {
    /// Answers an approval with one of the decisions it offered.
    pub fn decide(&self, decision: ApprovalDecision) -> Result<RespondToRequest, AnswerError> {
        self.answerable()?;
        self.offered(&decision)?;
        Ok(RespondToRequest::new(
            self,
            Reply::Decision {
                decision,
                feedback: None,
            },
        ))
    }

    /// Declines an approval with a message for the agent. T3 Code takes it only from a provider
    /// that supports it ([`ResponseCapability::Live`] with `supports_feedback`), and refuses the
    /// rest itself.
    pub fn decline_with_feedback(
        &self,
        feedback: impl Into<String>,
    ) -> Result<RespondToRequest, AnswerError> {
        self.answerable()?;
        self.offered(&ApprovalDecision::Decline)?;
        let feedback = feedback.into();
        if feedback.trim().is_empty() {
            return Err(AnswerError::BlankFeedback);
        }
        Ok(RespondToRequest::new(
            self,
            Reply::Decision {
                decision: ApprovalDecision::Decline,
                feedback: Some(FreeText(feedback)),
            },
        ))
    }

    /// Declines a request the adapter does not read ([`Ask::Unread`]), with a message for the agent:
    /// the one answer that needs no knowledge of what is asked. T3 Code takes it from a provider that
    /// supports feedback, and the adapter refuses the rest first. A question takes no decision.
    pub fn decline_unread(
        &self,
        feedback: impl Into<String>,
    ) -> Result<RespondToRequest, AnswerError> {
        let takes_feedback = ResponseCapability::Live {
            supports_feedback: true,
        };
        if self.ask != Ask::Unread
            || self.kind == RequestKind::UserInput
            || self.response_capability != takes_feedback
        {
            return Err(AnswerError::WrongAsk);
        }
        let feedback = feedback.into();
        if feedback.trim().is_empty() {
            return Err(AnswerError::BlankFeedback);
        }
        Ok(RespondToRequest::new(
            self,
            Reply::Decision {
                decision: ApprovalDecision::Decline,
                feedback: Some(FreeText(feedback)),
            },
        ))
    }

    /// Answers questions, keyed by their ids, each with an answer its question takes, as T3 Code's
    /// own client would submit it. Every question that is not optional needs one.
    pub fn answer(
        &self,
        answers: BTreeMap<QuestionId, Answer>,
    ) -> Result<RespondToRequest, AnswerError> {
        let (_, answers) = self.submitted(answers)?;
        Ok(RespondToRequest::new(self, Reply::Answers { answers }))
    }

    /// The text of the message that T3 Code itself makes of these answers to questions no run waits on
    /// ([`ResponseCapability::Message`]), under the same checks as [`Self::answer`]. `None` when they say
    /// nothing, which T3 Code refuses.
    ///
    /// It is written as `dispatchRuntimeRequestRespond` and `formatQuestionReplyText` of T3 Code 0.1.17 do.
    pub fn answer_in_words(
        &self,
        answers: BTreeMap<QuestionId, Answer>,
    ) -> Result<Option<String>, AnswerError> {
        let (questions, answers) = self.submitted(answers)?;
        let parts = questions.iter().filter_map(|question| {
            let said = question.in_words(answers.get(&question.id)?)?;
            Some(format!("{}\n{said}", question.question()))
        });
        let parts: Vec<_> = parts.collect();
        Ok((!parts.is_empty()).then(|| parts.join("\n\n")))
    }

    /// The questions, and these answers as T3 Code's own client would submit them.
    fn submitted(
        &self,
        answers: BTreeMap<QuestionId, Answer>,
    ) -> Result<(&[Question], BTreeMap<QuestionId, Answer>), AnswerError> {
        self.answerable()?;
        let Ask::Questions(questions) = &self.ask else {
            return Err(AnswerError::WrongAsk);
        };
        let answers = answers
            .into_iter()
            .map(|(id, answer)| {
                let question = questions
                    .iter()
                    .find(|question| question.id == id)
                    .ok_or_else(|| AnswerError::UnknownQuestion(id.clone()))?;
                Ok((id, question.submitted(answer)?))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        if let Some(unanswered) = questions
            .iter()
            .find(|question| question.required() && !answers.contains_key(&question.id))
        {
            return Err(AnswerError::Unanswered(unanswered.id.clone()));
        }
        Ok((questions, answers))
    }

    /// Puts questions aside without an answer. T3 Code takes it only for questions whose run goes
    /// on without them ([`ResponseCapability::Message`]), and the adapter refuses the rest first:
    /// an approval, a request it does not read, and questions the run waits on.
    pub fn dismiss(&self) -> Result<DismissRequest, AnswerError> {
        let Ask::Questions(_) = &self.ask else {
            return Err(AnswerError::WrongAsk);
        };
        if self.response_capability != ResponseCapability::Message {
            return Err(AnswerError::NotDismissible);
        }
        Ok(DismissRequest::new(self))
    }
}

impl PendingRequest {
    /// T3 Code refuses an answer to a request it can no longer pass on, with its own reason.
    fn answerable(&self) -> Result<(), AnswerError> {
        match self.response_capability {
            ResponseCapability::NotResumable { .. } => Err(AnswerError::NotResumable),
            _ => Ok(()),
        }
    }

    fn offered(&self, decision: &ApprovalDecision) -> Result<(), AnswerError> {
        let Ask::Approval(approval) = &self.ask else {
            return Err(AnswerError::WrongAsk);
        };
        if approval
            .options
            .iter()
            .any(|option| &option.decision == decision)
        {
            Ok(())
        } else {
            Err(AnswerError::NotOffered(decision.clone()))
        }
    }
}

impl Question {
    /// `answer` as T3 Code's client would submit it (`resolvePendingUserInputAnswer` in
    /// `pendingUserInput.ts`), or why that client would submit none.
    fn submitted(&self, answer: Answer) -> Result<Answer, AnswerError> {
        let id = || self.id.clone();
        match answer {
            Answer::Text(words) if words.trim().is_empty() => {
                if self.required == Some(false) && self.options.is_empty() {
                    Ok(Answer::Text(String::new()))
                } else {
                    Err(AnswerError::Blank(id()))
                }
            }
            Answer::Text(_) if !self.allow_custom_answer() => Err(AnswerError::NoOwnWords(id())),
            Answer::Text(words) => Ok(Answer::Text(words.trim().to_owned())),
            Answer::Choices(_) if !self.multi_select => Err(AnswerError::OneOption(id())),
            Answer::Choice(value) if !self.multi_select && self.offers(&value) => {
                Ok(Answer::Choice(value))
            }
            Answer::Choice(_) if !self.multi_select => Err(AnswerError::NotAnOption(id())),
            Answer::Choice(value) => self.selections(vec![value]),
            Answer::Choices(values) => self.selections(values),
        }
    }

    /// This answer as the bot reads it, with the label of each option. `None` for one that was skipped.
    fn in_words(&self, answer: &Answer) -> Option<String> {
        let values = match answer {
            Answer::Choice(one) | Answer::Text(one) => std::slice::from_ref(one),
            Answer::Choices(none) if none.is_empty() => return Some("None selected".into()),
            Answer::Choices(several) => &several[..],
        };
        let label = |value: &String| {
            let is = |option: &&QuestionOption| {
                option
                    .value
                    .as_ref()
                    .is_some_and(|own| own.as_str() == value)
            };
            let option = self.options.iter().find(is);
            option.map_or_else(|| value.clone(), |option| option.label().to_owned())
        };
        let said = values.iter().map(label).collect::<Vec<_>>().join(", ");
        let said = said.trim();
        (!said.is_empty()).then(|| said.to_owned())
    }

    /// Options of a multiple choice: each once, in the order first given.
    fn selections(&self, values: Vec<String>) -> Result<Answer, AnswerError> {
        if !values.iter().all(|value| self.offers(value)) {
            return Err(AnswerError::NotAnOption(self.id.clone()));
        }
        let mut distinct: Vec<String> = Vec::with_capacity(values.len());
        for value in values {
            if !distinct.contains(&value) {
                distinct.push(value);
            }
        }
        let enough = if distinct.is_empty() {
            self.takes_none()
        } else {
            distinct.len() >= self.min_selections() as usize
        };
        if !enough {
            return Err(AnswerError::TooFewChoices(self.id.clone()));
        }
        Ok(Answer::Choices(distinct))
    }

    /// `value` is what one of the options carries ([`QuestionOption::answer`]).
    fn offers(&self, value: &str) -> bool {
        self.options.iter().any(|option| match &option.value {
            Some(exact) => exact.as_str() == value,
            None => !value.is_empty() && option.answer() == value,
        })
    }
}

/// Why T3 Code refused an answer or a dismiss, as far as T3 Code lets the cases be told apart.
///
/// T3 Code looks a request up by thread and id together, so an id from another thread reads the
/// same as an id it never made. A dismiss says even less: a missing request, another thread's,
/// and one already answered all read the same.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RequestRefusal {
    /// The thread has no request with this id: it never had one, or the id is another thread's.
    #[error("the thread has no request with this id")]
    NotFound,
    /// The request no longer waits: it was answered, by this client or another, or it ended.
    /// Always `Resolved`, `Expired`, or `Cancelled`.
    #[error("the request no longer waits for an answer")]
    Ended(RequestStatus),
    /// The thread does not exist.
    #[error("the thread does not exist")]
    ThreadNotFound,
    /// A dismiss of a question that does not wait: missing, another thread's, or answered.
    #[error("the question does not wait for an answer")]
    NotWaiting,
    /// A dismiss of a question the run waits on. Answer it, or stop the turn.
    #[error("the question needs an answer")]
    NeedsAnswer,
    /// Feedback the request does not take, from a provider that does not support it.
    #[error("the request does not take feedback")]
    FeedbackNotTaken,
    /// T3 Code refused another answer or dismiss under this command id before, and refuses
    /// whatever comes under it from then on, a good answer too. Send it under a new id.
    #[error("the command id was refused before")]
    RefusedBefore,
}

impl RequestRefusal {
    /// Reads a refusal of [`RespondToRequest`] or [`DismissRequest`] from the error T3 Code
    /// answered with. `None` for any other error, including a refusal the adapter does not know.
    pub fn read(error: &T3Error) -> Option<Self> {
        let T3Error::Rejected {
            tag: "orchestration.dispatchCommand",
            cause,
        } = error
        else {
            return None;
        };
        let failure = cause
            .as_array()?
            .iter()
            .find(|part| part["_tag"] == "Fail")?;
        let error = &failure["error"];
        if error["_tag"] != "OrchestrationV2DispatchCommandError" {
            return None;
        }
        let command = error["commandType"].as_str()?;
        if !matches!(command, RESPOND | DISMISS) {
            return None;
        }
        if error["cause"]["cause"]["name"] == "ProjectionStoreThreadNotFoundError" {
            return Some(Self::ThreadNotFound);
        }
        let detail = error["detail"].as_str()?;
        // Before the rest: the first reason follows, and would read as this one's.
        if refused_before(error) {
            return Some(Self::RefusedBefore);
        }
        match command {
            RESPOND => Self::of_respond(detail),
            DISMISS => match detail {
                "This question has already been answered." => Some(Self::NotWaiting),
                "This question needs an answer. Answer it or stop the turn." => {
                    Some(Self::NeedsAnswer)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The request id is in the middle of the text and can hold anything, so the text is read by
    /// how it starts and how it ends. Only a status that ends a request reads as `Ended`: any
    /// other word there, such as `pending` or one T3 Code adds later, reads as nothing.
    fn of_respond(detail: &str) -> Option<Self> {
        if detail == "Feedback requires a live approval that supports it and a decline decision." {
            return Some(Self::FeedbackNotTaken);
        }
        let about_request = detail.strip_prefix("Runtime request ")?;
        if about_request.ends_with(" was not found.") {
            return Some(Self::NotFound);
        }
        let ended = [
            RequestStatus::Resolved,
            RequestStatus::Expired,
            RequestStatus::Cancelled,
        ];
        ended
            .into_iter()
            .find(|status| about_request.ends_with(&format!(" is {}.", status.as_str())))
            .map(Self::Ended)
    }
}

/// Whether the cause of a refused `orchestration.dispatchCommand` says that T3 Code refused the
/// command's id once, and so refuses it for ever. `error` is the cause's one `Fail`'s.
pub(crate) fn refused_before(error: &Value) -> bool {
    error["detail"].as_str().is_some_and(|detail| {
        detail.starts_with("Command ") && detail.contains(" was previously rejected: ")
    })
}

/// Whether the cause of a refused `orchestration.dispatchCommand` says that T3 Code took the
/// command's id before, for another thread than this one. `error` is the cause's one `Fail`'s.
pub(crate) fn taken_elsewhere(error: &Value) -> bool {
    error["detail"].as_str().is_some_and(|detail| {
        detail.starts_with("Command ")
            && detail.contains(" was already handled for thread ")
            && detail.contains(" and cannot be replayed for ")
    })
}

/// Whether the cause of a refused `queue.resume` says that the last turn that ran met the usage limit. T3 Code then
/// lets the queue go on with the owner's next message, or after a turn that it goes on with by itself. `error` is the
/// cause's one `Fail`'s.
pub(crate) fn held_by_the_limit(error: &Value) -> bool {
    let detail = error["detail"].as_str();
    detail.is_some_and(|why| why.contains("Continue the limited thread before resuming its queue."))
}

const RESPOND: &str = "runtime-request.respond";
const DISMISS: &str = "thread.user-input.dismiss";

/// The requests a thread waits on, read from its projection.
#[derive(Clone, Debug)]
pub struct PendingRequests {
    pub thread_id: ThreadId,
    pub requests: Vec<PendingRequest>,
}

impl<'de> Deserialize<'de> for PendingRequests {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Thread {
            id: ThreadId,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Slice {
            thread: Thread,
            runtime_requests: Vec<RequestRecord>,
            turn_items: Vec<TurnItem>,
        }
        let slice = Slice::deserialize(deserializer)?;
        let requests = pending(&slice.thread.id, &slice.runtime_requests, &slice.turn_items);
        Ok(Self {
            thread_id: slice.thread.id,
            requests,
        })
    }
}

/// A runtime request as T3 Code stores it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RequestRecord {
    pub(crate) id: RuntimeRequestId,
    /// The node the request belongs to. T3 Code always sends it. It is optional here so that a
    /// record without one still joins on its id.
    #[serde(default)]
    pub(crate) node_id: Option<String>,
    pub(crate) kind: RequestKind,
    pub(crate) status: RequestStatus,
    pub(crate) response_capability: ResponseCapability,
    pub(crate) created_at: CreatedAt,
    #[serde(default)]
    pub(crate) native_request_ref: Option<NativeRef>,
    #[serde(default)]
    decision: Option<ApprovalDecision>,
    #[serde(default)]
    feedback: Option<FreeText>,
    #[serde(default, deserialize_with = "answers_in_shape")]
    answers: Option<BTreeMap<QuestionId, Vec<FreeText>>>,
}

/// Reads the answers T3 Code keeps for each question: one text, or several for a multiple choice.
///
/// T3 Code keeps whatever a client sent, so what is not text is dropped. One odd answer must not
/// make the whole thread unreadable.
fn answers_in_shape<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<QuestionId, Vec<FreeText>>>, D::Error> {
    let Value::Object(answers) = Value::deserialize(deserializer)? else {
        return Ok(None);
    };
    let read = |given: Value| match given {
        Value::String(text) => Some(vec![text.into()]),
        Value::Array(several) => {
            let texts = several.iter().filter_map(Value::as_str);
            Some(texts.map(FreeText::from).collect())
        }
        _ => None,
    };
    let answers = answers.into_iter();
    Ok(Some(
        answers
            .filter_map(|(question, given)| Some((QuestionId::new(question), read(given)?)))
            .collect(),
    ))
}

/// The answer that ended a request, from whichever client it came.
///
/// T3 Code took this one, whatever other answers it said yes to. It does not say that the
/// provider heard it: the request ends first, and T3 Code hands the answer over after. See
/// [`TurnChange::AnswerUnconfirmed`](crate::turn::TurnChange::AnswerUnconfirmed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GivenAnswer {
    Decision {
        decision: ApprovalDecision,
        feedback: Option<FreeText>,
    },
    /// What was answered to each question: options and the owner's own words alike, since T3 Code
    /// does not tell them apart.
    Answers(BTreeMap<QuestionId, Vec<FreeText>>),
}

/// A request that no longer waits.
#[derive(Clone, Debug)]
pub(crate) struct EndedRequest {
    pub id: RuntimeRequestId,
    pub kind: RequestKind,
    pub status: RequestStatus,
    pub created_at: CreatedAt,
    pub answer: Option<GivenAnswer>,
}

impl RequestRecord {
    pub(crate) fn ended(&self) -> Option<EndedRequest> {
        (self.status != RequestStatus::Pending).then(|| EndedRequest {
            id: self.id.clone(),
            kind: self.kind.clone(),
            status: self.status.clone(),
            created_at: self.created_at.clone(),
            answer: self.given(),
        })
    }

    /// The answer that resolved the request. `None` for one that ended without an answer, or
    /// where T3 Code does not say which.
    pub(crate) fn given(&self) -> Option<GivenAnswer> {
        if self.status != RequestStatus::Resolved {
            return None;
        }
        // T3 Code takes answers for an approval too, where they mean nothing.
        if let (RequestKind::UserInput, Some(answers)) = (&self.kind, &self.answers) {
            return Some(GivenAnswer::Answers(answers.clone()));
        }
        Some(GivenAnswer::Decision {
            decision: self.decision.clone()?,
            feedback: self.feedback.clone(),
        })
    }
}

/// A turn item, read only for what a request asks.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum TurnItem {
    #[serde(rename = "approval_request", rename_all = "camelCase")]
    Approval {
        id: String,
        thread_id: ThreadId,
        #[serde(default)]
        run_id: Option<RunId>,
        #[serde(default)]
        node_id: Option<String>,
        #[serde(default)]
        status: ItemStatus,
        request_id: RuntimeRequestId,
        #[serde(default)]
        prompt: Option<FreeText>,
        #[serde(default)]
        reason: Option<FreeText>,
        #[serde(default)]
        options: Option<Vec<ApprovalOption>>,
        #[serde(default)]
        full_access_override: Option<FullAccessOverride>,
        #[serde(default)]
        app_name: Option<FreeText>,
        #[serde(default)]
        push_hooks: Option<PushHooks>,
    },
    #[serde(rename = "user_input_request", rename_all = "camelCase")]
    Questions {
        id: String,
        thread_id: ThreadId,
        #[serde(default)]
        run_id: Option<RunId>,
        #[serde(default)]
        node_id: Option<String>,
        #[serde(default)]
        status: ItemStatus,
        request_id: RuntimeRequestId,
        questions: Vec<Question>,
    },
    #[serde(other)]
    Other,
}

/// Whether a turn item still stands. Only the statuses that end one are told apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ItemStatus {
    Completed,
    Failed,
    Cancelled,
    Interrupted,
    #[default]
    #[serde(other)]
    Open,
}

/// `records` with one record per id: the last one listed, in the place of the first.
pub(crate) fn one_per_id(records: &[RequestRecord]) -> Vec<RequestRecord> {
    let mut index = BTreeMap::new();
    let mut kept: Vec<RequestRecord> = Vec::with_capacity(records.len());
    for record in records {
        match index.get(&record.id) {
            Some(&at) => kept[at] = record.clone(),
            None => {
                index.insert(record.id.clone(), kept.len());
                kept.push(record.clone());
            }
        }
    }
    kept
}

/// The pending requests among `records`, one per id, each with what its latest turn item asks,
/// as T3 Code's own client reads it: the last item listed for the request. An item that names
/// another thread than `thread_id` asks nothing.
pub(crate) fn pending(
    thread_id: &ThreadId,
    records: &[RequestRecord],
    items: &[TurnItem],
) -> Vec<PendingRequest> {
    one_per_id(records)
        .iter()
        .filter(|record| record.status == RequestStatus::Pending)
        .map(|record| {
            let asked = items
                .iter()
                .rev()
                .filter(|item| item.thread_id() == Some(thread_id))
                .find_map(|item| Some((item.ask_for(record)?, item.run_id())));
            let (ask, run_id) = asked.unwrap_or((Ask::Unread, None));
            PendingRequest {
                id: record.id.clone(),
                thread_id: thread_id.clone(),
                kind: record.kind.clone(),
                created_at: record.created_at.clone(),
                response_capability: record.response_capability.clone(),
                native_id: record
                    .native_request_ref
                    .as_ref()
                    .and_then(|native| native.native_id.clone()),
                run_id: run_id.cloned(),
                ask,
            }
        })
        .collect()
}

impl TurnItem {
    /// The thread the item names as its own, if it asks for a request.
    pub(crate) fn thread_id(&self) -> Option<&ThreadId> {
        match self {
            Self::Approval { thread_id, .. } | Self::Questions { thread_id, .. } => Some(thread_id),
            Self::Other => None,
        }
    }

    /// The run the item names, if it asks for a request.
    fn run_id(&self) -> Option<&RunId> {
        match self {
            Self::Approval { run_id, .. } | Self::Questions { run_id, .. } => run_id.as_ref(),
            Self::Other => None,
        }
    }

    /// The request the item asks for, and the turn that asks.
    pub(crate) fn asked_in(&self) -> Option<(&RuntimeRequestId, &RunId)> {
        match self {
            Self::Approval { request_id, .. } | Self::Questions { request_id, .. } => {
                Some((request_id, self.run_id()?))
            }
            Self::Other => None,
        }
    }

    /// The item's own id, if it asks for a request.
    pub(crate) fn item_id(&self) -> Option<&str> {
        match self {
            Self::Approval { id, .. } | Self::Questions { id, .. } => Some(id),
            Self::Other => None,
        }
    }

    /// Whether the item has ended: completed, failed, cancelled, or interrupted.
    pub(crate) fn ended(&self) -> bool {
        match self {
            Self::Approval { status, .. } | Self::Questions { status, .. } => {
                *status != ItemStatus::Open
            }
            Self::Other => true,
        }
    }

    /// Whether the item belongs to `record`: it names the record's request id, and it sits on the
    /// record's node. An item or record that names no node joins on the request id alone.
    pub(crate) fn belongs_to(&self, record: &RequestRecord) -> bool {
        let (request_id, node) = match self {
            Self::Approval {
                request_id,
                node_id,
                ..
            }
            | Self::Questions {
                request_id,
                node_id,
                ..
            } => (request_id, node_id),
            Self::Other => return false,
        };
        let on_node = match (node, &record.node_id) {
            (Some(item), Some(request)) => item == request,
            _ => true,
        };
        request_id == &record.id && on_node
    }

    /// What this item asks, if it belongs to `record` and is of the type its kind takes: an
    /// approval for an approval kind this adapter knows, questions for `user_input`.
    fn ask_for(&self, record: &RequestRecord) -> Option<Ask> {
        use RequestKind::*;
        if !self.belongs_to(record) {
            return None;
        }
        match self {
            Self::Approval {
                prompt,
                reason,
                options,
                full_access_override,
                app_name,
                push_hooks,
                ..
            } if matches!(
                record.kind,
                Command | FileRead | FileChange | Permission | McpElicitation
            ) =>
            {
                Some(Ask::Approval(Approval {
                    prompt: prompt.clone(),
                    reason: reason.clone(),
                    options: options.clone().unwrap_or_else(default_approval_options),
                    full_access_override: full_access_override.clone(),
                    app_name: app_name.clone(),
                    push_hooks: push_hooks.clone(),
                }))
            }
            Self::Questions { questions, .. } if record.kind == UserInput => {
                Some(Ask::Questions(questions.clone()))
            }
            _ => None,
        }
    }
}

/// What T3 Code's own client offers for an approval of a kind it knows whose provider names no
/// options. The provider offered none of them: they are the client's default.
fn default_approval_options() -> Vec<ApprovalOption> {
    [
        (ApprovalDecision::Cancel, "Cancel"),
        (ApprovalDecision::Decline, "Decline"),
        (
            ApprovalDecision::AcceptForSession,
            "Always allow this session",
        ),
        (ApprovalDecision::Accept, "Approve"),
    ]
    .into_iter()
    .map(|(decision, label)| ApprovalOption {
        decision,
        label: label.into(),
        warning: None,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub(super) const THREAD: &str = "6bd7c3f8-1f7e-4d0a-9c39-2f8e1a1f0b11";
    pub(super) const REQUEST: &str =
        "runtime-request:provider:codex:native-request:lab-item-1:0e8a";

    pub(super) fn record(id: &str, kind: &str, status: &str) -> Value {
        json!({
            "id": id,
            "nodeId": "node:runtime-request:x",
            "providerTurnId": "provider-turn:x",
            "nativeRequestRef": { "driver": "codex", "nativeId": "lab-item-1", "strength": "strong" },
            "kind": kind,
            "status": status,
            "responseCapability": { "type": "live", "providerSessionId": "provider-session:x" },
            "createdAt": "2026-12-20T04:54:17.895Z",
            "resolvedAt": null
        })
    }

    pub(super) fn approval_item(request: &str) -> Value {
        json!({
            "type": "approval_request",
            "id": format!("turn-item:approval:{request}"),
            "threadId": THREAD,
            "runId": "run-1",
            "requestId": request,
            "requestKind": "command",
            "prompt": "printf lab\ncwd /tmp/lab",
            "reason": "The lab asks to run a command.",
            "status": "waiting",
            "ordinal": 1000002
        })
    }

    pub(super) fn question_item(request: &str) -> Value {
        json!({
            "type": "user_input_request",
            "id": format!("turn-item:question:{request}"),
            "threadId": THREAD,
            "requestId": request,
            "questions": [{
                "id": "color",
                "header": "Color",
                "question": "Which color does the lab paint?",
                "options": [
                    { "label": "Red", "description": "Paint it red." },
                    { "label": "Blue", "description": "Paint it blue.", "value": "blue" }
                ]
            }],
            "status": "waiting"
        })
    }

    fn projection(records: Vec<Value>, items: Vec<Value>) -> Value {
        json!({
            "thread": { "id": THREAD, "title": "Lab thread" },
            "runtimeRequests": records,
            "turnItems": items,
            "updatedAt": "2026-12-20T04:54:18.000Z"
        })
    }

    fn read(value: Value) -> Vec<PendingRequest> {
        serde_json::from_value::<PendingRequests>(value)
            .expect("projection decodes")
            .requests
    }

    fn default_options() -> Vec<ApprovalOption> {
        [
            (ApprovalDecision::Cancel, "Cancel"),
            (ApprovalDecision::Decline, "Decline"),
            (
                ApprovalDecision::AcceptForSession,
                "Always allow this session",
            ),
            (ApprovalDecision::Accept, "Approve"),
        ]
        .into_iter()
        .map(|(decision, label)| ApprovalOption {
            decision,
            label: label.into(),
            warning: None,
        })
        .collect()
    }

    #[test]
    fn a_pending_approval_joins_its_record_and_its_item() {
        let found = read(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![
                json!({ "type": "user_message", "id": "m", "text": "hi" }),
                approval_item(REQUEST),
            ],
        ));
        assert_eq!(
            found,
            vec![PendingRequest {
                id: RuntimeRequestId::new(REQUEST),
                thread_id: ThreadId::new(THREAD),
                kind: RequestKind::Command,
                created_at: CreatedAt("2026-12-20T04:54:17.895Z".into()),
                response_capability: ResponseCapability::Live {
                    supports_feedback: false
                },
                native_id: Some("lab-item-1".into()),
                run_id: Some(RunId::new("run-1")),
                ask: Ask::Approval(Approval {
                    prompt: Some("printf lab\ncwd /tmp/lab".into()),
                    reason: Some("The lab asks to run a command.".into()),
                    options: default_options(),
                    full_access_override: None,
                    app_name: None,
                    push_hooks: None,
                }),
            }]
        );
    }

    /// For a push hook approval the prompt is one sentence; what the push runs is in `pushHooks`.
    #[test]
    fn an_approval_keeps_what_the_owner_needs_to_see() {
        let mut item = approval_item(REQUEST);
        item["prompt"] = json!("Run this repository's push hooks?");
        item["fullAccessOverride"] = json!("provider_check");
        item["appName"] = json!("Lab App");
        item["pushHooks"] = json!({
            "branch": "main",
            "files": [".git/hooks/pre-push"],
            "commands": [{ "name": "lint", "command": "make lint" }]
        });
        let request = one(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![item],
        ));
        let Ask::Approval(approval) = request.ask() else {
            panic!("{request:?}")
        };
        assert_eq!(
            approval.full_access_override(),
            Some(&FullAccessOverride::ProviderCheck)
        );
        assert_eq!(approval.app_name(), Some("Lab App"));
        let hooks = approval.push_hooks().expect("push hooks");
        assert_eq!(hooks.branch(), "main");
        assert_eq!(hooks.files().collect::<Vec<_>>(), [".git/hooks/pre-push"]);
        let [lint] = hooks.commands() else {
            panic!("{hooks:?}")
        };
        assert_eq!((lint.name(), lint.command()), ("lint", "make lint"));
    }

    #[test]
    fn options_the_provider_names_replace_t3_codes_defaults() {
        let mut item = approval_item(REQUEST);
        item["options"] = json!([
            { "decision": "accept", "label": "Yes" },
            { "decision": "decline", "label": "No", "warning": "The agent stops." }
        ]);
        let found = read(projection(
            vec![record(REQUEST, "permission", "pending")],
            vec![item],
        ));
        let Some(Ask::Approval(approval)) = found.first().map(|r| r.ask.clone()) else {
            panic!("no approval in {found:?}");
        };
        assert_eq!(
            approval.options,
            vec![
                ApprovalOption {
                    decision: ApprovalDecision::Accept,
                    label: "Yes".into(),
                    warning: None
                },
                ApprovalOption {
                    decision: ApprovalDecision::Decline,
                    label: "No".into(),
                    warning: Some("The agent stops.".into())
                },
            ]
        );
    }

    /// T3 Code's clients (web and both mobile apps) fall back to their default options only when
    /// the item has no `options` at all (`??`). An empty list shows no answer, and the adapter
    /// offers none either: the owner can only stop the run.
    #[test]
    fn an_empty_option_list_offers_no_answer_as_in_t3_codes_client() {
        let mut item = approval_item(REQUEST);
        item["options"] = json!([]);
        let request = one(projection(
            vec![record(REQUEST, "permission", "pending")],
            vec![item],
        ));
        let Ask::Approval(approval) = request.ask() else {
            panic!("{request:?}")
        };
        assert_eq!(approval.options(), []);
        for decision in [
            ApprovalDecision::Accept,
            ApprovalDecision::AcceptForSession,
            ApprovalDecision::Decline,
            ApprovalDecision::Cancel,
        ] {
            assert_eq!(
                request.decide(decision.clone()).err(),
                Some(AnswerError::NotOffered(decision))
            );
        }
    }

    #[test]
    fn a_pending_question_is_read_with_its_options() {
        let found = read(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![question_item(REQUEST)],
        ));
        let Some(Ask::Questions(questions)) = found.first().map(|r| r.ask.clone()) else {
            panic!("no questions in {found:?}");
        };
        assert_eq!(found[0].kind, RequestKind::UserInput);
        assert_eq!(questions.len(), 1);
        let question = &questions[0];
        assert_eq!(question.id, QuestionId::new("color"));
        assert_eq!(question.question(), "Which color does the lab paint?");
        assert!(!question.multi_select());
        let answers: Vec<&str> = question
            .options
            .iter()
            .map(QuestionOption::answer)
            .collect();
        assert_eq!(answers, ["Red", "blue"]);
    }

    #[test]
    fn a_request_that_no_longer_waits_is_not_pending() {
        let found = read(projection(
            vec![
                record("r-resolved", "command", "resolved"),
                record("r-expired", "command", "expired"),
                record("r-cancelled", "user_input", "cancelled"),
            ],
            vec![approval_item("r-resolved"), question_item("r-cancelled")],
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_kind_t3_code_adds_later_is_kept_and_its_ask_is_unread() {
        let found = read(projection(
            vec![record(REQUEST, "telepathy", "pending")],
            vec![],
        ));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, RequestKind::Other("telepathy".into()));
        assert_eq!(found[0].ask, Ask::Unread);
    }

    /// T3 Code's own client shows an approval only for the approval kinds and questions only for
    /// `user_input`, and skips `auth_refresh` and `dynamic_tool_call`. An item of the wrong type,
    /// or a kind the adapter does not know, gives a request that can be shown and not answered,
    /// so it can never be approved for the session on options T3 Code's client would not offer.
    #[test]
    fn a_request_joins_only_an_item_that_fits_its_kind() {
        for (kind, item) in [
            ("auth_refresh", approval_item(REQUEST)),
            ("dynamic_tool_call", approval_item(REQUEST)),
            ("telepathy", approval_item(REQUEST)),
            ("user_input", approval_item(REQUEST)),
            ("command", question_item(REQUEST)),
            ("permission", question_item(REQUEST)),
        ] {
            let request = one(projection(
                vec![record(REQUEST, kind, "pending")],
                vec![item],
            ));
            assert_eq!(request.ask(), &Ask::Unread, "{kind}");
            assert_eq!(
                request.decide(ApprovalDecision::AcceptForSession).err(),
                Some(AnswerError::WrongAsk),
                "{kind}"
            );
        }
        for kind in [
            "command",
            "file-read",
            "file-change",
            "permission",
            "mcp-elicitation",
        ] {
            let request = one(projection(
                vec![record(REQUEST, kind, "pending")],
                vec![approval_item(REQUEST)],
            ));
            let Ask::Approval(approval) = request.ask() else {
                panic!("{kind}: {request:?}")
            };
            assert_eq!(approval.options(), default_options(), "{kind}");
        }
    }

    /// An item that names another thread than the projection's asks nothing of its requests.
    #[test]
    fn an_item_of_another_thread_joins_no_request() {
        let mut item = approval_item(REQUEST);
        item["threadId"] = json!("thread:other");
        let request = one(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![item],
        ));
        assert_eq!(request.ask(), &Ask::Unread);
    }

    #[test]
    fn an_unknown_response_capability_is_kept_as_other() {
        let mut pending = record(REQUEST, "command", "pending");
        pending["responseCapability"] = json!({ "type": "carrier_pigeon" });
        let found = read(projection(vec![pending], vec![approval_item(REQUEST)]));
        assert_eq!(found[0].response_capability, ResponseCapability::Other);

        let mut pending = record(REQUEST, "user_input", "pending");
        pending["responseCapability"] = json!({ "type": "message" });
        let found = read(projection(vec![pending], vec![question_item(REQUEST)]));
        assert_eq!(found[0].response_capability, ResponseCapability::Message);
    }

    #[test]
    fn an_approval_item_without_its_request_id_fails_to_decode() {
        let mut item = approval_item(REQUEST);
        item.as_object_mut().map(|o| o.remove("requestId"));
        let decoded = serde_json::from_value::<PendingRequests>(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![item],
        ));
        assert!(decoded.is_err());
    }

    fn one(value: Value) -> PendingRequest {
        read(value).into_iter().next().expect("one pending request")
    }

    fn approval() -> PendingRequest {
        one(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![approval_item(REQUEST)],
        ))
    }

    /// It says nothing of what is asked, so it is the one answer to a request that does not read.
    #[test]
    fn only_a_request_that_does_not_read_is_declined_unread() {
        let live = |kind: &str, feedback: bool| {
            let mut record = record(REQUEST, kind, "pending");
            record["responseCapability"]["supportsFeedback"] = json!(feedback);
            record
        };
        for kind in ["command", "a_new_kind"] {
            let unread = one(projection(vec![live(kind, true)], vec![]));
            assert_eq!(unread.run_id(), None);
            let sent = unread.decline_unread("why").expect("declined");
            let sent = serde_json::to_value(sent).expect("json");
            assert_eq!(sent["decision"], "decline");
            assert_eq!(sent["feedback"], "why");
            let blank = unread.decline_unread(" ").err();
            assert_eq!(blank, Some(AnswerError::BlankFeedback));
        }
        let read = one(projection(
            vec![live("command", true)],
            vec![approval_item(REQUEST)],
        ));
        assert_eq!(read.run_id(), Some(&RunId::new("run-1")));
        let no_feedback = one(projection(vec![live("command", false)], vec![]));
        let question = one(projection(vec![live("user_input", true)], vec![]));
        for other in [read, no_feedback, question] {
            let refused = other.decline_unread("why").err();
            assert_eq!(refused, Some(AnswerError::WrongAsk));
        }
    }

    fn questions(multi_select: bool, allow_custom_answer: bool) -> PendingRequest {
        let mut item = question_item(REQUEST);
        item["questions"][0]["multiSelect"] = json!(multi_select);
        item["questions"][0]["allowCustomAnswer"] = json!(allow_custom_answer);
        item["questions"]
            .as_array_mut()
            .expect("questions")
            .push(json!({
                "id": "size", "header": "Size", "question": "How big?", "options": [],
                "allowCustomAnswer": allow_custom_answer, "required": false
            }));
        one(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![item],
        ))
    }

    fn sent(command: &impl Serialize) -> Value {
        let mut value = serde_json::to_value(command).expect("serializes");
        value["commandId"] = json!("c");
        value
    }

    fn answers<const N: usize>(pairs: [(&str, Answer); N]) -> BTreeMap<QuestionId, Answer> {
        pairs
            .into_iter()
            .map(|(id, answer)| (QuestionId::new(id), answer))
            .collect()
    }

    #[test]
    fn an_offered_decision_is_sent_as_t3_code_reads_it() {
        let respond = approval().decide(ApprovalDecision::AcceptForSession);
        assert_eq!(
            respond.as_ref().map(sent).ok(),
            Some(json!({
                "type": "runtime-request.respond",
                "commandId": "c",
                "threadId": THREAD,
                "requestId": REQUEST,
                "decision": "acceptForSession"
            }))
        );
    }

    #[test]
    fn a_decision_the_request_did_not_offer_is_refused() {
        assert_eq!(
            approval().decide(ApprovalDecision::AcceptAlways).err(),
            Some(AnswerError::NotOffered(ApprovalDecision::AcceptAlways))
        );
        assert_eq!(
            approval()
                .decide(ApprovalDecision::Other("acceptForever".into()))
                .err(),
            Some(AnswerError::NotOffered(ApprovalDecision::Other(
                "acceptForever".into()
            )))
        );
    }

    #[test]
    fn a_decline_with_feedback_is_sent_with_its_message() {
        let respond = approval().decline_with_feedback("Use the staging database.");
        assert_eq!(
            respond.as_ref().map(sent).ok(),
            Some(json!({
                "type": "runtime-request.respond",
                "commandId": "c",
                "threadId": THREAD,
                "requestId": REQUEST,
                "decision": "decline",
                "feedback": "Use the staging database."
            }))
        );
    }

    #[test]
    fn feedback_needs_an_offered_decline() {
        let mut item = approval_item(REQUEST);
        item["options"] = json!([{ "decision": "accept", "label": "Yes" }]);
        let request = one(projection(
            vec![record(REQUEST, "permission", "pending")],
            vec![item],
        ));
        assert_eq!(
            request.decline_with_feedback("no").err(),
            Some(AnswerError::NotOffered(ApprovalDecision::Decline))
        );
    }

    #[test]
    fn an_approval_and_questions_take_only_their_own_kind_of_answer() {
        assert_eq!(
            approval()
                .answer(answers([("color", Answer::Choice("Red".into()))]))
                .err(),
            Some(AnswerError::WrongAsk)
        );
        assert_eq!(
            questions(false, false)
                .decide(ApprovalDecision::Accept)
                .err(),
            Some(AnswerError::WrongAsk)
        );
        let unread = one(projection(
            vec![record(REQUEST, "telepathy", "pending")],
            vec![],
        ));
        assert_eq!(
            unread.decide(ApprovalDecision::Accept).err(),
            Some(AnswerError::WrongAsk)
        );
    }

    #[test]
    fn answers_are_sent_as_t3_code_reads_them() {
        let single =
            questions(false, false).answer(answers([("color", Answer::Choice("blue".into()))]));
        assert_eq!(
            single.as_ref().map(sent).ok(),
            Some(json!({
                "type": "runtime-request.respond",
                "commandId": "c",
                "threadId": THREAD,
                "requestId": REQUEST,
                "answers": { "color": "blue" }
            }))
        );
        let several = questions(true, true).answer(answers([
            ("color", Answer::Choices(vec!["Red".into(), "blue".into()])),
            ("size", Answer::Text("Large".into())),
        ]));
        assert_eq!(
            several
                .as_ref()
                .map(sent)
                .map(|v| v["answers"].clone())
                .ok(),
            Some(json!({ "color": ["Red", "blue"], "size": "Large" }))
        );
    }

    #[test]
    fn an_answer_the_question_did_not_offer_is_refused() {
        let request = questions(false, false);
        let color = QuestionId::new("color");
        let refused = |answer: Answer| request.answer(answers([("color", answer)])).err();
        // The second option has a value, and an answer names the value, not the label.
        assert_eq!(
            refused(Answer::Choice("Blue".into())),
            Some(AnswerError::NotAnOption(color.clone()))
        );
        assert_eq!(
            refused(Answer::Choice("Green".into())),
            Some(AnswerError::NotAnOption(color.clone()))
        );
        assert_eq!(
            refused(Answer::Choices(vec!["Red".into(), "blue".into()])),
            Some(AnswerError::OneOption(color.clone()))
        );
        assert_eq!(
            refused(Answer::Text("Green".into())),
            Some(AnswerError::NoOwnWords(color.clone()))
        );
        assert_eq!(
            request
                .answer(answers([("shape", Answer::Choice("Red".into()))]))
                .err(),
            Some(AnswerError::UnknownQuestion(QuestionId::new("shape")))
        );
        assert_eq!(
            questions(true, false)
                .answer(answers([(
                    "color",
                    Answer::Choices(vec!["Red".into(), "Green".into()])
                )]))
                .err(),
            Some(AnswerError::NotAnOption(color))
        );
    }

    /// T3 Code takes the owner's own words unless a question says `allowCustomAnswer: false`.
    /// Codex and Claude questions do not set it.
    #[test]
    fn own_words_are_taken_unless_the_question_refuses_them() {
        let read = |flag: Option<bool>| {
            let mut item = question_item(REQUEST);
            item["questions"].as_array_mut().expect("questions").push(
                json!({ "id": "size", "header": "Size", "question": "How big?", "options": [] }),
            );
            if let Some(flag) = flag {
                item["questions"][0]["allowCustomAnswer"] = json!(flag);
                item["questions"][1]["allowCustomAnswer"] = json!(flag);
            }
            one(projection(
                vec![record(REQUEST, "user_input", "pending")],
                vec![item],
            ))
        };
        let own_words = || {
            answers([
                ("color", Answer::Text("Green".into())),
                ("size", Answer::Text("Large".into())),
            ])
        };
        for flag in [None, Some(true)] {
            let request = read(flag);
            let Ask::Questions(questions) = request.ask() else {
                panic!("questions")
            };
            assert!(
                questions.iter().all(Question::allow_custom_answer),
                "{flag:?}"
            );
            let sent = request.answer(own_words()).as_ref().map(sent).ok();
            assert_eq!(
                sent.map(|v| v["answers"].clone()),
                Some(json!({ "color": "Green", "size": "Large" })),
                "{flag:?}"
            );
        }
        assert_eq!(
            read(Some(false)).answer(own_words()).err(),
            Some(AnswerError::NoOwnWords(QuestionId::new("color")))
        );
    }

    /// Questions as T3 Code may mark them: `color` takes one or more options, at least `min` when
    /// it says so; `size` takes words; `note` is optional.
    fn marked(min: Option<u32>) -> PendingRequest {
        let mut item = question_item(REQUEST);
        item["questions"][0]["multiSelect"] = json!(true);
        if let Some(min) = min {
            item["questions"][0]["minSelections"] = json!(min);
        }
        item["questions"][0]["options"]
            .as_array_mut()
            .expect("options")
            .push(json!({ "label": "Green", "description": "Paint it green." }));
        let questions = item["questions"].as_array_mut().expect("questions");
        questions
            .push(json!({ "id": "size", "header": "Size", "question": "How big?", "options": [] }));
        questions.push(json!({
            "id": "note", "header": "Note", "question": "Anything else?", "options": [],
            "required": false
        }));
        one(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![item],
        ))
    }

    /// What T3 Code writes of an answer that it makes a message of: the label of an option and not its value, and
    /// nothing of an optional question that was left out. `a_question_outlives_t3_code` pins the words on the
    /// real one.
    #[test]
    fn answers_read_in_words_as_t3_code_writes_them() {
        let one = questions(false, true);
        let said = |answer: Answer| one.answer_in_words(answers([("color", answer)]));
        let asked = "Which color does the lab paint?";
        for (answer, words) in [
            (Answer::Choice("blue".into()), "Blue"),
            (Answer::Choice("Red".into()), "Red"),
            (Answer::Text("  Teal, please ".into()), "Teal, please"),
        ] {
            assert_eq!(said(answer), Ok(Some(format!("{asked}\n{words}"))));
        }
        let several = marked(None).answer_in_words(answers([
            ("color", Answer::Choices(vec!["Red".into(), "blue".into()])),
            ("size", Answer::Text("Large".into())),
        ]));
        let whole = format!("{asked}\nRed, Blue\n\nHow big?\nLarge");
        assert_eq!(several, Ok(Some(whole)));
        let none = answers([("color", Answer::Choices(vec![]))]);
        let none = multiple_choice(None, None).answer_in_words(none);
        assert_eq!(none, Ok(Some(format!("{asked}\nNone selected"))));
        let without =
            marked(None).answer_in_words(answers([("color", Answer::Choice("Red".into()))]));
        assert_eq!(
            without,
            Err(AnswerError::Unanswered(QuestionId::new("size")))
        );
    }

    #[test]
    fn a_question_not_marked_optional_needs_an_answer() {
        let request = marked(None);
        assert_eq!(
            request.answer(BTreeMap::new()).err(),
            Some(AnswerError::Unanswered(QuestionId::new("color")))
        );
        assert_eq!(
            request
                .answer(answers([("color", Answer::Choice("Red".into()))]))
                .err(),
            Some(AnswerError::Unanswered(QuestionId::new("size")))
        );
        let without_the_optional = request.answer(answers([
            ("color", Answer::Choice("Red".into())),
            ("size", Answer::Text("Large".into())),
        ]));
        assert!(without_the_optional.is_ok(), "{without_the_optional:?}");
    }

    #[test]
    fn a_multiple_choice_needs_its_fewest_selections() {
        let color = QuestionId::new("color");
        let with = |min: Option<u32>, choices: &[&str]| {
            marked(min)
                .answer(answers([
                    (
                        "color",
                        Answer::Choices(choices.iter().map(|c| (*c).into()).collect()),
                    ),
                    ("size", Answer::Text("Large".into())),
                ]))
                .err()
        };
        assert_eq!(with(None, &["Red"]), None);
        assert_eq!(
            with(Some(2), &["Red"]),
            Some(AnswerError::TooFewChoices(color.clone()))
        );
        assert_eq!(
            with(Some(2), &["Red", "Red"]),
            Some(AnswerError::TooFewChoices(color.clone()))
        );
        assert_eq!(with(Some(2), &["Red", "blue"]), None);
    }

    /// One multiple choice, `color`, with options `Red`, `blue` (the value of `Blue`), and
    /// `Green`, marked as T3 Code may mark it.
    fn multiple_choice(required: Option<bool>, min: Option<u32>) -> PendingRequest {
        let mut item = question_item(REQUEST);
        let color = &mut item["questions"][0];
        color["multiSelect"] = json!(true);
        if let Some(required) = required {
            color["required"] = json!(required);
        }
        if let Some(min) = min {
            color["minSelections"] = json!(min);
        }
        color["options"]
            .as_array_mut()
            .expect("options")
            .push(json!({ "label": "Green", "description": "Paint it green." }));
        one(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![item],
        ))
    }

    /// What reaches T3 Code as `answers` when `color` is answered with `answer`.
    fn color_sent(request: &PendingRequest, answer: Answer) -> Result<Value, AnswerError> {
        request
            .answer(answers([("color", answer)]))
            .map(|respond| sent(&respond)["answers"]["color"].clone())
    }

    fn choices(values: &[&str]) -> Answer {
        Answer::Choices(values.iter().map(|v| (*v).into()).collect())
    }

    /// T3 Code's client sends a multiple choice as a list, always, and one option is one
    /// selection: it counts against `minSelections` like any other.
    #[test]
    fn one_choice_on_a_multiple_choice_is_a_list_of_one() {
        let color = QuestionId::new("color");
        assert_eq!(
            color_sent(
                &multiple_choice(None, Some(2)),
                Answer::Choice("Red".into())
            ),
            Err(AnswerError::TooFewChoices(color.clone()))
        );
        assert_eq!(
            color_sent(&multiple_choice(None, None), Answer::Choice("Red".into())),
            Ok(json!(["Red"]))
        );
        assert_eq!(
            color_sent(&multiple_choice(None, None), Answer::Choice("Teal".into())),
            Err(AnswerError::NotAnOption(color))
        );
    }

    /// "Text or attachments cannot stand in for a required minimum of checked options", in
    /// T3 Code's client: a multiple choice marked `required: true` with a `minSelections`.
    #[test]
    fn own_words_do_not_stand_in_for_a_required_minimum() {
        let words = || Answer::Text("Teal".into());
        assert_eq!(
            color_sent(&multiple_choice(Some(true), Some(2)), words()),
            Err(AnswerError::NoOwnWords(QuestionId::new("color")))
        );
        let Ask::Questions(questions) = multiple_choice(Some(true), Some(2)).ask else {
            panic!("questions")
        };
        assert!(!questions[0].allow_custom_answer());
        for (required, min) in [(Some(true), None), (None, Some(2)), (Some(false), Some(2))] {
            assert_eq!(
                color_sent(&multiple_choice(required, min), words()),
                Ok(json!("Teal")),
                "{required:?} {min:?}"
            );
        }
    }

    /// Checking nothing answers "none of these", which T3 Code's client sends as `[]` and the
    /// server reads as "None selected", unless the question says `required: true`.
    #[test]
    fn none_of_these_answers_a_multiple_choice_not_marked_required() {
        for required in [None, Some(false)] {
            let request = multiple_choice(required, Some(2));
            assert_eq!(
                color_sent(&request, choices(&[])),
                Ok(json!([])),
                "{required:?}"
            );
            let Ask::Questions(questions) = request.ask() else {
                panic!("questions")
            };
            assert!(questions[0].takes_none(), "{required:?}");
        }
    }

    #[test]
    fn none_of_these_does_not_answer_a_multiple_choice_marked_required() {
        for min in [None, Some(2)] {
            let request = multiple_choice(Some(true), min);
            assert_eq!(
                color_sent(&request, choices(&[])),
                Err(AnswerError::TooFewChoices(QuestionId::new("color"))),
                "{min:?}"
            );
            let Ask::Questions(questions) = request.ask() else {
                panic!("questions")
            };
            assert!(!questions[0].takes_none(), "{min:?}");
        }
    }

    /// T3 Code's client sends each option once, in the order first chosen, and counts them so.
    #[test]
    fn an_option_chosen_twice_is_sent_once() {
        assert_eq!(
            color_sent(
                &multiple_choice(None, Some(2)),
                choices(&["blue", "Red", "blue", "Red"])
            ),
            Ok(json!(["blue", "Red"]))
        );
        assert_eq!(
            color_sent(&multiple_choice(None, Some(2)), choices(&["Red", "Red"])),
            Err(AnswerError::TooFewChoices(QuestionId::new("color")))
        );
    }

    /// T3 Code's client trims the owner's own words, and sends an option that has no value by
    /// its trimmed label. An option's value stays exact, blanks included.
    #[test]
    fn own_words_and_a_label_are_sent_trimmed() {
        let mut item = question_item(REQUEST);
        item["questions"][0]["options"] = json!([
            { "label": " Red ", "description": "Paint it red." },
            { "label": "Blue", "description": "Paint it blue.", "value": " blue " },
            { "label": "  ", "description": "No name." }
        ]);
        let request = one(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![item],
        ));
        let Ask::Questions(questions) = request.ask() else {
            panic!("questions")
        };
        let offered: Vec<&str> = questions[0]
            .options()
            .iter()
            .map(QuestionOption::answer)
            .collect();
        assert_eq!(offered, ["Red", " blue ", ""]);

        assert_eq!(
            color_sent(&request, Answer::Choice("Red".into())),
            Ok(json!("Red"))
        );
        assert_eq!(
            color_sent(&request, Answer::Choice(" blue ".into())),
            Ok(json!(" blue "))
        );
        assert_eq!(
            color_sent(&request, Answer::Text("  Large \n".into())),
            Ok(json!("Large"))
        );
        for no_option in ["blue", " Red ", ""] {
            assert_eq!(
                color_sent(&request, Answer::Choice(no_option.into())),
                Err(AnswerError::NotAnOption(QuestionId::new("color"))),
                "{no_option:?}"
            );
        }
    }

    /// A single choice takes one option, and never a list, not even a list of one.
    #[test]
    fn a_single_choice_takes_one_option() {
        let request = questions(false, true);
        assert_eq!(
            color_sent(&request, Answer::Choice("blue".into())),
            Ok(json!("blue"))
        );
        for list in [choices(&["blue"]), choices(&[])] {
            assert_eq!(
                color_sent(&request, list),
                Err(AnswerError::OneOption(QuestionId::new("color")))
            );
        }
    }

    /// T3 Code's client sends `""` for a question marked `required: false` that has no options
    /// and gets no words, whether or not it takes own words. Blank words there are sent the
    /// same way; anywhere else they are no answer.
    #[test]
    fn blank_words_skip_an_optional_question_without_options() {
        for allow_custom_answer in [true, false] {
            for blank in ["", "  \n\t"] {
                let request = questions(false, allow_custom_answer);
                let sent = request
                    .answer(answers([
                        ("color", Answer::Choice("Red".into())),
                        ("size", Answer::Text(blank.into())),
                    ]))
                    .map(|respond| sent(&respond)["answers"]["size"].clone());
                assert_eq!(sent, Ok(json!("")), "{allow_custom_answer} {blank:?}");
            }
        }
    }

    #[test]
    fn blank_words_are_no_answer() {
        for blank in ["", "  \n\t"] {
            assert_eq!(
                marked(None)
                    .answer(answers([
                        ("color", Answer::Choice("Red".into())),
                        ("size", Answer::Text(blank.into())),
                    ]))
                    .err(),
                Some(AnswerError::Blank(QuestionId::new("size"))),
                "{blank:?}"
            );
            assert_eq!(
                approval().decline_with_feedback(blank).err(),
                Some(AnswerError::BlankFeedback),
                "{blank:?}"
            );
        }
    }

    fn not_resumable(request: PendingRequest) -> PendingRequest {
        PendingRequest {
            response_capability: ResponseCapability::NotResumable {
                reason: "The provider session ended.".into(),
            },
            ..request
        }
    }

    #[test]
    fn a_request_that_cannot_be_answered_any_more_is_not_answered() {
        let approval = not_resumable(approval());
        assert_eq!(
            approval.decide(ApprovalDecision::Decline).err(),
            Some(AnswerError::NotResumable)
        );
        assert_eq!(
            approval.decline_with_feedback("not now").err(),
            Some(AnswerError::NotResumable)
        );
        assert_eq!(
            not_resumable(questions(false, false))
                .answer(answers([("color", Answer::Choice("Red".into()))]))
                .err(),
            Some(AnswerError::NotResumable)
        );
    }

    fn with_capability(capability: ResponseCapability, request: PendingRequest) -> PendingRequest {
        PendingRequest {
            response_capability: capability,
            ..request
        }
    }

    #[test]
    fn a_dismiss_is_sent_as_t3_code_reads_it() {
        let request = with_capability(ResponseCapability::Message, questions(false, false));
        assert_eq!(
            request.dismiss().as_ref().map(sent).ok(),
            Some(json!({
                "type": "thread.user-input.dismiss",
                "commandId": "c",
                "threadId": THREAD,
                "requestId": REQUEST
            }))
        );
    }

    /// T3 Code puts aside only questions whose run goes on without them. The rest the adapter
    /// refuses unsent: questions the run waits on, an approval, and a request it does not read.
    #[test]
    fn only_questions_the_run_does_not_wait_on_are_dismissed() {
        assert_eq!(
            questions(false, false).dismiss().err(),
            Some(AnswerError::NotDismissible)
        );
        assert_eq!(
            not_resumable(questions(false, false)).dismiss().err(),
            Some(AnswerError::NotDismissible)
        );
        assert_eq!(
            with_capability(ResponseCapability::Message, approval())
                .dismiss()
                .err(),
            Some(AnswerError::WrongAsk)
        );
        let mut unread = record(REQUEST, "user_input", "pending");
        unread["responseCapability"] = json!({ "type": "message" });
        assert_eq!(
            one(projection(vec![unread], vec![])).dismiss().err(),
            Some(AnswerError::WrongAsk)
        );
    }

    /// Server text and the owner's words show in no `Debug` or `Display` of this module's types:
    /// prompts, reasons, question text, labels, descriptions, values, warnings, feedback, answers,
    /// a not-resumable reason, and words T3 Code puts where a kind, status, or decision goes.
    #[test]
    fn nothing_shows_server_text_or_the_owners_words() {
        let mut approval = approval_item(REQUEST);
        approval["prompt"] = json!("SECRET-prompt");
        approval["reason"] = json!("SECRET-reason");
        approval["fullAccessOverride"] = json!("SECRET-override");
        approval["appName"] = json!("SECRET-app");
        approval["pushHooks"] = json!({
            "branch": "SECRET-branch",
            "files": ["SECRET-file"],
            "commands": [{ "name": "SECRET-name", "command": "SECRET-command" }]
        });
        approval["options"] = json!([
            { "decision": "accept", "label": "SECRET-label", "warning": "SECRET-warning" },
            { "decision": "SECRET-decision", "label": "SECRET-label-2" },
            { "decision": "decline", "label": "No" }
        ]);
        let mut question = question_item("r-question");
        question["questions"][0]["header"] = json!("SECRET-header");
        question["questions"][0]["question"] = json!("SECRET-question");
        question["questions"][0]["options"] = json!([{
            "label": "SECRET-option", "description": "SECRET-description", "value": "SECRET-value"
        }]);
        let mut not_resumable = record("r-question", "user_input", "pending");
        not_resumable["responseCapability"] =
            json!({ "type": "not_resumable", "reason": "SECRET-not-resumable" });
        let mut open = question.clone();
        open["id"] = json!("turn-item:question:r-open");
        open["requestId"] = json!("r-open");
        let mut created = record(REQUEST, "permission", "pending");
        created["createdAt"] = json!("SECRET-created");
        let records = vec![
            created,
            not_resumable,
            record("r-kind", "SECRET-kind", "pending"),
            record("r-open", "user_input", "pending"),
        ];
        let items = vec![approval, question, open];
        let read: PendingRequests =
            serde_json::from_value(projection(records.clone(), items.clone())).expect("decodes");
        let mut shown = vec![format!("{read:?}")];

        let snapshot: RequestStreamItem = serde_json::from_value(json!({
            "kind": "snapshot",
            "projection": { "thread": { "id": THREAD }, "runtimeRequests": records, "turnItems": items }
        }))
        .expect("snapshot decodes");
        let ended: RequestStreamItem = serde_json::from_value(json!({
            "kind": "event",
            "event": {
                "threadId": THREAD,
                "type": "runtime-request.updated",
                "payload": record(REQUEST, "permission", "SECRET-status")
            }
        }))
        .expect("event decodes");
        let mut watch = RequestWatch::new(ThreadId::new(THREAD));
        shown.push(format!("{snapshot:?} {ended:?}"));
        shown.push(format!("{:?}", watch.apply(&snapshot)));
        shown.push(format!("{:?}", watch.apply(&ended)));
        shown.push(format!("{watch:?}"));

        let approval = &read.requests[0];
        let question = &read.requests[1];
        shown.push(format!("{:?}", approval.decide(ApprovalDecision::Accept)));
        shown.push(format!(
            "{:?}",
            approval.decide(ApprovalDecision::Other("SECRET-decision".into()))
        ));
        shown.push(format!(
            "{:?}",
            approval.decline_with_feedback("SECRET-feedback")
        ));
        let error = approval
            .decide(ApprovalDecision::Other("SECRET-unoffered".into()))
            .expect_err("not offered");
        shown.push(format!("{error:?} {error}"));
        let choice = answers([("color", Answer::Choice("SECRET-value".into()))]);
        shown.push(format!("{choice:?} {:?}", question.answer(choice.clone())));
        let open = read
            .requests
            .iter()
            .find(|request| request.id().as_str() == "r-open")
            .expect("the open question");
        for answer in [
            Answer::Choice("SECRET-value".into()),
            Answer::Text("SECRET-words".into()),
        ] {
            let respond = open
                .answer(answers([("color", answer)]))
                .expect("an answer the question takes");
            shown.push(format!("{respond:?}"));
        }
        shown.push(format!(
            "{:?} {:?}",
            Answer::Text("SECRET-words".into()),
            Answer::Choices(vec!["SECRET-choice".into()])
        ));
        for text in shown {
            assert!(!text.contains("SECRET"), "{text}");
        }
    }

    /// T3 Code writes `createdAt` as an ISO 8601 time, and `Debug` shows it only when it reads as
    /// one: anything else there is server text.
    #[test]
    fn created_at_shows_in_debug_only_when_it_reads_as_a_timestamp() {
        let with_created_at = |created_at: &str| {
            let mut record = record(REQUEST, "command", "pending");
            record["createdAt"] = json!(created_at);
            one(projection(vec![record], vec![approval_item(REQUEST)]))
        };
        for time in [
            "2026-12-20T04:54:17.895Z",
            "2026-12-20T04:54:17Z",
            "2026-12-20T04:54:17.895+02:00",
        ] {
            let request = with_created_at(time);
            assert_eq!(request.created_at(), time);
            assert!(format!("{request:?}").contains(time), "{time}");
        }
        for text in [
            "SECRET",
            "2026-12-20T04:54:17.895Z SECRET",
            "2026-12-20 SECRET",
            "",
        ] {
            let request = with_created_at(text);
            assert_eq!(request.created_at(), text);
            let shown = format!("{request:?}");
            assert!(!shown.contains("SECRET"), "{shown}");
            assert!(shown.contains("created_at: <redacted>"), "{shown}");
        }
    }

    #[test]
    fn a_projection_without_runtime_requests_fails_to_decode() {
        let mut value = projection(vec![], vec![]);
        value.as_object_mut().map(|o| o.remove("runtimeRequests"));
        assert!(serde_json::from_value::<PendingRequests>(value).is_err());
    }

    /// A refusal as T3 Code 0.1.17 and 0.1.16 word it, with the reason given in `detail`.
    fn refused(command_type: &str, detail: &str) -> T3Error {
        T3Error::Rejected {
            tag: "orchestration.dispatchCommand",
            cause: json!([{ "_tag": "Fail", "error": {
                "_tag": "OrchestrationV2DispatchCommandError",
                "cause": {
                    "cause": detail,
                    "message": "Failed to dispatch orchestration command.",
                    "name": "OrchestratorDispatchError"
                },
                "commandId": "c",
                "commandType": command_type,
                "detail": detail,
                "message": detail
            }}]),
        }
    }

    /// A command for a thread T3 Code has no projection of.
    fn thread_missing(command_type: &str) -> T3Error {
        let detail = "No orchestration projection exists for thread t-9.";
        T3Error::Rejected {
            tag: "orchestration.dispatchCommand",
            cause: json!([{ "_tag": "Fail", "error": {
                "_tag": "OrchestrationV2DispatchCommandError",
                "cause": {
                    "cause": { "message": detail, "name": "ProjectionStoreThreadNotFoundError" },
                    "message": "Failed to load orchestration projection for thread t-9.",
                    "name": "OrchestratorProjectionError"
                },
                "commandId": "c",
                "commandType": command_type,
                "detail": detail,
                "message": detail
            }}]),
        }
    }

    #[test]
    fn an_unknown_request_is_refused_as_not_found() {
        let error = refused(RESPOND, "Runtime request r-unknown was not found.");
        assert_eq!(RequestRefusal::read(&error), Some(RequestRefusal::NotFound));
    }

    #[test]
    fn a_request_that_ended_is_refused_with_its_status() {
        for (status, expected) in [
            ("resolved", RequestStatus::Resolved),
            ("expired", RequestStatus::Expired),
            ("cancelled", RequestStatus::Cancelled),
        ] {
            let error = refused(RESPOND, &format!("Runtime request r-1 is {status}."));
            assert_eq!(
                RequestRefusal::read(&error),
                Some(RequestRefusal::Ended(expected))
            );
        }
    }

    #[test]
    fn a_request_id_that_reads_like_a_refusal_is_read_by_how_the_text_ends() {
        let error = refused(RESPOND, "Runtime request a is resolved. was not found.");
        assert_eq!(RequestRefusal::read(&error), Some(RequestRefusal::NotFound));
    }

    #[test]
    fn a_missing_thread_is_refused_as_thread_not_found() {
        for command_type in [RESPOND, DISMISS] {
            assert_eq!(
                RequestRefusal::read(&thread_missing(command_type)),
                Some(RequestRefusal::ThreadNotFound)
            );
        }
    }

    #[test]
    fn a_dismiss_is_refused_as_not_waiting_or_as_needing_an_answer() {
        let answered = refused(DISMISS, "This question has already been answered.");
        let live = refused(
            DISMISS,
            "This question needs an answer. Answer it or stop the turn.",
        );
        assert_eq!(
            RequestRefusal::read(&answered),
            Some(RequestRefusal::NotWaiting)
        );
        assert_eq!(
            RequestRefusal::read(&live),
            Some(RequestRefusal::NeedsAnswer)
        );
    }

    #[test]
    fn feedback_the_request_does_not_take_is_refused() {
        let error = refused(
            RESPOND,
            "Feedback requires a live approval that supports it and a decline decision.",
        );
        assert_eq!(
            RequestRefusal::read(&error),
            Some(RequestRefusal::FeedbackNotTaken)
        );
    }

    #[test]
    fn an_id_refused_before_reads_as_such_whatever_the_first_reason() {
        for command in [RESPOND, DISMISS] {
            for reason in [
                "Feedback requires a live approval that supports it and a decline decision.",
                "Runtime request r-1 is resolved.",
                "This question has already been answered.",
                "Previously rejected.",
            ] {
                let detail = format!("Command c-1 was previously rejected: {reason}");
                assert_eq!(
                    RequestRefusal::read(&refused(command, &detail)),
                    Some(RequestRefusal::RefusedBefore),
                    "{command}: {reason}"
                );
            }
        }
        let other = refused("thread.stop", "Command c-1 was previously rejected: no.");
        assert_eq!(RequestRefusal::read(&other), None);
    }

    #[test]
    fn a_refusal_the_adapter_does_not_know_is_not_read() {
        let unknown = [
            refused(RESPOND, "The provider for this project is disabled."),
            refused(RESPOND, "Runtime request r-1 is resolved, maybe."),
            refused("thread.stop", "Runtime request r-1 was not found."),
            refused(DISMISS, "Runtime request r-1 was not found."),
            T3Error::Rejected {
                tag: "orchestration.getThreadProjection",
                cause: json!([{ "_tag": "Fail", "error": {
                    "commandType": RESPOND, "detail": "Runtime request r-1 was not found."
                }}]),
            },
            T3Error::Disconnected,
        ];
        for error in unknown {
            assert_eq!(RequestRefusal::read(&error), None, "{error:?}");
        }
    }

    #[test]
    fn a_status_the_adapter_does_not_know_as_ended_is_not_read() {
        for status in ["pending", "superseded", "on_hold"] {
            let error = refused(RESPOND, &format!("Runtime request r-1 is {status}."));
            assert_eq!(RequestRefusal::read(&error), None, "{status}");
        }
    }

    #[test]
    fn a_missing_thread_reads_as_such_only_for_the_request_commands() {
        for command_type in ["thread.stop", "message.dispatch", "thread.settle"] {
            assert_eq!(
                RequestRefusal::read(&thread_missing(command_type)),
                None,
                "{command_type}"
            );
        }
    }

    /// Server text that reaches a refusal must not show in it: not a request id, not a word
    /// T3 Code puts where a status goes.
    #[test]
    fn a_refusal_shows_nothing_the_server_sent() {
        for detail in [
            "Runtime request secret-request-id is resolved.",
            "Runtime request secret-request-id was not found.",
            "Runtime request r-1 is secretword.",
        ] {
            let read = RequestRefusal::read(&refused(RESPOND, detail));
            let shown = format!(
                "{read:?} {}",
                read.as_ref().map(ToString::to_string).unwrap_or_default()
            );
            assert!(!shown.contains("secret"), "{shown}");
        }
    }
}
