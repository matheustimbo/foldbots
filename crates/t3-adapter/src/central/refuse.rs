//! Refuses every request a bot makes of its owner: none reaches the app yet.
//!
//! | The request | What T3 Code is told |
//! |---|---|
//! | An approval | declined, with [`NOTE`] for the bot where the provider takes one |
//! | A tool server's form | declined; it takes no note |
//! | A question the bot waits on | answered with [`NOTE`], in the place of own words |
//! | A question the bot does not wait on | put aside |
//! | Anything that takes none of these, such as a question that takes only its options | the turn is stopped |
//!
//! No option of a question is ever picked, and nothing is ever accepted.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use tokio::time::Instant;

use super::ids::{self, Does};
use super::link::{Link, Place, Trouble};
use super::say::clean;
use crate::T3Client;
use crate::ids::{QuestionId, RuntimeRequestId};
use crate::requests::{
    Answer, ApprovalDecision, Ask, PendingRequest, Question, RequestRefusal, ResponseCapability,
};
use crate::rpc::{DismissRequest, RespondToRequest};

/// What the bot is told.
pub(super) const NOTE: &str = "Your owner cannot see or answer this yet, so take it as a no: \
    nothing was allowed. Go on without it, and say in your answer what you needed and why.";

/// How long a request may stay one the adapter does not read. What it asks can come after it.
const UNREAD: Duration = Duration::from_secs(10);

/// How many answers T3 Code may refuse before the turn is stopped.
const TRIES: u32 = 5;

#[derive(Debug)]
struct Tried {
    since: Instant,
    /// The next attempt.
    n: u32,
    /// T3 Code takes no note with this one.
    plain: bool,
    over: bool,
}

#[derive(Debug, Default)]
pub(super) struct Refuser {
    tried: HashMap<RuntimeRequestId, Tried>,
}

#[derive(Debug)]
enum Way {
    Respond(RespondToRequest),
    PutAside(DismissRequest),
    Stop,
    /// What it asks may still come.
    Wait,
}

impl Refuser {
    /// Refuses each request that waits and was not refused yet.
    pub async fn refuse(
        &mut self,
        link: &Link,
        client: &T3Client,
        place: &Place,
        pending: &[PendingRequest],
    ) -> Result<(), Trouble> {
        let waits = |id: &RuntimeRequestId| pending.iter().any(|request| request.id() == id);
        self.tried.retain(|id, _| waits(id));
        for request in pending {
            let id = request.id().clone();
            let tried = self.tried.entry(id).or_insert_with(|| Tried {
                since: Instant::now(),
                n: 1,
                plain: false,
                over: false,
            });
            if !tried.over {
                refuse_one(link, client, place, request, tried).await?;
            }
        }
        Ok(())
    }
}

async fn refuse_one(
    link: &Link,
    client: &T3Client,
    place: &Place,
    request: &PendingRequest,
    tried: &mut Tried,
) -> Result<(), Trouble> {
    let of = request.id().as_str();
    let first = ids::command(Does::Refuse, of);
    let what = clean(request.kind().as_str());
    while tried.n <= TRIES {
        let id = ids::attempt(&first, tried.n);
        let sent = match way(request, tried.plain) {
            Way::Wait if tried.since.elapsed() < UNREAD => return Ok(()),
            Way::Wait | Way::Stop => break,
            Way::Respond(answer) => client.call(answer.with_command_id(id)).await,
            Way::PutAside(dismiss) => client.call(dismiss.with_command_id(id)).await,
        };
        let Err(error) = sent else {
            tried.over = true;
            place.say(&format!(
                "it asked its owner something ({what}). That reaches no app yet, so it was refused"
            ));
            return Ok(());
        };
        match RequestRefusal::read(&error) {
            Some(
                RequestRefusal::Ended(_)
                | RequestRefusal::NotFound
                | RequestRefusal::NotWaiting
                | RequestRefusal::ThreadNotFound,
            ) => {
                tried.over = true;
                return Ok(());
            }
            Some(RequestRefusal::NeedsAnswer) => break,
            Some(RequestRefusal::FeedbackNotTaken) => tried.plain = true,
            Some(RequestRefusal::RefusedBefore) => {}
            None => return Err(Trouble::of("the refusal of a request", &error, "")),
        }
        tried.n += 1;
    }
    link.stop(client, place, of).await?;
    tried.over = true;
    place.say(&format!(
        "it asked its owner something ({what}) that takes no refusal, so its turn was stopped"
    ));
    Ok(())
}

/// How to refuse the request, with the note when `plain` is false and it takes one.
fn way(request: &PendingRequest, plain: bool) -> Way {
    match request.ask() {
        Ask::Unread => Way::Wait,
        Ask::Approval(_) => {
            let takes_note = matches!(
                request.response_capability(),
                ResponseCapability::Live {
                    supports_feedback: true
                }
            );
            let with_note = (takes_note && !plain)
                .then(|| request.decline_with_feedback(NOTE).ok())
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
            let answers: BTreeMap<QuestionId, Answer> = questions
                .iter()
                .filter_map(|question| Some((question.id().clone(), no(question)?)))
                .collect();
            // One that needs an answer and takes none of these fails here.
            request.answer(answers).map_or(Way::Stop, Way::Respond)
        }
    }
}

/// The answer to a question that says no and picks nothing.
fn no(question: &Question) -> Option<Answer> {
    if question.allow_custom_answer() {
        Some(Answer::Text(NOTE.to_owned()))
    } else {
        (question.required() && question.takes_none()).then(|| Answer::Choices(Vec::new()))
    }
}
