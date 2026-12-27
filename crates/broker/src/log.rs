//! The broker's decisions: who asked, for what, and what the broker did. Only the shape of a
//! call: never an argument, an id the bot chose, a message, or a credential. A git call may add a
//! [`Detail`] for the owner: the protected paths an import or a publish touches, which the bot's
//! commits name, or what a remote answered a push. A detail is bounded, and every character that
//! would hide or change how the text around it reads shows as `?`: as of Unicode 16.0, general
//! categories Cc, Cf, Zl, Zp, Zs but for U+0020, every Default_Ignorable_Code_Point, and U+2800
//! (see [`crate::git::for_owner`]).

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use node::BotId;

use crate::git::GitError;

/// The log keeps this many of a bot's other decisions, its newest ones, so one bot can push out
/// only its own.
pub const DECISIONS_KEPT_PER_BOT: usize = 4096;
/// The log keeps this many of a bot's calls that changed or may have changed state, allowed or
/// [`Verdict::Unknown`]: launches, imports and publishes, in a ring of their own. Reads,
/// refusals and pings never push one out.
pub const LAUNCHES_KEPT_PER_BOT: usize = 4096;

/// One tool operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    ListProjects,
    ListThreads,
    ReadThread,
    LaunchThread,
    ImportBranch,
    PublishBranch,
    TaskSteps,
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
    /// An unfiltered listing was answered without the projects the engine failed on, the reason
    /// being the first failure's.
    Partial(Reason),
    /// A git call waits for the owner's grant. It changed nothing.
    Pending,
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
    /// The git tool did not carry the call out.
    Git(GitError),
    /// The remote refused a push.
    RemoteRejected,
}

/// What the owner should know of a git call beyond its verdict. Its text comes from the bot's
/// commits or from the remote, so it is for the owner's eyes, never the bot's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// The protected paths an import changed that the owner's branches do not have, as
    /// [`crate::git::reported_paths`] shows them.
    Imported { touched_protected: Vec<String> },
    /// Why a publish the rule would have let through waits: the protected paths it would bring
    /// that the owner's branches do not have, shown the same way.
    Unseen { touched_protected: Vec<String> },
    /// What the remote printed for a push, as [`crate::git::for_owner`] shows it, at most
    /// [`crate::git::MAX_REMOTE_SAID`] characters.
    Remote { said: String },
}

/// One decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub bot: BotId,
    pub asked: Asked,
    pub verdict: Verdict,
    pub detail: Option<Detail>,
}

impl Decision {
    /// A launch, import or publish that may have been carried out.
    fn may_have_changed_state(&self) -> bool {
        matches!(
            self.asked,
            Asked::Tool(
                Operation::LaunchThread | Operation::ImportBranch | Operation::PublishBranch
            )
        ) && matches!(self.verdict, Verdict::Allowed | Verdict::Unknown(_))
    }
}

/// Each bot's newest decisions, each numbered in the order the broker made it.
#[derive(Default)]
pub(crate) struct DecisionLog(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    next: u64,
    per_bot: HashMap<BotId, Rings>,
}

/// One bot's two rings.
#[derive(Default)]
struct Rings {
    launches: VecDeque<(u64, Decision)>,
    others: VecDeque<(u64, Decision)>,
}

impl DecisionLog {
    pub(crate) fn record(&self, bot: &BotId, asked: Asked, verdict: Verdict) {
        self.record_with(bot, asked, verdict, None);
    }

    pub(crate) fn record_with(
        &self,
        bot: &BotId,
        asked: Asked,
        verdict: Verdict,
        detail: Option<Detail>,
    ) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let number = kept.next;
        kept.next += 1;
        let decision = Decision {
            bot: bot.clone(),
            asked,
            verdict,
            detail,
        };
        let rings = kept.per_bot.entry(bot.clone()).or_default();
        let (ring, size) = if decision.may_have_changed_state() {
            (&mut rings.launches, LAUNCHES_KEPT_PER_BOT)
        } else {
            (&mut rings.others, DECISIONS_KEPT_PER_BOT)
        };
        if ring.len() == size {
            ring.pop_front();
        }
        ring.push_back((number, decision));
    }

    /// Every bot's kept decisions, oldest first.
    pub(crate) fn snapshot(&self) -> Vec<Decision> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all: Vec<&(u64, Decision)> = kept
            .per_bot
            .values()
            .flat_map(|rings| rings.launches.iter().chain(&rings.others))
            .collect();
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

    #[test]
    fn a_bot_cannot_push_its_launches_out_with_other_calls() {
        let log = DecisionLog::default();
        let green = BotId::new("green");
        let launch = Asked::Tool(Operation::LaunchThread);
        log.record(&green, launch, Verdict::Unknown(Reason::Dropped));
        log.record(&green, launch, Verdict::Allowed);
        log.record(&green, launch, Verdict::Refused(Reason::Budget));
        for _ in 0..5000 {
            log.record(&green, Asked::Ping, Verdict::Allowed);
        }
        let kept = log.snapshot();
        let shapes: Vec<_> = kept.iter().take(2).map(|d| (d.asked, d.verdict)).collect();
        assert_eq!(
            shapes,
            [
                (launch, Verdict::Unknown(Reason::Dropped)),
                (launch, Verdict::Allowed)
            ],
            "the launches that may have changed state stay, oldest first"
        );
        assert_eq!(kept.len(), 2 + DECISIONS_KEPT_PER_BOT);
        assert!(kept[2..].iter().all(|d| d.asked == Asked::Ping));
    }

    #[test]
    fn a_bot_pushes_out_only_its_own_oldest_launches() {
        let log = DecisionLog::default();
        let green = BotId::new("green");
        let launch = Asked::Tool(Operation::LaunchThread);
        log.record(&green, launch, Verdict::Unknown(Reason::Deadline));
        for _ in 0..LAUNCHES_KEPT_PER_BOT {
            log.record(&green, launch, Verdict::Allowed);
        }
        let kept = log.snapshot();
        assert_eq!(kept.len(), LAUNCHES_KEPT_PER_BOT);
        assert!(kept.iter().all(|d| d.verdict == Verdict::Allowed));
    }
}
