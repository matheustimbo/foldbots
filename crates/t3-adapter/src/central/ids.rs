//! The ids the connector sends, each made from an id the store of the central service keeps, so
//! that sending something again after a kill anywhere is the same command, and changes nothing.
//!
//! | Id at T3 Code | Made from |
//! |---|---|
//! | Thread | the channel and the bot, the folder's number from the bot's second on, and a number once the ones before it were deleted |
//! | Project, when the bot's folder has none | the thread |
//! | The commands that make both | the thread |
//! | Message, and the command that sends it | the message's id, and the bot in a channel that others are in too |
//! | The same in the bot's second folder, or a later one | the message's id in the folder before |
//! | The message that has the bot go on with a task, and the command that sends it | the message that began the task, the bot, and the number of the try |
//! | The commands that put the thread's instance, mode and title right | the thread, and when it last changed |
//! | The owner's answer to a request, and this program's refusal of one | the thread, and T3 Code's id of the request |
//! | The message that an answer goes as, and the command that sends it | the same |
//! | What puts a question aside whose answer went, once T3 Code refused that too often | the same, and the moment: once more does no harm |
//! | The end of a turn, for a request it waits for | the thread, and T3 Code's id of the request |
//! | The end of a turn, for any other reason | T3 Code's id of the turn |
//! | The stop of a thread, for a turn without an id | the thread, and when it last changed |
//! | What lets a thread go on after a turn that was stopped for its mode | T3 Code's id of the turn |
//! | A message that goes again since its turn never began, and the command that sends it | T3 Code's id of the message |
//! | The stop of a thread whose bot is paused or was removed, or for a turn in a mode in which the bot does not ask | the thread, and the moment: once more does no harm |
//! | The stop of a thread whose bot left the channel, and the end of a session | the thread or the session, and the moment, as above |
//! | What keeps T3 Code from going on with a turn after the usage limit | T3 Code's id of the turn |
//! | What lets a thread go on whose bot was resumed | the thread, and the id of that delivery |
//! | What puts the thread of a folder the bot left in the archive | the thread |
//!
//! A command's id is of one thread. T3 Code refuses it for another, so one made from the owner's
//! message says that the bot got the message in a thread it was in before.
//!
//! In the other direction a [`Key`] is made from T3 Code's id of the message or of the request, which
//! can be longer than a key.

use central::engine::{Key, Turn};
use client_contract::{BotId, ChannelId, MessageId as OwnerMessage};
use sha2::{Digest, Sha256};

use crate::ids::{CommandId, MessageId, ProjectId, RuntimeRequestId, ThreadId};

/// What every id begins with that goes to T3 Code.
pub(super) const OURS: &str = "foldbots-";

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

/// The bot's `n`th thread in this generation of it, from 1. T3 Code never makes a thread again under the id of
/// one that was deleted, so the bot goes on in the next. A generation has a folder of its own and remembers
/// nothing of the one before, so it has threads of its own too. Those of the first are as they were before
/// there was a second.
pub(super) fn thread(channel: &ChannelId, bot: &BotId, generation: u64, n: u32) -> ThreadId {
    let (channel, bot) = (&*channel.0, &*bot.0);
    let id = match (generation, n) {
        (1, 1) => short(&["thread", channel, bot]),
        (1, n) => short(&["thread", channel, bot, &n.to_string()]),
        (g, n) => short(&["elsewhere", channel, bot, &g.to_string(), &n.to_string()]),
    };
    ThreadId::new(format!("{OURS}{id}"))
}

/// The `n`th project for a thread, from 1: the ones before it were deleted.
pub(super) fn project(thread: &ThreadId, n: u32) -> ProjectId {
    let id = match n {
        1 => short(&["project", thread.as_str()]),
        n => short(&["project", thread.as_str(), &n.to_string()]),
    };
    ProjectId::new(format!("{OURS}{id}"))
}

/// One message of the owner's goes to several bots, to each as another.
pub(super) fn to_one(id: &OwnerMessage, bot: &BotId) -> OwnerMessage {
    OwnerMessage(short(&["to", &id.0, &bot.0]))
}

/// The owner's message to a bot in this generation of it.
pub(super) fn message(id: &OwnerMessage, generation: u64) -> MessageId {
    let first = MessageId::new(format!("{OURS}{}", short(&["message", &id.0])));
    moved(&first, generation.saturating_sub(1))
}

/// The message that goes in place of this one to a bot that went to another folder so many times since. It has
/// the id that the owner's message has there, so that one which goes both ways is there once.
pub(super) fn moved(id: &MessageId, times: u64) -> MessageId {
    let next =
        |id: MessageId, _| MessageId::new(format!("{OURS}{}", short(&["moved", id.as_str()])));
    (0..times).fold(id.clone(), next)
}

/// The command that sends the owner's message.
pub(super) fn send(id: &OwnerMessage, generation: u64) -> CommandId {
    match generation {
        1 => command(Does::Send, &id.0),
        g => command(Does::Send, message(id, g).as_str()),
    }
}

/// The message that has the bot go on with a task, for this new try of it.
pub(super) fn new_try(turn: &Turn, bot: &BotId) -> OwnerMessage {
    let attempt = turn.attempt.to_string();
    OwnerMessage(short(&["go on", &turn.message.0, &bot.0, &attempt]))
}

/// Every message that can have begun this turn of the bot's in this generation of it. In a channel that others are in too, the owner's
/// goes to each as another.
pub(super) fn of_turn(turn: &Turn, bot: &BotId, generation: u64) -> Vec<MessageId> {
    let sent = sent_as(turn, bot);
    let sent = sent.iter().map(|id| message(id, generation));
    sent.flat_map(|id| [again(&id), id]).collect()
}

/// What this program can have sent to begin it.
pub(super) fn sent_as(turn: &Turn, bot: &BotId) -> Vec<OwnerMessage> {
    match turn.attempt {
        1 => vec![turn.message.clone(), to_one(&turn.message, bot)],
        _ => vec![new_try(turn, bot)],
    }
}

/// A thread that nothing ever makes.
pub(super) fn no_thread() -> ThreadId {
    ThreadId::new("foldbots-none")
}

/// The message that goes in place of this one, whose turn was stopped before it began.
pub(super) fn again(id: &MessageId) -> MessageId {
    MessageId::new(format!("{OURS}{}", short(&["again", id.as_str()])))
}

/// A request of the bot, for the central service and in the ids of what is told to T3 Code about it.
/// The thread is in it: T3 Code looks a request up by both, and takes a command's id for one thread.
pub(super) fn request(thread: &ThreadId, id: &RuntimeRequestId) -> Key {
    let id = short(&["request", thread.as_str(), id.as_str()]);
    Key::parse(&id).unwrap_or_else(|_| unreachable!("32 hexadecimal digits are a key"))
}

/// The message that the owner's answer to this request goes as, where it does not go as an answer.
pub(super) fn answer(request: &Key) -> OwnerMessage {
    OwnerMessage(format!("answer {}", request.as_str()))
}

/// What T3 Code begins the id of the message with that it makes itself of an answer to a question that no turn
/// waits for. Its id of the request follows, and nothing after that.
const ASYNC_ANSWER: &str = "async-answer:";

/// The request that a message answers which T3 Code made itself.
pub(super) fn answered_there(message: &MessageId) -> Option<RuntimeRequestId> {
    let request = message.as_str().strip_prefix(ASYNC_ANSWER)?;
    Some(RuntimeRequestId::new(request))
}

/// What a command does, as part of its id: two commands for one thing never share one.
#[derive(Clone, Copy, Debug)]
pub(super) enum Does {
    MakeProject,
    MakeThread,
    Send,
    SetSelection,
    SetMode,
    KeepTitle,
    TakeBack,
    Refuse,
    Answer,
    Stop,
    Hush,
    GoOn,
    Again,
    Detach,
    Archive,
    StayAfterLimit,
}

/// The command that does this for the thing `of`, which is one of the ids above or T3 Code's own.
pub(super) fn command(does: Does, of: &str) -> CommandId {
    CommandId::new(format!(
        "{OURS}{}",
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
        thread(&ChannelId(channel.into()), &BotId(bot.into()), 1, 1)
    }

    #[test]
    fn an_id_is_the_same_each_time_and_another_for_another_thing() {
        assert_eq!(of("c", "b"), of("c", "b"));
        for other in [of("c", "b2"), of("c2", "b"), of("cb", ""), of("", "cb")] {
            assert_ne!(of("c", "b"), other);
        }
        let next = |g, n| thread(&ChannelId("c".into()), &BotId("b".into()), g, n);
        let threads: std::collections::BTreeSet<_> = [1, 2, 3, 12]
            .into_iter()
            .flat_map(|g| [1, 2, 3, 12].map(|n| next(g, n).as_str().to_owned()))
            .collect();
        assert_eq!(threads.len(), 16);
        assert_ne!(project(&next(1, 1), 1), project(&next(1, 1), 2));
        let m = OwnerMessage("m".into());
        assert_eq!(message(&m, 3), moved(&message(&m, 1), 2));
        assert_eq!(message(&m, 3), moved(&message(&m, 2), 1));
        assert_ne!(message(&m, 1), message(&m, 2));
        assert_ne!(send(&m, 1), send(&m, 2));
        let of = "m";
        let ids = [
            Does::MakeProject,
            Does::MakeThread,
            Does::Send,
            Does::SetSelection,
            Does::SetMode,
            Does::KeepTitle,
            Does::TakeBack,
            Does::Refuse,
            Does::Answer,
            Does::Stop,
            Does::Hush,
            Does::GoOn,
            Does::Again,
            Does::Detach,
            Does::Archive,
            Does::StayAfterLimit,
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
            project(&thread, 1).as_str(),
            "foldbots-bcf6160825bba2144a01b6428cef34f4"
        );
        let sent = message(&OwnerMessage("m".into()), 1);
        assert_eq!(sent.as_str(), "foldbots-9e63eb3ab355805eba0377e90ccd0b9f");
        let to = |bot: &str| to_one(&OwnerMessage("m".into()), &BotId(bot.into()));
        assert_eq!(to("b").0, "d4bc02c32826424192a70399b7d9e925");
        assert_ne!(to("b"), to("b2"));
        let send = send(&OwnerMessage("m".into()), 1);
        assert_eq!(send.as_str(), "foldbots-72c7d7b8760c206405bda389e56bcb7a");
        let key = text(&MessageId::new("a"), 0);
        assert_eq!(key, "6dc4cbd509b3bb9734448e1b542cf0a8");
        let asked =
            |thread: &str, id: &str| request(&ThreadId::new(thread), &RuntimeRequestId::new(id));
        assert_eq!(asked("t", "r").as_str(), "6e1015bb913844948969037c5994c9a5");
        let sent = message(&answer(&asked("t", "r")), 1);
        assert_eq!(sent.as_str(), "foldbots-2035824896f3887b023ae22af75d0ae2");
        // T3 Code may name a request in two threads alike.
        assert_ne!(asked("t", "r"), asked("t2", "r"));
        assert_ne!(asked("t", "r"), asked("t", "r2"));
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
