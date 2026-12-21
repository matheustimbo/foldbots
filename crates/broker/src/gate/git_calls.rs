//! The git calls: find the commit, decide by the bot's rule and the owner's grants, then let the
//! git port carry out exactly what was decided.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use node::BotId;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};

use super::{Broker, Entry};
use crate::engine::{Engine, ProjectId, Slot};
use crate::git::{
    Charge, CommitId, Git, GitAction, GitError, Import, MAX_REMOTE_SAID, Namespace, PORT_GRACE,
    Publish, for_owner, reported_paths,
};
use crate::grant::Granted;
use crate::log::{Detail, Reason, Verdict};
use crate::pending::PendingRequest;
use crate::policy::Seen;
use crate::tools::{GitCall, GitRequest};

/// The window over which a bot's free imports are counted against its budget.
const DAY: Duration = Duration::from_secs(24 * 3600);
/// The step of that window: imports within one step are counted together.
const STEP: Duration = Duration::from_secs(3600);

/// What the gate made of a git call once the commit was known.
enum Decided {
    /// It goes; `free` when no grant was spent on it.
    Go {
        free: bool,
    },
    Pending,
}

/// What the port said before a call the rule would free can go.
enum Said {
    Namespace(Namespace),
    Unseen(Vec<String>),
}

/// The bytes each bot's free imports brought, in steps of [`STEP`] over the last [`DAY`].
#[derive(Default)]
pub(super) struct FreeImports(HashMap<BotId, VecDeque<(Instant, u64)>>);

impl FreeImports {
    fn steps(&mut self, bot: &BotId, now: Instant) -> &mut VecDeque<(Instant, u64)> {
        let steps = self.0.entry(bot.clone()).or_default();
        while steps
            .front()
            .is_some_and(|(start, _)| now.duration_since(*start) >= DAY)
        {
            steps.pop_front();
        }
        steps
    }

    fn spent(&mut self, bot: &BotId, now: Instant) -> u64 {
        self.steps(bot, now)
            .iter()
            .fold(0u64, |sum, (_, bytes)| sum.saturating_add(*bytes))
    }

    fn add(&mut self, bot: &BotId, now: Instant, bytes: u64) {
        let steps = self.steps(bot, now);
        match steps.back_mut() {
            Some((start, sum)) if now.duration_since(*start) < STEP => {
                *sum = sum.saturating_add(bytes);
            }
            _ => steps.push_back((now, bytes)),
        }
    }
}

impl<E: Engine, G: Git> Broker<E, G> {
    /// Runs one git call and writes its verdict into `entry`. `None` is a refusal.
    pub(super) async fn git(
        &self,
        bot: &BotId,
        call: GitCall,
        slot: Slot,
        entry: &mut Entry<'_>,
    ) -> Option<Value> {
        let deadline = Instant::now() + self.0.timing.git_deadline;
        let until = deadline.into_std();
        let git = &self.0.git;
        let project = &call.project;
        let commit = match &call.request {
            GitRequest::Import { branch, .. } => {
                port(deadline, git.tip(bot, project, branch, until, slot.clone())).await
            }
            GitRequest::Publish { branch, .. } => port(
                deadline,
                git.imported(bot, project, branch, until, slot.clone()),
            )
            .await
            .and_then(|found| found.ok_or(Reason::Git(GitError::NoBranch))),
        };
        let action = match commit {
            Ok(commit) => action(call.request, commit),
            Err(reason) => {
                entry.verdict = Verdict::Refused(reason);
                return None;
            }
        };
        let authorization = call.authorization.as_deref();
        // A call the rule may free needs the port's word first, read before the lock is taken;
        // the rule is checked again under it.
        let said = if authorization.is_none() && self.may_free(bot, &action) {
            let said = match &action {
                GitAction::Import(import) => port(
                    deadline,
                    git.namespace(bot, project, &import.branch, until, slot.clone()),
                )
                .await
                .map(Said::Namespace),
                GitAction::Publish(publish) => port(
                    deadline,
                    git.unseen(bot, project, &publish.commit, until, slot.clone()),
                )
                .await
                .map(Said::Unseen),
            };
            match said {
                Ok(said) => Some(said),
                Err(reason) => {
                    entry.verdict = Verdict::Refused(reason);
                    return None;
                }
            }
        } else {
            None
        };
        let free = match self.decide(bot, project, &action, authorization, said.as_ref()) {
            Err(reason) => {
                entry.verdict = Verdict::Refused(reason);
                return None;
            }
            Ok(Decided::Pending) => {
                entry.verdict = Verdict::Pending;
                if let Some(Said::Unseen(paths)) = &said
                    && !paths.is_empty()
                {
                    entry.detail = Some(Detail::Unseen {
                        touched_protected: reported_paths(paths),
                    });
                }
                return Some(json!({ "status": "awaiting_owner", "commit": commit_of(&action) }));
            }
            Ok(Decided::Go { free }) => free,
        };
        // From here on the action may happen.
        entry.verdict = Verdict::Unknown(Reason::Dropped);
        let (verdict, detail, answer) = match &action {
            GitAction::Import(import) => {
                let charge = if free {
                    self.charge(bot)
                } else {
                    Charge::nothing()
                };
                match port(
                    deadline,
                    git.import(bot, project, import, charge, until, slot),
                )
                .await
                {
                    Ok(imported) => (
                        Verdict::Allowed,
                        Some(Detail::Imported {
                            touched_protected: reported_paths(&imported.touched_protected),
                        }),
                        Some(json!({
                            "status": "imported",
                            "branch": import.branch,
                            "commit": import.commit,
                        })),
                    ),
                    Err(reason) => (outcome(reason), None, None),
                }
            }
            GitAction::Publish(publish) => {
                match port(deadline, git.publish(bot, project, publish, until, slot)).await {
                    Ok(published) => {
                        let detail = Some(Detail::Remote {
                            said: for_owner(&published.remote_said, MAX_REMOTE_SAID, true),
                        });
                        if published.accepted {
                            let answer = json!({
                                "status": "published",
                                "remote": publish.remote,
                                "target": publish.target,
                                "commit": publish.commit,
                            });
                            (Verdict::Allowed, detail, Some(answer))
                        } else {
                            (Verdict::Refused(Reason::RemoteRejected), detail, None)
                        }
                    }
                    Err(reason) => (outcome(reason), None, None),
                }
            }
        };
        entry.verdict = verdict;
        entry.detail = detail;
        answer
    }

    /// What counts the bytes a free import of `bot`'s writes to the owner's store against its
    /// budget, when they land: also after the call was dropped, or when the import then fails.
    fn charge(&self, bot: &BotId) -> Charge {
        let broker = Arc::downgrade(&self.0);
        let bot = bot.clone();
        Charge::new(move |bytes| {
            if let Some(inner) = broker.upgrade() {
                Broker(inner)
                    .lock()
                    .free_imports
                    .add(&bot, Instant::now(), bytes);
            }
        })
    }

    /// Whether the bot's rule, as the policy is now, may let `action` through without a grant.
    fn may_free(&self, bot: &BotId, action: &GitAction) -> bool {
        let state = self.lock();
        state
            .policy
            .as_ref()
            .and_then(|policy| policy.bot(bot))
            .is_some_and(|mine| mine.git.may_free(action))
    }

    /// Decides `action` under the policy as it is now: an authorization the bot passed must fit
    /// it exactly and is spent; without one the bot's rule decides, with what the port `said`,
    /// and what it does not allow waits for the owner.
    fn decide(
        &self,
        bot: &BotId,
        project: &ProjectId,
        action: &GitAction,
        authorization: Option<&str>,
        said: Option<&Said>,
    ) -> Result<Decided, Reason> {
        let mut state = self.lock();
        let state = &mut *state;
        let policy = state.policy.as_ref().ok_or(Reason::NoPolicy)?;
        let mine = policy.bot(bot).ok_or(Reason::UnknownBot)?;
        if !mine.projects.contains_key(project) {
            return Err(Reason::OutOfScope);
        }
        let request = PendingRequest {
            bot: bot.clone(),
            project: project.clone(),
            action: action.clone(),
        };
        if let Some(id) = authorization {
            let granted = Granted::Git {
                project: project.clone(),
                action: action.clone(),
            };
            if !state.grants.consume(id, bot, &granted) {
                return Err(Reason::Authorization);
            }
            state.pending.remove(&request);
            return Ok(Decided::Go { free: false });
        }
        let seen = said.map(|said| match said {
            Said::Namespace(namespace) => Seen::Import {
                namespace: *namespace,
                spent: state.free_imports.spent(bot, Instant::now()),
            },
            Said::Unseen(unseen) => Seen::Publish {
                unseen: unseen.clone(),
            },
        });
        if mine.git.free(action, seen.as_ref()) {
            return Ok(Decided::Go { free: true });
        }
        state.pending.add(request);
        Ok(Decided::Pending)
    }
}

fn action(request: GitRequest, commit: CommitId) -> GitAction {
    match request {
        GitRequest::Import { branch, force } => GitAction::Import(Import {
            branch,
            commit,
            force,
        }),
        GitRequest::Publish {
            branch,
            remote,
            target,
            force,
        } => GitAction::Publish(Publish {
            branch,
            commit,
            remote,
            target,
            force,
        }),
    }
}

fn commit_of(action: &GitAction) -> &CommitId {
    match action {
        GitAction::Import(import) => &import.commit,
        GitAction::Publish(publish) => &publish.commit,
    }
}

/// The verdict of an action that failed once sent: unknown when it may have changed anything
/// ([`GitError::Failed`]) or the port did not answer in time, refused otherwise. A refusal left
/// every ref and the remote as they were; after [`GitError::Moved`] or [`GitError::Locked`] the
/// owner's store may hold the import's objects, unreachable.
fn outcome(reason: Reason) -> Verdict {
    match reason {
        Reason::Git(GitError::Failed) | Reason::Deadline => Verdict::Unknown(reason),
        reason => Verdict::Refused(reason),
    }
}

/// A port call given the call's deadline, which the port ends its work by and answers within
/// [`PORT_GRACE`] of. Past that the broker stops waiting.
async fn port<T>(
    deadline: Instant,
    call: impl Future<Output = Result<T, GitError>>,
) -> Result<T, Reason> {
    match timeout_at(deadline + PORT_GRACE, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(Reason::Git(error)),
        Err(_) => Err(Reason::Deadline),
    }
}
