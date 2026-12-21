//! The contract between the FoldBots service and its clients.
//!
//! A client sends [`CommandEnvelope`]s and renders the stream of [`EventEnvelope`]s it receives.
//! Every rule lives in the service. The web client (TypeScript) and the mobile client (Dart) use
//! types generated from this crate, by way of the committed `schema.json`. The desktop client
//! uses this crate directly. The crate's `README.md` says how to change the contract.
//!
//! # The wire
//!
//! JSON text. Field names are camelCase. A union carries its kind in a tag field (`type`,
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
//! | Space | The privacy boundary. Every project in the engine belongs to one space. Nothing crosses spaces without the person's choice. |
//! | Bot | An identity with a name, a persona, and a policy. |
//! | Presence | A bot in one space, on one machine. Each presence has its own model access, confinement, state folder, and socket. It is the unit of isolation. |
//! | Channel | An endless conversation between a person and one or more bots. |
//! | Segment | An engine conversation that holds one stretch of a channel. A channel moves to a new segment when the model's context fills up. A client never sees the move: a channel reads as one history. |
//! | Source | Where a message or an attachment lives in the engine. The bot sees a short reference, and the service resolves it. |
//! | Note | A preference or a correction a bot saved. The service stamps its date and source and puts it in front of every new session. |
//! | Task | Autonomous work in steps that must finish even if the machine running it dies. An ordinary reply in a channel is not a task. |
//! | EffectDestination | An outside system a task changes. Each one is classed by how it recognizes a repeated effect. |
//! | Authorization | A one-time permission from a person, bound to a bot, a conversation, an operation, and a value, with an expiry. |
//! | Request | Something a bot asks its owner and waits on: a permission or questions. It names the answers it takes. The first answer wins, from any client or from the engine's own app. |
//! | Routine | A schedule or a trigger that creates work for the bot responsible for it. |
//! | Device | A phone or a browser registered to receive push notifications. |

mod bot;
mod bounded;
pub mod bounds;
mod command;
mod event;
mod message;
mod open;
mod request;
mod scalar;

pub use bot::*;
pub use bounded::{List, OverBound, Text, TextMap};
pub use command::*;
pub use event::*;
pub use message::*;
pub use request::*;
pub use scalar::*;

/// The version of this contract. It grows by one whenever the recorded fixtures change, and
/// every older version's fixtures must still decode. See the crate's `README.md`.
pub const CONTRACT_VERSION: u32 = 2;

/// The JSON Schema of the contract, as committed in `schema.json`. TypeScript and Dart are
/// generated from it.
pub fn schema() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<CommandEnvelope>();
    generator.subschema_for::<EventEnvelope>();
    let mut defs = generator.take_definitions(true);
    defs.values_mut().for_each(exclude_known_tags);
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$comment": "Generated from crates/client-contract by `mise run client-contract-gen`. Do not edit.",
        "title": "FoldBots client contract",
        "x-contract-version": CONTRACT_VERSION,
        "x-roots": ["CommandEnvelope", "EventEnvelope"],
        "$defs": defs,
    })
}

/// schemars writes the `Unknown` member of a union as any object, so a schema validator would
/// take a malformed known member, or one without a tag, as unknown. This narrows it to an object
/// whose tag is a string that no known member has, which is what each union's `Deserialize` does.
fn exclude_known_tags(def: &mut serde_json::Value) {
    use serde_json::{Value, json};
    let Some(Value::Array(members)) = def.get_mut("anyOf") else {
        return;
    };
    let tags: Vec<(String, Value)> = members
        .iter()
        .filter_map(|m| m.get("properties")?.as_object())
        .flat_map(|props| props.iter())
        .filter_map(|(prop, p)| Some((prop.clone(), p.get("const")?.clone())))
        .collect();
    let Some((tag, _)) = tags.first() else {
        return;
    };
    let known: Vec<Value> = tags.iter().map(|(_, value)| value.clone()).collect();
    for member in members.iter_mut() {
        if member.get("additionalProperties") == Some(&Value::Bool(true)) {
            member["required"] = json!([tag]);
            member["properties"] = json!({ tag: { "type": "string", "not": { "enum": known } } });
        }
    }
}
