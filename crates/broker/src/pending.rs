//! Requests waiting for the owner: what a bot asked for that its rule does not allow alone.

use std::collections::VecDeque;

use node::BotId;

use crate::engine::ProjectId;
use crate::git::GitAction;

/// The most requests one bot may have waiting. A newer one pushes out its oldest.
pub const MAX_PENDING_PER_BOT: usize = 16;

/// One request waiting for the owner, in words an owner's app can show: who asked, in which
/// project, for what, from which commit, to which target, with or without force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRequest {
    pub bot: BotId,
    pub project: ProjectId,
    pub action: GitAction,
}

/// Waiting requests, oldest first. The same request asked again is kept once.
#[derive(Default)]
pub(crate) struct Pending(VecDeque<PendingRequest>);

impl Pending {
    pub(crate) fn add(&mut self, request: PendingRequest) {
        if self.0.contains(&request) {
            return;
        }
        let bot = request.bot.clone();
        if self.0.iter().filter(|r| r.bot == bot).count() >= MAX_PENDING_PER_BOT
            && let Some(oldest) = self.0.iter().position(|r| r.bot == bot)
        {
            self.0.remove(oldest);
        }
        self.0.push_back(request);
    }

    /// Takes the request off the list: the owner answered it.
    pub(crate) fn remove(&mut self, request: &PendingRequest) {
        self.0.retain(|r| r != request);
    }

    pub(crate) fn keep_reachable(&mut self, reaches: impl Fn(&BotId, &ProjectId) -> bool) {
        self.0.retain(|r| reaches(&r.bot, &r.project));
    }

    pub(crate) fn list(&self) -> Vec<PendingRequest> {
        self.0.iter().cloned().collect()
    }
}
