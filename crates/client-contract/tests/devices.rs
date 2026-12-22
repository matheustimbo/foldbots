//! The owner's devices on the wire: what lets one in never reaches a formatted string, each secret
//! has one exact length, and the whole list fits an older reader.

use client_contract::*;
use serde_json::{Value, json};

/// Values a leak would show. Each is one letter repeated, so none can be mistaken for a real one.
fn code() -> String {
    "Q".repeat(bounds::DEVICE_LINK_CODE_LENGTH)
}
fn token() -> String {
    "Z".repeat(bounds::DEVICE_TOKEN_LENGTH)
}
fn key() -> String {
    "J".repeat(CLIENT_KEY_MIN)
}

/// No run of a secret's letter, which no word of a type or of an error holds.
fn shows_a_secret(text: &str) -> bool {
    ["QQ", "ZZ", "JJ"].iter().any(|run| text.contains(run))
}

fn link_made(code: &Value) -> Value {
    json!({
        "commandId": "cmd_make",
        "at": "2026-12-22T10:00:00Z",
        "reply": {
            "type": "deviceLinkMade",
            "linkId": "link_1",
            "code": code,
            "endsAt": "2026-12-22T10:05:00Z",
        },
    })
}

#[test]
fn a_secret_that_lets_a_device_in_never_reaches_a_formatted_string() {
    let made = ReplyEnvelope::from_text(&link_made(&json!(code())).to_string()).expect("a link");
    let pair = json!({ "code": code(), "name": "Safari on iPhone", "key": key() });
    let pair = PairRequest::from_text(&pair.to_string()).expect("a request");
    let session = SessionRequest::from_text(&json!({ "key": key() }).to_string()).expect("a key");
    let answer = json!({ "clientId": "cl_phone", "token": token() });
    let answer = PairAnswer::from_text(&answer.to_string()).expect("an answer");
    // They hold the secrets, so a string without them hides something.
    assert_eq!(pair.code.0, code());
    assert_eq!((&pair.key.0, &session.key.0), (&key(), &key()));
    assert_eq!(answer.token.as_ref().map(|t| &t.0), Some(&token()));
    let written = [
        format!("{made:?}"),
        format!("{made:#?}"),
        format!("{:?}", ServiceFrame::Reply(made)),
        format!("{pair:?}"),
        format!("{pair:#?}"),
        format!("{session:?}"),
        format!("{answer:?}"),
        format!("{:?}", DeviceLinkCode(code())),
        format!("{:?}", DeviceToken(token())),
        format!("{:?}", ClientKey(key())),
    ];
    for text in written {
        assert!(!shows_a_secret(&text), "{text}");
        assert!(text.contains("[redacted]"), "{text}");
    }
}

/// A decoder's error goes to logs. It names the rule, never the value, wherever the value stands.
#[test]
fn no_error_of_a_decoder_quotes_a_secret() {
    let (code, token, key) = (code(), token(), key());
    let bad = [
        // Off the shape, too short, too long.
        json!(format!("{}.", &code[1..])),
        json!(code[1..]),
        json!(format!("{code}Q")),
        json!([code]),
        json!({ "code": code }),
    ];
    let mut errors = vec![];
    for value in &bad {
        errors.push(ReplyEnvelope::from_text(&link_made(value).to_string()).err());
        errors.push(ServiceFrame::from_text(&link_made(value).to_string()).err());
        let pair = json!({ "code": value, "name": "x", "key": key });
        errors.push(PairRequest::from_text(&pair.to_string()).err());
    }
    // A secret where something else belongs: the whole body, a list, another field, a key.
    for body in [
        json!(code),
        json!([code, "x", key]),
        json!({ "code": code, "name": [code], "key": key }),
        json!({ "code": code, "name": token, "key": key }),
        json!({ "code": code, "name": "x", "key": format!("{key} ") }),
    ] {
        errors.push(PairRequest::from_text(&body.to_string()).err());
    }
    errors.push(PairRequest::from_text(&format!(r#"{{"{code}":1,"{code}":1}}"#)).err());
    errors.push(SessionRequest::from_text(&json!(key).to_string()).err());
    errors.push(SessionRequest::from_text(&json!([key]).to_string()).err());
    errors.push(PairAnswer::from_text(&json!(token).to_string()).err());
    errors.push(PairAnswer::from_text(&json!({ "clientId": [token] }).to_string()).err());
    errors.push(EntryRefused::from_text(&json!(token).to_string()).err());
    for (i, error) in errors.into_iter().enumerate() {
        let error = error.unwrap_or_else(|| panic!("input {i} was taken"));
        assert!(!shows_a_secret(&error.to_string()), "{i}: {error}");
        assert!(!shows_a_secret(&format!("{error:?}")), "{i}: {error:?}");
    }
}

#[test]
fn a_secret_has_one_length() {
    let takes = |body: Value| PairRequest::from_text(&body.to_string()).is_ok();
    for length in 0..64 {
        let code = "Q".repeat(length);
        assert_eq!(
            takes(json!({ "code": code, "name": "x", "key": key() })),
            length == 22,
            "a code of {length}"
        );
        let answer = json!({ "clientId": "cl_1", "token": "Z".repeat(length) });
        assert_eq!(
            PairAnswer::from_text(&answer.to_string()).is_ok(),
            length == 43,
            "a token of {length}"
        );
    }
    for (length, fits) in [(21, false), (22, true), (128, true), (129, false)] {
        let key = "J".repeat(length);
        assert_eq!(
            SessionRequest::from_text(&json!({ "key": key }).to_string()).is_ok(),
            fits,
            "a key of {length}"
        );
    }
}

/// The largest list a service sends, every string at its bound.
fn largest_list() -> Vec<Value> {
    let id = "i".repeat(bounds::ID_MAX);
    let device = json!({
        "clientId": id,
        "name": "n".repeat(bounds::DEVICE_NAME_MAX),
        "addedAt": "2026-12-19T10:00:00.123456789Z",
        "lastSeenAt": "2026-12-19T10:00:00.123456789Z",
        "way": "w".repeat(bounds::UNKNOWN_VALUE_MAX),
        "noticed": false,
        "addedBy": id,
    });
    vec![device; bounds::DEVICES_MAX]
}

/// A reader of version 2 or 3 keeps an event it does not know up to a weight, and refuses the
/// frame past it, which would close its connection.
#[test]
fn an_older_client_takes_the_largest_list_of_devices() {
    let id = "i".repeat(bounds::ID_MAX);
    let event = |kind: &str, devices: Vec<Value>| {
        let event = json!({ "type": kind, "devices": devices });
        let envelope = json!({ "seq": u64::MAX.to_string(), "at": "2026-12-19T10:00:00.123456789Z", "event": event });
        EventEnvelope::from_text(&envelope.to_string()).map(|e| e.event)
    };
    let known = event("devicesChanged", largest_list()).expect("a list this version reads");
    assert!(matches!(known, Event::DevicesChanged(_)));
    // A kind of the same length stands for this one in a client that does not know it.
    let unknown = event("x-unknown-evnt", largest_list()).expect("a list older ones keep");
    assert!(matches!(unknown, Event::Unknown(_)));
    // Room is left: a list three times as heavy still fits, and four times does not.
    let times = |n: usize| (0..n).flat_map(|_| largest_list()).collect();
    assert!(event("x-unknown-evnt", times(3)).is_ok());
    assert!(event("x-unknown-evnt", times(4)).is_err());

    let removed = |kind: &str| {
        let reply = json!({ "type": kind, "clientIds": vec![id.clone(); bounds::DEVICES_MAX] });
        let envelope =
            json!({ "commandId": id, "at": "2026-12-19T10:00:00Z", "reply": reply }).to_string();
        ReplyEnvelope::from_text(&envelope).map(|e| e.reply)
    };
    assert!(matches!(
        removed("devicesRemoved"),
        Ok(Reply::DevicesRemoved(_))
    ));
    assert!(matches!(removed("x-unknown-repl"), Ok(Reply::Unknown(_))));
}

/// The service takes a body of 1 KiB at most, so the largest one must fit.
#[test]
fn the_largest_body_a_device_sends_fits_a_kibibyte() {
    // Six bytes a character is the most JSON takes.
    let pair = json!({
        "code": code(),
        "name": "\u{1}".repeat(bounds::DEVICE_NAME_MAX),
        "key": "J".repeat(CLIENT_KEY_MAX),
    })
    .to_string();
    assert!(PairRequest::from_text(&pair).is_ok());
    assert!(pair.len() <= 1024, "{} bytes", pair.len());
}

/// What is wrong with the list itself is no decoder's to refuse: a client still shows the rest.
#[test]
fn a_device_whose_author_is_not_in_the_list_decodes() {
    let state = json!({ "type": "devicesChanged", "devices": [{
        "clientId": "cl_tablet",
        "name": "Chrome on Android",
        "addedAt": "2026-12-22T10:00:00Z",
        "lastSeenAt": "2026-12-22T10:00:00Z",
        "way": "network",
        "noticed": true,
        "addedBy": "cl_gone",
    }]});
    let envelope = json!({ "seq": "1", "at": "2026-12-22T10:00:00Z", "event": state });
    assert!(EventEnvelope::from_text(&envelope.to_string()).is_ok());
}
