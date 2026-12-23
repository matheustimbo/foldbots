//! Refuses, at the engine, what the owner cannot be shown: whole, exactly, and with answers T3 Code
//! takes. The bot is told why.
//!
//! | The request | What T3 Code is told |
//! |---|---|
//! | An approval | declined, with the reason for the bot where the provider takes one |
//! | One this program does not read | the same, where the provider takes a reason |
//! | A tool server's form | declined; it takes no reason |
//! | A question the bot waits on | answered with the reason, in the place of own words |
//! | A question the bot does not wait on | put aside |
//! | Anything that takes none of these, such as a question that takes only its options | the turn that waits for it is interrupted |
//!
//! No option of a question is ever picked, not even none of them where several may be, and nothing is
//! ever accepted.

use std::collections::BTreeMap;

use central::engine::Denial;

use crate::ids::QuestionId;
use crate::requests::{
    Answer, ApprovalDecision, Ask, PendingRequest, Question, ResponseCapability,
};
use crate::rpc::{DismissRequest, RespondToRequest};

/// Why the owner is not asked, or no longer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// It is of a kind this program does not know, or T3 Code never said what it asks.
    Unread,
    /// T3 Code has no word for what is asked.
    Blank,
    /// T3 Code does not say all that would be done.
    Untold,
    /// The same of a change of a file, which can be asked for in another way.
    ChangeUntold,
    /// T3 Code says two things of it.
    Differs,
    /// Its card closed before, and is shown once.
    Closed,
    /// It cannot be allowed once.
    OnlyForGood,
    /// A question wants a number of options, which the app cannot hold the owner to.
    ManyAtLeast,
    Denied(Denial),
    /// The space is full.
    Full,
    /// The owner answered, and T3 Code takes no such answer.
    Untakable,
}

impl Why {
    /// The reason, as the end of a sentence for the bot and for the terminal.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Unread | Self::Denied(Denial::Answers) => {
                "the program between you cannot read what is asked"
            }
            Self::Blank | Self::Denied(Denial::AsksNothing) => "it does not say what is wanted",
            Self::Untold => "the program between you does not say all of what would be done",
            Self::ChangeUntold => {
                "the program between you does not say what would change in the file"
            }
            Self::Differs => "what it says is not what would be done",
            Self::Closed => "its card in the app was closed before",
            Self::OnlyForGood => "it can only be allowed for good, and not once",
            Self::ManyAtLeast => "it wants a number of options picked, which the app cannot say",
            Self::Denied(Denial::PastABound) => "it is too long to be shown whole",
            Self::Denied(Denial::NotText) => "it holds something that is not text",
            Self::Denied(Denial::LabelTwice) => "two options of a question have the same name",
            Self::Denied(Denial::TooManyOpen) => "too many requests wait already",
            Self::Full => "there is no room left for a new request",
            Self::Denied(Denial::KeyReused) => "it changed after it was first shown",
            Self::Untakable => "their answer could not be passed on",
        }
    }

    /// What the bot is told.
    pub fn note(self) -> String {
        let head = match self {
            Self::Untakable => "Your owner answered this, but",
            _ => "Your owner cannot answer this:",
        };
        let again = match self {
            Self::Denied(Denial::PastABound) => "Ask again for less at a time, or go on",
            Self::Denied(Denial::LabelTwice) | Self::Blank | Self::Denied(Denial::AsksNothing) => {
                "Ask again in clearer words, or go on"
            }
            Self::ChangeUntold => {
                "Ask to change it with a command, which your owner can read whole, or go on"
            }
            Self::Untold => "Ask for it with a command, which your owner can read whole, or go on",
            Self::Closed => "Ask again, or go on",
            _ => "Go on",
        };
        format!(
            "{head} {}. Take it as a no: nothing was allowed. {again} without it, and say in your \
             answer what you needed and why.",
            self.reason()
        )
    }
}

#[derive(Debug)]
pub(super) enum Way {
    Respond(RespondToRequest),
    PutAside(DismissRequest),
    /// Only the end of the turn.
    Stop,
}

/// How to refuse the request, with the note when `plain` is false and it takes one.
pub(super) fn way(request: &PendingRequest, note: &str, plain: bool) -> Way {
    match request.ask() {
        Ask::Unread => request.decline_unread(note).map_or(Way::Stop, Way::Respond),
        Ask::Approval(_) => {
            let takes_note = matches!(
                request.response_capability(),
                ResponseCapability::Live {
                    supports_feedback: true
                }
            );
            let with_note = (takes_note && !plain)
                .then(|| request.decline_with_feedback(note).ok())
                .flatten();
            with_note
                .or_else(|| request.decide(ApprovalDecision::Decline).ok())
                .or_else(|| request.decide(ApprovalDecision::Cancel).ok())
                .map_or(Way::Stop, Way::Respond)
        }
        Ask::Questions(questions) => {
            if let Ok(dismiss) = request.dismiss() {
                return Way::PutAside(dismiss);
            }
            // Any answer without the note would be the owner's word on what they never saw.
            if !questions.iter().all(Question::allow_custom_answer) {
                return Way::Stop;
            }
            let answers: BTreeMap<QuestionId, Answer> = questions
                .iter()
                .map(|question| (question.id().clone(), Answer::Text(note.to_owned())))
                .collect();
            request.answer(answers).map_or(Way::Stop, Way::Respond)
        }
    }
}
