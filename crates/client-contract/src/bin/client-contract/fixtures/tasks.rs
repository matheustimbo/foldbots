//! Fixtures for tasks: every state, reason, and end, the two pages, and the commands with their refusals.

use super::bots::{
    empty_state, face, gota, longest, longest_id, longest_removed, longest_time, rejected,
};
use super::{Case, Fixture, command, event, list, raw, reply, text};
use client_contract::bounds::{PAGE_REMOVED_BOTS_MAX, TASK_STEPS_MAX, TASKS_PAGE_MAX};
use client_contract::*;
use serde_json::json;

fn time(hour: &str) -> Timestamp {
    Timestamp(format!("2026-12-28T{hour}:00Z"))
}

fn step(words: &str, done: Option<&str>) -> TaskStep {
    TaskStep {
        text: text(words),
        done_at: done.map(time),
    }
}

/// At its third step of four.
fn running() -> Task {
    Task {
        task_id: TaskId("task_1".into()),
        bot_id: BotId("bot_pipa".into()),
        channel_id: ChannelId("ch_pipa".into()),
        message_id: MessageId("m_40".into()),
        origin: TaskOrigin::Message,
        title: text("Links dos documentos"),
        state: TaskState::Running,
        steps: list(vec![
            step("Ler os documentos", Some("10:02")),
            step("Testar os links", Some("10:09")),
            step("Trocar os quebrados", None),
            step("Conferir de novo", None),
        ]),
        attempt: 1,
        created_at: time("10:00"),
        since: time("10:01"),
        resumed_at: None,
        outcome: None,
    }
}

fn suspended(reason: SuspendReason) -> Task {
    Task {
        state: TaskState::Suspended(Suspension { reason }),
        since: time("10:12"),
        ..running()
    }
}

fn ended(outcome: TaskOutcome) -> Task {
    Task {
        state: TaskState::Finished,
        since: time("10:30"),
        outcome: Some(outcome),
        ..running()
    }
}

/// The bot went on after a cut, and did every step.
fn done() -> Task {
    Task {
        steps: list(vec![
            step("Ler os documentos", Some("10:02")),
            step("Testar os links", Some("10:09")),
            step("Trocar os quebrados", Some("10:24")),
            step("Conferir de novo", Some("10:29")),
        ]),
        attempt: 2,
        resumed_at: Some(time("10:17")),
        ..ended(TaskOutcome::Done)
    }
}

fn failed(why: TaskFailure, said_why: Option<bool>) -> Task {
    Task {
        attempt: 3,
        resumed_at: Some(time("10:22")),
        ..ended(TaskOutcome::Failed(FailedTask { why, said_why }))
    }
}

fn unknown() -> Task {
    Task {
        origin: TaskOrigin::Unknown(raw(
            json!({ "kind": "x-unknown-origin", "routineId": "r_1" }),
        )),
        state: TaskState::Unknown(raw(json!({ "state": "x-unknown-state" }))),
        ..running()
    }
}

/// Every field there, each at its bound.
fn longest_task(n: usize) -> Task {
    Task {
        task_id: TaskId(longest_id("task", n)),
        bot_id: BotId(longest_id("bot", n)),
        channel_id: ChannelId(longest_id("ch", n)),
        message_id: MessageId(longest_id("m", n)),
        origin: TaskOrigin::Message,
        title: longest(),
        state: TaskState::Finished,
        steps: list(vec![
            TaskStep {
                text: longest(),
                done_at: Some(longest_time()),
            };
            TASK_STEPS_MAX
        ]),
        attempt: u32::MAX,
        created_at: longest_time(),
        since: longest_time(),
        resumed_at: Some(longest_time()),
        outcome: Some(TaskOutcome::Failed(FailedTask {
            why: TaskFailure::Interrupted,
            said_why: Some(false),
        })),
    }
}

pub fn all() -> Vec<Fixture> {
    [commands(), events(), replies()]
        .into_iter()
        .flatten()
        .collect()
}

fn commands() -> Vec<Fixture> {
    let id = || TaskId("task_1".into());
    let longest_task = || TaskId(longest_id("task", 0));
    let read = |bot_id, ended, before| {
        Command::ReadTasks(ReadTasks {
            bot_id,
            ended,
            before,
        })
    };
    let one = |task_id| Command::ReadTask(ReadTask { task_id });
    let cancel = |task_id| Command::CancelTask(CancelTask { task_id });
    vec![
        command("cmd_read_tasks", &[Case::Absent], read(None, false, None)),
        command(
            "cmd_read_tasks_ended_of_a_bot",
            &[],
            read(Some(BotId("bot_pipa".into())), true, Some(id())),
        ),
        command(
            "cmd_read_tasks_bounds",
            &[Case::LengthBounds],
            read(
                Some(BotId(longest_id("bot", 0))),
                true,
                Some(longest_task()),
            ),
        ),
        command("cmd_read_task", &[], one(id())),
        command(
            "cmd_read_task_bounds",
            &[Case::LengthBounds],
            one(longest_task()),
        ),
        command("cmd_cancel_task", &[], cancel(id())),
        command(
            "cmd_cancel_task_bounds",
            &[Case::LengthBounds],
            cancel(longest_task()),
        ),
    ]
}

fn events() -> Vec<Fixture> {
    let changed = |name, cases: &[Case], task| {
        event(
            name,
            cases,
            170,
            Event::TaskChanged(TaskChanged {
                task: Box::new(task),
            }),
        )
    };
    let stopped = |name, reason| changed(name, &[Case::NestedUnion, Case::Enum], suspended(reason));
    let waiting = Task {
        state: TaskState::Waiting,
        since: time("10:17"),
        attempt: 2,
        resumed_at: Some(time("10:17")),
        ..running()
    };
    let without_steps = Task {
        steps: list(vec![]),
        ..running()
    };
    let unknown_end = ended(TaskOutcome::Unknown(raw(
        json!({ "how": "x-unknown-end", "note": "later" }),
    )));
    vec![
        changed("evt_task_changed_running", &[Case::Absent], running()),
        changed(
            "evt_task_changed_without_steps",
            &[Case::Absent],
            without_steps,
        ),
        changed("evt_task_changed_new_try", &[Case::NestedUnion], waiting),
        stopped(
            "evt_task_changed_awaits_answer",
            SuspendReason::AwaitingAuthorization,
        ),
        stopped("evt_task_changed_rate_limited", SuspendReason::RateLimited),
        stopped(
            "evt_task_changed_server_offline",
            SuspendReason::ServerOffline,
        ),
        stopped("evt_task_changed_bot_paused", SuspendReason::BotPaused),
        stopped("evt_task_changed_steps_left", SuspendReason::StepsLeft),
        changed(
            "evt_task_changed_unknown_reason",
            &[Case::UnknownEnumValue],
            suspended(SuspendReason::Unknown(text("x-unknown-reason"))),
        ),
        changed("evt_task_changed_done", &[Case::NestedUnion], done()),
        changed(
            "evt_task_changed_done_with_a_step_left_of_an_unknown_origin",
            &[Case::UnknownUnionMember],
            Task {
                origin: unknown().origin,
                ..ended(TaskOutcome::Done)
            },
        ),
        changed(
            "evt_task_changed_failed",
            &[Case::NestedUnion, Case::Enum],
            failed(TaskFailure::BotFailed, Some(true)),
        ),
        changed(
            "evt_task_changed_failed_interrupted",
            &[Case::NestedUnion, Case::Enum],
            failed(TaskFailure::Interrupted, Some(false)),
        ),
        changed(
            "evt_task_changed_failed_unknown_why",
            &[Case::UnknownEnumValue],
            failed(TaskFailure::Unknown(text("x-unknown-why")), None),
        ),
        changed(
            "evt_task_changed_cancelled",
            &[Case::NestedUnion],
            ended(TaskOutcome::Cancelled),
        ),
        changed(
            "evt_task_changed_unknown",
            &[Case::UnknownUnionMember],
            unknown(),
        ),
        changed(
            "evt_task_changed_unknown_end",
            &[Case::UnknownUnionMember],
            unknown_end,
        ),
        changed(
            "evt_task_changed_bounds",
            &[Case::LengthBounds, Case::IntegerBounds],
            longest_task(0),
        ),
        changed(
            "evt_task_changed_bounds_lowest",
            &[Case::IntegerBounds],
            Task {
                attempt: 0,
                ..running()
            },
        ),
    ]
}

fn replies() -> Vec<Fixture> {
    use CommandRejection::{TaskEnded, TaskNotFound};
    let page = |tasks, has_older| {
        Reply::TasksRead(TasksRead {
            position: Uint64(170),
            tasks: list(tasks),
            has_older,
            removed_bots: None,
        })
    };
    let of_removed = |task| Task {
        bot_id: gota().bot_id,
        ..task
    };
    let other = Task {
        task_id: TaskId("task_2".into()),
        bot_id: BotId("bot_nilo".into()),
        channel_id: ChannelId("ch_nilo".into()),
        message_id: MessageId("m_44".into()),
        ..suspended(SuspendReason::StepsLeft)
    };
    vec![
        reply(
            "rpl_state_read_tasks",
            &[Case::Enum],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                abilities: Some(list(vec![Ability::Tasks])),
                ..empty_state()
            }),
        ),
        reply(
            "rpl_tasks_read",
            &[Case::NestedUnion],
            "cmd_read_tasks",
            page(vec![running(), other], false),
        ),
        reply(
            "rpl_tasks_read_ended",
            &[],
            "cmd_read_tasks_ended_of_a_bot",
            page(vec![failed(TaskFailure::BotFailed, None), done()], true),
        ),
        reply(
            "rpl_tasks_read_empty",
            &[],
            "cmd_read_tasks",
            page(vec![], false),
        ),
        reply(
            "rpl_tasks_read_bounds",
            &[Case::LengthBounds],
            "cmd_read_tasks_bounds",
            Reply::TasksRead(TasksRead {
                position: Uint64(u64::MAX),
                tasks: list((0..TASKS_PAGE_MAX).map(longest_task).collect()),
                has_older: true,
                removed_bots: Some(list(
                    (0..PAGE_REMOVED_BOTS_MAX)
                        .map(|n| face(&longest_removed(n)))
                        .collect(),
                )),
            }),
        ),
        reply(
            "rpl_tasks_read_removed_bot",
            &[],
            "cmd_read_tasks",
            Reply::TasksRead(TasksRead {
                position: Uint64(170),
                tasks: list(vec![of_removed(ended(TaskOutcome::Cancelled)), done()]),
                has_older: false,
                removed_bots: Some(list(vec![face(&gota())])),
            }),
        ),
        reply(
            "rpl_task_read_removed_bot",
            &[],
            "cmd_read_task",
            Reply::TaskRead(TaskRead {
                position: Uint64(170),
                task: of_removed(ended(TaskOutcome::Cancelled)),
                request: text("Arrume os links quebrados dos documentos."),
                removed_bots: Some(list(vec![face(&gota())])),
            }),
        ),
        reply(
            "rpl_task_read",
            &[],
            "cmd_read_task",
            Reply::TaskRead(TaskRead {
                position: Uint64(170),
                task: running(),
                request: text("Arrume os links quebrados dos documentos."),
                removed_bots: None,
            }),
        ),
        reply(
            "rpl_task_read_bounds",
            &[Case::LengthBounds],
            "cmd_read_task_bounds",
            Reply::TaskRead(TaskRead {
                position: Uint64(u64::MAX),
                task: longest_task(0),
                request: longest(),
                removed_bots: Some(list(vec![face(&longest_removed(0))])),
            }),
        ),
        rejected("rpl_rejected_task_not_found", "cmd_read_task", TaskNotFound),
        rejected("rpl_rejected_task_ended", "cmd_cancel_task", TaskEnded),
    ]
}
