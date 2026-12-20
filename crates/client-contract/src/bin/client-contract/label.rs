//! The kinds a decoded value holds, as one line: every union tag and enum value met on the way
//! down, in order, with `?` in front of one this build does not know. The TypeScript and Dart
//! checks write the same line with their own exhaustive matches, so a fixture that decodes to
//! different kinds in another language, or to an unknown case, does not go unnoticed.
//!
//! Every match here is exhaustive with no wildcard. That is what makes a new kind stop the
//! build until someone decides how to show it.
//!
//! `client-contract-check` builds this file with a `misuse` cfg to prove that the compiler
//! refuses mixed-up ids and a match that misses a kind.
#![allow(
    unexpected_cfgs,
    reason = "`misuse` is set only by the type-level checks"
)]

use client_contract::{
    Author, Command, CommandEnvelope, Decision, Event, EventEnvelope, SuspendReason, TaskState,
};
use serde_json::{Map, Value};

pub fn command(envelope: &CommandEnvelope) -> String {
    match &envelope.command {
        Command::PostMessage(_) => "postMessage".into(),
        Command::AnswerAuthorization(answer) => {
            format!("answerAuthorization {}", decision(&answer.decision))
        }
        Command::RenameBot(_) => "renameBot".into(),
        Command::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn event(envelope: &EventEnvelope) -> String {
    match &envelope.event {
        Event::MessageAdded(added) => format!("messageAdded {}", author(&added.author)),
        Event::MessageDelta(_) => "messageDelta".into(),
        Event::TaskStateChanged(changed) => {
            format!("taskStateChanged {}", task_state(&changed.state))
        }
        #[cfg(not(misuse = "missing_arm"))]
        Event::AuthorizationPending(_) => "authorizationPending".into(),
        Event::Unknown(raw) => unknown(raw, "type"),
    }
}

fn author(author: &Author) -> String {
    match author {
        Author::Person(_) => "person".into(),
        Author::Bot(_) => "bot".into(),
        Author::Unknown(raw) => unknown(raw, "kind"),
    }
}

fn task_state(state: &TaskState) -> String {
    match state {
        TaskState::Waiting => "waiting".into(),
        TaskState::Running => "running".into(),
        TaskState::Suspended(suspension) => format!("suspended {}", reason(&suspension.reason)),
        TaskState::Finished => "finished".into(),
        TaskState::Unknown(raw) => unknown(raw, "state"),
    }
}

fn decision(decision: &Decision) -> String {
    match decision {
        Decision::Approve => "approve".into(),
        Decision::Deny => "deny".into(),
        Decision::Unknown(value) => format!("?{value}"),
    }
}

fn reason(reason: &SuspendReason) -> String {
    match reason {
        SuspendReason::AwaitingAuthorization => "awaitingAuthorization".into(),
        SuspendReason::RateLimited => "rateLimited".into(),
        SuspendReason::ServerOffline => "serverOffline".into(),
        SuspendReason::Unknown(value) => format!("?{value}"),
    }
}

fn unknown(raw: &Map<String, Value>, tag: &str) -> String {
    format!(
        "?{}",
        raw.get(tag).and_then(Value::as_str).unwrap_or_default()
    )
}

/// Ids are distinct types: this does not compile. `client-contract-check` builds it with
/// `--cfg 'misuse="mixed_ids"'` and expects error E0308.
#[cfg(misuse = "mixed_ids")]
pub fn mixed_ids(channel: client_contract::ChannelId) -> client_contract::BotId {
    channel
}
