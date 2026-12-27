//! Routines: what a bot does by itself at the times the owner chose, and each run of one. The rules of
//! their pages are on [`ReadRoutines`](crate::ReadRoutines) and
//! [`ReadRoutineRuns`](crate::ReadRoutineRuns).

use crate::bounded::{List, Text};
use crate::bounds::{
    DEVICE_NAME_MAX, ROUTINE_NAME_MAX, ROUTINE_NOTICES_MAX, ROUTINE_TEXT_MAX, RUN_RESULT_MAX,
    WEEKDAYS_MAX,
};
use crate::event::TaskState;
use crate::open::{Member, UnknownMember, open_enum};
use crate::scalar::{
    BotId, ChannelId, ClientId, MessageId, RoutineId, RoutineNoticeId, RoutineRunId, TaskId,
    Timestamp, ZoneName,
};
use crate::task::TaskOutcome;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// A [Routine](crate#glossary), as it is now.
///
/// It begins by its schedule at most once per day, whatever the owner changes that day, and never beside
/// itself. The day is that of the zone its schedule has now, at the moment the run begins. One that did not
/// run does not use up the day, and neither does a `runRoutine`, which does not count.
///
/// A time that passed while the computer was off runs when it is back, once and for the latest of them,
/// however many days went by. The ones before are runs that [did not happen](RunProgress::DidNotRun). One
/// that begins so uses up the day it begins on, though it was due on another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub routine_id: RoutineId,
    /// Which writing of the `plan` this is, from 1. `changeRoutine` names the one the owner saw. A pause, a
    /// run, or a notice does not move it.
    pub revision: u32,
    pub plan: RoutinePlan,
    pub state: RoutineState,
    /// When it runs next by its schedule: the first of its times still ahead that is on a day it did not begin
    /// on. Moved from 8:00 to 9:00 at 8:30, one that began at 8:00 runs next on its next day, and one that did
    /// not begin runs at 9:00. There while it is `active` and its schedule has a next time, and absent
    /// otherwise. A `runRoutine` does not move it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<Timestamp>,
    /// The run with the latest `dueAt`. Absent when it never had one. `routineRunChanged` alone says that it
    /// changed: a client that holds the routine takes a run from there when it is this one, or due later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<RoutineRun>,
    /// The run that waits to begin, or that began and did not end, when it is not the `lastRun`: the times
    /// that passed meanwhile are runs due later, which did not happen. A routine has at most one open run, and
    /// it is here or it is the `lastRun`, never both. So this is absent when the `lastRun` is open, and when no run is.
    /// Its bot is never a removed one.
    ///
    /// `routineRunChanged` alone says that it changed. A client that holds the routine puts the run in the
    /// place of the one it has here or as the `lastRun` with the same `runId`, and drops from here one that
    /// ended. A run due later than the `lastRun` takes its place, and the one before, when it is open, comes
    /// here. Any other run changes nothing of the routine. Of a [`RunProgress`] it does not know, a client takes
    /// the run for open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_run: Option<RoutineRun>,
    /// Which devices wrote it, of those whose notice was not dismissed. The oldest comes first. Often empty.
    pub notices: List<RoutineNotice, ROUTINE_NOTICES_MAX>,
}

/// What the owner writes of a [`Routine`]. It travels whole: a change that gives one part gives them all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutinePlan {
    /// Not [blank](crate::is_blank), which the service sees to. Two routines can have the same.
    pub name: Text<ROUTINE_NAME_MAX>,
    /// What to do, as the bot gets it. Not [blank](crate::is_blank).
    pub text: Text<ROUTINE_TEXT_MAX>,
    pub bot_id: BotId,
    /// Where it runs and tells the result: the bot's own conversation, or a channel the bot is in.
    pub channel_id: ChannelId,
    pub schedule: RoutineSchedule,
}

/// When a [`Routine`] runs. A client shows one it does not know as a routine that runs at times this version
/// cannot tell, and does not offer to edit it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RoutineSchedule {
    Weekly(WeeklySchedule),
    /// A schedule this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

/// On some days of the week, at one time of the day. A [`Routine`] begins by it at most once per day of the
/// `zone`, also when the owner changes the time, the days or the zone after it began: then the day counts as
/// used in the new zone, and `nextAt` is on a later one.
///
/// The time is that of a clock on a wall in the `zone`. Where the clock goes forward over it, the routine
/// runs at the first moment after. Where it happens twice, at the first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeeklySchedule {
    /// Each at most once. Their order says nothing. The service refuses an empty list with `noDays`.
    pub days: List<Weekday, WEEKDAYS_MAX>,
    /// 0 to 23. The service refuses another with `invalid`.
    pub hour: u8,
    /// 0 to 59. The service refuses another with `invalid`.
    pub minute: u8,
    /// It stays with the routine when the owner travels.
    pub zone: ZoneName,
}

open_enum!(
    Weekday {
        Monday = "monday",
        Tuesday = "tuesday",
        Wednesday = "wednesday",
        Thursday = "thursday",
        Friday = "friday",
        Saturday = "saturday",
        Sunday = "sunday",
    }
);

/// Whether a [`Routine`] runs by itself. A client says of a state it does not know nothing but the rest of the
/// routine, and not that it is active.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum RoutineState {
    Active,
    /// It does not run by itself until it is active again. The times that pass meanwhile are no runs, and
    /// are not in its history.
    Paused(RoutinePause),
    /// A state this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutinePause {
    pub why: PauseReason,
}

open_enum!(
    /// Why a [`Routine`] is paused. All but `owner` ask something of the owner. A client says of one it does not
    /// know only that the routine is paused, and offers to resume it.
    PauseReason {
        /// The owner paused it.
        Owner = "owner",
        /// It failed three times in a row. The last runs say how.
        Failures = "failures",
        /// Its bot is no longer in the channel. It takes a `changeRoutine` with another place.
        BotLeftChannel = "botLeftChannel",
        /// The owner removed the channel. It takes a `changeRoutine` with another place.
        ChannelRemoved = "channelRemoved",
    }
);

/// A device created a [`Routine`], or changed its plan. A routine goes on after its device is taken out, so
/// every other device shows the notice until one of them dismisses it with
/// [`DismissRoutineNotice`](crate::DismissRoutineNotice). It goes with the routine when that is removed.
///
/// No notice takes the place of another device's. The device that left one does not show it, and cannot
/// dismiss it. A device that writes the routine again while its notice is there has that one still, with a
/// new `noticeId`: a dismissal of what the owner saw before does not reach what they did not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineNotice {
    /// What `dismissRoutineNotice` names it by.
    pub notice_id: RoutineNoticeId,
    pub client_id: ClientId,
    /// What that device called itself then. It may have left the list of devices since. A claim, as
    /// in [`Device`](crate::Device).
    pub device_name: Text<DEVICE_NAME_MAX>,
    /// The first of what the device did since its last notice was dismissed.
    pub what: RoutineWriting,
    /// When it did that.
    pub at: Timestamp,
}

open_enum!(
    /// What a device did to a [`Routine`]. A client says of one it does not know that the routine was changed.
    RoutineWriting {
        Created = "created",
        Changed = "changed",
    }
);

/// One time a [`Routine`] ran, or should have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub run_id: RoutineRunId,
    pub routine_id: RoutineId,
    /// The bot it was for, which need not be the one the routine has now, and may have been removed since.
    pub bot_id: BotId,
    /// The time it was for: the planned one, or when the owner asked. It never changes, and orders the runs: no
    /// two of a routine have the same.
    pub due_at: Timestamp,
    pub cause: RunCause,
    pub progress: RunProgress,
}

open_enum!(
    /// What made a [`RoutineRun`]. A client says nothing of one it does not know.
    RunCause {
        Schedule = "schedule",
        /// The owner, with `runRoutine`.
        Owner = "owner",
    }
);

/// How far a [`RoutineRun`] came. A client shows one it does not know by its time alone.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RunProgress {
    /// Its time came and it did not begin yet: the bot is at work elsewhere, or as many routines run as the
    /// service lets at once. It has no message and no task, and begins with the name and the text the routine
    /// has then.
    ///
    /// It ends as `didNotRun` when the day ends in the zone of the routine, with what kept it, or before, with
    /// `routinePaused`, `botLeftChannel`, `channelRemoved` or `planChanged`. When the routine is removed it goes
    /// with it, and has no end of its own.
    Waiting,
    Began(Box<RunWork>),
    /// It will not run. It never becomes anything else.
    DidNotRun(MissedRun),
    /// A progress this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

/// The work of a run: a message in the conversation, by [`Author::Routine`](crate::Author::Routine), and the
/// [`Task`](crate::Task) it began.
///
/// It says of the task what the history shows, so a client reads no task for it. It is over when the
/// `state` is `finished`, and then never changes again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunWork {
    pub task_id: TaskId,
    /// Where it ran, which need not be where the routine runs now.
    pub channel_id: ChannelId,
    /// The message it wrote there.
    pub message_id: MessageId,
    /// When it wrote it.
    pub started_at: Timestamp,
    /// What kept it from beginning at its `dueAt`. Absent when it began on time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late_why: Option<RunObstacle>,
    /// That of its task.
    pub state: TaskState,
    /// That of its task. There when the `state` is `finished`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    /// There when the `state` is `finished`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    /// How long the bot worked, without the waits for the owner. There when the `state` is `finished`, and
    /// absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_seconds: Option<u32>,
    /// Absent when the bot gave none. With an `outcome` of `done` some can be left, and a client says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<RunSteps>,
    /// One line of the bot's own words on how it went, or on what went wrong. A client shows it as text, and
    /// as the bot's. Absent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Text<RUN_RESULT_MAX>>,
}

/// How many steps the bot gave, and how many of them it said were done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunSteps {
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissedRun {
    pub why: RunObstacle,
}

open_enum!(
    /// What kept a run from its time: it began late, or did not run. A client says of one it does not know
    /// only that, and gives no reason.
    ///
    /// The last four end a run that waited, and are never why one began late.
    RunObstacle {
        /// The computer was off or asleep, or FoldBots was not running on it.
        ComputerOff = "computerOff",
        /// The owner had paused the bot.
        BotPaused = "botPaused",
        /// The bot was at work elsewhere. In a run that did not happen, until its day ended.
        BotBusy = "botBusy",
        /// The run before was open, and waited for the owner's answer.
        LastRunAwaitsOwner = "lastRunAwaitsOwner",
        /// The run before was open for any other reason.
        LastRunOpen = "lastRunOpen",
        /// As many routines ran as the service lets at once.
        OthersRunning = "othersRunning",
        /// The usage limit of the bot's login was reached.
        UsageLimit = "usageLimit",
        /// The space is full, and the run's message had no room.
        SpaceFull = "spaceFull",
        /// The owner paused the routine.
        RoutinePaused = "routinePaused",
        /// The bot of the routine left the channel.
        BotLeftChannel = "botLeftChannel",
        /// The owner removed the channel.
        ChannelRemoved = "channelRemoved",
        /// The owner gave the routine another bot or place, or another schedule than the one the run was of.
        PlanChanged = "planChanged",
    }
);

/// What a message written by a routine shows of it. It is as it was then, and stays when the routine is
/// changed or removed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoutineMark {
    pub name: Text<ROUTINE_NAME_MAX>,
    /// The `dueAt` of the run.
    pub due_at: Timestamp,
    /// As in [`RunWork`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late_why: Option<RunObstacle>,
}

impl<'de> Deserialize<'de> for RoutineSchedule {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "weekly" => Self::Weekly(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_ROUTINE_SCHEDULE)?),
        })
    }
}

impl<'de> Deserialize<'de> for RoutineState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "state")?;
        Ok(match member.kind.as_str() {
            "active" => Self::Active,
            "paused" => Self::Paused(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_ROUTINE_STATE)?),
        })
    }
}

impl<'de> Deserialize<'de> for RunProgress {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "waiting" => Self::Waiting,
            "began" => Self::Began(member.known()?),
            "didNotRun" => Self::DidNotRun(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_RUN_PROGRESS)?),
        })
    }
}
