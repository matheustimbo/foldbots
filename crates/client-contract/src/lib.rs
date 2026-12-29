//! The contract between the FoldBots service and its clients.
//!
//! A client sends [`CommandEnvelope`]s, and reads [`ServiceFrame`]s: the space's history as
//! [`EventEnvelope`]s, and one [`ReplyEnvelope`] for each command it sent.
//! Before it connects, a device proves itself over HTTP, with the bodies in `entry.rs`.
//! Every rule lives in the service. The web client (TypeScript) and the mobile client (Dart) use
//! types generated from this crate, by way of the committed `schema.json`. The desktop client
//! uses this crate directly. The crate's `README.md` says how to change the contract.
//!
//! # The wire
//!
//! UTF-8 JSON text, at most [`FRAME_BYTES_MAX`](bounds::FRAME_BYTES_MAX) bytes a frame. A frame is
//! read from its text with `from_text`, which scans the whole text before any part is decoded
//! (see `frame.rs`). Field names are camelCase. A union carries its kind in a tag field (`type`,
//! `kind`, or `state`). A [`Uint64`] travels as a decimal string. An optional field is absent
//! when it has no value: a writer never sends it as `null`, and a reader takes `null` as
//! absent. A nullable field is always present and travels as `null` when it has no value.
//!
//! # Forward compatibility
//!
//! An older build must keep working when a newer one talks to it. Every union and every enum
//! has an `Unknown` case, in all three languages:
//!
//! - A union member with a tag this build does not know decodes to `Unknown`, which keeps
//!   every field that arrived. This holds for commands, events, and nested unions.
//! - An enum value this build does not know decodes to `Unknown`, which keeps the value.
//! - An unknown field in a known member is ignored.
//!
//! None of these fails the envelope. A member with a known tag that is malformed does fail,
//! with an error that names the member. So does a member without a tag.
//!
//! # Glossary
//!
//! Each name means one thing, here and in every client.
//!
//! | Name | Meaning |
//! |---|---|
//! | Engine | What runs a bot's sessions and keeps the original conversations. The service talks to it through one adapter. A client never sees it, nor any of its names. |
//! | Space | The privacy boundary. Every project in the engine belongs to one space. Nothing crosses spaces without the person's choice. From version 5 the owner can have several. They share one history and one state, and each bot and each channel is in one of them. |
//! | Bot | An identity with a name, a persona, and a policy. |
//! | Presence | A bot in one space, on one machine. Each presence has its own model access, confinement, state folder, and socket. It is the unit of isolation. |
//! | Channel | An endless conversation between a person and one or more bots. |
//! | Segment | An engine conversation that holds one stretch of a channel. A channel moves to a new segment when the model's context fills up. A client never sees the move: a channel reads as one history. |
//! | Source | Where a message or an attachment lives in the engine. The bot sees a short reference, and the service resolves it. |
//! | Note | A preference or a correction a bot saved. The service stamps its date and source and puts it in front of every new session. |
//! | Task | Autonomous work in steps that must finish even if the machine running it dies. An ordinary reply in a channel is not a task. It becomes one, from version 7, when the bot says its steps. |
//! | EffectDestination | An outside system a task changes. Each one is classed by how it recognizes a repeated effect. |
//! | Authorization | A one-time permission from a person, bound to a bot, a conversation, an operation, and a value, with an expiry. |
//! | Request | Something a bot asks its owner and waits on: a permission or questions. It names the answers it takes. The first answer wins, from any client or from the engine's own app. |
//! | Routine | A schedule or a trigger that creates work for the bot responsible for it. From version 8, by the days of the week and one time. |
//! | Run | One time a routine ran, or should have. One that began is a message in the conversation, and a task. |
//! | Computer | The machine the bots and their folders are on. The service asks it, and it can be out of reach while the service is there. |
//! | Ability | A part of the contract the service does now. A client shows the rest closed. |
//! | Update | Bringing the version of FoldBots the computer follows, in place of the one that runs. The computer does it. A client only says yes to the offer it shows. |
//! | Device | A browser or an app the owner authorised, by a link that works once. The service knows it by a credential, and it is the client: its `ClientId` names both. |

mod blank;
mod bot;
mod bounded;
pub mod bounds;
mod command;
mod connection;
mod device;
mod entry;
mod event;
mod file;
mod folder;
mod frame;
mod label;
mod message;
mod open;
mod reply;
mod request;
mod routine;
mod scalar;
mod task;
mod update;

pub use blank::{BLANK, is_blank};
pub use bot::*;
pub use bounded::{List, OverBound, Text, TextMap};
pub use command::*;
pub use connection::*;
pub use device::*;
pub use entry::*;
pub use event::*;
pub use file::*;
pub use folder::*;
pub use frame::FrameError;
pub use label::{is_label, is_one_line, is_plain};
pub use message::*;
pub use open::UnknownMember;
pub use reply::*;
pub use request::*;
pub use routine::*;
pub use scalar::*;
pub use task::*;
pub use update::*;

/// The version of this contract. It grows by one whenever the recorded fixtures change, and
/// every older version's fixtures must still decode. See the crate's `README.md`.
pub const CONTRACT_VERSION: u32 = 10;

/// The JSON Schema of the contract, as committed in `schema.json`. TypeScript and Dart are
/// generated from it.
pub fn schema() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<CommandEnvelope>();
    generator.subschema_for::<ServiceFrame>();
    generator.subschema_for::<CloseReason>();
    generator.subschema_for::<PairRequest>();
    generator.subschema_for::<SessionRequest>();
    generator.subschema_for::<PairAnswer>();
    generator.subschema_for::<EntryRefused>();
    generator.subschema_for::<FileRequest>();
    let mut defs = generator.take_definitions(true);
    for (name, def) in defs.iter_mut() {
        open_member(name, def);
    }
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$comment": "Generated from crates/client-contract by `mise run client-contract-gen`. Do not edit.",
        "title": "FoldBots client contract",
        "x-contract-version": CONTRACT_VERSION,
        "x-roots": [
            "CommandEnvelope", "ServiceFrame", "EventEnvelope", "ReplyEnvelope",
            "PairRequest", "SessionRequest", "PairAnswer", "EntryRefused", "FileRequest",
        ],
        "x-frame": {
            "maxBytes": bounds::FRAME_BYTES_MAX,
            "maxDepth": bounds::FRAME_DEPTH_MAX,
        },
        "x-connection": {
            "subprotocol": SUBPROTOCOL,
            "clientKeyPrefix": CLIENT_KEY_PREFIX,
            "clientKeyMin": CLIENT_KEY_MIN,
            "clientKeyMax": CLIENT_KEY_MAX,
            "pingAfterMs": PING_AFTER_MS,
            "giveUpAfterMs": GIVE_UP_AFTER_MS,
            "giveUpAfterMaxMs": GIVE_UP_AFTER_MAX_MS,
        },
        "x-blank": BLANK,
        "$defs": defs,
    })
}

/// The bound of each union's unknown member, by the union's name. Each union's `Deserialize`
/// checks the same one.
fn unknown_bound(union: &str) -> bounds::UnknownBound {
    use bounds::*;
    match union {
        "Command" => UNKNOWN_COMMAND,
        "Event" => UNKNOWN_EVENT,
        "Reply" => UNKNOWN_REPLY,
        "Author" => UNKNOWN_AUTHOR,
        "TaskState" => UNKNOWN_TASK_STATE,
        "TaskOrigin" => UNKNOWN_TASK_ORIGIN,
        "TaskOutcome" => UNKNOWN_TASK_OUTCOME,
        "RoutineSchedule" => UNKNOWN_ROUTINE_SCHEDULE,
        "RoutineState" => UNKNOWN_ROUTINE_STATE,
        "RunProgress" => UNKNOWN_RUN_PROGRESS,
        "Resolution" => UNKNOWN_RESOLUTION,
        "RequestDetail" => UNKNOWN_REQUEST_DETAIL,
        "RequestReply" => UNKNOWN_REQUEST_REPLY,
        "DeviceLinkEnding" => UNKNOWN_DEVICE_LINK_ENDING,
        "FolderChoice" => UNKNOWN_FOLDER_CHOICE,
        other => panic!("the union {other} has no bound for its unknown member in lib.rs"),
    }
}

/// Writes what each union's `Deserialize` does with an unknown member into its schema: the tag
/// is one no known member has, and the member fits the union's bound.
fn open_member(name: &str, def: &mut serde_json::Value) {
    if let Some(open) = exclude_known_tags(def) {
        let bound = unknown_bound(name);
        open["x-maxDepth"] = bound.depth.into();
        open["x-maxWeight"] = bound.weight.into();
    }
}

/// schemars writes the `Unknown` member of a union as any object, so a schema validator would
/// take a malformed known member, or one without a tag, as unknown. This narrows it to an object
/// whose tag is a string that no known member has, which is what each union's `Deserialize` does.
/// Returns the unknown member, or `None` when `def` is not a union.
fn exclude_known_tags(def: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
    use serde_json::{Value, json};
    let Some(Value::Array(members)) = def.get_mut("anyOf") else {
        return None;
    };
    let tags: Vec<(String, Value)> = members
        .iter()
        .filter_map(|m| m.get("properties")?.as_object())
        .flat_map(|props| props.iter())
        .filter_map(|(prop, p)| Some((prop.clone(), p.get("const")?.clone())))
        .collect();
    let (tag, _) = tags.first()?;
    let known: Vec<Value> = tags.iter().map(|(_, value)| value.clone()).collect();
    let open = members
        .iter_mut()
        .find(|member| member.get("additionalProperties") == Some(&Value::Bool(true)))?;
    open["required"] = json!([tag]);
    open["properties"] = json!({ tag: { "type": "string", "not": { "enum": known } } });
    Some(open)
}
