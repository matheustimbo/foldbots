//! Tasks, as the owner follows them. The rules of their pages are on [`ReadTasks`](crate::ReadTasks).

use crate::bounded::{List, Text};
use crate::bounds::{TASK_STEP_MAX, TASK_STEPS_MAX, TASK_TITLE_MAX};
use crate::event::TaskState;
use crate::open::{Member, UnknownMember, open_enum};
use crate::scalar::{BotId, ChannelId, MessageId, RoutineId, RoutineRunId, TaskId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// A [Task](crate#glossary): a request the service holds until it has an end. A message becomes one when
/// the bot that answers it says the steps it will take.
///
/// It runs in the conversation it came from. What the bot answers, and what it asks, are there, as
/// for every other message.
///
/// The title and the steps are the bot's own words, and a client shows them as text. That a step is done is the bot's
/// word too. How the task ended is not: the service knows it by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub task_id: TaskId,
    /// The bot that does it, which may have been removed since.
    pub bot_id: BotId,
    /// The conversation it runs in. A bot has at most one task there that did not end.
    pub channel_id: ChannelId,
    /// The message that began it. `taskRead` has its text.
    pub message_id: MessageId,
    pub origin: TaskOrigin,
    /// One line, and not [blank](crate::is_blank), which the service sees to. It can change while the
    /// task has not ended.
    pub title: Text<TASK_TITLE_MAX>,
    pub state: TaskState,
    /// In the order the bot gave them. The list can change whole while the task has not ended. Empty when the bot gave
    /// none. The step the bot is at is the first without a `doneAt`. A client draws each step by its own `doneAt`,
    /// never by the `outcome`: a task can be done with steps left.
    pub steps: List<TaskStep, TASK_STEPS_MAX>,
    /// Which try this is, from 1. It grows when the service has the bot go on after its work failed or was cut,
    /// and not for a wait on the usage limit or on the computer.
    pub attempt: u32,
    /// When the message that began it was sent.
    pub created_at: Timestamp,
    /// When it came into its `state`: of one that is `finished`, when it ended.
    pub since: Timestamp,
    /// When the bot last went on with it after it was cut. Absent when it never was. The `attempt` need not have
    /// grown: a wait for the computer or for the usage limit is no new try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_at: Option<Timestamp>,
    /// How it ended. There when the `state` is `finished`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
}

/// One step of a [`Task`], in the bot's own words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskStep {
    pub text: Text<TASK_STEP_MAX>,
    /// When the bot said that it was done. Absent until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<Timestamp>,
}

/// What a [`Task`] came from. A client shows one it does not know as a task, and says nothing of where it came from.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TaskOrigin {
    /// A message of the owner's.
    Message,
    /// A run of a routine, from version 8. It is a task from its start, with or without steps, and its title is the
    /// name of the routine until the bot gives one. It is never `suspended` with `stepsLeft`: the bot that stops
    /// with steps undone ends it as `done`, because nobody may be there to answer.
    Routine(RoutineOrigin),
    /// An origin this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineOrigin {
    /// The routine may have been removed since.
    pub routine_id: RoutineId,
    pub run_id: RoutineRunId,
}

/// How a [`Task`] ended. A client says of one it does not know only that the task ended.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "how", rename_all = "camelCase")]
pub enum TaskOutcome {
    /// The bot finished its work. A task that came from a message left no step undone. One of another
    /// origin may have, because nobody is there to go on with it.
    Done,
    Failed(FailedTask),
    /// The owner cancelled it, or removed the bot, or took it out of the channel, or stopped the work in
    /// the engine's own app. What was done in the bot's folder until then stays.
    Cancelled,
    /// An outcome this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

/// The service had the bot try as many times as it does, and the last one did not end well either.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FailedTask {
    pub why: TaskFailure,
    /// Whether the bot wrote a message in the try that failed, so that a client can send the owner to it.
    /// Absent when that is not known, and a client then promises no message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said_why: Option<bool>,
}

open_enum!(
    /// What ended the last try of a [`Task`] that failed. A client says of one it does not know only that
    /// the task failed.
    TaskFailure {
        /// The bot's own work failed.
        BotFailed = "botFailed",
        /// Something outside the bot cut its work.
        Interrupted = "interrupted",
        /// It worked for longer than the service lets a run of a routine, and was stopped. From version 8.
        TookTooLong = "tookTooLong",
    }
);

impl<'de> Deserialize<'de> for TaskOrigin {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "message" => Self::Message,
            "routine" => Self::Routine(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_TASK_ORIGIN)?),
        })
    }
}

impl<'de> Deserialize<'de> for TaskOutcome {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "how")?;
        Ok(match member.kind.as_str() {
            "done" => Self::Done,
            "failed" => Self::Failed(member.known()?),
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_TASK_OUTCOME)?),
        })
    }
}
