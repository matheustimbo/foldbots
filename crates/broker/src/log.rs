//! The broker's decisions: who asked, for what, and what the broker did. Only the shape of a
//! call: never an argument, an id the bot chose, a message, or a credential.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use node::BotId;

/// The log keeps this many decisions, the newest last.
pub const DECISIONS_KEPT: usize = 4096;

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

#[derive(Default)]
pub(crate) struct DecisionLog(Mutex<VecDeque<Decision>>);

impl DecisionLog {
    pub(crate) fn record(&self, bot: &BotId, asked: Asked, verdict: Verdict) {
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if log.len() == DECISIONS_KEPT {
            log.pop_front();
        }
        log.push_back(Decision {
            bot: bot.clone(),
            asked,
            verdict,
        });
    }

    pub(crate) fn snapshot(&self) -> Vec<Decision> {
        let log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log.iter().cloned().collect()
    }
}
