//! The broker's decisions: who asked, for what, and what the broker did. Only the shape of a
//! call: never an argument, an id the bot chose, a message, or a credential.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use node::BotId;

/// The log keeps this many decisions per bot, its newest ones, so one bot can push out only its
/// own.
pub const DECISIONS_KEPT_PER_BOT: usize = 4096;

/// One tool operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    ListProjects,
    ListThreads,
    ReadThread,
    LaunchThread,
}

/// What the bot asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Asked {
    Initialize,
    Ping,
    ToolList,
    Notification,
    Tool(Operation),
    /// A tool call naming no tool this broker has. The name is the bot's text and is not kept.
    UnknownTool,
    /// Anything else on the wire: another method, a batch, a reply, bad JSON, a `GET`.
    Other,
}

/// What the broker did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    Allowed,
    Refused(Reason),
    /// A launch was allowed and sent, and the engine did not confirm it. It may have happened.
    /// Its budget or authorization stays spent.
    Unknown(Reason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The broker has no valid policy.
    NoPolicy,
    /// The policy does not name this bot.
    UnknownBot,
    NotATool,
    /// Arguments that do not fit the tool's schema exactly.
    BadArguments,
    /// The target is outside the bot's policy, or does not exist.
    OutOfScope,
    /// The bot's launch budget is spent.
    Budget,
    /// The authorization does not exist, was used, expired, was voided, or was made for another
    /// bot, target or value.
    Authorization,
    /// A message the wire does not serve.
    Wire,
    EngineFailed,
    Deadline,
    /// The call was dropped before the engine answered: the bot hung up, or its exit closed.
    Dropped,
    /// The bot already has [`crate::MAX_ENGINE_CALLS_PER_BOT`] engine calls running.
    Busy,
}

/// One decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub bot: BotId,
    pub asked: Asked,
    pub verdict: Verdict,
}

/// Each bot's newest decisions, each numbered in the order the broker made it.
#[derive(Default)]
pub(crate) struct DecisionLog(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    next: u64,
    per_bot: HashMap<BotId, VecDeque<(u64, Decision)>>,
}

impl DecisionLog {
    pub(crate) fn record(&self, bot: &BotId, asked: Asked, verdict: Verdict) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let number = kept.next;
        kept.next += 1;
        let log = kept.per_bot.entry(bot.clone()).or_default();
        if log.len() == DECISIONS_KEPT_PER_BOT {
            log.pop_front();
        }
        log.push_back((
            number,
            Decision {
                bot: bot.clone(),
                asked,
                verdict,
            },
        ));
    }

    /// Every bot's kept decisions, oldest first.
    pub(crate) fn snapshot(&self) -> Vec<Decision> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all: Vec<&(u64, Decision)> = kept.per_bot.values().flatten().collect();
        all.sort_unstable_by_key(|(number, _)| *number);
        all.into_iter()
            .map(|(_, decision)| decision.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_can_push_out_only_its_own_decisions() {
        let log = DecisionLog::default();
        let (green, blue) = (BotId::new("green"), BotId::new("blue"));
        log.record(&blue, Asked::Initialize, Verdict::Allowed);
        for _ in 0..5 {
            log.record(&green, Asked::Ping, Verdict::Allowed);
        }
        for _ in 0..DECISIONS_KEPT_PER_BOT {
            log.record(&green, Asked::ToolList, Verdict::Allowed);
        }
        log.record(&blue, Asked::Notification, Verdict::Allowed);

        let kept = log.snapshot();
        let of = |bot: &BotId| kept.iter().filter(|d| d.bot == *bot).count();
        assert_eq!(of(&green), DECISIONS_KEPT_PER_BOT);
        assert_eq!(of(&blue), 2);
        assert!(
            !kept.iter().any(|d| d.asked == Asked::Ping),
            "green's oldest go"
        );
        // Oldest first, across bots.
        assert_eq!(kept.first().map(|d| d.asked), Some(Asked::Initialize));
        assert_eq!(kept.last().map(|d| d.asked), Some(Asked::Notification));
    }
}
