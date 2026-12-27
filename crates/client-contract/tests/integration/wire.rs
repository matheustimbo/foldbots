//! What the JSON wire looks like, decoded and encoded by the Rust types.

use client_contract::*;
use serde_json::{Value, json};

fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn encode<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("the contract always encodes")
}

fn message_added(extra: Value) -> Value {
    let mut event = json!({
        "type": "messageAdded",
        "messageId": "m_1",
        "channelId": "ch_1",
        "author": { "kind": "person", "personId": "p_1" },
        "text": "hi",
        "attachments": [],
        "editedAt": null,
        "reactions": {}
    });
    for (k, v) in extra.as_object().expect("object").clone() {
        event[k] = v;
    }
    json!({ "seq": "1", "at": "2026-12-19T10:00:00Z", "event": event })
}

fn event_of(envelope: Result<EventEnvelope, String>) -> Event {
    envelope.expect("decodes").event
}

#[test]
fn an_absent_field_stays_absent() {
    let env: EventEnvelope = decode(message_added(json!({}))).expect("decodes");
    let Event::MessageAdded(m) = &env.event else {
        panic!("{env:?}")
    };
    assert_eq!(m.reply_to, None);
    assert!(encode(&env)["event"].get("replyTo").is_none());
}

#[test]
fn an_optional_field_sent_as_null_reads_as_absent() {
    let env: EventEnvelope = decode(message_added(json!({ "replyTo": null }))).expect("decodes");
    let Event::MessageAdded(m) = &env.event else {
        panic!("{env:?}")
    };
    assert_eq!(m.reply_to, None);
    assert!(encode(&env)["event"].get("replyTo").is_none());
}

#[test]
fn a_present_optional_field_round_trips() {
    let env: EventEnvelope = decode(message_added(json!({ "replyTo": "m_0" }))).expect("decodes");
    let Event::MessageAdded(m) = &env.event else {
        panic!("{env:?}")
    };
    assert_eq!(m.reply_to, Some(MessageId("m_0".into())));
    assert_eq!(encode(&env)["event"]["replyTo"], json!("m_0"));
}

#[test]
fn a_nullable_field_is_required_and_null_travels_as_null() {
    let env: EventEnvelope = decode(message_added(json!({}))).expect("decodes");
    assert_eq!(encode(&env)["event"]["editedAt"], Value::Null);

    let mut missing = message_added(json!({}));
    missing["event"]
        .as_object_mut()
        .expect("object")
        .remove("editedAt");
    let err = decode::<EventEnvelope>(missing).expect_err("editedAt is required");
    assert!(err.contains("editedAt"), "{err}");
}

#[test]
fn u64_travels_as_a_decimal_string_at_full_range() {
    for n in [0, (1u64 << 53) + 1, u64::MAX] {
        let env: EventEnvelope = decode(json!({
            "seq": n.to_string(),
            "at": "2026-12-19T10:00:00Z",
            "event": { "type": "messageDelta", "messageId": "m_1", "delta": "x" }
        }))
        .expect("decodes");
        assert_eq!(env.seq, Uint64(n));
        assert_eq!(encode(&env)["seq"], json!(n.to_string()));
    }
    let err = decode::<Uint64>(json!(5)).expect_err("a JSON number is not a u64 on this wire");
    assert!(err.contains("string"), "{err}");
    decode::<Uint64>(json!("18446744073709551616")).expect_err("above u64::MAX");
}

#[test]
fn a_uint64_has_one_spelling() {
    assert_eq!(decode::<Uint64>(json!("0")), Ok(Uint64(0)));
    for spelling in [
        "01",
        "000000000000000000001",
        "",
        "+1",
        "-1",
        " 1",
        "1 ",
        "1e3",
        "18446744073709551616",
        "99999999999999999999",
    ] {
        let decoded = decode::<Uint64>(json!(spelling));
        assert!(decoded.is_err(), "{spelling:?} decoded to {decoded:?}");
    }
}

#[test]
fn an_unknown_event_kind_keeps_what_arrived() {
    let raw = json!({ "type": "x-unknown-event", "botId": "bot_9", "config": { "x": [1, 2] } });
    let env: EventEnvelope =
        decode(json!({ "seq": "9", "at": "2026-12-19T10:00:09Z", "event": raw.clone() }))
            .expect("decodes");
    assert_eq!(env.seq, Uint64(9));
    let Event::Unknown(kept) = &env.event else {
        panic!("{env:?}")
    };
    assert_eq!(Value::Object(kept.0.clone()), raw);
    assert_eq!(encode(&env)["event"], raw);
}

#[test]
fn an_unknown_command_kind_keeps_what_arrived() {
    let raw = json!({ "type": "x-unknown-command", "channelId": "ch_1" });
    let env: CommandEnvelope =
        decode(json!({ "commandId": "cmd_9", "command": raw.clone() })).expect("decodes");
    assert_eq!(env.command_id, CommandId("cmd_9".into()));
    let Command::Unknown(kept) = &env.command else {
        panic!("{env:?}")
    };
    assert_eq!(Value::Object(kept.0.clone()), raw);
    assert_eq!(encode(&env)["command"], raw);
}

#[test]
fn an_unknown_member_of_a_nested_union_keeps_what_arrived() {
    let state = json!({ "state": "x-unknown-state", "resumeAt": "2026-12-20T00:00:00Z" });
    let event = event_of(decode(json!({
        "seq": "3",
        "at": "2026-12-19T10:00:03Z",
        "event": { "type": "taskStateChanged", "taskId": "t_1", "botId": "bot_1", "state": state.clone() }
    })));
    let Event::TaskStateChanged(changed) = &event else {
        panic!("{event:?}")
    };
    let TaskState::Unknown(kept) = &changed.state else {
        panic!("{changed:?}")
    };
    assert_eq!(Value::Object(kept.0.clone()), state);
    assert_eq!(encode(&event)["state"], state);

    let author = json!({ "kind": "x-unknown-author", "deviceId": "d_1" });
    let event = event_of(decode(message_added(json!({ "author": author.clone() }))));
    let Event::MessageAdded(m) = &event else {
        panic!("{event:?}")
    };
    assert!(matches!(&m.author, Author::Unknown(kept) if Value::Object(kept.0.clone()) == author));
}

#[test]
fn an_unknown_enum_value_keeps_what_arrived() {
    let event = event_of(decode(json!({
        "seq": "4",
        "at": "2026-12-19T10:00:04Z",
        "event": {
            "type": "taskStateChanged", "taskId": "t_1", "botId": "bot_1",
            "state": { "state": "suspended", "reason": "x-unknown-reason" }
        }
    })));
    let Event::TaskStateChanged(changed) = &event else {
        panic!("{event:?}")
    };
    assert_eq!(
        changed.state,
        TaskState::Suspended(Suspension {
            reason: SuspendReason::Unknown(Text::new("x-unknown-reason").expect("short"))
        })
    );
    assert_eq!(encode(&event)["state"]["reason"], json!("x-unknown-reason"));

    let env: CommandEnvelope = decode(json!({
        "commandId": "cmd_2",
        "command": { "type": "answerAuthorization", "authorizationId": "a_1", "decision": "x-unknown-decision" }
    }))
    .expect("decodes");
    let Command::AnswerAuthorization(answer) = &env.command else {
        panic!("{env:?}")
    };
    assert_eq!(
        answer.decision,
        Decision::Unknown(Text::new("x-unknown-decision").expect("short"))
    );
}

#[test]
fn unknown_fields_of_a_known_kind_are_ignored() {
    let env: EventEnvelope = decode(json!({
        "seq": "10", "at": "2026-12-19T10:00:10Z", "x-unknown-envelope-field": "abc",
        "event": { "type": "messageDelta", "messageId": "m_2", "delta": "!", "x-unknown-event-field": { "bold": true } }
    }))
    .expect("decodes");
    assert_eq!(
        env.event,
        Event::MessageDelta(MessageDelta {
            message_id: MessageId("m_2".into()),
            delta: Text::new("!").expect("short")
        })
    );
}

#[test]
fn a_known_kind_with_a_missing_field_fails_loudly() {
    let err = decode::<EventEnvelope>(json!({
        "seq": "1", "at": "2026-12-19T10:00:00Z",
        "event": { "type": "messageDelta", "messageId": "m_1" }
    }))
    .expect_err("a messageDelta without delta is malformed, not unknown");
    assert!(
        err.contains("messageDelta") && err.contains("delta"),
        "{err}"
    );

    let err = decode::<CommandEnvelope>(json!({
        "commandId": "cmd_1",
        "command": { "type": "renameBot", "botId": 7, "name": "x" }
    }))
    .expect_err("a renameBot with a number for botId is malformed, not unknown");
    assert!(err.contains("renameBot"), "{err}");

    let err = decode::<EventEnvelope>(json!({
        "seq": "1", "at": "2026-12-19T10:00:00Z",
        "event": {
            "type": "taskStateChanged", "taskId": "t_1", "botId": "bot_1",
            "state": { "state": "suspended" }
        }
    }))
    .expect_err("a suspended state without a reason is malformed, not unknown");
    assert!(err.contains("suspended") && err.contains("reason"), "{err}");
}

#[test]
fn a_union_member_without_its_tag_fails_loudly() {
    let err = decode::<EventEnvelope>(json!({
        "seq": "1", "at": "2026-12-19T10:00:00Z",
        "event": { "messageId": "m_1", "delta": "x" }
    }))
    .expect_err("no tag");
    assert!(err.contains("type"), "{err}");

    decode::<CommandEnvelope>(json!({ "commandId": "c", "command": { "type": 3 } }))
        .expect_err("a tag that is not a string");
    decode::<Decision>(json!(1)).expect_err("an enum value that is not a string");
}

/// An enum value travels as a string and nothing else, as the schema and the other languages
/// read it. serde's derive would also take the externally tagged form `{"approve": null}`.
#[test]
fn an_enum_value_is_only_a_string() {
    for value in [
        json!({ "approve": null }),
        json!({ "deny": null }),
        json!({ "x-unknown": null }),
        json!(["approve"]),
        json!(null),
    ] {
        let decoded = decode::<Decision>(value.clone());
        assert!(decoded.is_err(), "{value} decoded to {decoded:?}");
    }
    for value in [
        json!({ "rateLimited": null }),
        json!({ "serverOffline": null }),
    ] {
        let decoded = decode::<SuspendReason>(value.clone());
        assert!(decoded.is_err(), "{value} decoded to {decoded:?}");
    }
    assert_eq!(decode::<Decision>(json!("approve")), Ok(Decision::Approve));
    assert_eq!(
        decode::<SuspendReason>(json!("x-unknown")),
        Ok(SuspendReason::Unknown(
            Text::new("x-unknown").expect("short")
        ))
    );
}

/// The schema's unknown member of each union accepts only an object whose tag is a string that no
/// known member has, as `Deserialize` does. Otherwise a schema validator would take a malformed
/// known member, or a member without a tag, as unknown.
#[test]
fn the_schema_reads_only_an_unknown_tag_as_unknown() {
    let schema = client_contract::schema();
    let mut unions = 0;
    for (name, def) in schema["$defs"].as_object().expect("defs") {
        let Some(members) = def["anyOf"].as_array() else {
            continue;
        };
        let tags: Vec<(&String, &Value)> = members
            .iter()
            .filter_map(|m| m["properties"].as_object())
            .flat_map(|props| props.iter())
            .filter_map(|(prop, p)| p.get("const").map(|tag| (prop, tag)))
            .collect();
        let Some((tag, _)) = tags.first() else {
            continue;
        };
        unions += 1;
        let known: Vec<&Value> = tags.iter().map(|(_, value)| *value).collect();
        let open: Vec<&Value> = members
            .iter()
            .filter(|m| m["additionalProperties"] == json!(true))
            .collect();
        assert_eq!(open.len(), 1, "{name}");
        assert_eq!(open[0]["required"], json!([tag]), "{name}");
        assert_eq!(
            open[0]["properties"][tag.as_str()],
            json!({ "type": "string", "not": { "enum": known } }),
            "{name}"
        );
    }
    assert_eq!(
        unions, 15,
        "Command, Event, Reply, Author, TaskState, TaskOrigin, TaskOutcome, RoutineSchedule, RoutineState, RunProgress, RequestDetail, RequestReply, Resolution, DeviceLinkEnding, FolderChoice"
    );
}

/// A frame read from its text, as a service reads it: the scan, then the types.
fn command_from_text(text: &str) -> Result<CommandEnvelope, String> {
    CommandEnvelope::from_text(text).map_err(|e| e.to_string())
}

fn nested_arrays(n: usize) -> String {
    format!("{}{}", "[".repeat(n), "]".repeat(n))
}

#[test]
fn a_frame_nests_at_most_its_depth_the_envelope_included() {
    use client_contract::bounds::FRAME_DEPTH_MAX;
    // The envelope is level 1 and the command level 2, so n arrays reach level 2 + n.
    let frame = |n| {
        format!(
            r#"{{"commandId":"c","command":{{"type":"postMessage","channelId":"ch","text":"x","attachments":[],"x-unknown-field":{}}}}}"#,
            nested_arrays(n)
        )
    };
    command_from_text(&frame(FRAME_DEPTH_MAX - 2)).expect("at the bound");
    let err = command_from_text(&frame(FRAME_DEPTH_MAX - 1)).expect_err("past the bound");
    assert!(err.contains("levels"), "{err}");
}

#[test]
fn a_number_is_an_integer_with_one_spelling() {
    let event = |count: &str| {
        format!(
            r#"{{"seq":"1","at":"2026-12-19T10:00:00Z","event":{{"type":"messageAdded","messageId":"m","channelId":"c","author":{{"kind":"bot","botId":"b"}},"text":"x","attachments":[],"editedAt":null,"reactions":{{"e":{{"count":{count},"byMe":false}}}}}}}}"#
        )
    };
    let env = EventEnvelope::from_text(&event("3")).expect("3");
    assert_eq!(encode(&env)["event"]["reactions"]["e"]["count"], json!(3));
    for refused in [
        "3.0",
        "3e0",
        "0.3e1",
        "-0",
        "100.99999999999999",
        "3.5",
        "-1",
        "4294967296",
        "1e400",
    ] {
        EventEnvelope::from_text(&event(refused)).expect_err(refused);
    }
}

#[test]
fn a_key_appears_once_in_an_object() {
    for text in [
        r#"{"commandId":"a","commandId":"b","command":{"type":"x-unknown-command"}}"#,
        r#"{"commandId":"a","command":{"type":"x-unknown-command","v":"\ud800","v":1}}"#,
        r#"{"commandId":"a","command":{"type":"x-unknown-command","v":1,"\u0076":1}}"#,
    ] {
        let err = command_from_text(text).expect_err(text);
        assert!(err.contains("twice") || err.contains("surrogate"), "{err}");
    }
}

#[test]
fn an_unknown_member_is_kept_within_its_bound() {
    use client_contract::bounds::UNKNOWN_AUTHOR;
    let event = |author: Value| {
        json!({ "seq": "1", "at": "2026-12-19T10:00:00Z", "event": {
            "type": "messageAdded", "messageId": "m", "channelId": "c", "author": author,
            "text": "x", "attachments": [], "editedAt": null, "reactions": {}
        } })
    };
    // 1 for the member, 4 + 1 + 16 for its tag, 1 + 1 for "v", and the rest for v's text.
    let with_text = |n: usize| event(json!({ "kind": "x-unknown-author", "v": "a".repeat(n) }));
    let room = UNKNOWN_AUTHOR.weight - 24;
    decode::<EventEnvelope>(with_text(room)).expect("at the bound");
    let err = decode::<EventEnvelope>(with_text(room + 1)).expect_err("past it");
    assert!(err.contains("weighs at most"), "{err}");

    let deep = |n: usize| {
        let mut v = json!([]);
        for _ in 1..n {
            v = json!([v]);
        }
        event(json!({ "kind": "x-unknown-author", "v": v }))
    };
    // The member is level 1, so v's arrays start at level 2.
    decode::<EventEnvelope>(deep(UNKNOWN_AUTHOR.depth - 1)).expect("at the bound");
    let err = decode::<EventEnvelope>(deep(UNKNOWN_AUTHOR.depth)).expect_err("past it");
    assert!(err.contains("levels"), "{err}");

    for number in [
        json!(1.5),
        json!(9_007_199_254_740_992_u64),
        json!(-9_007_199_254_740_992_i64),
    ] {
        let err =
            decode::<EventEnvelope>(event(json!({ "kind": "x-unknown-author", "v": number })))
                .expect_err("not a safe whole number");
        assert!(err.contains("whole numbers"), "{err}");
    }
    let env = EventEnvelope::from_text(
        r#"{"seq":"1","at":"2026-12-19T10:00:00Z","event":{"type":"x-unknown-event","v":-9007199254740991,"w":2}}"#,
    )
    .expect("whole numbers");
    assert_eq!(
        encode(&env)["event"],
        json!({ "type": "x-unknown-event", "v": -9_007_199_254_740_991_i64, "w": 2 })
    );
    for refused in ["-0", "2.0", "2e0"] {
        let text = format!(
            r#"{{"seq":"1","at":"2026-12-19T10:00:00Z","event":{{"type":"x-unknown-event","v":{refused}}}}}"#
        );
        EventEnvelope::from_text(&text).expect_err(refused);
    }
}

/// An answer that approves carries the token of a read: 22 to 128 characters of base64url. A
/// refusal carries none.
#[test]
fn an_approval_carries_the_token_of_a_read() {
    let answer = |reply: &str| {
        command_from_text(&format!(
            r#"{{"commandId":"cmd_token-0f3a9c2e7b5d0f3a9c","command":{{"type":"answerBotRequest","requestId":"req_1","reply":{reply}}}}}"#
        ))
    };
    let token = "Qm90UmVxdWVzdFRva2VuMDAx";
    for kind in ["approveOnce", "approveForSession"] {
        let taken = answer(&format!(
            r#"{{"answer":"{kind}","approvalToken":"{token}"}}"#
        ));
        assert!(taken.is_ok(), "{kind}: {taken:?}");
        assert!(
            answer(&format!(r#"{{"answer":"{kind}"}}"#)).is_err(),
            "{kind} without a token"
        );
    }
    let replies = r#""replies":[{"chosen":["Bug"]}]"#;
    assert!(
        answer(&format!(
            r#"{{"answer":"reply",{replies},"approvalToken":"{token}"}}"#
        ))
        .is_ok()
    );
    assert!(answer(&format!(r#"{{"answer":"reply",{replies}}}"#)).is_err());
    assert!(
        answer(r#"{"answer":"deny"}"#).is_ok(),
        "a refusal needs no token"
    );
    let shortest = &token[..22];
    let longest = "A-_z".repeat(32);
    for (i, good) in [shortest, longest.as_str()].into_iter().enumerate() {
        let taken = answer(&format!(
            r#"{{"answer":"approveOnce","approvalToken":"{good}"}}"#
        ));
        assert!(taken.is_ok(), "good token {i}: {taken:?}");
    }
    let too_long = "A".repeat(129);
    let bad = [
        &token[..21],
        too_long.as_str(),
        "Qm90UmVxdWVzdFRva2VuMDAx=",
        "Qm90UmVxdWVzdFRva2VuMDA+",
        "Qm90UmVxdWVzdFRva2VuMDAé",
    ];
    for (i, bad) in bad.into_iter().enumerate() {
        let refused = answer(&format!(
            r#"{{"answer":"approveOnce","approvalToken":"{bad}"}}"#
        ));
        assert!(refused.is_err(), "bad token {i} was taken");
    }
}

/// A timestamp is RFC 3339 in UTC with one shape: `YYYY-MM-DDTHH:MM:SS`, an optional fraction of
/// 1 to 9 digits, then `Z`.
#[test]
fn a_timestamp_has_one_shape() {
    let at = |at: &str| decode::<Timestamp>(json!(at));
    for good in [
        "2026-12-19T10:00:00Z",
        "0000-01-01T00:00:00Z",
        "9999-12-31T23:59:59Z",
        "2026-12-19T10:00:00.5Z",
        "2026-12-19T10:00:00.123456789Z",
        "2026-02-30T10:00:00Z",
    ] {
        assert!(at(good).is_ok(), "{good} was refused");
    }
    for bad in [
        "",
        "t",
        "2026-12-19T10:00:00+00:00",
        "2026-12-19t10:00:00Z",
        "2026-12-19T10:00:00z",
        "2026-12-19 10:00:00Z",
        "2026-12-19T10:00Z",
        "2026-12-19T10:00:00",
        "2026-00-19T10:00:00Z",
        "2026-13-19T10:00:00Z",
        "2026-12-00T10:00:00Z",
        "2026-12-32T10:00:00Z",
        "2026-12-19T24:00:00Z",
        "2026-12-19T10:60:00Z",
        "2026-12-31T23:59:60Z",
        "2026-12-19T10:00:00.Z",
        "2026-12-19T10:00:00.0000000001Z",
        "2026-12-19T10:00:00,5Z",
        "2026-12-19T10:00:00Z\n",
        "+2026-12-19T10:00:00Z",
        "٢٠٢٦-12-19T10:00:00Z",
    ] {
        assert!(at(bad).is_err(), "{bad:?} was taken");
    }
}

/// A page of ended requests, a reply a version 2 client keeps as unknown, fits that client's bound
/// for one at its worst: every string full and every unknown member at its weight.
#[test]
fn an_older_client_takes_the_largest_page_of_ended_requests() {
    let id = "i".repeat(bounds::ID_MAX);
    let value = "v".repeat(bounds::UNKNOWN_VALUE_MAX);
    // One for the object, one for each value, and every code point of its keys and strings.
    let left = bounds::UNKNOWN_RESOLUTION.weight - 3 - "by".len() - value.len();
    let request = json!({
        "requestId": id,
        "botId": id,
        "channelId": id,
        "openedAt": "2026-12-19T10:00:00.123456789Z",
        "title": "t".repeat(bounds::REQUEST_TITLE_MAX),
        "summary": "s".repeat(bounds::SUMMARY_MAX),
        "kind": value,
        "place": { "after": id },
    });
    let ended =
        json!({ "request": request, "resolution": { "by": value, "n": "n".repeat(left - 1) } });
    let look = json!({ "shape": value, "color": value, "eyes": value, "mouth": value, "cheek": value, "temperament": value });
    let face = json!({
        "botId": id, "name": "n".repeat(bounds::BOT_NAME_MAX), "job": "j".repeat(bounds::BOT_JOB_MAX), "look": look,
    });
    let page = |kind: &str| {
        let reply = json!({
            "type": kind,
            "position": u64::MAX.to_string(),
            "channelId": id,
            "requests": vec![ended.clone(); bounds::ENDED_REQUESTS_MAX],
            "hasOlder": true,
            "removedBots": vec![face.clone(); bounds::PAGE_REMOVED_BOTS_MAX],
        });
        json!({ "commandId": id, "at": "2026-12-19T10:00:00.123456789Z", "reply": reply })
    };
    let known: ReplyEnvelope =
        decode(page("endedRequestsRead")).expect("a page this version reads");
    assert!(matches!(known.reply, Reply::EndedRequestsRead(_)));
    // A kind of the same length stands for this one in a client that does not know it.
    let unknown: ReplyEnvelope = decode(page("x-unknown-replies")).expect("a page older ones keep");
    assert!(matches!(unknown.reply, Reply::Unknown(_)));
}
