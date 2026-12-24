//! What a request of the bot is for its owner.
//!
//! **The owner never allows more than they read.** T3 Code gives the tool the whole of what the bot
//! asked for, whatever its own text of the request says: that text is one argument of the tool, or a
//! title, or a summary that may be cut. So a request is sorted by the item T3 Code keeps for the tool
//! that asks, and shown only when the two together say all of it:
//!
//! | The tool's item | The owner is asked for | With |
//! |---|---|---|
//! | A command, and the request names the same | a command | the request's text, exact. T3 Code tells neither its folder nor the tool's other fields |
//! | A command, and the request names another | a permission | both, as a claim |
//! | Any other tool | a permission | its name and its whole input, as a claim, after T3 Code's text where that says something else |
//! | The same, with more than 16 KiB of input | nothing | T3 Code tells only how the input begins |
//! | A read or a search of the web | a permission | T3 Code's text, when that is the whole input and names the same place |
//! | A change of a file | nothing | T3 Code does not say what would change |
//! | None: a tool server's form, or the hooks of a push | a permission | T3 Code's text, and the hooks |
//! | None, for anything else | nothing | there is only a text, which may be a title |
//! | (a question) | the questions | each whole, with its options |
//!
//! What cannot be said so is not shown at all: see [`Why`].

use central::engine::Denial;
use central::engine::{Ask as Wanted, Asked, AskedQuestion, Key};
use client_contract::bounds::SUMMARY_MAX;
use client_contract::{Approval as Allows, ChannelId, Refusal, is_blank};

use super::refuse::Why;
use crate::requests::{
    Approval, ApprovalDecision, ApprovalOption, Ask, FreeText, PendingRequest, PushHooks, Question,
    RequestKind, ResponseCapability,
};
use crate::turn::{Tool, ToolAction};
use serde_json::Value;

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
            let form = *request.kind() == RequestKind::McpElicitation;
            let (summary, ask) = permission(approval, tool, form)?;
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

fn permission(
    approval: &Approval,
    tool: Option<&Tool>,
    form: bool,
) -> Result<(String, Wanted), Why> {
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
    let mut action = match tool.map(Tool::action) {
        None if form || approval.push_hooks().is_some() => text.to_owned(),
        None => return Err(Why::Untold),
        Some(ToolAction::Command(first)) => {
            format!("{text} (it first asked for: {})", first.as_str())
        }
        Some(ToolAction::ChangeFile { .. }) => return Err(Why::ChangeUntold),
        Some(ToolAction::Web(places)) => web(text, places)?,
        Some(ToolAction::Other { name, input }) => {
            whole(text, name.as_ref().map(FreeText::as_str), input.as_json())?
        }
    };
    if let Some(hooks) = approval.push_hooks() {
        action += &pushes(hooks);
    }
    let ask = Wanted::AppPermission {
        app: approval.app_name().map(Into::into),
        action: action.clone().into(),
    };
    Ok((action, ask))
}

/// The tool's name and all it is given. T3 Code's text goes before it when it is words about the call.
fn whole(text: &str, name: Option<&str>, input: &Value) -> Result<String, Why> {
    let name = name.filter(|name| !is_blank(name)).ok_or(Why::Untold)?;
    if input.is_null() || is_a_summary(input) {
        return Err(Why::Untold);
    }
    let call = format!("{name}: {input}");
    // T3 Code cuts its summary of a longer one, so the two could not be compared.
    if call.chars().count() > SUMMARY_MAX {
        return Err(Why::Denied(Denial::PastABound));
    }
    let given = |field: &&str| input[*field].as_str().filter(|given| !is_blank(given));
    // T3 Code always says the `command` there is, as it stands in the request.
    if let Some(command) = given(&"command") {
        return if text == command {
            Ok(call)
        } else {
            Err(Why::Differs)
        };
    }
    let Some(said) = text.strip_prefix(&format!("{name}: ")) else {
        return Ok(format!("{text} ({call})"));
    };
    let same = match serde_json::from_str::<Value>(said) {
        Ok(said) => said == *input,
        Err(_) => SUMMED_UP
            .iter()
            .filter_map(given)
            .any(|given| given.trim() == said.trim()),
    };
    if same { Ok(call) } else { Err(Why::Differs) }
}

/// Whether this is what T3 Code tells in the place of an input of more than 16 KiB: how it begins.
fn is_a_summary(input: &Value) -> bool {
    let fields = input.as_object().map_or(0, serde_json::Map::len);
    fields == 2 && input["summary"].is_string() && input["truncated"] == true
}

/// The arguments that T3 Code says in the place of all, when a tool has one.
const SUMMED_UP: [&str; 6] = ["cmd", "script", "file_path", "path", "filename", "fileName"];

/// T3 Code's item has the place alone, and its text can be the whole input.
fn web(text: &str, places: &[FreeText]) -> Result<String, Why> {
    let input = text.split_once(": ").map(|(_, input)| input);
    let input = input.and_then(|input| serde_json::from_str::<Value>(input).ok());
    let input = input.filter(Value::is_object).ok_or(Why::Untold)?;
    let named = |place: &FreeText| {
        let mut named = ["url", "query"]
            .iter()
            .filter_map(|field| input[*field].as_str());
        named.any(|named| named.trim() == place.as_str().trim())
    };
    if places.is_empty() || !places.iter().all(named) {
        return Err(Why::Differs);
    }
    Ok(text.to_owned())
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
