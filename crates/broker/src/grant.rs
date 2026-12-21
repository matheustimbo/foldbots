//! Authorizations: the owner's one-time permission for one launch or one git action, with exact
//! values.

use std::collections::HashMap;
use std::fmt;

use node::BotId;
use tokio::time::Instant;

use crate::engine::{Launch, ProjectId};
use crate::git::GitAction;

/// The most authorizations pending at once, across all bots.
pub const MAX_PENDING_AUTHORIZATIONS: usize = 1024;

/// Names one authorization. Random, so a bot cannot guess one it was not given.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AuthorizationId(String);

impl AuthorizationId {
    fn random() -> Self {
        Self(uuid::Uuid::new_v4().simple().to_string())
    }

    /// The text to hand to the bot, which passes it back in the call it was made for.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Shows no value: the id is a capability.
impl fmt::Debug for AuthorizationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AuthorizationId(..)")
    }
}

/// What one authorization allows: every value of it, compared whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Granted {
    Launch(Launch),
    Git {
        project: ProjectId,
        action: GitAction,
    },
}

impl Granted {
    fn project(&self) -> &ProjectId {
        match self {
            Granted::Launch(launch) => &launch.project,
            Granted::Git { project, .. } => project,
        }
    }
}

struct Grant {
    bot: BotId,
    what: Granted,
    until: Instant,
}

/// Pending authorizations. A grant leaves the map when used, when it expires, or when its bot
/// loses access to its project, and nothing brings it back.
#[derive(Default)]
pub(crate) struct Grants(HashMap<AuthorizationId, Grant>);

impl Grants {
    /// `None` when [`MAX_PENDING_AUTHORIZATIONS`] are pending.
    pub(crate) fn issue(
        &mut self,
        bot: BotId,
        what: Granted,
        until: Instant,
    ) -> Option<AuthorizationId> {
        let now = Instant::now();
        self.0.retain(|_, grant| grant.until > now);
        if self.0.len() >= MAX_PENDING_AUTHORIZATIONS {
            return None;
        }
        let id = AuthorizationId::random();
        self.0.insert(id.clone(), Grant { bot, what, until });
        Some(id)
    }

    /// Spends the grant named `id` if it was made for this bot and exactly these values and has
    /// not expired. A grant offered with another bot or other values stays as it was.
    pub(crate) fn consume(&mut self, id: &str, bot: &BotId, what: &Granted) -> bool {
        let key = AuthorizationId(id.to_owned());
        let fits = self.0.get(&key).is_some_and(|grant| {
            grant.bot == *bot && grant.what == *what && grant.until > Instant::now()
        });
        fits && self.0.remove(&key).is_some()
    }

    /// Voids every grant whose bot no longer reaches its project.
    pub(crate) fn keep_reachable(&mut self, reaches: impl Fn(&BotId, &ProjectId) -> bool) {
        self.0
            .retain(|_, grant| reaches(&grant.bot, grant.what.project()));
    }
}
