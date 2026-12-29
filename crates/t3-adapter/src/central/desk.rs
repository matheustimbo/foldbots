//! The requests of one thread on their way to the owner, and the owner's answers on their way back.
//!
//! **Nothing here is the only place where something is known.** What waits is what T3 Code says waits,
//! and what the owner was shown and answered is in the central service's store, by a key made from T3
//! Code's id. So a start of either side asks both:
//!
//! | T3 Code | The store | Then |
//! |---|---|---|
//! | waits | never had it | the owner is asked |
//! | waits | open | the card stays |
//! | waits | ended, and the owner's answer is still to be handed over | nothing is shown |
//! | waits | ended, and no answer is on its way | it is refused: nobody would ever answer it |
//! | does not wait | open | the card closes, with the answer when T3 Code tells one |
//! | does not wait | ended | nothing |
//!
//! **The service keeps an answer until T3 Code is done with it.** That is when T3 Code took it, or took
//! the refusal that goes to the bot in its place, or when the turn that asked is over. Until then the
//! answer comes again, also after either side starts again, so no step of the way back is known here
//! alone.
//!
//! **What the owner wrote in an answer reaches the bot.** When the request ended with no answer before
//! theirs came, as with the turn that a pause cut, their words go to the bot as a message of theirs would:
//! see [`Came::TooLate`].
//!
//! **The answer to a question that no turn waits for goes as a message**, on the bot's own instance, and then the
//! question is put aside: see [`Came::AsMessage`]. Both have ids made from the request's, so whichever of the two a
//! crash comes after, the answer comes again and each is there once. When T3 Code refuses to put it aside, the
//! answer went all the same and the service is done with it. The question is then put aside later: see
//! [`Stage::Sent`].
//!
//! **"Stop the task" ends the turn that asked**, whatever became of the request meanwhile, and is done
//! only once that turn is over. No other turn is ever ended for it.
//!
//! Only a request of a turn on the bot's own instance comes here: see `follow.rs`.

use std::collections::HashMap;
use std::time::Duration;

use central::Reports;
use central::engine::{Answer, Ask, Asked, Denial, Ended, Key, Refused, Report};
use client_contract::{BotActivity, Refusal, RequestAnswer};
use tokio::time::Instant;

use super::answer;
use super::ask;
use super::ids::{self, Does};
use super::link::{Link, Place, Trouble, once};
use super::refuse::{self, Way, Why};
use super::say::clean;
use super::story::Story;
use crate::T3Error;
use crate::client::Connection;
use crate::ids::{CommandId, MessageId, RunId, RuntimeRequestId, ThreadId};
use crate::requests::{
    AnswerError, Ask as Asks, CreatedAt, EndedRequest, GivenAnswer, PendingRequest, RequestKind,
    RequestRefusal, RequestStatus, ResponseCapability,
};
use crate::turn::{RunStatus, Tool};

/// How long a request may stay one the adapter does not read. What it asks can come after it. A
/// request that reads waits for the owner as long as it takes.
const UNREAD: Duration = Duration::from_secs(10);

/// How many answers T3 Code may refuse before the turn is stopped.
const TRIES: u32 = 5;

/// How long after T3 Code refused to put an answered question aside it is asked again. It doubles each time, up to
/// 64 times this.
const ASIDE: Duration = Duration::from_secs(5);

/// How many times a turn is stopped that does not end, before its owner hears of it.
const STOPS: u32 = 3;

/// How long a turn may take to end once T3 Code took the word for it.
const ENDS: Duration = Duration::from_secs(3);

/// What the desk works with.
#[derive(Clone, Copy)]
pub(super) struct At<'a> {
    pub link: &'a Link,
    pub client: &'a Connection,
    pub place: &'a Place,
    pub thread: &'a ThreadId,
    pub reports: &'a Reports,
}

/// A request of the bot that waits, with the tool that asks and the turn.
pub(super) struct Waits<'a> {
    pub request: &'a PendingRequest,
    pub tool: Option<&'a Tool>,
    pub run: RunId,
    /// T3 Code says that this turn asks. It is else the turn under way, which is no reason to take
    /// the request for the bot's.
    pub named: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The owner was not asked yet.
    New,
    /// The owner is asked.
    Open,
    /// The service has the owner's answer, and hands it over.
    Answered,
    Refusing(Why),
    /// The owner's answer went as a message, and T3 Code did not put the question aside yet. The owner is not
    /// asked again. After so many times in vain it is due then.
    Sent {
        due: Instant,
        vain: u32,
    },
    /// T3 Code took an answer, or takes none.
    Over,
    /// The request ended with no answer, and the owner's holds words of theirs.
    TooLate,
}

/// What became of the owner's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Came {
    /// It is to come again later.
    Again,
    /// Nothing more is to be done with it.
    Done,
    /// Nobody waits for it any more, and nobody answered. Its words are still to reach the bot.
    TooLate,
    /// It is to go as this message, and then to come here again, as one that was sent.
    AsMessage(String),
}

impl Came {
    /// What becomes of an answer to a request that is not there, or that ended with none.
    pub fn with_no_request(answer: &Answer) -> Self {
        match answer::in_words(answer) {
            Some(_) => Self::TooLate,
            None => Self::Done,
        }
    }
}

#[derive(Debug)]
struct Case {
    request: PendingRequest,
    /// The tool as it stood when the request first read. What is told of it later, as that it was
    /// cancelled, does not change what is asked.
    tool: Option<Tool>,
    run: RunId,
    named: bool,
    since: Instant,
    stage: Stage,
    /// The next attempt to tell T3 Code.
    n: u32,
    /// T3 Code takes no note with this one.
    plain: bool,
}

#[derive(Debug, Default)]
pub(super) struct Desk {
    cases: HashMap<RuntimeRequestId, Case>,
    /// What is still to be told of requests that ended. The service knows which of them it shows.
    ending: Vec<(Key, Ended)>,
    /// How the requests that no longer wait ended, as far as T3 Code told since the connection.
    past: HashMap<Key, Past>,
    /// The turn that asked, as far as T3 Code told since the connection.
    asked_in: HashMap<Key, RunId>,
    /// The turns the owner stops, by the request they answered so.
    stops: HashMap<Key, Stop>,
    /// The cards from before this connection were compared with what waits.
    compared: bool,
}

/// A request that no longer waits.
#[derive(Debug)]
struct Past {
    status: RequestStatus,
    created_at: CreatedAt,
    how: Ended,
    given: Option<GivenAnswer>,
}

/// A turn that is to end.
#[derive(Debug)]
struct Stop {
    run: RunId,
    /// When it is to be interrupted, if it did not end by then.
    due: Instant,
    /// The next attempt.
    n: u32,
}

/// What T3 Code said to an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Taken,
    /// The request no longer waits. Somebody else answered it, or nobody did.
    Gone {
        answered: bool,
    },
    /// It takes none of what was tried.
    Never,
}

impl Desk {
    /// Takes a request that no longer waits.
    pub fn ended(&mut self, thread: &ThreadId, request: EndedRequest) {
        let key = ids::request(thread, &request.id);
        let question = request.kind == RequestKind::UserInput;
        let given = request.answer;
        let how = given
            .as_ref()
            .and_then(|given| answer::given(given, question));
        let how = how.map_or(Ended::Withdrawn, Ended::Answered);
        if self.cases.remove(&request.id).is_some() {
            self.ending.push((key.clone(), how.clone()));
        }
        let past = Past {
            status: request.status,
            created_at: request.created_at,
            how,
            given,
        };
        self.past.insert(key, past);
    }

    /// Takes the turn that asked something.
    pub fn asked_in(&mut self, thread: &ThreadId, request: &RuntimeRequestId, run: &RunId) {
        self.asked_in
            .insert(ids::request(thread, request), run.clone());
    }

    /// What the terminal says of a request whose end the bot may not have heard of, and whose turn was
    /// stopped for it. It goes by the answer T3 Code has, whoever gave it. This program refuses a
    /// question with an answer too.
    pub fn unheard(&self, thread: &ThreadId, request: &RuntimeRequestId) -> &'static str {
        let past = self.past.get(&ids::request(thread, request));
        match past.map(|past| &past.how) {
            Some(Ended::Answered(
                RequestAnswer::ApproveOnce | RequestAnswer::ApproveForSession,
            )) => {
                "T3 Code cannot say whether the bot heard that its request was allowed, so its turn \
                 was stopped. What was allowed may have been done or not: look before you ask again"
            }
            Some(Ended::Answered(
                RequestAnswer::Deny
                | RequestAnswer::DenyWithNote
                | RequestAnswer::CancelTask
                | RequestAnswer::Dismiss,
            )) => {
                "T3 Code cannot say whether the bot learned that its request was refused, so its \
                 turn was stopped. Nothing was allowed"
            }
            Some(Ended::Answered(RequestAnswer::Reply)) => {
                "T3 Code cannot say whether the bot heard what was answered to its question, so its \
                 turn was stopped"
            }
            _ => {
                "T3 Code cannot say whether the bot heard how its request ended, so its turn was \
                 stopped. If something was allowed, it may have been done or not: look before you \
                 ask again"
            }
        }
    }

    /// What the bot does while it waits for the owner. T3 Code says of its turn that it runs. A
    /// question the bot does not wait on is told only while it does nothing else.
    pub fn activity(&self, at_work: bool) -> Option<BotActivity> {
        let aside =
            |case: &Case| *case.request.response_capability() == ResponseCapability::Message;
        let open = self.cases.values().filter(|case| case.stage == Stage::Open);
        let waits = open.filter(|case| !at_work || !aside(case));
        let question = |case: &Case| *case.request.kind() == RequestKind::UserInput;
        waits
            .map(|case| match question(case) {
                true => BotActivity::Asking,
                false => BotActivity::AwaitingApproval,
            })
            .min_by_key(|activity| *activity == BotActivity::Asking)
    }

    /// Asks the owner what is new, closes the cards of what ended, and refuses what cannot be shown.
    pub async fn attend(
        &mut self,
        at: &At<'_>,
        waiting: &[Waits<'_>],
        turns: &Story,
    ) -> Result<(), Trouble> {
        let waits = |id: &RuntimeRequestId| waiting.iter().any(|w| w.request.id() == id);
        let gone: Vec<_> = self.cases.extract_if(|id, _| !waits(id)).collect();
        for (id, _) in gone {
            // T3 Code no longer lists it, and did not say how it ended.
            let key = ids::request(at.thread, &id);
            self.ending.push((key, Ended::Withdrawn));
        }
        if !self.compared && !self.compare(at, waiting).await {
            return Ok(());
        }
        self.close(at).await;
        self.end_stopped(at, turns).await?;
        for Waits {
            request,
            tool,
            run,
            named,
        } in waiting
        {
            let case = self.cases.entry(request.id().clone());
            let case = case.or_insert_with(|| Case {
                request: (*request).clone(),
                tool: tool.cloned(),
                run: run.clone(),
                named: *named,
                since: Instant::now(),
                stage: Stage::New,
                n: 1,
                plain: false,
            });
            if case.tool.is_none() && case.stage == Stage::New {
                case.tool = tool.cloned();
            }
            if case.request != **request {
                if *case.request.ask() == Asks::Unread {
                    case.tool = tool.cloned();
                }
                case.request = (*request).clone();
                (case.run, case.named) = (run.clone(), *named);
                if matches!(case.stage, Stage::Open | Stage::Answered) {
                    case.ask(at, turns).await;
                }
            }
            if case.stage == Stage::New {
                case.ask(at, turns).await;
            }
            if let Stage::Sent { due, vain } = case.stage
                && due <= Instant::now()
            {
                case.put_aside(at, vain).await?;
            }
            if let Stage::Refusing(why) = case.stage {
                case.refuse(at, why).await?;
            }
        }
        Ok(())
    }

    /// Finds the cards of what no longer waits. `false` when the service cannot say now.
    async fn compare(&mut self, at: &At<'_>, waiting: &[Waits<'_>]) -> bool {
        let Ok(open) = at
            .reports
            .open_requests(&at.place.bot, &at.place.channel)
            .await
        else {
            return false;
        };
        let waiting: Vec<_> = waiting
            .iter()
            .map(|w| ids::request(at.thread, w.request.id()))
            .collect();
        for key in open.into_iter().filter(|key| !waiting.contains(key)) {
            let how = self.past.get(&key).map(|past| past.how.clone());
            self.ending.push((key, how.unwrap_or(Ended::Withdrawn)));
        }
        self.compared = true;
        true
    }

    /// Closes the cards of requests that ended. What the service does not take now stays.
    async fn close(&mut self, at: &At<'_>) {
        for (key, how) in std::mem::take(&mut self.ending) {
            if close(at, &key, &how).await == Err(Refused::Unavailable) {
                self.ending.push((key, how));
            }
        }
    }

    /// Hands T3 Code the owner's answer. One that comes again goes under the same id, so T3 Code has it
    /// once. Of one that was `sent` as a message, only the question is still to be put aside.
    pub async fn answer(
        &mut self,
        at: &At<'_>,
        key: &Key,
        answer: &Answer,
        sent: bool,
        turns: &Story,
    ) -> Result<Came, Trouble> {
        let done = |done| if done { Came::Done } else { Came::Again };
        if !self.compared {
            return Ok(Came::Again);
        }
        let stops = *answer == Answer::CancelTask;
        if stops && let Some(stop) = self.stops.get(key) {
            return Ok(done(stop.given_up() || !turns.is_open(&stop.run)));
        }
        let mut cases = self.cases.iter_mut();
        let case = cases.find(|(id, _)| ids::request(at.thread, id) == *key);
        let Some((_, case)) = case else {
            let message = ids::message(&ids::answer(key), at.place.generation);
            if sent || turns.has(&message) {
                return Ok(Came::Done);
            }
            match self.past.get(key) {
                Some(past) if stops => {
                    // Of an old request T3 Code can leave out which turn asked.
                    let known = self.asked_in.get(key).cloned();
                    let run = known.or_else(|| turns.under_way_since(past.created_at.as_str()));
                    return self.stop_late(at, key, run, turns).await.map(done);
                }
                // One that T3 Code tells nothing of was in a thread that is gone. Said twice is better
                // than lost.
                past if past.is_none_or(|past| past.status != RequestStatus::Resolved)
                    && Came::with_no_request(answer) == Came::TooLate =>
                {
                    return Ok(Came::TooLate);
                }
                Some(past) if !past.came_of(answer) => at.place.say(LATE),
                _ => {}
            }
            return Ok(Came::Done);
        };
        match case.stage {
            // What is refused is told to the bot first: only then is the answer of no more use.
            Stage::New | Stage::Refusing(_) => return Ok(Came::Again),
            Stage::Over | Stage::Sent { .. } => return Ok(Came::Done),
            Stage::TooLate => return Ok(Came::TooLate),
            Stage::Open | Stage::Answered => {}
        }
        if !case.may_go(at).await? {
            return Ok(Came::Again);
        }
        case.stage = Stage::Answered;
        if sent {
            // Whoever else ended the question meanwhile, the owner's answer went.
            let way = |case: &Case| case.request.dismiss().map(Way::PutAside);
            case.stage = match case.tell(at, Does::Answer, way).await? {
                Heard::Never => case.stays(at, 0),
                Heard::Taken | Heard::Gone { .. } => Stage::Over,
            };
            return Ok(Came::Done);
        }
        if let Some(text) = answer::as_message(&case.request, answer) {
            return Ok(Came::AsMessage(text));
        }
        // T3 Code ends the turn with the `cancel` of a tool, and none with a question put aside.
        let aside = case.request.dismiss().is_ok();
        let heard = case.answer(at, answer).await?;
        if !stops {
            return Ok(match case.stage {
                Stage::Over => Came::Done,
                Stage::TooLate => Came::TooLate,
                _ => Came::Again,
            });
        }
        let run = case.run.clone();
        let over = match heard {
            Heard::Gone { .. } => self.stop_late(at, key, Some(run), turns).await,
            Heard::Taken if !aside => self.stop(at, key, run, ENDS, turns).await,
            Heard::Taken | Heard::Never => self.stop(at, key, run, Duration::ZERO, turns).await,
        };
        over.map(done)
    }

    /// Ends the turn that asked, once it had so long to end by itself. `true` when it is over.
    async fn stop(
        &mut self,
        at: &At<'_>,
        key: &Key,
        run: RunId,
        after: Duration,
        turns: &Story,
    ) -> Result<bool, Trouble> {
        if !turns.is_open(&run) {
            return Ok(true);
        }
        let due = Instant::now() + after;
        self.stops.insert(key.clone(), Stop { run, due, n: 1 });
        self.end_stopped(at, turns).await?;
        Ok(false)
    }

    /// The same for a request that was over before the answer came. The owner hears of a task that was
    /// over too: the app has it that they stopped it.
    async fn stop_late(
        &mut self,
        at: &At<'_>,
        key: &Key,
        run: Option<RunId>,
        turns: &Story,
    ) -> Result<bool, Trouble> {
        let stands = run.as_ref().and_then(|run| turns.status(run));
        let over = match run {
            Some(run) => self.stop(at, key, run, Duration::ZERO, turns).await?,
            None => true,
        };
        if over && stands != Some(RunStatus::Interrupted) {
            at.place.say(LATE_STOP);
        }
        Ok(over)
    }

    /// Interrupts each turn the owner stopped that did not end in time.
    async fn end_stopped(&mut self, at: &At<'_>, turns: &Story) -> Result<(), Trouble> {
        for (key, stop) in &mut self.stops {
            if stop.given_up() || stop.due > Instant::now() || !turns.is_open(&stop.run) {
                continue;
            }
            if stop.n > STOPS {
                at.place.say(NO_STOP);
            } else {
                // T3 Code does nothing more for an id it had, and says that it did.
                let of = match stop.n {
                    1 => key.as_str().to_owned(),
                    n => format!("{} {n}", key.as_str()),
                };
                let (link, client) = (at.link, at.client);
                link.interrupt(client, at.place, at.thread, &stop.run, &of)
                    .await?;
            }
            stop.n += 1;
            stop.due = Instant::now() + ENDS;
        }
        Ok(())
    }
}

impl Stop {
    /// Whether the owner was told that the turn does not end.
    fn given_up(&self) -> bool {
        self.n > STOPS + 1
    }
}

/// What the terminal says of an answer that came after T3 Code had ended the request.
const LATE: &str = "your answer came after its request was over in T3 Code, so nothing came of it";

/// The same when the answer was to stop the task, and the task was over too.
const LATE_STOP: &str =
    "you stopped its task, and that task was over by then, so nothing was stopped";

/// What it says of a turn that goes on whatever T3 Code is told.
const NO_STOP: &str = "you stopped its task, and T3 Code does not end the turn, which may still act. \
                       Stop it in its thread in T3 Code";

/// What it says of a question that stays in T3 Code though its answer went.
const STAYS: &str = "your answer to a question went to the bot as a message, and T3 Code does not put the question \
                     aside, so it still waits in its thread there. FoldBots tries again";

impl Past {
    /// Whether the request ended as this answer has it.
    fn came_of(&self, answer: &Answer) -> bool {
        let how = match &self.how {
            Ended::Answered(how) if self.status == RequestStatus::Resolved => Some(how),
            _ => None,
        };
        match answer {
            // The end of the turn is what counts, or that nobody waits for an answer.
            Answer::CancelTask | Answer::Dismiss => true,
            Answer::ApproveOnce => how == Some(&RequestAnswer::ApproveOnce),
            Answer::ApproveForSession => how == Some(&RequestAnswer::ApproveForSession),
            Answer::Deny | Answer::DenyWithNote(_) => {
                matches!(how, Some(RequestAnswer::Deny | RequestAnswer::DenyWithNote))
            }
            Answer::Reply(replies) => {
                let given = self.given.as_ref();
                given.is_some_and(|given| answer::same(replies, given))
            }
        }
    }
}

/// Closes every card of a bot in a channel whose thread is gone.
pub(super) async fn close_all(place: &Place, reports: &Reports) -> Result<(), Refused> {
    for request in reports.open_requests(&place.bot, &place.channel).await? {
        let how = Ended::Withdrawn;
        let ended = Report::RequestEnded { request, how };
        match reports.report(&place.bot, ended).await {
            Err(Refused::Unavailable) => return Err(Refused::Unavailable),
            _ => continue,
        }
    }
    Ok(())
}

async fn close(at: &At<'_>, key: &Key, how: &Ended) -> Result<(), Refused> {
    let report = Report::RequestEnded {
        request: key.clone(),
        how: how.clone(),
    };
    at.reports.report(&at.place.bot, report).await
}

impl Case {
    fn key(&self, at: &At<'_>) -> Key {
        ids::request(at.thread, self.request.id())
    }

    /// Asks the owner, or finds why not. Asking again the same changes nothing.
    async fn ask(&mut self, at: &At<'_>, turns: &Story) {
        let read = self.named && *self.request.ask() != Asks::Unread;
        if !read {
            if self.since.elapsed() >= UNREAD {
                self.turn_down(at, Why::Unread).await;
            }
            return;
        }
        let channel = &at.place.channel;
        let key = self.key(at);
        let asked = ask::ask(&self.request, self.tool.as_ref(), key, channel);
        let asked = match asked {
            Ok(asked) => asked,
            // T3 Code can tell of the tool only later.
            Err(Why::Untold) if self.tool.is_none() && self.since.elapsed() < UNREAD => return,
            Err(why) => return self.turn_down(at, why).await,
        };
        let mut taken = show(at, asked.clone()).await;
        let reused = Err(Refused::Denied(Denial::KeyReused));
        if taken == reused && asked.refusals.contains(&Refusal::Dismiss) {
            // T3 Code let the question be put aside only after a restart of its own. The card is from
            // before, and says the same but for that.
            let refusals = asked.refusals.into_iter();
            let refusals = refusals.filter(|refusal| *refusal != Refusal::Dismiss);
            let before = Asked {
                refusals: refusals.collect(),
                ..asked
            };
            taken = show(at, before).await;
        }
        match taken {
            Ok(()) => self.stage = Stage::Open,
            Err(Refused::Answered) => self.stage = Stage::Answered,
            // The answer went before this connection, and only the question is left.
            Err(Refused::Ended) if turns.has(&self.answer_sent(at)) => {
                let due = Instant::now();
                self.stage = Stage::Sent { due, vain: 0 };
            }
            Err(Refused::Ended) => self.turn_down(at, Why::Closed).await,
            // Asked again when something happens, or at the next look.
            Err(Refused::Unavailable) => {}
            Err(Refused::Full) => self.turn_down(at, Why::Full).await,
            Err(Refused::Denied(denial)) => self.turn_down(at, Why::Denied(denial)).await,
            Err(_) => self.turn_down(at, Why::Unread).await,
        }
    }

    /// The message that the owner's answer goes as.
    fn answer_sent(&self, at: &At<'_>) -> MessageId {
        ids::message(&ids::answer(&self.key(at)), at.place.generation)
    }

    /// Puts the question aside whose answer went. The id is another each time: T3 Code refuses for ever the ones
    /// it refused, and a question that is over is put aside no more.
    async fn put_aside(&mut self, at: &At<'_>, vain: u32) -> Result<(), Trouble> {
        if !self.may_go(at).await? {
            let due = Instant::now() + ASIDE;
            self.stage = Stage::Sent { due, vain };
            return Ok(());
        }
        let id = ids::command(Does::Answer, &once(self.key(at).as_str()));
        let way = self.request.dismiss().map(Way::PutAside);
        self.stage = match self.tell_once(at, way, id).await? {
            Some(Heard::Taken | Heard::Gone { .. }) => Stage::Over,
            Some(Heard::Never) | None => self.stays(at, vain),
        };
        Ok(())
    }

    /// T3 Code did not put the question aside, after so many times in vain before.
    fn stays(&self, at: &At<'_>, vain: u32) -> Stage {
        let about = format!("aside {}", self.key(at).as_str());
        at.place.tell_once(about, STAYS);
        Stage::Sent {
            due: Instant::now() + ASIDE * (1 << vain.min(6)),
            vain: vain + 1,
        }
    }

    /// The request will be refused, and a card of it closes first.
    async fn turn_down(&mut self, at: &At<'_>, why: Why) {
        close(at, &self.key(at), &Ended::Withdrawn).await.ok();
        self.stage = Stage::Refusing(why);
        (self.n, self.plain) = (1, false);
    }

    async fn refuse(&mut self, at: &At<'_>, why: Why) -> Result<(), Trouble> {
        let note = why.note();
        let what = clean(self.request.kind().as_str());
        let way = |case: &Self| Ok(refuse::way(&case.request, &note, case.plain));
        let end = match self.tell(at, Does::Refuse, way).await? {
            Heard::Gone { .. } => None,
            Heard::Taken => Some("so it was refused, and the bot was told so"),
            Heard::Never if self.stop(at).await? => {
                Some("and it takes no refusal, so its turn was stopped")
            }
            // No turn waits for it, so there is none to end.
            Heard::Never if self.request.dismiss().is_ok() => {
                Some("and it takes no refusal, so it waits in its thread in T3 Code")
            }
            Heard::Never => return Ok(()),
        };
        self.stage = Stage::Over;
        let Some(end) = end else { return Ok(()) };
        // One that still waits comes again with each connection.
        let about = format!("refusal {}", self.key(at).as_str());
        let line = match why {
            Why::Untakable => {
                format!("T3 Code did not take your answer to what it asked ({what}), {end}")
            }
            _ => format!(
                "it asked its owner something ({what}) that the app does not show: {}, {end}",
                why.reason()
            ),
        };
        at.place.tell_once(about, &line);
        Ok(())
    }

    /// Whether an answer may reach T3 Code now. One to a question that no turn waits for begins a turn, and
    /// waits until the thread is on the bot's own instance and in its mode. No answer reaches a bot the owner
    /// paused.
    async fn may_go(&self, at: &At<'_>) -> Result<bool, Trouble> {
        let aside = *self.request.response_capability() == ResponseCapability::Message;
        let goes = !aside || at.link.runs_here(at.client, at.place, at.thread).await?;
        Ok(goes && !at.place.is_paused())
    }

    /// Tells T3 Code the answer. When it takes none, the bot is told so before the answer is dropped.
    async fn answer(&mut self, at: &At<'_>, answer: &Answer) -> Result<Heard, Trouble> {
        let way = |case: &Self| answer::way(&case.request, answer, case.plain);
        let heard = self.tell(at, Does::Answer, way).await?;
        self.stage = Stage::Over;
        if *answer == Answer::CancelTask {
            return Ok(heard);
        }
        let holds_words = Came::with_no_request(answer) == Came::TooLate;
        match heard {
            Heard::Taken => {}
            Heard::Gone { answered: false } if holds_words => self.stage = Stage::TooLate,
            Heard::Gone { .. } => at.place.say(LATE),
            Heard::Never => {
                self.stage = Stage::Refusing(Why::Untakable);
                (self.n, self.plain) = (1, false);
                self.refuse(at, Why::Untakable).await?;
            }
        }
        Ok(heard)
    }

    /// Ends the turn that asks, and no other. `false` when T3 Code refuses, as when it is over.
    async fn stop(&self, at: &At<'_>) -> Result<bool, Trouble> {
        let of = self.key(at);
        let ended = at
            .link
            .interrupt(at.client, at.place, at.thread, &self.run, of.as_str());
        ended.await
    }

    /// Tells T3 Code what `way` says, each try under the next id once T3 Code refused one.
    async fn tell(
        &mut self,
        at: &At<'_>,
        does: Does,
        way: impl Fn(&Self) -> Result<Way, AnswerError>,
    ) -> Result<Heard, Trouble> {
        let first = ids::command(does, self.key(at).as_str());
        while self.n <= TRIES {
            let id = ids::attempt(&first, self.n);
            if let Some(heard) = self.tell_once(at, way(self), id).await? {
                return Ok(heard);
            }
            self.n += 1;
        }
        Ok(Heard::Never)
    }

    /// The same once, under this id. `None` when T3 Code refused it, and may take it under another.
    async fn tell_once(
        &mut self,
        at: &At<'_>,
        way: Result<Way, AnswerError>,
        id: CommandId,
    ) -> Result<Option<Heard>, Trouble> {
        let sent = match way {
            Ok(Way::Respond(answer)) => at.client.call(answer.with_command_id(id)).await,
            Ok(Way::PutAside(dismiss)) => at.client.call(dismiss.with_command_id(id)).await,
            Ok(Way::Stop) | Err(_) => return Ok(Some(Heard::Never)),
        };
        let Err(error) = sent else {
            return Ok(Some(Heard::Taken));
        };
        // The gate says nothing of the request. The thread is read anew, and that tells.
        let trouble = Trouble::of("the answer to a request", &error);
        if matches!(trouble, Trouble::NotLet(_) | Trouble::NoAnswer(_)) {
            return Err(trouble);
        }
        Ok(match RequestRefusal::read(&error) {
            Some(RequestRefusal::Ended(RequestStatus::Resolved)) => {
                Some(Heard::Gone { answered: true })
            }
            Some(
                RequestRefusal::Ended(_)
                | RequestRefusal::NotFound
                | RequestRefusal::NotWaiting
                | RequestRefusal::ThreadNotFound,
            ) => Some(Heard::Gone { answered: false }),
            Some(RequestRefusal::NeedsAnswer) => Some(Heard::Never),
            Some(RequestRefusal::FeedbackNotTaken) => {
                self.plain = true;
                None
            }
            Some(RequestRefusal::RefusedBefore) => None,
            None if matches!(error, T3Error::Rejected { .. }) => None,
            None => return Err(trouble),
        })
    }
}

async fn show(at: &At<'_>, asked: Asked) -> Result<(), Refused> {
    debug_assert!(!matches!(asked.ask, Ask::ChangeFiles { .. }));
    let report = Report::Asked(Box::new(asked));
    at.reports.report(&at.place.bot, report).await
}
