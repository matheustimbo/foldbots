//! Fixtures for routines: every state, notice, and reason, every way a run goes, the message one writes, the
//! two pages, and the commands with their refusals.

use super::bots::{
    empty_state, face, gota, longest, longest_id, longest_removed, longest_time, longest_value,
    rejected,
};
use super::screens::message;
use super::{Case, Fixture, command, event, list, raw, reply, text};
use client_contract::bounds::*;
use client_contract::*;
use serde_json::json;

/// 28 December 2026 is a Monday. Eight in the morning in São Paulo is 11:00 in UTC.
fn on(day: u32, hour: &str) -> Timestamp {
    Timestamp(format!("2026-12-{day:02}T{hour}:00Z"))
}

fn routine_id() -> RoutineId {
    RoutineId("routine_1".into())
}

fn plan() -> RoutinePlan {
    use Weekday::{Friday, Monday, Thursday, Tuesday, Wednesday};
    RoutinePlan {
        name: text("Resumo da manhã"),
        text: text("Resuma o que mudou no projeto desde ontem e diga o que está parado."),
        bot_id: BotId("bot_pipa".into()),
        channel_id: ChannelId("ch_pipa".into()),
        schedule: RoutineSchedule::Weekly(WeeklySchedule {
            days: list(vec![Monday, Tuesday, Wednesday, Thursday, Friday]),
            hour: 8,
            minute: 0,
            zone: ZoneName("America/Sao_Paulo".into()),
        }),
    }
}

fn with_days(days: Vec<Weekday>, hour: u8, minute: u8) -> RoutinePlan {
    RoutinePlan {
        schedule: RoutineSchedule::Weekly(WeeklySchedule {
            days: list(days),
            hour,
            minute,
            zone: ZoneName("Europe/Lisbon".into()),
        }),
        ..plan()
    }
}

/// Active, and never ran.
fn active() -> Routine {
    Routine {
        routine_id: routine_id(),
        revision: 1,
        plan: plan(),
        state: RoutineState::Active,
        next_at: Some(on(29, "11:00")),
        last_run: None,
        open_run: None,
        notices: list(vec![]),
    }
}

fn paused(why: PauseReason) -> Routine {
    Routine {
        state: RoutineState::Paused(RoutinePause { why }),
        next_at: None,
        ..active()
    }
}

fn notice(n: usize, device: &str, what: RoutineWriting) -> RoutineNotice {
    RoutineNotice {
        notice_id: RoutineNoticeId(format!("routine_notice_{n}")),
        client_id: ClientId(format!("client_{n}")),
        device_name: text(device),
        what,
        at: on(27, "12:12"),
    }
}

fn run(day: u32, progress: RunProgress) -> RoutineRun {
    RoutineRun {
        run_id: RoutineRunId(format!("run_{day}")),
        routine_id: routine_id(),
        bot_id: BotId("bot_pipa".into()),
        due_at: on(day, "11:00"),
        cause: RunCause::Schedule,
        progress,
    }
}

fn did_not_run(day: u32, why: RunObstacle) -> RoutineRun {
    run(day, RunProgress::DidNotRun(MissedRun { why }))
}

/// Begun on time, and at its work.
fn work(day: u32) -> RunWork {
    RunWork {
        task_id: TaskId(format!("task_{day}")),
        channel_id: ChannelId("ch_pipa".into()),
        message_id: MessageId(format!("m_{day}")),
        started_at: on(day, "11:00"),
        late_why: None,
        state: TaskState::Running,
        outcome: None,
        ended_at: None,
        worked_seconds: None,
        steps: None,
        result: None,
    }
}

fn awaits_owner(day: u32) -> RunWork {
    RunWork {
        state: TaskState::Suspended(Suspension {
            reason: SuspendReason::AwaitingAuthorization,
        }),
        ..work(day)
    }
}

fn ended(day: u32, outcome: TaskOutcome, result: Option<&str>) -> RunWork {
    RunWork {
        state: TaskState::Finished,
        outcome: Some(outcome),
        ended_at: Some(on(day, "14:00")),
        worked_seconds: Some(184),
        result: result.map(text),
        ..work(day)
    }
}

fn failed(day: u32, why: TaskFailure, result: Option<&str>) -> RoutineRun {
    let outcome = TaskOutcome::Failed(FailedTask {
        why,
        said_why: Some(result.is_some()),
    });
    run(
        day,
        RunProgress::Began(Box::new(ended(day, outcome, result))),
    )
}

fn done(day: u32) -> RoutineRun {
    let work = ended(day, TaskOutcome::Done, Some("Resumo na conversa"));
    run(day, RunProgress::Began(Box::new(work)))
}

/// The computer was off at eight.
fn late() -> RoutineRun {
    let work = RunWork {
        started_at: on(28, "13:32"),
        late_why: Some(RunObstacle::ComputerOff),
        ..ended(28, TaskOutcome::Done, None)
    };
    run(28, RunProgress::Began(Box::new(work)))
}

/// The owner asked for it at 10:40, and it is at its work.
fn asked() -> RoutineRun {
    RoutineRun {
        run_id: RoutineRunId("run_asked".into()),
        due_at: on(28, "13:40"),
        cause: RunCause::Owner,
        ..run(
            28,
            RunProgress::Began(Box::new(RunWork {
                started_at: on(28, "13:40"),
                ..work(28)
            })),
        )
    }
}

fn mark(late: Option<RunObstacle>) -> RoutineMark {
    RoutineMark {
        name: text("Resumo da manhã"),
        due_at: on(28, "11:00"),
        late_why: late,
    }
}

fn written(sent_at: &str, late: Option<RunObstacle>) -> Message {
    let author = Author::Routine(RoutineAuthor {
        routine_id: routine_id(),
    });
    Message {
        channel_id: ChannelId("ch_pipa".into()),
        sent_at: on(28, sent_at),
        routine: Some(mark(late)),
        ..message(
            "m_28",
            author,
            plan().text.as_str(),
            MessageState::Complete,
            None,
        )
    }
}

fn longest_plan(n: usize) -> RoutinePlan {
    RoutinePlan {
        name: longest(),
        text: longest(),
        bot_id: BotId(longest_id("bot", n)),
        channel_id: ChannelId(longest_id("ch", n)),
        schedule: RoutineSchedule::Weekly(WeeklySchedule {
            days: list(vec![Weekday::Unknown(longest_value()); WEEKDAYS_MAX]),
            hour: u8::MAX,
            minute: u8::MAX,
            zone: ZoneName("😀".repeat(ZONE_NAME_MAX)),
        }),
    }
}

/// Every field there, each at its bound.
fn longest_run(n: usize) -> RoutineRun {
    RoutineRun {
        run_id: RoutineRunId(longest_id("run", n)),
        routine_id: RoutineId(longest_id("routine", 0)),
        bot_id: BotId(longest_id("bot", n)),
        due_at: longest_time(),
        cause: RunCause::Unknown(longest_value()),
        progress: RunProgress::Began(Box::new(RunWork {
            task_id: TaskId(longest_id("task", n)),
            channel_id: ChannelId(longest_id("ch", n)),
            message_id: MessageId(longest_id("m", n)),
            started_at: longest_time(),
            late_why: Some(RunObstacle::Unknown(longest_value())),
            state: TaskState::Finished,
            outcome: Some(TaskOutcome::Failed(FailedTask {
                why: TaskFailure::Unknown(longest_value()),
                said_why: Some(false),
            })),
            ended_at: Some(longest_time()),
            worked_seconds: Some(u32::MAX),
            steps: Some(RunSteps {
                done: u32::MAX,
                total: u32::MAX,
            }),
            result: Some(longest()),
        })),
    }
}

fn longest_routine(n: usize) -> Routine {
    let notice = |k| RoutineNotice {
        notice_id: RoutineNoticeId(longest_id("notice", k)),
        client_id: ClientId(longest_id("client", k)),
        device_name: longest(),
        what: RoutineWriting::Unknown(longest_value()),
        at: longest_time(),
    };
    Routine {
        routine_id: RoutineId(longest_id("routine", n)),
        revision: u32::MAX,
        plan: longest_plan(n),
        state: RoutineState::Paused(RoutinePause {
            why: PauseReason::Unknown(longest_value()),
        }),
        next_at: Some(longest_time()),
        last_run: Some(longest_run(n)),
        open_run: Some(longest_run(n)),
        notices: list((0..ROUTINE_NOTICES_MAX).map(notice).collect()),
    }
}

pub fn all() -> Vec<Fixture> {
    [commands(), routines(), runs(), messages(), replies()]
        .into_iter()
        .flatten()
        .collect()
}

fn commands() -> Vec<Fixture> {
    use Case::{Absent, IntegerBounds, LengthBounds, UnknownUnionMember};
    let longest_routine = || RoutineId(longest_id("routine", 0));
    let read = |bot_id, before| Command::ReadRoutines(ReadRoutines { bot_id, before });
    let runs =
        |routine_id, before| Command::ReadRoutineRuns(ReadRoutineRuns { routine_id, before });
    let create = |plan| Command::CreateRoutine(CreateRoutine { plan });
    let change = |routine_id, revision, plan| {
        Command::ChangeRoutine(ChangeRoutine {
            routine_id,
            revision,
            plan,
        })
    };
    let pause = |routine_id| Command::PauseRoutine(PauseRoutine { routine_id });
    let resume = |routine_id| Command::ResumeRoutine(ResumeRoutine { routine_id });
    let run = |routine_id| Command::RunRoutine(RunRoutine { routine_id });
    let remove = |routine_id| Command::RemoveRoutine(RemoveRoutine { routine_id });
    let dismiss = |routine_id, notice_id| {
        Command::DismissRoutineNotice(DismissRoutineNotice {
            routine_id,
            notice_id,
        })
    };
    let later = RoutinePlan {
        schedule: RoutineSchedule::Unknown(raw(
            json!({ "kind": "x-unknown-schedule", "every": 3 }),
        )),
        ..plan()
    };
    vec![
        command("cmd_read_routines", &[Absent], read(None, None)),
        command(
            "cmd_read_routines_of_a_bot",
            &[],
            read(Some(BotId("bot_pipa".into())), Some(routine_id())),
        ),
        command(
            "cmd_read_routines_bounds",
            &[LengthBounds],
            read(Some(BotId(longest_id("bot", 0))), Some(longest_routine())),
        ),
        command("cmd_read_routine_runs", &[Absent], runs(routine_id(), None)),
        command(
            "cmd_read_routine_runs_older",
            &[],
            runs(routine_id(), Some(RoutineRunId("run_21".into()))),
        ),
        command(
            "cmd_read_routine_runs_bounds",
            &[LengthBounds],
            runs(longest_routine(), Some(RoutineRunId(longest_id("run", 0)))),
        ),
        command("cmd_create_routine", &[Case::NestedUnion], create(plan())),
        command(
            "cmd_create_routine_at_the_weekend",
            &[Case::Enum],
            create(with_days(vec![Weekday::Saturday, Weekday::Sunday], 18, 30)),
        ),
        command(
            "cmd_create_routine_bounds",
            &[LengthBounds, IntegerBounds],
            create(longest_plan(0)),
        ),
        command(
            "cmd_create_routine_bounds_lowest",
            &[IntegerBounds],
            create(with_days(vec![], 0, 0)),
        ),
        command(
            "cmd_create_routine_unknown_schedule",
            &[UnknownUnionMember],
            create(later),
        ),
        command(
            "cmd_change_routine",
            &[],
            change(routine_id(), 1, with_days(vec![Weekday::Monday], 9, 0)),
        ),
        command(
            "cmd_change_routine_bounds",
            &[LengthBounds, IntegerBounds],
            change(longest_routine(), u32::MAX, longest_plan(0)),
        ),
        command(
            "cmd_change_routine_bounds_lowest",
            &[IntegerBounds],
            change(routine_id(), 0, plan()),
        ),
        command("cmd_pause_routine", &[], pause(routine_id())),
        command(
            "cmd_pause_routine_bounds",
            &[LengthBounds],
            pause(longest_routine()),
        ),
        command("cmd_resume_routine", &[], resume(routine_id())),
        command(
            "cmd_resume_routine_bounds",
            &[LengthBounds],
            resume(longest_routine()),
        ),
        command("cmd_run_routine", &[], run(routine_id())),
        command(
            "cmd_run_routine_bounds",
            &[LengthBounds],
            run(longest_routine()),
        ),
        command("cmd_remove_routine", &[], remove(routine_id())),
        command(
            "cmd_remove_routine_bounds",
            &[LengthBounds],
            remove(longest_routine()),
        ),
        command(
            "cmd_dismiss_routine_notice",
            &[],
            dismiss(routine_id(), RoutineNoticeId("routine_notice_1".into())),
        ),
        command(
            "cmd_dismiss_routine_notice_bounds",
            &[LengthBounds],
            dismiss(longest_routine(), RoutineNoticeId(longest_id("notice", 0))),
        ),
    ]
}

fn routines() -> Vec<Fixture> {
    use Case::{Absent, Enum, IntegerBounds, LengthBounds, NestedUnion, UnknownUnionMember};
    let changed = |name, cases: &[Case], routine| {
        event(
            name,
            cases,
            180,
            Event::RoutineChanged(RoutineChanged {
                routine: Box::new(routine),
            }),
        )
    };
    let stopped = |name, why| changed(name, &[NestedUnion, Enum], paused(why));
    let three = Routine {
        last_run: Some(failed(
            28,
            TaskFailure::BotFailed,
            Some("catalogo.json não abriu."),
        )),
        ..paused(PauseReason::Failures)
    };
    let written = Routine {
        notices: list(vec![notice(1, "Notebook", RoutineWriting::Created)]),
        ..active()
    };
    let written_twice = Routine {
        revision: 3,
        notices: list(vec![
            notice(1, "Notebook", RoutineWriting::Created),
            notice(2, "Celular", RoutineWriting::Changed),
        ]),
        ..active()
    };
    let unknown = Routine {
        plan: RoutinePlan {
            schedule: RoutineSchedule::Unknown(raw(
                json!({ "kind": "x-unknown-schedule", "of": { "project": "p_1" } }),
            )),
            ..plan()
        },
        state: RoutineState::Unknown(raw(json!({ "state": "x-unknown-state" }))),
        next_at: None,
        ..active()
    };
    let unknown_values = Routine {
        plan: with_days(
            vec![Weekday::Monday, Weekday::Unknown(text("x-unknown-day"))],
            8,
            0,
        ),
        notices: list(vec![notice(
            1,
            "Notebook",
            RoutineWriting::Unknown(text("x-unknown-writing")),
        )]),
        ..paused(PauseReason::Unknown(text("x-unknown-why")))
    };
    let removed = |name, cases: &[Case], routine_id| {
        event(
            name,
            cases,
            181,
            Event::RoutineRemoved(RoutineRemoved { routine_id }),
        )
    };
    vec![
        changed("evt_routine_changed", &[Absent, NestedUnion], active()),
        changed(
            "evt_routine_changed_with_last_run",
            &[NestedUnion],
            Routine {
                last_run: Some(late()),
                ..active()
            },
        ),
        changed(
            "evt_routine_changed_with_open_run",
            &[NestedUnion],
            Routine {
                last_run: Some(did_not_run(28, RunObstacle::LastRunAwaitsOwner)),
                open_run: Some(run(27, RunProgress::Began(Box::new(awaits_owner(27))))),
                ..active()
            },
        ),
        changed(
            "evt_routine_changed_unknown_schedule_without_next_time",
            &[Absent, Case::UnknownUnionMember],
            Routine {
                state: RoutineState::Active,
                ..unknown.clone()
            },
        ),
        stopped("evt_routine_changed_paused_by_owner", PauseReason::Owner),
        changed(
            "evt_routine_changed_paused_by_failures",
            &[NestedUnion, Enum],
            three,
        ),
        stopped(
            "evt_routine_changed_bot_left_channel",
            PauseReason::BotLeftChannel,
        ),
        stopped(
            "evt_routine_changed_channel_removed",
            PauseReason::ChannelRemoved,
        ),
        changed("evt_routine_changed_with_notice", &[Enum], written),
        changed(
            "evt_routine_changed_with_two_notices",
            &[Enum],
            written_twice,
        ),
        changed(
            "evt_routine_changed_unknown",
            &[UnknownUnionMember],
            unknown,
        ),
        changed(
            "evt_routine_changed_unknown_values",
            &[Case::UnknownEnumValue],
            unknown_values,
        ),
        changed(
            "evt_routine_changed_bounds",
            &[LengthBounds, IntegerBounds],
            longest_routine(0),
        ),
        changed(
            "evt_routine_changed_bounds_lowest",
            &[IntegerBounds],
            Routine {
                revision: 0,
                plan: with_days(vec![Weekday::Sunday], 0, 0),
                ..active()
            },
        ),
        removed("evt_routine_removed", &[], routine_id()),
        removed(
            "evt_routine_removed_bounds",
            &[LengthBounds],
            RoutineId(longest_id("routine", 0)),
        ),
    ]
}

fn runs() -> Vec<Fixture> {
    use Case::{Absent, Enum, IntegerBounds, LengthBounds, NestedUnion, UnknownEnumValue};
    use RunObstacle::*;
    let changed = |name, cases: &[Case], run| {
        event(
            name,
            cases,
            190,
            Event::RoutineRunChanged(RoutineRunChanged { run: Box::new(run) }),
        )
    };
    let began = |work| run(28, RunProgress::Began(Box::new(work)));
    let missed = |name, why| changed(name, &[NestedUnion, Enum], did_not_run(25, why));
    let steps = |done| Some(RunSteps { done, total: 4 });
    let steps_left = RunWork {
        steps: steps(3),
        ..ended(28, TaskOutcome::Done, None)
    };
    vec![
        changed(
            "evt_run_changed_waiting",
            &[NestedUnion],
            run(28, RunProgress::Waiting),
        ),
        changed(
            "evt_run_changed_running",
            &[Absent, NestedUnion],
            began(work(28)),
        ),
        changed(
            "evt_run_changed_running_with_steps",
            &[NestedUnion],
            began(RunWork {
                steps: steps(1),
                ..work(28)
            }),
        ),
        changed(
            "evt_run_changed_awaits_answer",
            &[NestedUnion],
            began(awaits_owner(28)),
        ),
        changed("evt_run_changed_asked_by_owner", &[Enum], asked()),
        changed("evt_run_changed_done", &[NestedUnion], done(28)),
        changed("evt_run_changed_done_late", &[Enum], late()),
        changed(
            "evt_run_changed_done_with_a_step_left",
            &[NestedUnion],
            began(steps_left),
        ),
        changed(
            "evt_run_changed_failed",
            &[NestedUnion],
            failed(28, TaskFailure::BotFailed, Some("catalogo.json não abriu.")),
        ),
        changed(
            "evt_run_changed_failed_took_too_long",
            &[Enum],
            failed(28, TaskFailure::TookTooLong, None),
        ),
        changed(
            "evt_run_changed_cancelled",
            &[NestedUnion],
            began(ended(28, TaskOutcome::Cancelled, None)),
        ),
        missed("evt_run_did_not_run_computer_off", ComputerOff),
        missed("evt_run_did_not_run_bot_paused", BotPaused),
        missed("evt_run_did_not_run_bot_busy", BotBusy),
        missed(
            "evt_run_did_not_run_last_run_awaits_owner",
            LastRunAwaitsOwner,
        ),
        missed("evt_run_did_not_run_last_run_open", LastRunOpen),
        missed("evt_run_did_not_run_others_running", OthersRunning),
        missed("evt_run_did_not_run_usage_limit", UsageLimit),
        missed("evt_run_did_not_run_space_full", SpaceFull),
        missed("evt_run_did_not_run_routine_paused", RoutinePaused),
        missed("evt_run_did_not_run_bot_left_channel", BotLeftChannel),
        missed("evt_run_did_not_run_channel_removed", ChannelRemoved),
        missed("evt_run_did_not_run_plan_changed", PlanChanged),
        changed(
            "evt_run_did_not_run_unknown_why",
            &[UnknownEnumValue],
            did_not_run(25, Unknown(text("x-unknown-why"))),
        ),
        changed(
            "evt_run_changed_unknown_values",
            &[UnknownEnumValue],
            RoutineRun {
                cause: RunCause::Unknown(text("x-unknown-cause")),
                ..began(RunWork {
                    started_at: on(28, "11:20"),
                    late_why: Some(Unknown(text("x-unknown-late"))),
                    ..work(28)
                })
            },
        ),
        changed(
            "evt_run_changed_unknown",
            &[Case::UnknownUnionMember],
            run(
                28,
                RunProgress::Unknown(raw(json!({ "kind": "x-unknown-progress", "part": 2 }))),
            ),
        ),
        changed(
            "evt_run_changed_bounds",
            &[LengthBounds, IntegerBounds],
            longest_run(0),
        ),
        changed(
            "evt_run_changed_bounds_lowest",
            &[IntegerBounds],
            began(RunWork {
                worked_seconds: Some(0),
                steps: Some(RunSteps { done: 0, total: 0 }),
                ..ended(28, TaskOutcome::Done, None)
            }),
        ),
    ]
}

/// What a run writes in the conversation, and the task it begins there.
fn messages() -> Vec<Fixture> {
    use Case::{Enum, LengthBounds, NestedUnion};
    let created = |name, cases: &[Case], message| {
        event(
            name,
            cases,
            191,
            Event::MessageCreated(MessageCreated { message }),
        )
    };
    let longest_message = Message {
        author: Author::Routine(RoutineAuthor {
            routine_id: RoutineId(longest_id("routine", 0)),
        }),
        routine: Some(RoutineMark {
            name: longest(),
            due_at: longest_time(),
            late_why: Some(RunObstacle::Unknown(longest_value())),
        }),
        ..written("11:00", None)
    };
    let task = Task {
        task_id: TaskId("task_28".into()),
        bot_id: BotId("bot_pipa".into()),
        channel_id: ChannelId("ch_pipa".into()),
        message_id: MessageId("m_28".into()),
        origin: TaskOrigin::Routine(RoutineOrigin {
            routine_id: routine_id(),
            run_id: RoutineRunId("run_28".into()),
        }),
        title: text("Resumo da manhã"),
        state: TaskState::Running,
        steps: list(vec![]),
        attempt: 1,
        created_at: on(28, "11:00"),
        since: on(28, "11:00"),
        resumed_at: None,
        outcome: None,
    };
    let step = |words: &str, done_at| TaskStep {
        text: text(words),
        done_at,
    };
    let left = Task {
        state: TaskState::Finished,
        steps: list(vec![
            step("Ler o que mudou", Some(on(28, "11:01"))),
            step("Dizer o que está parado", None),
        ]),
        since: on(28, "11:03"),
        outcome: Some(TaskOutcome::Done),
        ..task.clone()
    };
    let of_task = |name, task| {
        event(
            name,
            &[NestedUnion],
            192,
            Event::TaskChanged(TaskChanged {
                task: Box::new(task),
            }),
        )
    };
    vec![
        created(
            "evt_message_created_by_routine",
            &[NestedUnion],
            written("11:00", None),
        ),
        created(
            "evt_message_created_by_routine_late",
            &[Enum],
            written("13:32", Some(RunObstacle::ComputerOff)),
        ),
        created(
            "evt_message_created_by_routine_bounds",
            &[LengthBounds],
            longest_message,
        ),
        of_task("evt_task_changed_of_a_routine", task),
        of_task("evt_task_changed_of_a_routine_done_with_a_step_left", left),
    ]
}

fn replies() -> Vec<Fixture> {
    use Case::LengthBounds;
    use CommandRejection::*;
    let zone = || ZoneName("America/Sao_Paulo".into());
    let page = |routines, has_older, removed_bots| {
        Reply::RoutinesRead(RoutinesRead {
            position: Uint64(200),
            routines: list(routines),
            has_older,
            zone: zone(),
            removed_bots,
        })
    };
    let history = |runs, has_older, removed_bots| {
        Reply::RoutineRunsRead(RoutineRunsRead {
            position: Uint64(200),
            routine_id: routine_id(),
            runs: list(runs),
            has_older,
            removed_bots,
        })
    };
    let of_removed = |run| RoutineRun {
        bot_id: gota().bot_id,
        ..run
    };
    let removed = || Some(list(vec![face(&gota())]));
    let faces = || {
        let faces = (0..PAGE_REMOVED_BOTS_MAX).map(|n| face(&longest_removed(n)));
        Some(list(faces.collect()))
    };
    let other = Routine {
        routine_id: RoutineId("routine_2".into()),
        ..paused(PauseReason::Owner)
    };
    let created = |name, cases: &[Case], to, routine_id| {
        reply(
            name,
            cases,
            to,
            Reply::RoutineCreated(RoutineCreated { routine_id }),
        )
    };
    vec![
        reply(
            "rpl_state_read_routines",
            &[Case::Enum],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                abilities: Some(list(vec![Ability::Tasks, Ability::Routines])),
                ..empty_state()
            }),
        ),
        reply(
            "rpl_routines_read",
            &[],
            "cmd_read_routines",
            page(vec![active(), other], false, None),
        ),
        reply(
            "rpl_routines_read_empty",
            &[],
            "cmd_read_routines",
            page(vec![], false, None),
        ),
        reply(
            "rpl_routines_read_removed_bot",
            &[],
            "cmd_read_routines",
            page(
                vec![Routine {
                    revision: 2,
                    last_run: Some(of_removed(done(28))),
                    ..active()
                }],
                true,
                removed(),
            ),
        ),
        reply(
            "rpl_routines_read_bounds",
            &[LengthBounds],
            "cmd_read_routines_bounds",
            Reply::RoutinesRead(RoutinesRead {
                position: Uint64(u64::MAX),
                routines: list((0..ROUTINES_PAGE_MAX).map(longest_routine).collect()),
                has_older: true,
                zone: ZoneName("😀".repeat(ZONE_NAME_MAX)),
                removed_bots: faces(),
            }),
        ),
        reply(
            "rpl_routine_runs_read",
            &[Case::NestedUnion],
            "cmd_read_routine_runs",
            history(
                vec![
                    done(21),
                    did_not_run(22, RunObstacle::ComputerOff),
                    did_not_run(23, RunObstacle::ComputerOff),
                    late(),
                    asked(),
                ],
                true,
                None,
            ),
        ),
        reply(
            "rpl_routine_runs_read_empty",
            &[],
            "cmd_read_routine_runs",
            history(vec![], false, None),
        ),
        reply(
            "rpl_routine_runs_read_removed_bot",
            &[],
            "cmd_read_routine_runs_older",
            history(vec![of_removed(done(14)), done(15)], false, removed()),
        ),
        reply(
            "rpl_routine_runs_read_bounds",
            &[LengthBounds],
            "cmd_read_routine_runs_bounds",
            Reply::RoutineRunsRead(RoutineRunsRead {
                position: Uint64(u64::MAX),
                routine_id: RoutineId(longest_id("routine", 0)),
                runs: list((0..ROUTINE_RUNS_PAGE_MAX).map(longest_run).collect()),
                has_older: true,
                removed_bots: faces(),
            }),
        ),
        created(
            "rpl_routine_created",
            &[],
            "cmd_create_routine",
            routine_id(),
        ),
        created(
            "rpl_routine_created_bounds",
            &[LengthBounds],
            "cmd_create_routine_bounds",
            RoutineId(longest_id("routine", 0)),
        ),
        rejected(
            "rpl_rejected_routine_not_found",
            "cmd_run_routine",
            RoutineNotFound,
        ),
        rejected(
            "rpl_rejected_routine_changed_meanwhile",
            "cmd_change_routine",
            RoutineChangedMeanwhile,
        ),
        rejected(
            "rpl_rejected_routine_run_open",
            "cmd_run_routine",
            RoutineRunOpen,
        ),
        rejected(
            "rpl_rejected_too_many_routines",
            "cmd_create_routine",
            TooManyRoutines,
        ),
        rejected(
            "rpl_rejected_unknown_zone",
            "cmd_create_routine",
            UnknownZone,
        ),
        rejected("rpl_rejected_no_days", "cmd_create_routine", NoDays),
        rejected(
            "rpl_rejected_bot_not_in_channel",
            "cmd_create_routine",
            BotNotInChannel,
        ),
    ]
}
