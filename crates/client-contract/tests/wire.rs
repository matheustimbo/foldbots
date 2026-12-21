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
    assert_eq!(Value::Object(kept.clone()), raw);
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
    assert_eq!(Value::Object(kept.clone()), raw);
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
    assert_eq!(Value::Object(kept.clone()), state);
    assert_eq!(encode(&event)["state"], state);

    let author = json!({ "kind": "x-unknown-author", "deviceId": "d_1" });
    let event = event_of(decode(message_added(json!({ "author": author.clone() }))));
    let Event::MessageAdded(m) = &event else {
        panic!("{event:?}")
    };
    assert!(matches!(&m.author, Author::Unknown(kept) if Value::Object(kept.clone()) == author));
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
        unions, 7,
        "Command, Event, Author, TaskState, RequestDetail, RequestReply, Resolution"
    );
}
