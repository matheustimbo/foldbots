//! Files on the wire: an older reader takes everything version 9 adds, and what is said of one is held to its bounds.

use client_contract::bounds::*;
use client_contract::*;
use serde_json::{Value, json};

const AT: &str = "2026-12-29T10:00:00.123456789Z";

fn event(event: &Value) -> Result<Event, FrameError> {
    let frame = json!({ "seq": u64::MAX.to_string(), "at": AT, "event": event });
    EventEnvelope::from_text(&frame.to_string()).map(|e| e.event)
}

fn longest(n: usize) -> Value {
    json!({
        "fileId": format!("{n:0>ID_MAX$}"), "at": u32::MAX, "length": u32::MAX,
        "state": "s".repeat(UNKNOWN_VALUE_MAX), "missing": "m".repeat(UNKNOWN_VALUE_MAX),
        "picture": {
            "mediaType": "t".repeat(MEDIA_TYPE_MAX), "sizeBytes": u64::MAX.to_string(),
            "width": u32::MAX, "height": u32::MAX,
        },
    })
}

fn changed(kind: &str, files: usize) -> Value {
    json!({
        "type": kind, "messageId": "m".repeat(ID_MAX), "channelId": "c".repeat(ID_MAX),
        "files": (0..files).map(longest).collect::<Vec<_>>(),
    })
}

/// What a client of version 8 does with the event: it keeps it as one it does not know, whatever its size.
#[test]
fn an_older_client_takes_the_event_at_its_largest() {
    let read = event(&changed("x-unknown-files", MESSAGE_FILES_MAX));
    assert!(matches!(read, Ok(Event::Unknown(_))), "{read:?}");
}

#[test]
fn a_message_names_no_more_files_than_the_bound() {
    let read = event(&changed("messageFilesChanged", MESSAGE_FILES_MAX));
    assert!(
        matches!(read, Ok(Event::MessageFilesChanged(_))),
        "{read:?}"
    );
    event(&changed("messageFilesChanged", MESSAGE_FILES_MAX + 1)).expect_err("one more");
}

/// The key is a credential: what is wrong with the body never shows it.
#[test]
fn a_file_request_that_is_refused_shows_no_key() {
    let key = "Kq3vR8sT1uW5xY9zA2bC4dE6fG7hJ0kL";
    let right = json!({ "key": key, "fileId": "file_1" });
    let read = FileRequest::from_text(&right.to_string()).expect("a request");
    assert!(!format!("{read:?}").contains(key));
    let wrong = json!({ "key": key, "fileId": 1 }).to_string();
    let error = FileRequest::from_text(&wrong).expect_err("no id");
    assert!(!error.to_string().contains(key), "{error}");
    FileRequest::from_text(&json!({ "fileId": "file_1" }).to_string()).expect_err("no key");
}
