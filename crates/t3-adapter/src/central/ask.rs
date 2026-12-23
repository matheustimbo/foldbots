//! What a request of the bot is for its owner.
//!
//! The contract calls a command a fact: it must be exactly what runs. T3 Code's own kind does not say
//! that much, since it calls `command` also a search of the web or a tool that takes a `command` of
//! its own. So a request is sorted by the item T3 Code keeps for the tool that asks:
//!
//! | The tool's item | The owner is asked for | With |
//! |---|---|---|
//! | A command, and the request names the same | a command | the request's text, exact. No folder: T3 Code does not say it |
//! | A command, and the request names another | a permission | both, as a claim |
//! | A change of a file | a permission | T3 Code's text and the path, as a claim. On 0.1.17 the item has neither the change nor its lines, so it is not a change of files |
//! | Any other, or none | a permission | T3 Code's text and the tool's name, as a claim |
//! | (a question) | the questions | each whole, with its options |
//!
//! What cannot be said so is not shown at all: see [`Why`].

use central::engine::{Ask as Wanted, Asked, AskedQuestion, Key};
use client_contract::bounds::SUMMARY_MAX;
use client_contract::{Approval as Allows, ChannelId, Refusal, is_blank};

use super::refuse::Why;
use crate::requests::{
    Approval, ApprovalDecision, ApprovalOption, Ask, PendingRequest, PushHooks, Question,
    ResponseCapability,
};
use crate::turn::{Tool, ToolAction};

/// What the owner is shown, under this key.
pub(super) fn ask(
    request: &PendingRequest,
    tool: Option<&Tool>,
    key: Key,
    channel: &ChannelId,
) -> Result<Asked, Why> {
    let answerable = matches!(
        request.response_capability(),
        ResponseCapability::Live { .. } | ResponseCapability::Message
    );
    if !answerable {
        return Err(Why::Unread);
    }
    let (summary, reason, ask) = match request.ask() {
        Ask::Unread => return Err(Why::Unread),
        Ask::Approval(approval) => {
            let (summary, ask) = permission(approval, tool)?;
            (summary, reason(approval), ask)
        }
        Ask::Questions(questions) => {
            let asked: Result<Vec<_>, Why> = questions.iter().map(question).collect();
            (headline(questions), None, Wanted::Questions(asked?))
        }
    };
    let (approvals, refusals) = answers(request)?;
    Ok(Asked {
        request: key,
        channel: channel.clone(),
        summary: summary.into(),
        reason: reason.map(Into::into),
        ask,
        approvals,
        refusals,
        recommended: None,
    })
}

fn permission(approval: &Approval, tool: Option<&Tool>) -> Result<(String, Wanted), Why> {
    let text = approval.prompt().filter(|text| !is_blank(text));
    let text = text.ok_or(Why::Blank)?;
    if tool.is_some_and(|tool| tool.is_command(text)) {
        let ask = Wanted::RunCommand {
            command: text.into(),
            directory: None,
            destination: Vec::new(),
        };
        let characters = text.chars().count();
        let summary = if characters <= SUMMARY_MAX {
            text.to_owned()
        } else {
            format!("A command of {characters} characters")
        };
        return Ok((summary, ask));
    }
    let mut action = claim(text, tool.map(Tool::action));
    if let Some(hooks) = approval.push_hooks() {
        action += &pushes(hooks);
    }
    let ask = Wanted::AppPermission {
        app: approval.app_name().map(Into::into),
        action: action.clone().into(),
    };
    Ok((action, ask))
}

/// T3 Code's text, with what the tool's item says of it and the text does not.
fn claim(text: &str, action: Option<&ToolAction>) -> String {
    let more = match action {
        None => Vec::new(),
        Some(ToolAction::Command(first)) => {
            return format!("{text} (it first asked for: {})", first.as_str());
        }
        Some(ToolAction::ChangeFile { path }) => vec![path.as_str()],
        Some(ToolAction::Web(places)) => places.iter().map(|place| place.as_str()).collect(),
        Some(ToolAction::Other { name, .. }) => name.iter().map(|name| name.as_str()).collect(),
    };
    let more: Vec<_> = more
        .into_iter()
        .filter(|more| !text.contains(more))
        .collect();
    if more.is_empty() {
        text.to_owned()
    } else {
        format!("{text} ({})", more.join(", "))
    }
}

fn pushes(hooks: &PushHooks) -> String {
    let commands = hooks.commands().iter();
    let commands = commands.map(|hook| format!("{}: {}", hook.name(), hook.command()));
    let runs: Vec<String> = hooks.files().map(str::to_owned).chain(commands).collect();
    format!(" ({}; {})", hooks.branch(), runs.join(", "))
}

/// Why the bot asks, and what T3 Code warns of when it is allowed.
fn reason(approval: &Approval) -> Option<String> {
    let warning = once(approval).and_then(ApprovalOption::warning);
    let said = [approval.reason(), warning].into_iter().flatten();
    let said: Vec<_> = said.filter(|said| !is_blank(said)).collect();
    (!said.is_empty()).then(|| said.join("\n"))
}

fn once(approval: &Approval) -> Option<&ApprovalOption> {
    let mut options = approval.options().iter();
    options.find(|option| *option.decision() == ApprovalDecision::Accept)
}

fn question(question: &Question) -> Result<AskedQuestion, Why> {
    if question.multi_select() && question.min_selections() > 1 {
        return Err(Why::ManyAtLeast);
    }
    let options = question.options().iter().map(|option| {
        // One that carries nothing cannot be picked.
        if option.answer().is_empty() {
            return Err(Why::Unread);
        }
        // T3 Code repeats the label where the bot said no more.
        let more = Some(option.description()).filter(|more| *more != option.label());
        Ok((option.label().into(), more.unwrap_or_default().into()))
    });
    Ok(AskedQuestion {
        header: question.header().into(),
        prompt: question.question().into(),
        options: options.collect::<Result<_, _>>()?,
        multiple: question.multi_select(),
        own_words: question.allow_custom_answer(),
        required: question.required(),
    })
}

/// The one line for a list of requests: the question, or the headers of several, whole or not at all.
fn headline(questions: &[Question]) -> String {
    let fits = |text: &String| !is_blank(text) && text.chars().count() <= SUMMARY_MAX;
    let headers: Vec<_> = questions.iter().map(Question::header).collect();
    let only = match questions {
        [only] => Some(only.question().to_owned()),
        _ => None,
    };
    let first = headers.first().map(|header| (*header).to_owned());
    let lines = [only, Some(headers.join(", ")), first];
    let line = lines.into_iter().flatten().find(fits);
    line.unwrap_or_else(|| format!("{} questions", questions.len()))
}

/// The answers T3 Code takes, in the order the owner is offered them. That a whole session or more be
/// allowed never is: T3 Code can make of it a rule for every use of the tool, and the card shows one.
fn answers(request: &PendingRequest) -> Result<(Vec<Allows>, Vec<Refusal>), Why> {
    match request.ask() {
        Ask::Approval(approval) => {
            once(approval).ok_or(Why::OnlyForGood)?;
            let mut refusals = Vec::new();
            if request.decide(ApprovalDecision::Decline).is_ok() {
                refusals.push(Refusal::Deny);
                let takes_note = ResponseCapability::Live {
                    supports_feedback: true,
                };
                if *request.response_capability() == takes_note {
                    refusals.push(Refusal::DenyWithNote);
                }
            }
            refusals.push(Refusal::CancelTask);
            Ok((vec![Allows::ApproveOnce], refusals))
        }
        _ => {
            let mut refusals = Vec::new();
            if request.dismiss().is_ok() {
                refusals.push(Refusal::Dismiss);
            }
            refusals.push(Refusal::CancelTask);
            Ok((vec![Allows::Reply], refusals))
        }
    }
}
