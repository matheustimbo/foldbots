//! The kinds a decoded value holds, as one line: every union tag and enum value met on the way
//! down, in order, with `?` in front of one this build does not know. The TypeScript and Dart
//! checks write the same line with their own exhaustive matches, so a fixture that decodes to
//! different kinds in another language, or to an unknown case, does not go unnoticed.
//!
//! Every match here is exhaustive with no wildcard. That is what makes a new kind stop the
//! build until someone decides how to show it.
//!
//! `client-contract-check` builds this file with a `misuse` cfg to prove that the compiler
//! refuses mixed-up ids and a match that misses a kind.
#![allow(
    unexpected_cfgs,
    reason = "`misuse` is set only by the type-level checks"
)]

use client_contract::{
    Ability, Acts, Approval, Author, AwayKind, AwayNotice, Bot, BotActivity, BotColor, BotRequest,
    BotTrouble, Channel, Cheek, Command, CommandEnvelope, CommandRejection, ComputerState,
    Decision, Device, DeviceLinkEnding, DeviceWay, EntryRefusal, EntryRefused, Event,
    EventEnvelope, Eyes, FailureReason, FileMissing, FileState, FolderChoice, FolderEntry,
    FolderProblem, FolderState, Look, Message, MessageFile, MessageState, Mouth, NeedsComputer,
    PauseReason, Publishes, Refusal, RemovedBot, RemovedBotNotice, Reply, ReplyEnvelope,
    RequestAnswer, RequestDetail, RequestKind, RequestReply, RequestSummary, Resolution, Routine,
    RoutinePlan, RoutineRun, RoutineSchedule, RoutineState, RoutineWriting, RunCause, RunObstacle,
    RunProgress, Shape, Strength, SuspendReason, Task, TaskFailure, TaskOrigin, TaskOutcome,
    TaskState, Temperament, Update, UpdatePhase, UpdateProblem, UpdateResult, Weekday,
};
use serde_json::{Map, Value};

pub fn command(envelope: &CommandEnvelope) -> String {
    match &envelope.command {
        Command::PostMessage(_) => "postMessage".into(),
        Command::AnswerAuthorization(answer) => {
            format!("answerAuthorization {}", decision(&answer.decision))
        }
        Command::RenameBot(_) => "renameBot".into(),
        Command::ReadMessages(_) => "readMessages".into(),
        Command::MarkRead(_) => "markRead".into(),
        Command::AnswerBotRequest(answer) => {
            format!("answerBotRequest {}", request_reply(&answer.reply))
        }
        Command::Hello(_) => "hello".into(),
        Command::ReadState => "readState".into(),
        Command::ReadRequest(_) => "readRequest".into(),
        Command::DismissAway(_) => "dismissAway".into(),
        Command::Ping => "ping".into(),
        Command::ReadEndedRequests(_) => "readEndedRequests".into(),
        Command::RemoveDevice(_) => "removeDevice".into(),
        Command::NoticeDevice(_) => "noticeDevice".into(),
        Command::MakeDeviceLink => "makeDeviceLink".into(),
        Command::EndDeviceLink(_) => "endDeviceLink".into(),
        Command::ReadFolders(_) => "readFolders".into(),
        Command::MakeBot(make) => format!(
            "makeBot {} {} {}",
            look(&make.look),
            folder_choice(&make.folder),
            settings(
                Some(&make.acts),
                Some(&make.publishes),
                Some(&make.strength)
            )
        ),
        Command::ReadBotSettings(_) => "readBotSettings".into(),
        Command::EditBot(edit) => {
            let mut words = vec!["editBot".to_string()];
            words.extend(edit.look.as_ref().map(look));
            words.extend(edit.folder.as_ref().map(folder_choice));
            words.push(settings(
                edit.acts.as_ref(),
                edit.publishes.as_ref(),
                edit.strength.as_ref(),
            ));
            words.join(" ")
        }
        Command::NoticeBots(_) => "noticeBots".into(),
        Command::ReadFolderNotices(_) => "readFolderNotices".into(),
        Command::PauseBot(_) => "pauseBot".into(),
        Command::ResumeBot(_) => "resumeBot".into(),
        Command::RemoveBot(_) => "removeBot".into(),
        Command::ReadRemovedBots(_) => "readRemovedBots".into(),
        Command::ReadRemovedBotNotices(_) => "readRemovedBotNotices".into(),
        Command::MakeChannel(_) => "makeChannel".into(),
        Command::EditChannel(_) => "editChannel".into(),
        Command::RemoveChannel(_) => "removeChannel".into(),
        Command::MakeSpace(_) => "makeSpace".into(),
        Command::RenameSpace(_) => "renameSpace".into(),
        Command::RemoveSpace(_) => "removeSpace".into(),
        Command::LookForUpdate => "lookForUpdate".into(),
        Command::StartUpdate(_) => "startUpdate".into(),
        Command::LeaveUpdate(_) => "leaveUpdate".into(),
        Command::DismissUpdateNotice(_) => "dismissUpdateNotice".into(),
        Command::ReadTasks(_) => "readTasks".into(),
        Command::ReadTask(_) => "readTask".into(),
        Command::CancelTask(_) => "cancelTask".into(),
        Command::CreateRoutine(create) => format!("createRoutine {}", schedule(&create.plan)),
        Command::ChangeRoutine(change) => format!("changeRoutine {}", schedule(&change.plan)),
        Command::ReadRoutines(_) => "readRoutines".into(),
        Command::ReadRoutineRuns(_) => "readRoutineRuns".into(),
        Command::ReadMessageFiles(_) => "readMessageFiles".into(),
        Command::PauseRoutine(_) => "pauseRoutine".into(),
        Command::ResumeRoutine(_) => "resumeRoutine".into(),
        Command::RunRoutine(_) => "runRoutine".into(),
        Command::RemoveRoutine(_) => "removeRoutine".into(),
        Command::DismissRoutineNotice(_) => "dismissRoutineNotice".into(),
        Command::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn event(envelope: &EventEnvelope) -> String {
    match &envelope.event {
        Event::MessageAdded(added) => format!("messageAdded {}", author(&added.author)),
        Event::MessageDelta(_) => "messageDelta".into(),
        Event::TaskStateChanged(changed) => {
            format!("taskStateChanged {}", task_state(&changed.state))
        }
        #[cfg(not(misuse = "missing_arm"))]
        Event::AuthorizationPending(_) => "authorizationPending".into(),
        Event::MessageCreated(created) => format!("messageCreated {}", message(&created.message)),
        Event::MessageAppended(_) => "messageAppended".into(),
        Event::MessageFinished(_) => "messageFinished".into(),
        Event::MessageFailed(failed) => with_failure("messageFailed", failed.reason.as_ref()),
        Event::ChannelPreviewChanged(changed) => {
            format!("channelPreviewChanged {}", author(&changed.preview.author))
        }
        Event::UnreadChanged(_) => "unreadChanged".into(),
        Event::BotChanged(changed) => format!("botChanged {}", bot(&changed.bot)),
        Event::BotActivityChanged(changed) => {
            format!("botActivityChanged {}", activity(&changed.activity))
        }
        Event::BotRequestOpened(opened) => with_kind("botRequestOpened", &opened.request),
        Event::BotRequestResolved(resolved) => {
            format!("botRequestResolved {}", resolution(&resolved.resolution))
        }
        Event::AwayDismissed(_) => "awayDismissed".into(),
        Event::SpaceFullChanged(_) => "spaceFullChanged".into(),
        Event::DevicesChanged(changed) => {
            let mut words = vec!["devicesChanged".to_string()];
            words.extend(changed.devices.iter().map(device));
            words.join(" ")
        }
        Event::DeviceLinkEnded(ended) => format!("deviceLinkEnded {}", ending(&ended.ending)),
        Event::ChannelChanged(changed) => format!("channelChanged {}", channel(&changed.channel)),
        Event::ChannelRemoved(_) => "channelRemoved".into(),
        Event::BotRemoved(removed) => format!("botRemoved {}", removed_bot(&removed.bot)),
        Event::SpacesChanged(_) => "spacesChanged".into(),
        Event::ComputerChanged(changed) => {
            format!("computerChanged {}", computer(&changed.computer))
        }
        Event::UpdateChanged(changed) => format!("updateChanged {}", update(&changed.update)),
        Event::TaskChanged(changed) => format!("taskChanged {}", task(&changed.task)),
        Event::RoutineChanged(changed) => format!("routineChanged {}", routine(&changed.routine)),
        Event::RoutineRemoved(_) => "routineRemoved".into(),
        Event::RoutineRunChanged(changed) => format!("routineRunChanged {}", run(&changed.run)),
        Event::MessageFilesChanged(changed) => {
            with_files("messageFilesChanged".into(), changed.files.iter())
        }
        Event::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn reply(envelope: &ReplyEnvelope) -> String {
    match &envelope.reply {
        Reply::Welcome(_) => "welcome".into(),
        Reply::StateRead(state) => {
            let mut words = vec!["stateRead".to_string()];
            words.extend(state.bots.iter().map(bot));
            words.extend(state.channels.iter().map(channel));
            words.extend(state.requests.iter().map(|r| with_kind("request", r)));
            words.push(away(state.away.as_ref()));
            words.extend(state.devices.iter().flat_map(|d| d.iter()).map(device));
            let removed = state.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(removed_bot));
            let notices = state.removed_bot_notices.iter().flat_map(|n| n.iter());
            words.extend(notices.map(removed_bot_notice));
            words.extend(state.computer.as_ref().map(computer));
            words.extend(state.abilities.iter().flat_map(|a| a.iter()).map(ability));
            words.extend(state.update.as_deref().map(update));
            words.join(" ")
        }
        Reply::MessagesRead(read) => {
            let mut words = vec!["messagesRead".to_string()];
            words.extend(read.messages.iter().map(message));
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::RequestRead(read) => format!(
            "requestRead {} {}",
            read.approval_token.0,
            request(&read.request)
        ),
        Reply::EndedRequestsRead(read) => {
            let mut words = vec!["endedRequestsRead".to_string()];
            words.extend(read.requests.iter().map(|ended| {
                let request = with_kind("request", &ended.request);
                format!("{request} {}", resolution(&ended.resolution))
            }));
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::DevicesRemoved(_) => "devicesRemoved".into(),
        // Never the code: a label is written to the manifest.
        Reply::DeviceLinkMade(_) => "deviceLinkMade".into(),
        Reply::CommandAccepted(_) => "commandAccepted".into(),
        Reply::CommandRejected(rejected) => {
            let mut words = vec![format!("commandRejected {}", rejection(&rejected.reason))];
            words.extend(rejected.folder_problem.as_ref().map(folder_problem));
            words.join(" ")
        }
        // Never the name of a folder, for the same reason.
        Reply::FoldersRead(read) => {
            let mut words = vec!["foldersRead".to_string()];
            words.extend(read.folders.iter().map(folder));
            words.join(" ")
        }
        Reply::BotMade(_) => "botMade".into(),
        Reply::BotSettingsRead(read) => {
            let of = &read.settings;
            format!(
                "botSettingsRead {}",
                settings(Some(&of.acts), Some(&of.publishes), Some(&of.strength))
            )
        }
        Reply::RemovedBotsRead(read) => {
            let mut words = vec!["removedBotsRead".to_string()];
            words.extend(read.removed_bots.iter().map(removed_bot));
            words.join(" ")
        }
        Reply::FolderNoticesRead(_) => "folderNoticesRead".into(),
        Reply::RemovedBotNoticesRead(read) => {
            let mut words = vec!["removedBotNoticesRead".to_string()];
            words.extend(read.notices.iter().map(removed_bot_notice));
            words.join(" ")
        }
        Reply::ChannelMade(_) => "channelMade".into(),
        Reply::SpaceMade(_) => "spaceMade".into(),
        Reply::TasksRead(read) => {
            let mut words = vec!["tasksRead".to_string()];
            words.extend(read.tasks.iter().map(task));
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::RoutinesRead(read) => {
            let mut words = vec!["routinesRead".to_string()];
            words.extend(read.routines.iter().map(routine));
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::MessageFilesRead(read) => with_files("messageFilesRead".into(), read.files.iter()),
        Reply::RoutineRunsRead(read) => {
            let mut words = vec!["routineRunsRead".to_string()];
            words.extend(read.runs.iter().map(run));
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::RoutineCreated(_) => "routineCreated".into(),
        Reply::TaskRead(read) => {
            let mut words = vec!["taskRead".to_string(), task(&read.task)];
            let removed = read.removed_bots.iter().flat_map(|r| r.iter());
            words.extend(removed.map(|bot| format!("by {}", look(&bot.look))));
            words.join(" ")
        }
        Reply::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn entry_refused(refused: &EntryRefused) -> String {
    let reason = match &refused.reason {
        EntryRefusal::LinkUnknown => "linkUnknown".into(),
        EntryRefusal::LinkUsed => "linkUsed".into(),
        EntryRefusal::LinkExpired => "linkExpired".into(),
        EntryRefusal::TooManyDevices => "tooManyDevices".into(),
        EntryRefusal::TooManyAttempts => "tooManyAttempts".into(),
        EntryRefusal::Invalid => "invalid".into(),
        EntryRefusal::NotPaired => "notPaired".into(),
        EntryRefusal::DeviceRemoved => "deviceRemoved".into(),
        EntryRefusal::DeviceExpired => "deviceExpired".into(),
        EntryRefusal::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("entryRefused {reason}")
}

fn device(device: &Device) -> String {
    let way = match &device.way {
        DeviceWay::ThisComputer => "thisComputer".into(),
        DeviceWay::Network => "network".into(),
        DeviceWay::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("device {way}")
}

fn ending(ending: &DeviceLinkEnding) -> String {
    match ending {
        DeviceLinkEnding::Used(_) => "used".into(),
        DeviceLinkEnding::Expired => "expired".into(),
        DeviceLinkEnding::Cancelled => "cancelled".into(),
        DeviceLinkEnding::Replaced => "replaced".into(),
        DeviceLinkEnding::Unknown(raw) => unknown(raw, "how"),
    }
}

fn author(author: &Author) -> String {
    match author {
        Author::Person(_) => "person".into(),
        Author::Bot(_) => "bot".into(),
        Author::Routine(_) => "routine".into(),
        Author::Unknown(raw) => unknown(raw, "kind"),
    }
}

fn task_state(state: &TaskState) -> String {
    match state {
        TaskState::Waiting => "waiting".into(),
        TaskState::Running => "running".into(),
        TaskState::Suspended(suspension) => format!("suspended {}", reason(&suspension.reason)),
        TaskState::Finished => "finished".into(),
        TaskState::Unknown(raw) => unknown(raw, "state"),
    }
}

/// What it came from, its state, and how it ended when it did.
fn task(task: &Task) -> String {
    let origin = match &task.origin {
        TaskOrigin::Message => "message".into(),
        TaskOrigin::Routine(_) => "routine".into(),
        TaskOrigin::Unknown(raw) => unknown(raw, "kind"),
    };
    let mut words = vec!["task".into(), origin, task_state(&task.state)];
    words.extend(task.outcome.as_ref().map(task_outcome));
    words.join(" ")
}

fn task_outcome(outcome: &TaskOutcome) -> String {
    match outcome {
        TaskOutcome::Done => "done".into(),
        TaskOutcome::Failed(failed) => format!("failed {}", task_failure(&failed.why)),
        TaskOutcome::Cancelled => "cancelled".into(),
        TaskOutcome::Unknown(raw) => unknown(raw, "how"),
    }
}

/// Its days or kind, its state, its last run, and what its notices tell.
fn routine(routine: &Routine) -> String {
    let state = match &routine.state {
        RoutineState::Active => "active".into(),
        RoutineState::Paused(paused) => format!("paused {}", pause_reason(&paused.why)),
        RoutineState::Unknown(raw) => unknown(raw, "state"),
    };
    let mut words = vec!["routine".into(), schedule(&routine.plan), state];
    words.extend(routine.last_run.as_ref().map(run));
    words.extend((routine.open_run.as_ref()).map(|open| format!("open {}", run(open))));
    let notices = routine.notices.iter();
    words.extend(notices.map(|notice| format!("notice {}", routine_writing(&notice.what))));
    words.join(" ")
}

fn schedule(plan: &RoutinePlan) -> String {
    match &plan.schedule {
        RoutineSchedule::Weekly(weekly) => {
            let days = weekly.days.iter().map(weekday);
            std::iter::once("weekly".into())
                .chain(days)
                .collect::<Vec<String>>()
                .join(" ")
        }
        RoutineSchedule::Unknown(raw) => unknown(raw, "kind"),
    }
}

/// What made it, how far it came, and what kept it from its time.
fn run(run: &RoutineRun) -> String {
    let progress = match &run.progress {
        RunProgress::Waiting => "waiting".into(),
        RunProgress::Began(work) => {
            let mut words = vec!["began".into(), task_state(&work.state)];
            words.extend(work.outcome.as_ref().map(task_outcome));
            words.extend(work.late_why.as_ref().map(late));
            words.join(" ")
        }
        RunProgress::DidNotRun(missed) => format!("didNotRun {}", run_obstacle(&missed.why)),
        RunProgress::Unknown(raw) => unknown(raw, "kind"),
    };
    format!("run {} {progress}", run_cause(&run.cause))
}

fn late(why: &RunObstacle) -> String {
    format!("late {}", run_obstacle(why))
}

fn weekday(value: &Weekday) -> String {
    match value {
        Weekday::Monday => "monday".into(),
        Weekday::Tuesday => "tuesday".into(),
        Weekday::Wednesday => "wednesday".into(),
        Weekday::Thursday => "thursday".into(),
        Weekday::Friday => "friday".into(),
        Weekday::Saturday => "saturday".into(),
        Weekday::Sunday => "sunday".into(),
        Weekday::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn pause_reason(value: &PauseReason) -> String {
    match value {
        PauseReason::Owner => "owner".into(),
        PauseReason::Failures => "failures".into(),
        PauseReason::BotLeftChannel => "botLeftChannel".into(),
        PauseReason::ChannelRemoved => "channelRemoved".into(),
        PauseReason::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn routine_writing(value: &RoutineWriting) -> String {
    match value {
        RoutineWriting::Created => "created".into(),
        RoutineWriting::Changed => "changed".into(),
        RoutineWriting::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn run_cause(value: &RunCause) -> String {
    match value {
        RunCause::Schedule => "schedule".into(),
        RunCause::Owner => "owner".into(),
        RunCause::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn run_obstacle(value: &RunObstacle) -> String {
    match value {
        RunObstacle::ComputerOff => "computerOff".into(),
        RunObstacle::BotPaused => "botPaused".into(),
        RunObstacle::BotBusy => "botBusy".into(),
        RunObstacle::LastRunAwaitsOwner => "lastRunAwaitsOwner".into(),
        RunObstacle::LastRunOpen => "lastRunOpen".into(),
        RunObstacle::OthersRunning => "othersRunning".into(),
        RunObstacle::UsageLimit => "usageLimit".into(),
        RunObstacle::SpaceFull => "spaceFull".into(),
        RunObstacle::RoutinePaused => "routinePaused".into(),
        RunObstacle::BotLeftChannel => "botLeftChannel".into(),
        RunObstacle::ChannelRemoved => "channelRemoved".into(),
        RunObstacle::PlanChanged => "planChanged".into(),
        RunObstacle::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn task_failure(why: &TaskFailure) -> String {
    match why {
        TaskFailure::BotFailed => "botFailed".into(),
        TaskFailure::Interrupted => "interrupted".into(),
        TaskFailure::TookTooLong => "tookTooLong".into(),
        TaskFailure::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn bot(bot: &Bot) -> String {
    let mut words = vec![format!(
        "bot {} {}",
        look(&bot.look),
        activity(&bot.activity)
    )];
    words.extend(bot.job.as_ref().map(|job| format!("for {}", job.as_str())));
    words.extend(bot.trouble.as_ref().map(|trouble| match trouble {
        BotTrouble::FolderGone => "folderGone".into(),
        BotTrouble::CannotStart => "cannotStart".into(),
        BotTrouble::Unknown(value) => format!("?{}", value.as_str()),
    }));
    words.join(" ")
}

fn removed_bot(bot: &RemovedBot) -> String {
    let last = match &bot.last_message {
        Some(last) => author(&last.author),
        None => "-".into(),
    };
    format!("removed {} {last}", look(&bot.look))
}

fn removed_bot_notice(of: &RemovedBotNotice) -> String {
    format!("notice {}", look(&of.bot.look))
}

fn folder_choice(choice: &FolderChoice) -> String {
    match choice {
        FolderChoice::Fresh(_) => "fresh".into(),
        FolderChoice::Make(_) => "make".into(),
        FolderChoice::Use(_) => "use".into(),
        FolderChoice::Unknown(raw) => unknown(raw, "kind"),
    }
}

/// How a bot works, `-` for what an edit leaves as it is.
fn settings(
    acts: Option<&Acts>,
    publishes: Option<&Publishes>,
    strength: Option<&Strength>,
) -> String {
    let acts = acts.map(|acts| match acts {
        Acts::Directly => "directly".into(),
        Acts::AsksFirst => "asksFirst".into(),
        Acts::Unknown(value) => format!("?{}", value.as_str()),
    });
    let publishes = publishes.map(|publishes| match publishes {
        Publishes::AsksAlways => "asksAlways".into(),
        Publishes::AsksToSend => "asksToSend".into(),
        Publishes::OnItsOwn => "onItsOwn".into(),
        Publishes::Unknown(value) => format!("?{}", value.as_str()),
    });
    let strength = strength.map(|strength| match strength {
        Strength::Strongest => "strongest".into(),
        Strength::Fastest => "fastest".into(),
        Strength::Unknown(value) => format!("?{}", value.as_str()),
    });
    [acts, publishes, strength]
        .map(|word| word.unwrap_or_else(|| "-".into()))
        .join(" ")
}

/// Its state, with `+git` after it for a git project.
fn folder(folder: &FolderEntry) -> String {
    let state = match &folder.state {
        FolderState::Free => "free".into(),
        FolderState::HoldsBot => "holdsBot".into(),
        FolderState::OpenOnly => "openOnly".into(),
        FolderState::TakenByBot => "takenByBot".into(),
        FolderState::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("{state}{}", if folder.git { "+git" } else { "" })
}

fn folder_problem(problem: &FolderProblem) -> String {
    match problem {
        FolderProblem::Missing => "missing".into(),
        FolderProblem::Exists => "exists".into(),
        FolderProblem::TopFolder => "topFolder".into(),
        FolderProblem::TakenByBot => "takenByBot".into(),
        FolderProblem::NotAllowed => "notAllowed".into(),
        FolderProblem::OthersCanWrite => "othersCanWrite".into(),
        FolderProblem::CannotWork => "cannotWork".into(),
        FolderProblem::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn computer(state: &ComputerState) -> String {
    match state {
        ComputerState::Reachable => "reachable".into(),
        ComputerState::Unreachable => "unreachable".into(),
        ComputerState::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn ability(ability: &Ability) -> String {
    match ability {
        Ability::MakeBots => "makeBots".into(),
        Ability::ExistingFolders => "existingFolders".into(),
        Ability::EditBots => "editBots".into(),
        Ability::ChangeFolder => "changeFolder".into(),
        Ability::PauseBots => "pauseBots".into(),
        Ability::RemoveBots => "removeBots".into(),
        Ability::Channels => "channels".into(),
        Ability::Spaces => "spaces".into(),
        Ability::AsksFirst => "asksFirst".into(),
        Ability::PublishOnItsOwn => "publishOnItsOwn".into(),
        Ability::Updates => "updates".into(),
        Ability::Tasks => "tasks".into(),
        Ability::Routines => "routines".into(),
        Ability::Attachments => "attachments".into(),
        Ability::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn update(update: &Update) -> String {
    let phase = match &update.phase {
        UpdatePhase::Idle => "idle".into(),
        UpdatePhase::Looking => "looking".into(),
        UpdatePhase::Fetching => "fetching".into(),
        UpdatePhase::Building => "building".into(),
        UpdatePhase::Leaving => "leaving".into(),
        UpdatePhase::Changing => "changing".into(),
        UpdatePhase::Unknown(value) => format!("?{}", value.as_str()),
    };
    let mut words = vec!["update".into(), phase];
    let offer = update.offer.as_ref();
    words.extend(
        offer
            .and_then(|o| o.needs_computer.as_ref())
            .map(|why| match why {
                NeedsComputer::FailedThreeTimes => "failedThreeTimes".into(),
                NeedsComputer::NeedsAnswer => "needsAnswer".into(),
                NeedsComputer::HistoryChanged => "historyChanged".into(),
                NeedsComputer::Unknown(value) => format!("?{}", value.as_str()),
            }),
    );
    if let Some(last) = &update.last {
        words.push(match &last.result {
            UpdateResult::Updated => "updated".into(),
            UpdateResult::Failed => "failed".into(),
            UpdateResult::WentBack => "wentBack".into(),
            UpdateResult::Unknown(value) => format!("?{}", value.as_str()),
        });
        words.extend(last.problem.as_ref().map(|problem| match problem {
            UpdateProblem::NoRoom => "noRoom".into(),
            UpdateProblem::NetworkLost => "networkLost".into(),
            UpdateProblem::CannotBuild => "cannotBuild".into(),
            UpdateProblem::Interrupted => "interrupted".into(),
            UpdateProblem::HistoryChanged => "historyChanged".into(),
            UpdateProblem::NeedsComputer => "needsComputer".into(),
            UpdateProblem::Unknown(value) => format!("?{}", value.as_str()),
        }));
    }
    words.join(" ")
}

fn look(look: &Look) -> String {
    let shape = match &look.shape {
        Shape::Sprout => "sprout".into(),
        Shape::Cat => "cat".into(),
        Shape::Wave => "wave".into(),
        Shape::Flame => "flame".into(),
        Shape::Clover => "clover".into(),
        Shape::Bolt => "bolt".into(),
        Shape::Curl => "curl".into(),
        Shape::Sheet => "sheet".into(),
        Shape::Pebble => "pebble".into(),
        Shape::Arch => "arch".into(),
        Shape::Tent => "tent".into(),
        Shape::Kite => "kite".into(),
        Shape::Ears => "ears".into(),
        Shape::Drop => "drop".into(),
        Shape::Loaf => "loaf".into(),
        Shape::Unknown(value) => format!("?{}", value.as_str()),
    };
    let color = match &look.color {
        BotColor::Iris => "iris".into(),
        BotColor::Peach => "peach".into(),
        BotColor::Mint => "mint".into(),
        BotColor::Sky => "sky".into(),
        BotColor::Leaf => "leaf".into(),
        BotColor::Sun => "sun".into(),
        BotColor::Pitanga => "pitanga".into(),
        BotColor::Sand => "sand".into(),
        BotColor::Grape => "grape".into(),
        BotColor::Ice => "ice".into(),
        BotColor::Unknown(value) => format!("?{}", value.as_str()),
    };
    let eyes = match &look.eyes {
        Eyes::Sparkle => "sparkle".into(),
        Eyes::Moon => "moon".into(),
        Eyes::Star => "star".into(),
        Eyes::Seed => "seed".into(),
        Eyes::Round => "round".into(),
        Eyes::Oval => "oval".into(),
        Eyes::Line => "line".into(),
        Eyes::Block => "block".into(),
        Eyes::Wide => "wide".into(),
        Eyes::Unknown(value) => format!("?{}", value.as_str()),
    };
    let mouth = match &look.mouth {
        Mouth::Smile => "smile".into(),
        Mouth::Double => "double".into(),
        Mouth::Dot => "dot".into(),
        Mouth::None => "none".into(),
        Mouth::Straight => "straight".into(),
        Mouth::Smirk => "smirk".into(),
        Mouth::Frown => "frown".into(),
        Mouth::Unknown(value) => format!("?{}", value.as_str()),
    };
    let cheek = match &look.cheek {
        Cheek::Dashes => "dashes".into(),
        Cheek::Freckles => "freckles".into(),
        Cheek::Spot => "spot".into(),
        Cheek::Heart => "heart".into(),
        Cheek::Plain => "plain".into(),
        Cheek::Glasses => "glasses".into(),
        Cheek::Brows => "brows".into(),
        Cheek::Crease => "crease".into(),
        Cheek::Band => "band".into(),
        Cheek::Unknown(value) => format!("?{}", value.as_str()),
    };
    let temperament = match &look.temperament {
        Temperament::Calm => "calm".into(),
        Temperament::Shy => "shy".into(),
        Temperament::Lively => "lively".into(),
        Temperament::Curious => "curious".into(),
        Temperament::Unknown(value) => format!("?{}", value.as_str()),
    };
    [shape, color, eyes, mouth, cheek, temperament].join(" ")
}

fn activity(activity: &BotActivity) -> String {
    match activity {
        BotActivity::Idle => "idle".into(),
        BotActivity::Thinking => "thinking".into(),
        BotActivity::Working => "working".into(),
        BotActivity::Writing => "writing".into(),
        BotActivity::AwaitingApproval => "awaitingApproval".into(),
        BotActivity::Asking => "asking".into(),
        BotActivity::Done => "done".into(),
        BotActivity::Paused => "paused".into(),
        BotActivity::Error => "error".into(),
        BotActivity::RateLimited => "rateLimited".into(),
        BotActivity::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn channel(channel: &Channel) -> String {
    match &channel.last_message {
        Some(last) => format!("channel {}", author(&last.author)),
        None => "channel -".into(),
    }
}

fn message(message: &Message) -> String {
    let state = match &message.state {
        MessageState::Writing => "writing".into(),
        MessageState::Complete => "complete".into(),
        MessageState::Failed => "failed".into(),
        MessageState::Unknown(value) => format!("?{}", value.as_str()),
    };
    let mut words = format!("message {} {state}", author(&message.author));
    if let Some(why) = message
        .routine
        .as_ref()
        .and_then(|mark| mark.late_why.as_ref())
    {
        words = format!("{words} {}", late(why));
    }
    with_failure(&words, message.failure.as_ref())
}

/// The words, and each file after them: its state, whether it is a picture, and why it cannot be had.
fn with_files<'a>(mut words: String, files: impl Iterator<Item = &'a MessageFile>) -> String {
    for file in files {
        let state = match &file.state {
            FileState::Coming => "coming".into(),
            FileState::Ready => "ready".into(),
            FileState::Missing => "missing".into(),
            FileState::Unknown(value) => format!("?{}", value.as_str()),
        };
        words.push_str(&format!(" file {state}"));
        if file.picture.is_some() {
            words.push_str(" picture");
        }
        let Some(missing) = &file.missing else {
            continue;
        };
        let missing = match missing {
            FileMissing::NotFound => "notFound".into(),
            FileMissing::Outside => "outside".into(),
            FileMissing::NotShown => "notShown".into(),
            FileMissing::TooLarge => "tooLarge".into(),
            FileMissing::NoRoom => "noRoom".into(),
            FileMissing::Removed => "removed".into(),
            FileMissing::Unavailable => "unavailable".into(),
            FileMissing::Unknown(value) => format!("?{}", value.as_str()),
        };
        words.push_str(&format!(" {missing}"));
    }
    words
}

/// The words, and the reason after them when there is one: version 2 had none.
fn with_failure(words: &str, reason: Option<&FailureReason>) -> String {
    let Some(reason) = reason else {
        return words.into();
    };
    let reason = match reason {
        FailureReason::Stopped => "stopped".into(),
        FailureReason::SpaceFull => "spaceFull".into(),
        FailureReason::TooLong => "tooLong".into(),
        FailureReason::Unreadable => "unreadable".into(),
        FailureReason::Silent => "silent".into(),
        FailureReason::ServiceRestarted => "serviceRestarted".into(),
        FailureReason::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("{words} {reason}")
}

/// The words, and the request's kind after them when there is one: version 2 had none.
fn with_kind(words: &str, request: &RequestSummary) -> String {
    let Some(kind) = &request.kind else {
        return words.into();
    };
    let kind = match kind {
        RequestKind::RunCommand => "runCommand".into(),
        RequestKind::ReadFiles => "readFiles".into(),
        RequestKind::ChangeFiles => "changeFiles".into(),
        RequestKind::AppPermission => "appPermission".into(),
        RequestKind::AppAccess => "appAccess".into(),
        RequestKind::Questions => "questions".into(),
        RequestKind::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("{words} {kind}")
}

fn request(request: &BotRequest) -> String {
    let detail = match &request.detail {
        RequestDetail::RunCommand(_) => "runCommand".into(),
        RequestDetail::ReadFiles(_) => "readFiles".into(),
        RequestDetail::ChangeFiles(_) => "changeFiles".into(),
        RequestDetail::AppPermission(_) => "appPermission".into(),
        RequestDetail::AppAccess(_) => "appAccess".into(),
        RequestDetail::Questions(_) => "questions".into(),
        RequestDetail::Unknown(raw) => unknown(raw, "kind"),
    };
    let mut words = vec!["request".to_string(), detail];
    words.extend(request.approvals.iter().map(approval));
    words.extend(request.refusals.iter().map(refusal));
    if let Some(r) = &request.recommended {
        words.push(format!("recommends {} {}", r.question, r.option.as_str()));
    }
    words.join(" ")
}

fn approval(approval: &Approval) -> String {
    match approval {
        Approval::ApproveOnce => "approveOnce".into(),
        Approval::ApproveForSession => "approveForSession".into(),
        Approval::Reply => "reply".into(),
        Approval::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn refusal(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Deny => "deny".into(),
        Refusal::DenyWithNote => "denyWithNote".into(),
        Refusal::CancelTask => "cancelTask".into(),
        Refusal::Dismiss => "dismiss".into(),
        Refusal::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn answer(answer: &RequestAnswer) -> String {
    match answer {
        RequestAnswer::ApproveOnce => "approveOnce".into(),
        RequestAnswer::ApproveForSession => "approveForSession".into(),
        RequestAnswer::Deny => "deny".into(),
        RequestAnswer::DenyWithNote => "denyWithNote".into(),
        RequestAnswer::CancelTask => "cancelTask".into(),
        RequestAnswer::Reply => "reply".into(),
        RequestAnswer::Dismiss => "dismiss".into(),
        RequestAnswer::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn request_reply(reply: &RequestReply) -> String {
    match reply {
        RequestReply::ApproveOnce(a) => format!("approveOnce {}", a.approval_token.0),
        RequestReply::ApproveForSession(a) => format!("approveForSession {}", a.approval_token.0),
        RequestReply::Deny => "deny".into(),
        RequestReply::DenyWithNote(_) => "denyWithNote".into(),
        RequestReply::CancelTask => "cancelTask".into(),
        RequestReply::Reply(r) => format!("reply {}", r.approval_token.0),
        RequestReply::Dismiss => "dismiss".into(),
        RequestReply::Unknown(raw) => unknown(raw, "answer"),
    }
}

fn resolution(resolution: &Resolution) -> String {
    match resolution {
        Resolution::Client(by) => format!("client {}", answer(&by.answer)),
        Resolution::Engine(by) => format!("engine {}", answer(&by.answer)),
        Resolution::Expired => "expired".into(),
        Resolution::Withdrawn => "withdrawn".into(),
        Resolution::TaskCancelled => "taskCancelled".into(),
        Resolution::Unknown(raw) => unknown(raw, "by"),
    }
}

fn away(away: Option<&AwayNotice>) -> String {
    let Some(away) = away else {
        return "away -".into();
    };
    let mut words = vec!["away".to_string()];
    words.extend(away.counts.iter().map(|count| match &count.kind {
        AwayKind::Messages => "messages".into(),
        AwayKind::Requests => "requests".into(),
        AwayKind::TasksFinished => "tasksFinished".into(),
        AwayKind::Failures => "failures".into(),
        AwayKind::Unknown(value) => format!("?{}", value.as_str()),
    }));
    words.join(" ")
}

fn rejection(reason: &CommandRejection) -> String {
    match reason {
        CommandRejection::UnknownCommand => "unknownCommand".into(),
        CommandRejection::UnsupportedVersion => "unsupportedVersion".into(),
        CommandRejection::HelloFirst => "helloFirst".into(),
        CommandRejection::NotFound => "notFound".into(),
        CommandRejection::NotOffered => "notOffered".into(),
        CommandRejection::RequestEnded => "requestEnded".into(),
        CommandRejection::NotShown => "notShown".into(),
        CommandRejection::IdReused => "idReused".into(),
        CommandRejection::Invalid => "invalid".into(),
        CommandRejection::SpaceFull => "spaceFull".into(),
        CommandRejection::TooManyDevices => "tooManyDevices".into(),
        CommandRejection::NameTaken => "nameTaken".into(),
        CommandRejection::FolderRefused => "folderRefused".into(),
        CommandRejection::ComputerUnreachable => "computerUnreachable".into(),
        CommandRejection::ComputerFull => "computerFull".into(),
        CommandRejection::BotWorking => "botWorking".into(),
        CommandRejection::LoginMayNotPublish => "loginMayNotPublish".into(),
        CommandRejection::MadeInFile => "madeInFile".into(),
        CommandRejection::TooMany => "tooMany".into(),
        CommandRejection::WaitingFull => "waitingFull".into(),
        CommandRejection::NoticesFull => "noticesFull".into(),
        CommandRejection::SpaceNotEmpty => "spaceNotEmpty".into(),
        CommandRejection::OfferGone => "offerGone".into(),
        CommandRejection::UpdateOpen => "updateOpen".into(),
        CommandRejection::UpdateChanging => "updateChanging".into(),
        CommandRejection::NeedsComputer => "needsComputer".into(),
        CommandRejection::TaskNotFound => "taskNotFound".into(),
        CommandRejection::TaskEnded => "taskEnded".into(),
        CommandRejection::RoutineNotFound => "routineNotFound".into(),
        CommandRejection::RoutineChangedMeanwhile => "routineChangedMeanwhile".into(),
        CommandRejection::RoutineRunOpen => "routineRunOpen".into(),
        CommandRejection::TooManyRoutines => "tooManyRoutines".into(),
        CommandRejection::UnknownZone => "unknownZone".into(),
        CommandRejection::NoDays => "noDays".into(),
        CommandRejection::BotNotInChannel => "botNotInChannel".into(),
        CommandRejection::Busy => "busy".into(),
        CommandRejection::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn decision(decision: &Decision) -> String {
    match decision {
        Decision::Approve => "approve".into(),
        Decision::Deny => "deny".into(),
        Decision::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn reason(reason: &SuspendReason) -> String {
    match reason {
        SuspendReason::AwaitingAuthorization => "awaitingAuthorization".into(),
        SuspendReason::RateLimited => "rateLimited".into(),
        SuspendReason::ServerOffline => "serverOffline".into(),
        SuspendReason::BotPaused => "botPaused".into(),
        SuspendReason::StepsLeft => "stepsLeft".into(),
        SuspendReason::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn unknown(raw: &Map<String, Value>, tag: &str) -> String {
    format!(
        "?{}",
        raw.get(tag).and_then(Value::as_str).unwrap_or_default()
    )
}

/// Ids are distinct types: this does not compile. `client-contract-check` builds it with
/// `--cfg 'misuse="mixed_ids"'` and expects error E0308.
#[cfg(misuse = "mixed_ids")]
pub fn mixed_ids(channel: client_contract::ChannelId) -> client_contract::BotId {
    channel
}
