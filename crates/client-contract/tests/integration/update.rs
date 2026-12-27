//! Updating FoldBots from a client, on the wire: no command chooses what is brought, nothing that is
//! told names a place or where the code comes from, and an older reader takes everything version 6 adds.

use client_contract::bounds::*;
use client_contract::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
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

fn notice() -> Value {
    json!({
        "noticeId": id(), "clientId": id(), "deviceName": "n".repeat(DEVICE_NAME_MAX), "at": AT,
        "waiting": u32::MAX,
    })
}

fn device() -> Value {
    json!({ "clientId": id(), "deviceName": "n".repeat(DEVICE_NAME_MAX) })
}

fn run() -> Value {
    json!({ "runId": id(), "by": device(), "at": AT })
}

/// Every field there, each at its bound.
fn update() -> Value {
    let value = "v".repeat(UNKNOWN_VALUE_MAX);
    json!({
        "running": { "versionId": id(), "madeAt": AT },
        "phase": value,
        "since": AT,
        "run": run(),
        "look": { "at": AT, "failed": false },
        "offer": {
            "offerId": id(), "madeAt": AT,
            "changes": vec!["c".repeat(UPDATE_CHANGE_MAX); UPDATE_CHANGES_MAX],
            "moreChanges": u32::MAX, "needsComputer": value,
        },
        "last": { "run": run(), "offerId": id(), "result": value, "problem": value, "at": AT },
        "left": { "run": run(), "by": device(), "at": AT },
        "notices": vec![notice(); UPDATE_NOTICES_MAX],
    })
}

fn recorded_commands(version: u32) -> Vec<Value> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("golden/v{version}"));
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the fixtures") {
        let path = entry.expect("a fixture").path();
        let name = path.file_name().expect("a name").to_string_lossy();
        if name.starts_with("cmd_") {
            let text = std::fs::read_to_string(&path).expect("text");
            let envelope: Value = serde_json::from_str(&text).expect("JSON");
            found.push(envelope["command"].clone());
        }
    }
    found
}

/// The recorded commands of every kind the contract has and version 5 had not. The kinds are the schema's,
/// so one added to version 6 is held to the rules here with nobody writing it down.
fn commands() -> Vec<Value> {
    let schema = schema();
    let kinds = schema["$defs"]["Command"]["anyOf"]
        .as_array()
        .expect("the kinds of a command");
    let kinds: BTreeSet<&str> = kinds
        .iter()
        .filter_map(|kind| kind["properties"]["type"]["const"].as_str())
        .collect();
    let before = recorded_commands(5);
    let before: BTreeSet<&str> = before.iter().filter_map(|c| c["type"].as_str()).collect();
    let mut commands = recorded_commands(6);
    // One that carries a field no kind has is written back without it.
    commands.retain(|c| {
        let read = command(c).expect("a command");
        serde_json::to_value(read).expect("JSON") == *c
    });
    let mut all = Vec::new();
    for kind in kinds.difference(&before) {
        let of_it: Vec<Value> = commands
            .iter()
            .filter(|c| c["type"] == **kind)
            .cloned()
            .collect();
        assert!(!of_it.is_empty(), "no recorded {kind}");
        all.extend(of_it);
    }
    assert!(!all.is_empty());
    all
}

/// The same member under a kind of as many characters that this build does not know, which is what
/// it is to an older reader.
fn as_unknown(member: &Value) -> Value {
    let mut member = member.clone();
    let length = member["type"].as_str().expect("a type").len();
    member["type"] = json!(format!("{:-<length$}", "x-un"));
    member
}

/// A reader of version 5 refuses a frame whose unknown member passes its weight, and its connection
/// would close.
#[test]
fn an_older_client_takes_the_new_event_at_its_largest() {
    let changed = json!({ "type": "updateChanged", "update": update() });
    assert!(matches!(event(&changed), Ok(Event::UpdateChanged(_))));
    assert!(matches!(
        event(&as_unknown(&changed)),
        Ok(Event::Unknown(_))
    ));
}

/// To a reader of version 5, `update` is a field it does not know in a state it does.
#[test]
fn an_older_client_reads_the_same_state_without_the_update() {
    let state = |field: &str| {
        let mut state = json!({
            "type": "stateRead", "position": "1", "space": { "name": "Lume" }, "owner": "p_owner",
            "bots": [], "channels": [], "requests": [], "away": null, "abilities": ["makeBots", "updates"],
        });
        if !field.is_empty() {
            state[field] = update();
        }
        reply(&state).expect("a state")
    };
    assert_eq!(state("x-unknown-update"), state(""));
    assert_ne!(state("update"), state(""));
}

/// The service is the older reader here: it answers `unknownCommand`, and does not close.
#[test]
fn an_older_service_keeps_every_new_command() {
    for new in commands() {
        let known = command(&new).unwrap_or_else(|e| panic!("{new}: {e}"));
        assert!(!matches!(known, Command::Unknown(_)), "{new}");
        let older = command(&as_unknown(&new)).unwrap_or_else(|e| panic!("{new}: {e}"));
        assert!(matches!(older, Command::Unknown(_)), "{new}");
    }
}

/// Every name of a field the contract has, and names it must never have in a command of an update.
fn names() -> BTreeSet<String> {
    fn collect(schema: &Value, names: &mut BTreeSet<String>) {
        match schema {
            Value::Object(fields) => {
                if let Some(properties) = fields.get("properties").and_then(Value::as_object) {
                    names.extend(properties.keys().cloned());
                }
                fields.values().for_each(|value| collect(value, names));
            }
            Value::Array(values) => values.iter().for_each(|value| collect(value, names)),
            _ => {}
        }
    }
    let mut names = BTreeSet::from(
        [
            "version",
            "commit",
            "gitRef",
            "branch",
            "url",
            "evenIfWorking",
            "x-a-field-of-tomorrow",
        ]
        .map(String::from),
    );
    collect(&schema(), &mut names);
    names
}

/// The rule, and not a list of names: a command of an update holds its type and at most one id, of what the
/// owner saw. The contract ignores a field it does not know in a member it does, so whatever else a client
/// writes is gone before anything can act on it.
#[test]
fn a_command_carries_the_id_of_what_the_owner_saw_and_nothing_else() {
    let names = names();
    assert!(names.len() > 100, "{names:?}");
    for plain in commands() {
        let own = plain.as_object().expect("a command");
        assert!(own.len() <= 2, "{plain}");
        let asked = command(&plain).expect("a command");
        for field in names.iter().filter(|name| !own.contains_key(*name)) {
            for value in [json!("https://example.invalid/fork"), json!(true)] {
                let mut more = plain.clone();
                more[field] = value;
                let read = command(&more).unwrap_or_else(|e| panic!("{field}: {e}"));
                assert_eq!(read, asked, "{field}");
                assert_eq!(serde_json::to_value(&read).expect("JSON"), plain, "{field}");
            }
        }
    }
}

/// Every `update` in the frames and in the runs recorded for version 6, with the file it is in.
fn recorded() -> Vec<(String, Update)> {
    fn collect(value: &Value, found: &mut Vec<Update>) {
        match value {
            Value::Object(fields) => {
                if let Some(update) = fields.get("update").filter(|u| u.get("running").is_some()) {
                    found.push(serde_json::from_value(update.clone()).expect("an update"));
                }
                fields.values().for_each(|value| collect(value, found));
            }
            Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
            _ => {}
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    for folder in ["golden/v6", "sequences"] {
        for entry in std::fs::read_dir(root.join(folder)).expect("a folder") {
            let path = entry.expect("a file").path();
            let text = std::fs::read_to_string(&path).expect("text");
            let mut found = Vec::new();
            // The manifest and the frames that no version reads hold none.
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                collect(&value, &mut found);
            }
            let name = path
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            all.extend(found.into_iter().map(|update| (name.clone(), update)));
        }
    }
    all
}

/// What the types cannot say. The recorded frames and runs are what a service and a page are built from.
#[test]
fn every_recorded_update_agrees_with_itself() {
    let all = recorded();
    assert!(all.len() > 50, "{}", all.len());
    // What a run holds one after another.
    for pair in all.windows(2) {
        let [(name, before), (next, after)] = pair else {
            unreachable!("windows of two")
        };
        if name == next && before.phase != after.phase {
            let (before, after) = (&before.since.0, &after.since.0);
            assert!(
                before < after,
                "{name}: a phase since {after}, after {before}"
            );
        }
    }
    for (name, update) in all {
        let ends = [
            update.look.as_ref().map(|look| &look.at),
            update.last.as_ref().map(|last| &last.at),
            update.left.as_ref().map(|left| &left.at),
        ];
        if let Some(end) = ends.into_iter().flatten().map(|end| &end.0).max() {
            let since = &update.since.0;
            assert!(
                end <= since,
                "{name}: a phase since {since}, before the end {end}"
            );
            // No record is of a service that started again by itself, which would be idle since later.
            assert!(
                update.phase != UpdatePhase::Idle || end == since,
                "{name}: idle since {since}, and nothing ended after {end}"
            );
        }
        let under_way = !matches!(update.phase, UpdatePhase::Idle | UpdatePhase::Looking);
        assert_eq!(update.run.is_some(), under_way, "{name}: who began it");
        assert!(
            !under_way || update.offer.is_some(),
            "{name}: what it brings"
        );
        if let Some(run) = &update.run {
            assert!(run.at.0 <= update.since.0, "{name}: a phase before its run");
        }
        for notice in update.notices.iter() {
            assert!(
                notice.at.0 <= update.since.0,
                "{name}: a run begun in this phase"
            );
        }
        if let Some(last) = &update.last {
            let failed = matches!(last.result, UpdateResult::Failed | UpdateResult::Unknown(_));
            assert_eq!(last.problem.is_some(), failed, "{name}: why it failed");
            assert!(last.run.at.0 <= last.at.0, "{name}: an end before its run");
        }
        if let (Some(last), Some(left)) = (&update.last, &update.left) {
            assert!(last.at.0 <= left.at.0, "{name}: one left before the last");
            assert!(
                last.run.run_id != left.run.run_id,
                "{name}: one run, two ends"
            );
        }
        if let [first, second] = &update.notices[..] {
            assert!(
                first.client_id != second.client_id,
                "{name}: two of one device"
            );
            let bounds = first.waiting == u32::MAX;
            assert!(
                bounds || first.waiting > second.waiting,
                "{name}: what waits"
            );
        }
    }
}

/// Every field of what version 6 adds. A new one is a decision made here too: none names a place on the
/// computer, a commit, or an address, and none is a line of a build's log.
#[test]
fn nothing_told_of_an_update_says_more_than_this() {
    let schema = schema();
    let defs = schema["$defs"].as_object().expect("$defs");
    let mut fields = BTreeMap::<&str, Vec<&str>>::new();
    for (name, def) in defs {
        let of_an_update = name.contains("Update") || name == "RunningVersion";
        if let (true, Some(properties)) = (of_an_update, def["properties"].as_object()) {
            fields.insert(name, properties.keys().map(String::as_str).collect());
        }
    }
    for fields in fields.values_mut() {
        fields.sort_unstable();
    }
    let expected: BTreeMap<&str, Vec<&str>> = [
        ("DismissUpdateNotice", vec!["noticeId"]),
        (
            "EndedUpdate",
            vec!["at", "offerId", "problem", "result", "run"],
        ),
        ("LeaveUpdate", vec!["runId"]),
        ("LeftUpdate", vec!["at", "by", "run"]),
        ("RunningVersion", vec!["madeAt", "versionId"]),
        ("StartUpdate", vec!["offerId"]),
        (
            "Update",
            vec![
                "last", "left", "look", "notices", "offer", "phase", "run", "running", "since",
            ],
        ),
        ("UpdateChanged", vec!["update"]),
        ("UpdateDevice", vec!["clientId", "deviceName"]),
        ("UpdateLook", vec!["at", "failed"]),
        (
            "UpdateNotice",
            vec!["at", "clientId", "deviceName", "noticeId", "waiting"],
        ),
        (
            "UpdateOffer",
            vec![
                "changes",
                "madeAt",
                "moreChanges",
                "needsComputer",
                "offerId",
            ],
        ),
        ("UpdateRun", vec!["at", "by", "runId"]),
    ]
    .into();
    assert_eq!(fields, expected);
}
