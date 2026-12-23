//! Updating FoldBots from a client, on the wire: no command chooses what is brought, nothing that is
//! told names a place or where the code comes from, and an older reader takes everything version 6 adds.

use client_contract::bounds::*;
use client_contract::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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

/// Every field there, each at its bound.
fn update() -> Value {
    let value = "v".repeat(UNKNOWN_VALUE_MAX);
    json!({
        "running": { "versionId": id(), "madeAt": AT },
        "phase": value,
        "since": AT,
        "look": { "at": AT, "failed": false },
        "offer": {
            "offerId": id(), "madeAt": AT,
            "changes": vec!["c".repeat(UPDATE_CHANGE_MAX); UPDATE_CHANGES_MAX],
            "moreChanges": u32::MAX, "needsComputer": false,
        },
        "last": { "offerId": id(), "result": value, "problem": value, "at": AT },
        "notice": notice(),
    })
}

fn commands() -> [Value; 5] {
    [
        json!({ "type": "lookForUpdate" }),
        json!({ "type": "startUpdate", "offerId": id() }),
        json!({ "type": "leaveUpdate", "offerId": id() }),
        json!({ "type": "dismissUpdateNotice", "noticeId": id() }),
        json!({ "type": "readUpdateNotices", "after": id() }),
    ]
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
fn an_older_client_takes_the_new_event_and_the_new_reply_at_their_largest() {
    let changed = json!({ "type": "updateChanged", "update": update() });
    assert!(matches!(event(&changed), Ok(Event::UpdateChanged(_))));
    assert!(matches!(
        event(&as_unknown(&changed)),
        Ok(Event::Unknown(_))
    ));

    let read =
        json!({ "type": "updateNoticesRead", "notices": vec![notice(); UPDATE_NOTICES_PAGE_MAX] });
    assert!(matches!(reply(&read), Ok(Reply::UpdateNoticesRead(_))));
    assert!(matches!(reply(&as_unknown(&read)), Ok(Reply::Unknown(_))));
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

/// The contract ignores a field it does not know in a member it does, in every kind of command. So one
/// that would choose what is brought is not refused: it is gone before anything can act on it.
#[test]
fn a_field_that_would_choose_the_version_is_gone_once_read() {
    for plain in commands() {
        let asked = command(&plain).expect("a command");
        for field in [
            "version",
            "versionId",
            "commit",
            "branch",
            "tag",
            "url",
            "address",
            "repository",
            "path",
            "evenIfWorking",
        ] {
            let mut more = plain.clone();
            more[field] = json!("https://example.invalid/fork");
            let read = command(&more).unwrap_or_else(|e| panic!("{field}: {e}"));
            assert_eq!(read, asked, "{field}");
            assert_eq!(serde_json::to_value(&read).expect("JSON"), plain, "{field}");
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
        ("EndedUpdate", vec!["at", "offerId", "problem", "result"]),
        ("LeaveUpdate", vec!["offerId"]),
        ("ReadUpdateNotices", vec!["after"]),
        ("RunningVersion", vec!["madeAt", "versionId"]),
        ("StartUpdate", vec!["offerId"]),
        (
            "Update",
            vec![
                "last", "look", "notice", "offer", "phase", "running", "since",
            ],
        ),
        ("UpdateChanged", vec!["update"]),
        ("UpdateLook", vec!["at", "failed"]),
        (
            "UpdateNotice",
            vec!["at", "clientId", "deviceName", "noticeId", "waiting"],
        ),
        ("UpdateNoticesRead", vec!["notices"]),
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
    ]
    .into();
    assert_eq!(fields, expected);
}
