//! Tasks on the wire: an older reader takes everything version 7 adds, a page of them fits, and what is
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

/// A member of a union that weighs as much as a later version may give it: itself, its tag, and one text.
fn heaviest(tag: &str, bound: UnknownBound) -> Value {
    let name = "x-unknown-kind";
    let left = bound.weight - 3 - tag.len() - name.len() - 1;
    json!({ tag: name, "x": "x".repeat(left) })
}

/// Every field there, each at its bound.
fn task() -> Value {
    json!({
        "taskId": id(), "botId": id(), "channelId": id(), "messageId": id(),
        "origin": heaviest("kind", UNKNOWN_TASK_ORIGIN),
        "title": "t".repeat(TASK_TITLE_MAX),
        "state": heaviest("state", UNKNOWN_TASK_STATE),
        "steps": vec![json!({ "text": "s".repeat(TASK_STEP_MAX), "doneAt": AT }); TASK_STEPS_MAX],
        "attempt": u32::MAX, "createdAt": AT, "since": AT, "resumedAt": AT,
        "outcome": heaviest("how", UNKNOWN_TASK_OUTCOME),
    })
}

/// As many removed bots as a page names, each field at its bound.
fn faces() -> Value {
    let face = json!({
        "botId": id(), "name": "n".repeat(BOT_NAME_MAX), "job": "j".repeat(BOT_JOB_MAX),
        "look": {
            "shape": "x".repeat(UNKNOWN_VALUE_MAX), "color": "x".repeat(UNKNOWN_VALUE_MAX),
            "eyes": "x".repeat(UNKNOWN_VALUE_MAX), "mouth": "x".repeat(UNKNOWN_VALUE_MAX),
            "cheek": "x".repeat(UNKNOWN_VALUE_MAX), "temperament": "x".repeat(UNKNOWN_VALUE_MAX),
        },
    });
    json!(vec![face; PAGE_REMOVED_BOTS_MAX])
}

/// The same member under a kind that this build does not know, which is what it is to an older reader.
fn as_unknown(member: &Value) -> Value {
    let mut member = member.clone();
    let length = member["type"].as_str().expect("a type").len();
    member["type"] = json!(format!("{:-<length$}", "x-un"));
    member
}

/// A client of version 6 refuses a frame whose unknown member passes its weight, and its connection
/// would close.
#[test]
fn a_client_of_version_six_reads_a_task_changed_at_its_largest() {
    let changed = json!({ "type": "taskChanged", "task": task() });
    assert!(matches!(event(&changed), Ok(Event::TaskChanged(_))));
    let older = event(&as_unknown(&changed)).expect("an event it keeps");
    assert!(matches!(older, Event::Unknown(_)));
}

#[test]
fn a_full_page_and_a_whole_task_weigh_what_a_reader_keeps() {
    let page = json!({
        "type": "tasksRead", "position": u64::MAX.to_string(),
        "tasks": vec![task(); TASKS_PAGE_MAX], "hasOlder": true,
        "removedBots": faces(),
    });
    let Ok(Reply::TasksRead(read)) = reply(&page) else {
        panic!("not a page");
    };
    let named = read.removed_bots.map(|bots| bots.len());
    assert_eq!(named, Some(PAGE_REMOVED_BOTS_MAX));
    reply(&as_unknown(&page)).expect("a page an older reader would keep");
    let one = json!({
        "type": "taskRead", "position": u64::MAX.to_string(), "task": task(),
        "request": "r".repeat(MESSAGE_TEXT_MAX), "removedBots": faces(),
    });
    let Ok(Reply::TaskRead(read)) = reply(&one) else {
        panic!("not a task");
    };
    assert!(read.removed_bots.is_some());
    reply(&as_unknown(&one)).expect("a task an older reader would keep");
}

/// The service is the older reader here: it answers `unknownCommand`, and does not close.
#[test]
fn an_older_service_keeps_every_new_command() {
    for new in [
        json!({ "type": "readTasks", "botId": id(), "ended": true, "before": id() }),
        json!({ "type": "readTask", "taskId": id() }),
        json!({ "type": "cancelTask", "taskId": id() }),
    ] {
        let known = command(&new).unwrap_or_else(|e| panic!("{new}: {e}"));
        assert!(!matches!(known, Command::Unknown(_)), "{new}");
        let older = command(&as_unknown(&new)).unwrap_or_else(|e| panic!("{new}: {e}"));
        assert!(matches!(older, Command::Unknown(_)), "{new}");
    }
}

/// What a later version may bring, a client of this one keeps and draws as something it cannot name.
#[test]
fn a_task_of_a_later_version_is_read_with_what_it_does_not_name_unknown() {
    let mut later = task();
    later["x-unknown-field"] = json!({ "a": [1, 2] });
    let changed = json!({ "type": "taskChanged", "task": later });
    let Ok(Event::TaskChanged(changed)) = event(&changed) else {
        panic!("not a task");
    };
    assert!(matches!(changed.task.origin, TaskOrigin::Unknown(_)));
    assert!(matches!(changed.task.state, TaskState::Unknown(_)));
    assert!(matches!(
        changed.task.outcome,
        Some(TaskOutcome::Unknown(_))
    ));
}

/// Whether the bot said why is known, or not known: never taken for a no.
#[test]
fn a_failed_task_says_whether_the_bot_wrote_or_that_it_is_not_known() {
    for (written, said) in [
        (json!({ "how": "failed", "why": "botFailed" }), None),
        (
            json!({ "how": "failed", "why": "botFailed", "saidWhy": true }),
            Some(true),
        ),
        (
            json!({ "how": "failed", "why": "botFailed", "saidWhy": false }),
            Some(false),
        ),
    ] {
        let outcome: TaskOutcome = serde_json::from_value(written.clone()).expect("an outcome");
        let TaskOutcome::Failed(failed) = &outcome else {
            panic!("{written}: not a failure");
        };
        assert_eq!(failed.said_why, said);
        assert_eq!(serde_json::to_value(&outcome).expect("JSON"), written);
    }
}

/// Every task in the frames recorded for version 7, with the file it is in.
fn recorded() -> Vec<(String, Task)> {
    fn collect(value: &Value, found: &mut Vec<Task>) {
        match value {
            Value::Object(fields) if fields.contains_key("steps") => {
                found.push(serde_json::from_value(value.clone()).expect("a task"));
            }
            Value::Object(fields) => fields.values().for_each(|value| collect(value, found)),
            Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
            _ => {}
        }
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("golden/v7");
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
        collect(&serde_json::from_str(&text).expect("JSON"), &mut found);
        all.extend(found.into_iter().map(|task| (name.to_string(), task)));
    }
    all
}

/// What the types cannot say. The recorded frames are what a service and a page are built from.
#[test]
fn every_recorded_task_agrees_with_itself() {
    let all = recorded();
    assert!(all.len() > 15, "{}", all.len());
    for (name, task) in all {
        let ended = task.state == TaskState::Finished;
        assert_eq!(task.outcome.is_some(), ended, "{name}: how it ended");
        assert!(task.attempt >= 1, "{name}: the first try is 1");
        assert!(!is_blank(&task.title), "{name}: a title");
        assert!(task.created_at.0 <= task.since.0, "{name}: its times");
        assert!(
            task.attempt == 1 || task.resumed_at.is_some(),
            "{name}: when it went on"
        );
        for done in task.steps.iter().filter_map(|step| step.done_at.as_ref()) {
            assert!(task.created_at.0 <= done.0, "{name}: a step before it");
            assert!(!ended || done.0 <= task.since.0, "{name}: a step after it");
        }
        let left = task.steps.iter().any(|step| step.done_at.is_none());
        // One of another origin can be done with steps left.
        if task.outcome == Some(TaskOutcome::Done) && task.origin == TaskOrigin::Message {
            assert!(!left, "{name}: done with steps left");
        }
        if let TaskState::Suspended(of) = &task.state
            && of.reason == SuspendReason::StepsLeft
        {
            assert!(left, "{name}: no step is left");
        }
    }
}
