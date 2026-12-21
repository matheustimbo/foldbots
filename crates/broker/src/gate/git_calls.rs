//! The git calls: find the commit, decide by the bot's rule and the owner's grants, then let the
//! git port carry out exactly what was decided.

use std::future::Future;

use node::BotId;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};

use super::{Broker, Entry};
use crate::engine::{Engine, ProjectId, Slot};
use crate::git::{CommitId, Git, GitAction, GitError, Import, Publish};
use crate::grant::Granted;
use crate::log::{Detail, Reason, Verdict};
use crate::pending::PendingRequest;
use crate::tools::{GitCall, GitRequest};

/// What the gate made of a git call once the commit was known.
enum Decided {
    Go,
    Pending,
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
        let deadline = Instant::now() + self.0.timing.call_deadline;
        let git = &self.0.git;
        let project = &call.project;
        let commit = match &call.request {
            GitRequest::Import { branch, .. } => {
                port(deadline, git.tip(bot, project, branch, slot.clone())).await
            }
            GitRequest::Publish { branch, .. } => {
                port(deadline, git.imported(bot, project, branch, slot.clone()))
                    .await
                    .and_then(|found| found.ok_or(Reason::Git(GitError::NoBranch)))
            }
        };
        let action = match commit {
            Ok(commit) => action(call.request, commit),
            Err(reason) => {
                entry.verdict = Verdict::Refused(reason);
                return None;
            }
        };
        match self.decide(bot, project, &action, call.authorization.as_deref()) {
            Err(reason) => {
                entry.verdict = Verdict::Refused(reason);
                return None;
            }
            Ok(Decided::Pending) => {
                entry.verdict = Verdict::Pending;
                return Some(json!({ "status": "awaiting_owner", "commit": commit_of(&action) }));
            }
            Ok(Decided::Go) => {}
        }
        // From here on the action may happen.
        entry.verdict = Verdict::Unknown(Reason::Dropped);
        let (verdict, detail, answer) = match &action {
            GitAction::Import(import) => {
                match port(deadline, git.import(bot, project, import, slot)).await {
                    Ok(imported) => (
                        Verdict::Allowed,
                        Some(Detail::Imported {
                            touched_protected: imported.touched_protected,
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
                match port(deadline, git.publish(bot, project, publish, slot)).await {
                    Ok(published) => {
                        let detail = Some(Detail::Remote {
                            said: published.remote_said,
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

    /// Decides `action` under the policy as it is now: an authorization the bot passed must fit
    /// it exactly and is spent; without one the bot's rule decides, and what it does not allow
    /// waits for the owner.
    fn decide(
        &self,
        bot: &BotId,
        project: &ProjectId,
        action: &GitAction,
        authorization: Option<&str>,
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
            return Ok(Decided::Go);
        }
        if mine.git.free(action) {
            return Ok(Decided::Go);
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

/// The verdict of an action that failed once sent: refused when the port says nothing changed,
/// unknown otherwise.
fn outcome(reason: Reason) -> Verdict {
    match reason {
        Reason::Git(GitError::Failed) | Reason::Deadline => Verdict::Unknown(reason),
        reason => Verdict::Refused(reason),
    }
}

/// A port call that must end by the call's deadline.
async fn port<T>(
    deadline: Instant,
    call: impl Future<Output = Result<T, GitError>>,
) -> Result<T, Reason> {
    match timeout_at(deadline, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(Reason::Git(error)),
        Err(_) => Err(Reason::Deadline),
    }
}
