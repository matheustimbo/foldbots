//! The gate: every tool call is checked here against the bot's policy, with the bot's identity
//! taken from the exit, never from the call.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use node::BotId;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::time::{Instant, timeout_at};

use crate::engine::{Engine, EngineError, Launch, ProjectId, Slot, ThreadId};
use crate::grant::{AuthorizationId, Grants};
use crate::log::{Asked, Decision, DecisionLog, Reason, Verdict};
use crate::policy::{Access, Policy, PolicyError};
use crate::tools::Call;

/// A listing passes on at most this many threads.
pub const MAX_LISTED: usize = 200;
/// A read passes on at most this many of the newest messages.
pub const MAX_MESSAGES: usize = 20;
/// A message's text is cut to this many characters.
pub const MAX_MESSAGE_TEXT: usize = 2000;
/// A title is cut to this many characters.
pub const MAX_SHOWN_TITLE: usize = 200;
/// Engine calls one bot may have running at once.
pub const MAX_ENGINE_CALLS_PER_BOT: usize = 4;

/// How long the broker waits, per call.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// The most one tool call may wait on the engine. Past it the call is refused, and a launch
    /// is logged as [`Verdict::Unknown`].
    pub call_deadline: Duration,
    /// How often a tool call answered as an event stream sends a keep-alive while it waits, so a
    /// bot that hung up is noticed at the next write.
    pub keep_alive: Duration,
}

/// The longest [`Timing::call_deadline`] and [`Timing::keep_alive`] a broker takes: one hour.
pub const MAX_WAIT: Duration = Duration::from_secs(3600);
/// The shortest [`Timing::call_deadline`] and [`Timing::keep_alive`] a broker takes: ten
/// milliseconds. Shorter is a mistake, not a setting: a deadline under it fails engine calls
/// that would have answered, and a keep-alive under it writes to each waiting socket hundreds of
/// times a second.
pub const MIN_WAIT: Duration = Duration::from_millis(10);

/// A [`Timing`] field outside its range: at least [`MIN_WAIT`] and at most [`MAX_WAIT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Timing::{field} must be at least {MIN_WAIT:?} and at most {MAX_WAIT:?}")]
pub struct InvalidTiming {
    pub field: &'static str,
}

impl Timing {
    fn check(&self) -> Result<(), InvalidTiming> {
        let fits = |wait: Duration| (MIN_WAIT..=MAX_WAIT).contains(&wait);
        if !fits(self.call_deadline) {
            return Err(InvalidTiming {
                field: "call_deadline",
            });
        }
        if !fits(self.keep_alive) {
            return Err(InvalidTiming {
                field: "keep_alive",
            });
        }
        Ok(())
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            call_deadline: Duration::from_secs(30),
            keep_alive: Duration::from_secs(10),
        }
    }
}

/// The broker. Clones share one policy, one set of budgets, one set of authorizations and one
/// log, so one broker serves every exit of a node.
pub struct Broker<E>(pub(crate) Arc<Inner<E>>);

impl<E> Clone for Broker<E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

pub(crate) struct Inner<E> {
    engine: E,
    path: PathBuf,
    pub(crate) timing: Timing,
    /// Held for a whole reload, read included, so reloads run one at a time and each installs
    /// what the file held when it read it.
    reloading: Mutex<()>,
    state: Mutex<State>,
    pub(crate) log: DecisionLog,
}

#[derive(Default)]
struct State {
    /// `None` refuses everything.
    policy: Option<Policy>,
    /// The highest revision ever loaded and its file's bytes, so an older file, or a changed one
    /// that kept its revision, is never taken.
    seen: Option<(u64, Arc<[u8]>)>,
    /// Launches each bot spent since the broker started. A reload does not refill them.
    launched: HashMap<BotId, u32>,
    /// Each bot's engine calls running now, up to [`MAX_ENGINE_CALLS_PER_BOT`].
    engine_calls: HashMap<BotId, Arc<Semaphore>>,
    grants: Grants,
}

impl State {
    /// Whether `bot` may read `project` under the policy as it is, and if not, why.
    fn reads(&self, bot: &BotId, project: &ProjectId) -> Result<(), Reason> {
        let policy = self.policy.as_ref().ok_or(Reason::NoPolicy)?;
        let mine = policy.bot(bot).ok_or(Reason::UnknownBot)?;
        if mine.may(project, Access::Read) {
            Ok(())
        } else {
            Err(Reason::OutOfScope)
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuthorizeError {
    #[error("the bot has no access to the project")]
    NoAccess,
    #[error("too many authorizations are pending")]
    Full,
    #[error("the authorization's lifetime does not fit the clock")]
    TooLong,
    #[error("the authorization's lifetime is zero")]
    NoTime,
}

/// What a checked call still has to do once the lock is released.
enum Plan {
    Answer(Value),
    List(Vec<ProjectId>),
    Read(ThreadId),
    Launch(Launch),
}

impl<E: Engine> Broker<E> {
    /// A broker that reads its policy from `path` now and on each [`Broker::reload`]. Without a
    /// valid policy it refuses every call; the second value says why there is none. A `timing`
    /// field outside its range is refused.
    pub fn open(
        path: impl Into<PathBuf>,
        engine: E,
        timing: Timing,
    ) -> Result<(Self, Result<u64, PolicyError>), InvalidTiming> {
        timing.check()?;
        let broker = Self(Arc::new(Inner {
            engine,
            path: path.into(),
            timing,
            reloading: Mutex::default(),
            state: Mutex::default(),
            log: DecisionLog::default(),
        }));
        let loaded = broker.reload();
        Ok((broker, loaded))
    }

    /// Reads the policy file again and returns its revision. A file that cannot be read, is not
    /// valid, is older than one already loaded, or changed and kept the revision already loaded
    /// leaves the broker with no policy, refusing everything, until a reload succeeds.
    /// Authorizations whose bot no longer reaches their project are voided for good; with no
    /// policy, all are.
    ///
    /// Reloads run one at a time, each reading the file when its turn comes, so a reload never
    /// installs a file older than one another reload read. An older revision is then a rollback
    /// on disk, such as a restored backup, and is refused: give the restored file a new revision.
    pub fn reload(&self) -> Result<u64, PolicyError> {
        self.reload_with(|| {}, || Policy::read(&self.0.path))
    }

    /// [`Broker::reload`] with the file read by `read`, and `waits` run when the reload must wait
    /// for another to end: the seams where tests make reloads overlap.
    pub(crate) fn reload_with(
        &self,
        waits: impl FnOnce(),
        read: impl FnOnce() -> Result<Policy, PolicyError>,
    ) -> Result<u64, PolicyError> {
        let _one_at_a_time = match self.0.reloading.try_lock() {
            Ok(turn) => turn,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                waits();
                self.0
                    .reloading
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
            }
        };
        let read = read();
        let mut state = self.lock();
        let read = read.and_then(|policy| match &state.seen {
            Some((seen, _)) if policy.revision() < *seen => Err(PolicyError::Rollback {
                offered: policy.revision(),
                seen: *seen,
            }),
            Some((seen, bytes)) if policy.revision() == *seen && policy.bytes() != bytes => {
                Err(PolicyError::SameRevision { revision: *seen })
            }
            _ => Ok(policy),
        });
        match read {
            Ok(policy) => {
                let revision = policy.revision();
                state
                    .grants
                    .keep_reachable(|bot, project| policy.reaches(bot, project));
                state.seen = Some((revision, policy.bytes().clone()));
                state.policy = Some(policy);
                Ok(revision)
            }
            Err(error) => {
                state.policy = None;
                state.grants.keep_reachable(|_, _| false);
                Err(error)
            }
        }
    }

    /// The owner allows `bot` one launch with exactly these values, until `valid_for` passes.
    /// The bot must reach the project under the current policy, and `valid_for` must not be zero.
    /// Hand the id to the bot.
    pub fn authorize(
        &self,
        bot: &BotId,
        launch: Launch,
        valid_for: Duration,
    ) -> Result<AuthorizationId, AuthorizeError> {
        let mut state = self.lock();
        let reaches = state
            .policy
            .as_ref()
            .is_some_and(|policy| policy.reaches(bot, &launch.project));
        if !reaches {
            return Err(AuthorizeError::NoAccess);
        }
        if valid_for.is_zero() {
            return Err(AuthorizeError::NoTime);
        }
        let until = Instant::now()
            .checked_add(valid_for)
            .ok_or(AuthorizeError::TooLong)?;
        state
            .grants
            .issue(bot.clone(), launch, until)
            .ok_or(AuthorizeError::Full)
    }

    /// The decisions this broker made, oldest first: of each bot, the newest
    /// [`crate::LAUNCHES_KEPT_PER_BOT`] launches that were allowed or may have happened, and the
    /// newest [`crate::DECISIONS_KEPT_PER_BOT`] other decisions.
    pub fn decisions(&self) -> Vec<Decision> {
        self.0.log.snapshot()
    }

    pub(crate) fn note(&self, bot: &BotId, asked: Asked, verdict: Verdict) {
        self.0.log.record(bot, asked, verdict);
    }

    /// Runs one tool call for `bot` and logs it. `None` is a refusal.
    ///
    /// The decision is logged when `entry` drops, so a call dropped at an await, as when the bot
    /// hangs up, is logged too: as [`Verdict::Unknown`] once a launch has spent its budget or
    /// authorization, else as refused. A call dropped before its first poll never ran: it
    /// changed nothing and leaves no line.
    pub(crate) async fn run(&self, bot: &BotId, call: Call) -> Option<Value> {
        let mut entry = Entry {
            log: &self.0.log,
            bot,
            asked: Asked::Tool(call.operation()),
            verdict: Verdict::Refused(Reason::Dropped),
        };
        // Everything that decides runs here, under the lock, before the first await, so two calls
        // racing for one budget or one authorization cannot both pass.
        // The slot is one of the bot's engine slots. Each engine call gets a clone, and the slot
        // is free again once the call and the engine's work for it have ended.
        let (plan, slot) = match self.plan(bot, call) {
            Ok(plan) => plan,
            Err(reason) => {
                entry.verdict = Verdict::Refused(reason);
                return None;
            }
        };
        if let Plan::Launch(_) = plan {
            // Spent: from here on the launch may happen.
            entry.verdict = Verdict::Unknown(Reason::Dropped);
        }
        let (verdict, value) = match plan {
            Plan::Answer(value) => (Verdict::Allowed, Some(value)),
            Plan::List(projects) => match self.list(bot, &projects, &slot).await {
                Ok(value) => (Verdict::Allowed, Some(value)),
                Err(reason) => (Verdict::Refused(reason), None),
            },
            Plan::Read(thread) => match self.read(bot, &thread, &slot).await {
                Ok(value) => (Verdict::Allowed, Some(value)),
                Err(reason) => (Verdict::Refused(reason), None),
            },
            Plan::Launch(launch) => {
                let deadline = Instant::now() + self.0.timing.call_deadline;
                match bounded(deadline, self.0.engine.launch(bot, &launch, slot)).await {
                    Ok(thread) => (Verdict::Allowed, Some(json!({ "threadId": thread }))),
                    Err(reason) => (Verdict::Unknown(reason), None),
                }
            }
        };
        entry.verdict = verdict;
        value
    }

    /// Decides a call. A call that reaches the engine takes one of the bot's engine slots first,
    /// so a bot at its bound spends no budget or authorization on a call it cannot make.
    fn plan(&self, bot: &BotId, call: Call) -> Result<(Plan, Slot), Reason> {
        let mut state = self.lock();
        let state = &mut *state;
        let policy = state.policy.as_ref().ok_or(Reason::NoPolicy)?;
        let mine = policy.bot(bot).ok_or(Reason::UnknownBot)?;
        let slot = match call {
            // Answered from the policy: no engine call to count.
            Call::ListProjects => Slot::untracked(),
            _ => {
                let slots = state
                    .engine_calls
                    .entry(bot.clone())
                    .or_insert_with(|| Arc::new(Semaphore::new(MAX_ENGINE_CALLS_PER_BOT)));
                let permit = slots
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| Reason::Busy)?;
                Slot::taken(permit)
            }
        };
        let plan = match call {
            Call::ListProjects => {
                let projects: Vec<Value> = mine
                    .projects
                    .iter()
                    .map(|(project, granted)| {
                        let access: Vec<&str> = granted
                            .iter()
                            .map(|a| match a {
                                Access::Read => "read",
                                Access::Launch => "launch",
                            })
                            .collect();
                        json!({ "id": project, "access": access })
                    })
                    .collect();
                Ok(Plan::Answer(json!({ "projects": projects })))
            }
            Call::ListThreads {
                project: Some(project),
            } => {
                if mine.may(&project, Access::Read) {
                    Ok(Plan::List(vec![project]))
                } else {
                    Err(Reason::OutOfScope)
                }
            }
            // A bot that reads no project has nothing to list or read, and the engine is not
            // asked: its calls cost the engine nothing.
            Call::ListThreads { project: None } | Call::ReadThread { .. }
                if mine.readable().next().is_none() =>
            {
                Err(Reason::OutOfScope)
            }
            Call::ListThreads { project: None } => {
                Ok(Plan::List(mine.readable().cloned().collect()))
            }
            Call::ReadThread { thread } => Ok(Plan::Read(thread)),
            Call::Launch {
                launch,
                authorization,
            } => {
                // An authorization exists only while its bot reaches its project: it is
                // voided when the access goes.
                match authorization {
                    Some(id) => {
                        if !state.grants.consume(&id, bot, &launch) {
                            return Err(Reason::Authorization);
                        }
                    }
                    None => {
                        if !mine.may(&launch.project, Access::Launch) {
                            return Err(Reason::OutOfScope);
                        }
                        let spent = state.launched.entry(bot.clone()).or_default();
                        if *spent >= mine.launch_budget {
                            return Err(Reason::Budget);
                        }
                        *spent += 1;
                    }
                }
                Ok(Plan::Launch(launch))
            }
        }?;
        Ok((plan, slot))
    }

    /// One thread, if the bot may read it. Its project comes from the engine's state and is
    /// checked against the policy as it is after each wait. A thread that does not exist gets the
    /// same refusal as one out of reach, and neither has its content fetched.
    async fn read(&self, bot: &BotId, thread: &ThreadId, slot: &Slot) -> Result<Value, Reason> {
        let deadline = Instant::now() + self.0.timing.call_deadline;
        let project = bounded(deadline, self.0.engine.locate(thread, slot.clone())).await?;
        if !project.is_some_and(|project| self.may(bot, &project, Access::Read)) {
            return Err(Reason::OutOfScope);
        }
        match bounded(deadline, self.0.engine.thread(thread, slot.clone())).await? {
            Some(view) if self.may(bot, &view.project, Access::Read) => Ok(shown_thread(view)),
            _ => Err(Reason::OutOfScope),
        }
    }

    /// The threads of `projects`. The engine is asked for a project only while the bot reads it,
    /// and what it answered is shown only for the projects the bot still reads once every answer
    /// is in. A listing left with none of its projects readable is refused, whether it named one
    /// project or listed them all.
    async fn list(
        &self,
        bot: &BotId,
        projects: &[ProjectId],
        slot: &Slot,
    ) -> Result<Value, Reason> {
        let deadline = Instant::now() + self.0.timing.call_deadline;
        let mut answered = Vec::new();
        let mut room = MAX_LISTED;
        for project in projects {
            if room == 0 {
                break;
            }
            if self.lock().reads(bot, project).is_err() {
                continue;
            }
            let mut entries =
                bounded(deadline, self.0.engine.threads(project, slot.clone())).await?;
            entries.truncate(room);
            room -= entries.len();
            answered.push((project, entries));
        }
        let state = self.lock();
        let mut lost = None;
        for project in projects {
            match state.reads(bot, project) {
                Ok(()) => {
                    lost = None;
                    break;
                }
                Err(reason) => lost = Some(reason),
            }
        }
        if let Some(reason) = lost {
            return Err(reason);
        }
        let shown: Vec<Value> = answered
            .into_iter()
            .filter(|(project, _)| state.reads(bot, project).is_ok())
            .flat_map(|(project, entries)| {
                entries.into_iter().map(move |entry| {
                    json!({
                        "id": entry.id,
                        "projectId": project,
                        "title": cut(&entry.title, MAX_SHOWN_TITLE),
                    })
                })
            })
            .collect();
        Ok(json!({ "threads": shown }))
    }

    fn may(&self, bot: &BotId, project: &ProjectId, access: Access) -> bool {
        let state = self.lock();
        state
            .policy
            .as_ref()
            .and_then(|policy| policy.bot(bot))
            .is_some_and(|mine| mine.may(project, access))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One tool call's line in the log, written when it drops, whether the call ended or was dropped.
struct Entry<'a> {
    log: &'a DecisionLog,
    bot: &'a BotId,
    asked: Asked,
    verdict: Verdict,
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.log.record(self.bot, self.asked, self.verdict);
    }
}

#[cfg(test)]
mod tests;

/// An engine call that must end by the call's deadline.
async fn bounded<T>(
    deadline: Instant,
    call: impl Future<Output = Result<T, EngineError>>,
) -> Result<T, Reason> {
    match timeout_at(deadline, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(EngineError)) => Err(Reason::EngineFailed),
        Err(_) => Err(Reason::Deadline),
    }
}

fn shown_thread(view: crate::engine::ThreadView) -> Value {
    let skip = view.messages.len().saturating_sub(MAX_MESSAGES);
    let messages: Vec<Value> = view
        .messages
        .into_iter()
        .skip(skip)
        .map(|m| json!({ "role": m.role, "text": cut(&m.text, MAX_MESSAGE_TEXT) }))
        .collect();
    json!({
        "id": view.id,
        "projectId": view.project,
        "title": cut(&view.title, MAX_SHOWN_TITLE),
        "messages": messages,
    })
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
