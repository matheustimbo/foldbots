//! The ids the connector sends, each made from an id the store of the central service keeps, so
//! that sending something again after a kill anywhere is the same command, and changes nothing.
//!
//! | Id at T3 Code | Made from |
//! |---|---|
//! | Thread | the channel and the bot |
//! | Project, when the bot's folder has none | the thread |
//! | The commands that make both | the thread |
//! | Message, and the command that sends it | the message's id |
//! | The command that sets the thread's mode | the message that needs it |
//! | The answer to a request, and the stop when none is taken | T3 Code's id of the request |
//! | The stop when the space is full | the key of the text that found it full |
//!
//! In the other direction a [`Key`] is made from T3 Code's id of the message, which can be longer
//! than a key.

use central::engine::Key;
use client_contract::{BotId, ChannelId, MessageId as OwnerMessage};
use sha2::{Digest, Sha256};

use crate::ids::{CommandId, MessageId, ProjectId, ThreadId};

/// 32 hexadecimal digits of the parts, each with its length so that no two lists of parts read the
/// same.
fn short(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    let digest = hash.finalize();
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn thread(channel: &ChannelId, bot: &BotId) -> ThreadId {
    ThreadId::new(format!(
        "foldbots-{}",
        short(&["thread", &channel.0, &bot.0])
    ))
}

pub(super) fn project(thread: &ThreadId) -> ProjectId {
    ProjectId::new(format!("foldbots-{}", short(&["project", thread.as_str()])))
}

pub(super) fn message(id: &OwnerMessage) -> MessageId {
    MessageId::new(format!("foldbots-{}", short(&["message", &id.0])))
}

/// What a command does, as part of its id: two commands for one thing never share one.
#[derive(Clone, Copy, Debug)]
pub(super) enum Does {
    MakeProject,
    MakeThread,
    Send,
    SetMode,
    Refuse,
    Stop,
}

/// The command that does this for the thing `of`, which is one of the ids above or T3 Code's own.
pub(super) fn command(does: Does, of: &str) -> CommandId {
    CommandId::new(format!(
        "foldbots-{}",
        short(&["command", &format!("{does:?}"), of])
    ))
}

/// The `n`th id for one command, from 1. T3 Code refuses an id for ever once it refused a command
/// under it, whatever comes under it later, so a command it refused goes again under the next.
pub(super) fn attempt(first: &CommandId, n: u32) -> CommandId {
    match n {
        1 => first.clone(),
        n => CommandId::new(format!("{first}.{n}")),
    }
}

/// The key of a text the bot writes. A text that changed where the owner already read it goes
/// again whole as another, the next `version` of it, from 0.
pub(super) fn text(id: &MessageId, version: u32) -> String {
    short(&["text", id.as_str(), &version.to_string()])
}

/// The `n`th key of the chain a text goes on under, from 1: see
/// [`Written::Failed`](central::engine::Written::Failed). `None` past what a key holds.
pub(super) fn link(text: &str, n: u32) -> Option<Key> {
    match n {
        1 => Key::parse(text).ok(),
        n => Key::parse(&format!("{text}.{n}")).ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(channel: &str, bot: &str) -> ThreadId {
        thread(&ChannelId(channel.into()), &BotId(bot.into()))
    }

    #[test]
    fn an_id_is_the_same_each_time_and_another_for_another_thing() {
        assert_eq!(of("c", "b"), of("c", "b"));
        for other in [of("c", "b2"), of("c2", "b"), of("cb", ""), of("", "cb")] {
            assert_ne!(of("c", "b"), other);
        }
        let of = "m";
        let ids = [
            Does::MakeProject,
            Does::MakeThread,
            Does::Send,
            Does::SetMode,
            Does::Refuse,
            Does::Stop,
        ]
        .map(|does| command(does, of));
        let distinct: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(distinct.len(), ids.len());
    }

    /// They are kept by T3 Code and by the store, so another build must make the same.
    #[test]
    fn the_ids_do_not_change_from_one_build_to_the_next() {
        let thread = of("c", "b");
        assert_eq!(thread.as_str(), "foldbots-8c914da15cba1bc10278e7e8edf71c36");
        assert_eq!(
            project(&thread).as_str(),
            "foldbots-bcf6160825bba2144a01b6428cef34f4"
        );
        let sent = message(&OwnerMessage("m".into()));
        assert_eq!(sent.as_str(), "foldbots-9e63eb3ab355805eba0377e90ccd0b9f");
        let send = command(Does::Send, "m");
        assert_eq!(send.as_str(), "foldbots-72c7d7b8760c206405bda389e56bcb7a");
        let key = text(&MessageId::new("a"), 0);
        assert_eq!(key, "6dc4cbd509b3bb9734448e1b542cf0a8");
    }

    #[test]
    fn the_longest_id_makes_a_key_with_room_for_its_chain() {
        let long = MessageId::new("m".repeat(500));
        let key = text(&long, 0);
        assert_eq!(key.len(), 32);
        assert!(link(&key, u32::MAX).is_some());
        assert_ne!(key, text(&long, 1));
        assert_eq!(link(&key, 2).expect("a key").as_str(), format!("{key}.2"));
    }
}
