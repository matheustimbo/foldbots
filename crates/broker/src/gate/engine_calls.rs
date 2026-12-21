//! The calls that wait on the engine: a read and a listing, each checked against the policy as
//! it is after every wait.

use std::future::Future;

use node::BotId;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};

use super::{Broker, MAX_LISTED, MAX_MESSAGE_TEXT, MAX_MESSAGES, MAX_SHOWN_TITLE};
use crate::engine::{Engine, EngineError, ProjectId, Slot, ThreadId, ThreadView};
use crate::log::Reason;
use crate::policy::Access;

impl<E: Engine> Broker<E> {
    /// One thread, if the bot may read it. Its project comes from the engine's state and is
    /// checked against the policy as it is after each wait. A thread that does not exist gets the
    /// same refusal as one out of reach, and neither has its content fetched.
    pub(super) async fn read(
        &self,
        bot: &BotId,
        thread: &ThreadId,
        slot: &Slot,
    ) -> Result<Value, Reason> {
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
    /// is in. A listing left with none of its projects readable is refused.
    ///
    /// A named listing (`all` false) the engine fails on is refused. An unfiltered one leaves out
    /// each project the engine fails on, and the projects a passed deadline left unasked, and
    /// returns with its answer the first failure's reason; it is refused only when that leaves
    /// nothing to show.
    pub(super) async fn list(
        &self,
        bot: &BotId,
        projects: &[ProjectId],
        all: bool,
        slot: &Slot,
    ) -> Result<(Value, Option<Reason>), Reason> {
        let deadline = Instant::now() + self.0.timing.call_deadline;
        let mut answered = Vec::new();
        let mut failed = None;
        let mut room = MAX_LISTED;
        for project in projects {
            if room == 0 {
                break;
            }
            if self.lock().reads(bot, project).is_err() {
                continue;
            }
            match bounded(deadline, self.0.engine.threads(project, slot.clone())).await {
                Ok(mut entries) => {
                    entries.truncate(room);
                    room -= entries.len();
                    answered.push((project, entries));
                }
                Err(reason) if all => {
                    failed.get_or_insert(reason);
                    // No time is left for the others.
                    if reason == Reason::Deadline {
                        break;
                    }
                }
                Err(reason) => return Err(reason),
            }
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
        let kept: Vec<_> = answered
            .into_iter()
            .filter(|(project, _)| state.reads(bot, project).is_ok())
            .collect();
        drop(state);
        if let Some(failure) = failed
            && kept.is_empty()
        {
            return Err(failure);
        }
        let shown: Vec<Value> = kept
            .into_iter()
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
        Ok((json!({ "threads": shown }), failed))
    }
}

/// An engine call that must end by the call's deadline.
pub(super) async fn bounded<T>(
    deadline: Instant,
    call: impl Future<Output = Result<T, EngineError>>,
) -> Result<T, Reason> {
    match timeout_at(deadline, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(EngineError)) => Err(Reason::EngineFailed),
        Err(_) => Err(Reason::Deadline),
    }
}

fn shown_thread(view: ThreadView) -> Value {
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
