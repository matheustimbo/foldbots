//! Routines on the wire: an older reader takes everything version 8 adds, a page of them fits, and what is
//! recorded agrees with itself.

use client_contract::bounds::*;
use client_contract::*;
use serde_json::{Value, json};
use std::path::Path;

const AT: &str = "2026-12-28T10:00:00.123456789Z";

fn event(event: &Value) -> Result<Event, FrameError> {
    let frame = json!({ "seq": u64::MAX.to_string(), "at": AT, "event": event });
    EventEnvelope::from_text(&frame.to_string()).map(|e| e.event)
}

fn reply(reply: &Value) -> Result<Reply, FrameError> {
    let frame = json!({ "commandId": "cmd_1", "at": AT, "reply": reply });
    ReplyEnvelope::from_text(&frame.to_string()).map(|r| r.reply)
}

fn command(command: &Value) -> Result<Command, FrameError> {
    let frame = json!({ "commandId": "cmd_1", "command": command });
    CommandEnvelope::from_text(&frame.to_string()).map(|c| c.command)
}

fn id() -> String {
    "i".repeat(ID_MAX)
}

fn value() -> String {
    "v".repeat(UNKNOWN_VALUE_MAX)
}

/// A member of a union that weighs as much as a later version may give it: itself, its tag, and one text.
fn heaviest(tag: &str, bound: UnknownBound) -> Value {
    let name = "x-unknown-kind";
    let left = bound.weight - 3 - tag.len() - name.len() - 1;
    json!({ tag: name, "x": "x".repeat(left) })
}

fn plan() -> Value {
    json!({
        "name": "n".repeat(ROUTINE_NAME_MAX), "text": "t".repeat(ROUTINE_TEXT_MAX),
        "botId": id(), "channelId": id(),
        "schedule": heaviest("kind", UNKNOWN_ROUTINE_SCHEDULE),
    })
}

/// Every field there, each at its bound.
fn run() -> Value {
    json!({
        "runId": id(), "routineId": id(), "botId": id(), "dueAt": AT, "cause": value(),
        "progress": {
            "kind": "began", "taskId": id(), "channelId": id(), "messageId": id(), "startedAt": AT,
            "lateWhy": value(), "state": heaviest("state", UNKNOWN_TASK_STATE),
            "outcome": heaviest("how", UNKNOWN_TASK_OUTCOME), "endedAt": AT,
            "workedSeconds": u32::MAX, "steps": { "done": u32::MAX, "total": u32::MAX },
            "result": "r".repeat(RUN_RESULT_MAX),
        },
    })
}

fn routine() -> Value {
    let notice = json!({
        "noticeId": id(), "clientId": id(), "deviceName": "d".repeat(DEVICE_NAME_MAX),
        "what": value(), "at": AT,
    });
    json!({
        "routineId": id(), "revision": u32::MAX, "plan": plan(),
        "state": heaviest("state", UNKNOWN_ROUTINE_STATE), "nextAt": AT, "lastRun": run(),
        "notices": vec![notice; ROUTINE_NOTICES_MAX],
    })
}

/// The same member under a kind that this build does not know, which is what it is to an older reader.
fn as_unknown(member: &Value) -> Value {
    let mut member = member.clone();
    let length = member["type"].as_str().expect("a type").len();
    member["type"] = json!(format!("{:-<length$}", "x-un"));
    member
}

/// A client of version 7 refuses a frame whose unknown member passes its weight, and its connection
/// would close.
#[test]
fn a_client_of_version_seven_reads_every_new_event_at_its_largest() {
    for new in [
        json!({ "type": "routineChanged", "routine": routine() }),
        json!({ "type": "routineRemoved", "routineId": id() }),
        json!({ "type": "routineRunChanged", "run": run() }),
    ] {
        let known = event(&new).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(!matches!(known, Event::Unknown(_)), "{}", new["type"]);
        let older = event(&as_unknown(&new)).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(matches!(older, Event::Unknown(_)), "{}", new["type"]);
    }
}

/// To a client of version 7 the author is one it cannot name, the message is whole, and what the message
/// says of the routine is a field it does not read.
#[test]
fn a_client_of_version_seven_shows_the_message_of_a_routine() {
    let author = json!({ "kind": "x-unkno", "routineId": id() });
    let created = |author: &Value| {
        json!({ "type": "messageCreated", "message": {
            "messageId": "m_1", "channelId": "ch_1", "author": author, "sentAt": AT,
            "text": "Say what changed.", "attachments": [], "state": "complete",
            "routine": { "name": "n".repeat(ROUTINE_NAME_MAX), "dueAt": AT, "lateWhy": value() },
        }})
    };
    let Ok(Event::MessageCreated(older)) = event(&created(&author)) else {
        panic!("not a message");
    };
    assert!(matches!(older.message.author, Author::Unknown(_)));
    assert_eq!(older.message.text.as_str(), "Say what changed.");
    let named = json!({ "kind": "routine", "routineId": id() });
    let Ok(Event::MessageCreated(newer)) = event(&created(&named)) else {
        panic!("not a message");
    };
    assert!(matches!(newer.message.author, Author::Routine(_)));
}

/// `taskChanged` is a kind that version 7 has, so what is new in it must fit where it stands.
#[test]
fn a_client_of_version_seven_reads_the_origin_of_a_routines_task() {
    let origin = |kind: &str| json!({ "kind": kind, "routineId": id(), "runId": id() });
    let older: TaskOrigin = serde_json::from_value(origin("x-unkno")).expect("an origin it keeps");
    assert!(matches!(older, TaskOrigin::Unknown(_)));
    let newer: TaskOrigin = serde_json::from_value(origin("routine")).expect("an origin");
    assert!(matches!(newer, TaskOrigin::Routine(_)));
}

/// As many removed bots as a page names, each field at its bound.
fn faces() -> Value {
    let face = json!({
        "botId": id(), "name": "n".repeat(BOT_NAME_MAX), "job": "j".repeat(BOT_JOB_MAX),
        "look": { "shape": value(), "color": value(), "eyes": value(), "mouth": value(),
            "cheek": value(), "temperament": value() },
    });
    json!(vec![face; PAGE_REMOVED_BOTS_MAX])
}

#[test]
fn a_full_page_weighs_what_a_reader_keeps() {
    let routines = json!({
        "type": "routinesRead", "position": u64::MAX.to_string(), "zone": "z".repeat(ZONE_NAME_MAX),
        "routines": vec![routine(); ROUTINES_PAGE_MAX], "hasOlder": true,
        "removedBots": faces(),
    });
    assert!(matches!(reply(&routines), Ok(Reply::RoutinesRead(_))));
    reply(&as_unknown(&routines)).expect("a page an older reader would keep");
    let runs = json!({
        "type": "routineRunsRead", "position": u64::MAX.to_string(), "routineId": id(),
        "runs": vec![run(); ROUTINE_RUNS_PAGE_MAX], "hasOlder": true,
        "removedBots": faces(),
    });
    assert!(matches!(reply(&runs), Ok(Reply::RoutineRunsRead(_))));
    reply(&as_unknown(&runs)).expect("a page an older reader would keep");
}

/// The service is the older reader here: it answers `unknownCommand`, and does not close.
#[test]
fn an_older_service_keeps_every_new_command() {
    for new in [
        json!({ "type": "readRoutines", "botId": id(), "before": id() }),
        json!({ "type": "readRoutineRuns", "routineId": id(), "before": id() }),
        json!({ "type": "createRoutine", "plan": plan() }),
        json!({ "type": "changeRoutine", "routineId": id(), "revision": u32::MAX, "plan": plan() }),
        json!({ "type": "pauseRoutine", "routineId": id() }),
        json!({ "type": "resumeRoutine", "routineId": id() }),
        json!({ "type": "runRoutine", "routineId": id() }),
        json!({ "type": "removeRoutine", "routineId": id() }),
        json!({ "type": "dismissRoutineNotice", "routineId": id(), "noticeId": id() }),
    ] {
        let known = command(&new).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(!matches!(known, Command::Unknown(_)), "{}", new["type"]);
        let older = command(&as_unknown(&new)).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(matches!(older, Command::Unknown(_)), "{}", new["type"]);
    }
}

/// What a later version may bring, a client of this one keeps and draws as something it cannot name.
#[test]
fn a_routine_of_a_later_version_is_read_with_what_it_does_not_name_unknown() {
    let mut later = routine();
    later["x-unknown-field"] = json!({ "a": [1, 2] });
    let Ok(Event::RoutineChanged(changed)) =
        event(&json!({ "type": "routineChanged", "routine": later }))
    else {
        panic!("not a routine");
    };
    let routine = changed.routine;
    assert!(matches!(routine.plan.schedule, RoutineSchedule::Unknown(_)));
    assert!(matches!(routine.state, RoutineState::Unknown(_)));
    let mut later = run();
    later["progress"] = heaviest("kind", UNKNOWN_RUN_PROGRESS);
    let Ok(Event::RoutineRunChanged(changed)) =
        event(&json!({ "type": "routineRunChanged", "run": later }))
    else {
        panic!("not a run");
    };
    assert!(matches!(changed.run.progress, RunProgress::Unknown(_)));
}

/// Every object in the frames recorded for version 8 that has the field, with the file it is in.
fn recorded<T: serde::de::DeserializeOwned>(field: &str) -> Vec<(String, T)> {
    fn collect<T: serde::de::DeserializeOwned>(value: &Value, field: &str, found: &mut Vec<T>) {
        match value {
            Value::Object(fields) => {
                if fields.contains_key(field) {
                    found.push(serde_json::from_value(value.clone()).expect("the type"));
                }
                fields
                    .values()
                    .for_each(|value| collect(value, field, found));
            }
            Value::Array(values) => values.iter().for_each(|value| collect(value, field, found)),
            _ => {}
        }
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("golden/v8");
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the fixtures") {
        let path = entry.expect("a file").path();
        let name = path.file_name().expect("a name").to_string_lossy();
        // The bounds are of the types alone, and agree with nothing.
        if name == "manifest.json" || name.contains("bounds") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("text");
        let mut found = Vec::new();
        collect(
            &serde_json::from_str(&text).expect("JSON"),
            field,
            &mut found,
        );
        all.extend(found.into_iter().map(|one| (name.to_string(), one)));
    }
    all
}

/// What the types cannot say. The recorded frames are what a service and a page are built from.
#[test]
fn every_recorded_routine_agrees_with_itself() {
    let all: Vec<(String, Routine)> = recorded("plan")
        .into_iter()
        .filter_map(|(name, value): (String, Value)| {
            // The commands have a plan too, and no notices.
            value.get("notices")?;
            Some((name, serde_json::from_value(value).expect("a routine")))
        })
        .collect();
    assert!(all.len() > 8, "{}", all.len());
    for (name, routine) in all {
        assert!(!is_blank(&routine.plan.name), "{name}: a name");
        assert!(!is_blank(&routine.plan.text), "{name}: what to do");
        assert!(routine.revision >= 1, "{name}: the first revision is 1");
        assert_eq!(
            routine.next_at.is_some(),
            routine.state == RoutineState::Active,
            "{name}: one that is active has a next time, and no other"
        );
        if let RoutineSchedule::Weekly(weekly) = &routine.plan.schedule {
            assert!(!weekly.days.is_empty(), "{name}: a day");
            assert!(weekly.hour < 24 && weekly.minute < 60, "{name}: a time");
        }
        if let Some(run) = &routine.last_run {
            assert_eq!(run.routine_id, routine.routine_id, "{name}: its own run");
        }
        let mut devices: Vec<_> = routine.notices.iter().map(|n| &n.client_id.0).collect();
        devices.sort();
        devices.dedup();
        assert_eq!(devices.len(), routine.notices.len(), "{name}: one a device");
    }
}

#[test]
fn every_recorded_run_agrees_with_itself() {
    let all: Vec<(String, RoutineRun)> = recorded("progress");
    assert!(all.len() > 15, "{}", all.len());
    let mut done_with_steps_left = false;
    for (name, run) in all {
        let RunProgress::Began(work) = &run.progress else {
            continue;
        };
        let ended = work.state == TaskState::Finished;
        assert_eq!(work.outcome.is_some(), ended, "{name}: how it ended");
        assert_eq!(work.ended_at.is_some(), ended, "{name}: when it ended");
        assert_eq!(work.worked_seconds.is_some(), ended, "{name}: how long");
        assert!(run.due_at.0 <= work.started_at.0, "{name}: before its time");
        assert!(
            work.late_why.is_none() || run.due_at.0 < work.started_at.0,
            "{name}: late, and on time"
        );
        if let Some(end) = &work.ended_at {
            assert!(work.started_at.0 <= end.0, "{name}: its times");
        }
        if let Some(steps) = &work.steps {
            assert!(steps.done <= steps.total, "{name}: steps");
            done_with_steps_left |=
                steps.done < steps.total && work.outcome == Some(TaskOutcome::Done);
        }
    }
    // Only a task a message began promises that `done` leaves no step.
    assert!(done_with_steps_left, "no run is done with steps left");
}

/// The name and the time a message shows are there exactly when a routine wrote it.
#[test]
fn every_recorded_message_of_a_routine_says_which() {
    let all: Vec<(String, Message)> = recorded("attachments")
        .into_iter()
        .filter_map(|(name, value): (String, Value)| {
            value.get("sentAt")?;
            Some((name, serde_json::from_value(value).expect("a message")))
        })
        .collect();
    let mut of_routines = 0;
    for (name, message) in all {
        let by_routine = matches!(message.author, Author::Routine(_));
        of_routines += usize::from(by_routine);
        assert_eq!(message.routine.is_some(), by_routine, "{name}");
    }
    assert!(of_routines >= 2, "{of_routines}");
}
