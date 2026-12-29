//! The fixture set: one envelope per case the wire must carry, as the current contract writes it.
//! `write` records it under `golden/v<CONTRACT_VERSION>/`.

mod bots;
mod devices;
mod files;
mod routines;
mod screens;
mod tasks;
mod update;

use client_contract::bounds::{EMOJI_MAX, REACTIONS_MAX};
use client_contract::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Case {
    Absent,
    Null,
    U64AboveSafeInteger,
    U64Max,
    IntegerBounds,
    Enum,
    Map,
    NestedUnion,
    ContentByReference,
    UnknownCommandKind,
    UnknownEventKind,
    UnknownReplyKind,
    UnknownUnionMember,
    UnknownEnumValue,
    UnknownField,
    LengthBounds,
}

impl Case {
    #[cfg(test)]
    pub const ALL: [Case; 16] = [
        Case::Absent,
        Case::Null,
        Case::U64AboveSafeInteger,
        Case::U64Max,
        Case::IntegerBounds,
        Case::Enum,
        Case::Map,
        Case::NestedUnion,
        Case::ContentByReference,
        Case::UnknownCommandKind,
        Case::UnknownEventKind,
        Case::UnknownReplyKind,
        Case::UnknownUnionMember,
        Case::UnknownEnumValue,
        Case::UnknownField,
        Case::LengthBounds,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Case::Absent => "absent",
            Case::Null => "null",
            Case::U64AboveSafeInteger => "u64AboveSafeInteger",
            Case::U64Max => "u64Max",
            Case::IntegerBounds => "integerBounds",
            Case::Enum => "enum",
            Case::Map => "map",
            Case::NestedUnion => "nestedUnion",
            Case::ContentByReference => "contentByReference",
            Case::UnknownCommandKind => "unknownCommandKind",
            Case::UnknownEventKind => "unknownEventKind",
            Case::UnknownReplyKind => "unknownReplyKind",
            Case::UnknownUnionMember => "unknownUnionMember",
            Case::UnknownEnumValue => "unknownEnumValue",
            Case::UnknownField => "unknownField",
            Case::LengthBounds => "lengthBounds",
        }
    }
}

/// What a fixture is: a frame's envelope, or a body that travels over HTTP, which has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Envelope {
    Command,
    Event,
    Reply,
    PairRequest,
    SessionRequest,
    PairAnswer,
    EntryRefused,
    FileRequest,
}

impl Envelope {
    pub fn name(self) -> &'static str {
        match self {
            Envelope::Command => "command",
            Envelope::Event => "event",
            Envelope::Reply => "reply",
            Envelope::PairRequest => "pairRequest",
            Envelope::SessionRequest => "sessionRequest",
            Envelope::PairAnswer => "pairAnswer",
            Envelope::EntryRefused => "entryRefused",
            Envelope::FileRequest => "fileRequest",
        }
    }
}

pub struct Fixture {
    pub name: &'static str,
    pub envelope: Envelope,
    pub cases: Vec<Case>,
    pub json: Value,
}

const U64_ABOVE_SAFE_INTEGER: u64 = (1 << 53) + 1;

/// The start of every name the fixtures give to a kind, a value, or a field the contract does not
/// know. A real name is camelCase and has no `-`, so it never starts like this.
#[cfg(test)]
pub const UNKNOWN: &str = "x-unknown-";

pub fn all() -> Vec<Fixture> {
    use Case::*;
    vec![
        command(
            "cmd_post_message",
            &[ContentByReference, U64Max, U64AboveSafeInteger],
            post_message(vec![
                attachment("att_a", "image/png", u64::MAX),
                attachment("att_b", "text/plain", U64_ABOVE_SAFE_INTEGER),
            ]),
        ),
        command("cmd_post_message_text_only", &[], post_message(vec![])),
        command(
            "cmd_answer_authorization_approve",
            &[Enum],
            answer(Decision::Approve),
        ),
        command(
            "cmd_answer_authorization_deny",
            &[Enum],
            answer(Decision::Deny),
        ),
        command(
            "cmd_rename_bot",
            &[],
            Command::RenameBot(RenameBot {
                bot_id: bot(),
                name: text("Scout"),
            }),
        ),
        command(
            "cmd_unknown_kind",
            &[UnknownCommandKind],
            Command::Unknown(raw(json!({
                "type": "x-unknown-command", "channelId": "ch_1", "reason": { "note": "done" }
            }))),
        ),
        command(
            "cmd_unknown_decision",
            &[UnknownEnumValue],
            answer(Decision::Unknown(text("x-unknown-decision"))),
        ),
        event(
            "evt_message_by_person",
            &[
                Absent,
                Null,
                Map,
                U64Max,
                U64AboveSafeInteger,
                ContentByReference,
                NestedUnion,
            ],
            u64::MAX,
            Event::MessageAdded(MessageAdded {
                message_id: MessageId("m_1".into()),
                channel_id: channel(),
                author: Author::Person(PersonAuthor {
                    person_id: PersonId("p_1".into()),
                }),
                text: text("see attached ✓ \"quoted\""),
                attachments: list(vec![attachment(
                    "att_a",
                    "image/png",
                    U64_ABOVE_SAFE_INTEGER,
                )]),
                reply_to: None,
                edited_at: None,
                reactions: reactions([
                    (
                        "eyes".into(),
                        Reaction {
                            count: 1,
                            by_me: false,
                        },
                    ),
                    (
                        "👍".into(),
                        Reaction {
                            count: 3,
                            by_me: true,
                        },
                    ),
                ]),
            }),
        ),
        event(
            "evt_integer_bounds",
            &[IntegerBounds],
            0,
            Event::MessageAdded(MessageAdded {
                message_id: MessageId("m_4".into()),
                channel_id: channel(),
                author: Author::Bot(BotAuthor { bot_id: bot() }),
                text: text(""),
                attachments: list(vec![attachment("att_c", "text/plain", 0)]),
                reply_to: None,
                edited_at: None,
                reactions: reactions([
                    (
                        "none".into(),
                        Reaction {
                            count: 0,
                            by_me: false,
                        },
                    ),
                    (
                        "most".into(),
                        Reaction {
                            count: u32::MAX,
                            by_me: true,
                        },
                    ),
                ]),
            }),
        ),
        event(
            "evt_message_by_bot",
            &[NestedUnion],
            2,
            Event::MessageAdded(MessageAdded {
                message_id: MessageId("m_2".into()),
                channel_id: channel(),
                author: Author::Bot(BotAuthor { bot_id: bot() }),
                text: text("done"),
                attachments: List::default(),
                reply_to: Some(MessageId("m_1".into())),
                edited_at: Some(Timestamp("2026-12-19T10:05:00Z".into())),
                reactions: TextMap::default(),
            }),
        ),
        event(
            "evt_message_delta",
            &[U64AboveSafeInteger],
            U64_ABOVE_SAFE_INTEGER,
            Event::MessageDelta(MessageDelta {
                message_id: MessageId("m_2".into()),
                delta: text(" more"),
            }),
        ),
        event(
            "evt_task_waiting",
            &[NestedUnion],
            4,
            task(TaskState::Waiting),
        ),
        event(
            "evt_task_running",
            &[NestedUnion],
            5,
            task(TaskState::Running),
        ),
        event(
            "evt_task_suspended_awaiting_authorization",
            &[NestedUnion, Enum],
            6,
            suspended(SuspendReason::AwaitingAuthorization),
        ),
        event(
            "evt_task_suspended_rate_limited",
            &[NestedUnion, Enum],
            7,
            suspended(SuspendReason::RateLimited),
        ),
        event(
            "evt_task_suspended_server_offline",
            &[NestedUnion, Enum],
            8,
            suspended(SuspendReason::ServerOffline),
        ),
        event(
            "evt_task_finished",
            &[NestedUnion],
            9,
            task(TaskState::Finished),
        ),
        event(
            "evt_authorization_pending",
            &[],
            10,
            Event::AuthorizationPending(AuthorizationPending {
                authorization_id: AuthorizationId("auth_1".into()),
                task_id: TaskId("t_1".into()),
                bot_id: bot(),
                summary: text("Push branch fix/login to origin"),
            }),
        ),
        event(
            "evt_unknown_kind",
            &[UnknownEventKind],
            11,
            Event::Unknown(raw(json!({
                "type": "x-unknown-event", "botId": "bot_9", "name": "New", "config": { "x": [1, 2, 3], "y": null }
            }))),
        ),
        event(
            "evt_unknown_task_state",
            &[UnknownUnionMember],
            12,
            task(TaskState::Unknown(raw(json!({
                "state": "x-unknown-state", "resumeAt": "2026-12-20T00:00:00Z"
            })))),
        ),
        event(
            "evt_unknown_author",
            &[UnknownUnionMember],
            13,
            Event::MessageAdded(MessageAdded {
                message_id: MessageId("m_3".into()),
                channel_id: channel(),
                author: Author::Unknown(raw(
                    json!({ "kind": "x-unknown-author", "routineId": "r_1" }),
                )),
                text: text("daily report"),
                attachments: List::default(),
                reply_to: None,
                edited_at: None,
                reactions: TextMap::default(),
            }),
        ),
        event(
            "evt_unknown_suspend_reason",
            &[UnknownEnumValue],
            14,
            suspended(SuspendReason::Unknown(text("x-unknown-reason"))),
        ),
        unknown_fields(),
    ]
    .into_iter()
    .chain(screens::all())
    .chain(devices::all())
    .chain(bots::all())
    .chain(update::all())
    .chain(tasks::all())
    .chain(routines::all())
    .chain(files::all())
    .collect()
}

/// A newer service added fields to a known event and to the envelope. Only this fixture is
/// written as JSON, because the current types cannot hold the extra fields.
fn unknown_fields() -> Fixture {
    let mut fixture = event(
        "evt_unknown_fields",
        &[Case::UnknownField],
        15,
        Event::MessageDelta(MessageDelta {
            message_id: MessageId("m_2".into()),
            delta: text("!"),
        }),
    );
    fixture.json["x-unknown-envelope-field"] = json!("abc");
    fixture.json["event"]["x-unknown-event-field"] = json!({ "bold": true });
    fixture
}

/// The id a client gives a fixture's command: random enough for the service, and readable.
pub fn command_id(name: &str) -> CommandId {
    CommandId(format!("{name}-0f3a9c2e7b5d"))
}

pub fn command(name: &'static str, cases: &[Case], command: Command) -> Fixture {
    let envelope = CommandEnvelope {
        command_id: command_id(name),
        command,
    };
    Fixture {
        name,
        envelope: Envelope::Command,
        cases: cases.to_vec(),
        json: to_json(&envelope),
    }
}

pub fn event(name: &'static str, cases: &[Case], seq: u64, event: Event) -> Fixture {
    let envelope = EventEnvelope {
        seq: Uint64(seq),
        at: Timestamp("2026-12-19T10:00:00Z".into()),
        event,
    };
    Fixture {
        name,
        envelope: Envelope::Event,
        cases: cases.to_vec(),
        json: to_json(&envelope),
    }
}

pub fn reply(name: &'static str, cases: &[Case], command: &str, reply: Reply) -> Fixture {
    let envelope = ReplyEnvelope {
        command_id: command_id(command),
        at: Timestamp("2026-12-19T10:00:00Z".into()),
        reply,
    };
    Fixture {
        name,
        envelope: Envelope::Reply,
        cases: cases.to_vec(),
        json: to_json(&envelope),
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value)
        .unwrap_or_else(|e| panic!("the contract cannot fail to encode: {e}"))
}

/// Text the fixtures write. Every fixture is within its bounds, so this never fails.
pub fn text<const N: usize>(s: &str) -> Text<N> {
    Text::new(s).unwrap_or_else(|e| panic!("{s:?}: {e}"))
}

pub fn list<T, const N: usize>(items: Vec<T>) -> List<T, N> {
    List::new(items).unwrap_or_else(|e| panic!("{e}"))
}

fn reactions<const N: usize>(
    entries: [(String, Reaction); N],
) -> TextMap<Reaction, REACTIONS_MAX, EMOJI_MAX> {
    TextMap::new(BTreeMap::from(entries)).unwrap_or_else(|e| panic!("{e}"))
}

pub fn raw(value: Value) -> UnknownMember {
    match value {
        Value::Object(fields) => UnknownMember(fields),
        other => panic!("an unknown member is an object, got {other}"),
    }
}

fn channel() -> ChannelId {
    ChannelId("ch_1".into())
}

fn bot() -> BotId {
    BotId("bot_1".into())
}

fn attachment(id: &str, media_type: &str, size: u64) -> AttachmentRef {
    AttachmentRef {
        attachment_id: AttachmentId(id.into()),
        media_type: text(media_type),
        size_bytes: Uint64(size),
        sha256: text("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
    }
}

fn post_message(attachments: Vec<AttachmentRef>) -> Command {
    let attachments = list(attachments);
    Command::PostMessage(PostMessage {
        channel_id: channel(),
        text: text("hello"),
        attachments,
        to: None,
    })
}

fn answer(decision: Decision) -> Command {
    Command::AnswerAuthorization(AnswerAuthorization {
        authorization_id: AuthorizationId("auth_1".into()),
        decision,
    })
}

fn task(state: TaskState) -> Event {
    Event::TaskStateChanged(TaskStateChanged {
        task_id: TaskId("t_1".into()),
        bot_id: bot(),
        state,
    })
}

fn suspended(reason: SuspendReason) -> Event {
    task(TaskState::Suspended(Suspension { reason }))
}
