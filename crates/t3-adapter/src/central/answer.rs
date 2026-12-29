//! The owner's answer in T3 Code's words, and an answer given in T3 Code's own app in those of the
//! central service.
//!
//! | The owner's answer | What T3 Code is told |
//! |---|---|
//! | Approve once | `accept` |
//! | Deny | `decline` |
//! | Deny with a note | `decline`, with the note for the bot |
//! | Stop the task | `cancel` for a tool, where it is offered: T3 Code refuses the tool and has the turn cut. For anything else the turn is ended, and a question that waits for no turn is put aside |
//! | Reply, to a question the bot waits on | the answers, by question |
//! | Reply, to one that no turn waits for | a message of the owner's on the bot's own instance, in T3 Code's words for the answers, and then the question is put aside. T3 Code would make the same message, and name no instance in it: see [`as_message`] |
//! | Dismiss | the question is put aside |

use std::collections::BTreeMap;

use central::engine::Answer as Said;
use client_contract::{QuestionReply, RequestAnswer, is_blank};

use super::refuse::Way;
use crate::ids::QuestionId;
use crate::requests::{
    Answer, AnswerError, ApprovalDecision, Ask, GivenAnswer, PendingRequest, Question, RequestKind,
};

/// How to pass the answer on, without its note when `plain`.
pub(super) fn way(
    request: &PendingRequest,
    answer: &Said,
    plain: bool,
) -> Result<Way, AnswerError> {
    let decide = |decision| request.decide(decision).map(Way::Respond);
    match answer {
        Said::ApproveOnce => decide(ApprovalDecision::Accept),
        // Never offered.
        Said::ApproveForSession => Err(AnswerError::NotOffered(ApprovalDecision::AcceptForSession)),
        Said::DenyWithNote(note) if !plain && !is_blank(note) => {
            let declined = request.decline_with_feedback(note.as_str());
            declined.map(Way::Respond)
        }
        Said::Deny | Said::DenyWithNote(_) => decide(ApprovalDecision::Decline),
        // The bot goes on after a `cancel` of a tool server's form: that one stops the form alone.
        Said::CancelTask if *request.kind() == RequestKind::McpElicitation => Ok(Way::Stop),
        Said::CancelTask => Ok(decide(ApprovalDecision::Cancel)
            .or_else(|_| request.dismiss().map(Way::PutAside))
            .unwrap_or(Way::Stop)),
        Said::Dismiss => request.dismiss().map(Way::PutAside),
        Said::Reply(replies) => {
            let respond = request.answer(to_each(request, replies)?)?;
            // What there was to say to one that no turn waits for went as a message.
            let aside = request.dismiss().map(Way::PutAside);
            Ok(aside.unwrap_or(Way::Respond(respond)))
        }
    }
}

/// The message that this answer goes as, when it is one to a question that no turn waits for. `None` for any
/// other, for one that says nothing, and for one that the question does not take: [`way`] says why.
pub(super) fn as_message(request: &PendingRequest, answer: &Said) -> Option<String> {
    let Said::Reply(replies) = answer else {
        return None;
    };
    request.dismiss().ok()?;
    let answers = to_each(request, replies).ok()?;
    request.answer_in_words(answers).ok()?
}

/// The answers by question, without those the owner left out.
fn to_each(
    request: &PendingRequest,
    replies: &[QuestionReply],
) -> Result<BTreeMap<QuestionId, Answer>, AnswerError> {
    let Ask::Questions(questions) = request.ask() else {
        return Err(AnswerError::WrongAsk);
    };
    let mut answers = BTreeMap::new();
    for (question, reply) in questions.iter().zip(replies) {
        if let Some(answer) = to_one(question, reply)? {
            answers.insert(question.id().clone(), answer);
        }
    }
    Ok(answers)
}

/// What the bot reads of an answer that came after nobody waited for it any more. `None` when the owner
/// neither wrote nor picked anything.
pub(super) fn in_words(answer: &Said) -> Option<String> {
    match answer {
        Said::DenyWithNote(note) if !is_blank(note) => Some(format!(
            "Your owner refused what you asked, after the turn that asked was over. Nothing was allowed. \
             Their note: {note}"
        )),
        Said::Reply(replies) => {
            let said: Vec<_> = replies.iter().map(one_in_words).collect();
            let head = "Your owner answered what you asked, after the turn that asked was over.";
            match &said[..] {
                _ if said.iter().all(Option::is_none) => None,
                [Some(one)] => Some(format!("{head} Their answer: {one}")),
                several => {
                    let line = |(n, one): (usize, &Option<String>)| {
                        let one = one.as_deref().unwrap_or("(no answer)");
                        format!("\n{}. {one}", n + 1)
                    };
                    let lines: String = several.iter().enumerate().map(line).collect();
                    Some(format!(
                        "{head} Their answers, in the order you asked:{lines}"
                    ))
                }
            }
        }
        _ => None,
    }
}

fn one_in_words(reply: &QuestionReply) -> Option<String> {
    let words = reply.own_words.as_ref().map(|words| words.as_str());
    let labels = reply.chosen.iter().map(|label| label.as_str());
    let all: Vec<_> = labels
        .chain(words.filter(|words| !is_blank(words)))
        .collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// The answer to one question, or `None` for one the owner left out. T3 Code takes options or own
/// words: of an owner who gave both, all of it goes as words.
fn to_one(question: &Question, reply: &QuestionReply) -> Result<Option<Answer>, AnswerError> {
    let words = reply.own_words.as_ref().map(|words| words.as_str());
    let words = words.filter(|words| !is_blank(words));
    let mut picked = Vec::new();
    for label in reply.chosen.iter() {
        let mut options = question.options().iter();
        let option = options.find(|option| option.label() == label.as_str());
        picked.push(option.ok_or_else(|| AnswerError::NotAnOption(question.id().clone()))?);
    }
    if let Some(words) = words {
        let labels = picked.iter().map(|option| option.label());
        let all: Vec<_> = labels.chain([words]).collect();
        return Ok(Some(Answer::Text(all.join(", "))));
    }
    Ok(match &picked[..] {
        [] => None,
        [one] if !question.multi_select() => Some(Answer::Choice(one.answer().to_owned())),
        several => {
            let values = several.iter().map(|option| option.answer().to_owned());
            Some(Answer::Choices(values.collect()))
        }
    })
}

/// Whether these are the answers T3 Code has. The questions are no longer at hand, so it goes by what
/// was picked and written, whatever question it is of.
pub(super) fn same(replies: &[QuestionReply], given: &GivenAnswer) -> bool {
    let GivenAnswer::Answers(answers) = given else {
        return false;
    };
    let mut theirs: Vec<String> = Vec::new();
    for reply in replies {
        let labels = reply.chosen.iter().map(|label| label.as_str());
        let words = reply.own_words.as_ref().map(|words| words.as_str());
        match words.filter(|words| !is_blank(words)) {
            Some(words) => theirs.push(labels.chain([words]).collect::<Vec<_>>().join(", ")),
            None => theirs.extend(labels.map(str::to_owned)),
        }
    }
    let given = answers.values().flatten();
    let mut given: Vec<_> = given.map(|text| text.as_str().to_owned()).collect();
    theirs.sort();
    given.sort();
    theirs == given
}

/// The answer that ended a request in another client of T3 Code. `None` for one the contract has no
/// word for.
pub(super) fn given(answer: &GivenAnswer, question: bool) -> Option<RequestAnswer> {
    let GivenAnswer::Decision { decision, feedback } = answer else {
        return Some(RequestAnswer::Reply);
    };
    match decision {
        ApprovalDecision::Accept => Some(RequestAnswer::ApproveOnce),
        ApprovalDecision::AcceptForSession => Some(RequestAnswer::ApproveForSession),
        ApprovalDecision::Decline if feedback.is_some() => Some(RequestAnswer::DenyWithNote),
        ApprovalDecision::Decline => Some(RequestAnswer::Deny),
        ApprovalDecision::Cancel if question => Some(RequestAnswer::Dismiss),
        ApprovalDecision::Cancel => Some(RequestAnswer::CancelTask),
        ApprovalDecision::AcceptAlways | ApprovalDecision::Other(_) => None,
    }
}
