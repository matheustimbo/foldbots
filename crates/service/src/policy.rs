//! The node's policy: the owner's file and the rule of each bot from the app, joined in memory.
//!
//! The broker takes a policy only under a higher revision than the last. The owner's file has
//! revisions of its own, and a bot that comes or goes changes the policy without them. So the
//! node counts what it gives the broker, and holds the owner's file to the file's revisions here.
//! A bot that comes or goes never reads the file again: an edit waits for the owner's SIGHUP.

use std::sync::{Mutex, MutexGuard, PoisonError};

use broker::{Broker, Engine, GitMode, Policy, PolicyError, Revisions};
use node::BotId;

use crate::config::PolicyFile;
use crate::publishes_a_login;

pub(crate) struct Joint {
    file: PolicyFile,
    /// The file's bots that ask for the owner's login.
    with_login: Vec<BotId>,
    app_on_login: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The owner's file as last loaded. `None` after a load that failed: no bot has a policy.
    owners: Option<Policy>,
    seen: Revisions,
    app: Vec<(BotId, GitMode)>,
    given: u64,
}

impl Joint {
    pub(crate) fn new(
        file: PolicyFile,
        with_login: Vec<BotId>,
        app_on_login: bool,
        app: Vec<(BotId, GitMode)>,
    ) -> Joint {
        let state = State {
            app,
            ..State::default()
        };
        Joint {
            file,
            with_login,
            app_on_login,
            state: Mutex::new(state),
        }
    }

    /// Reads the owner's file again and joins the app's bots to it.
    pub(crate) fn read(&self) -> Result<Policy, PolicyError> {
        let mut state = self.lock();
        state.owners = None;
        let owners = Policy::read_open(self.file.open().map_err(PolicyError::Refused)?)?;
        let joined = self.join(&owners, state.given + 1, &state.app)?;
        state.seen.take(&owners)?;
        state.given += 1;
        state.owners = Some(owners);
        Ok(joined)
    }

    /// The revision of the owner's file as last loaded.
    pub(crate) fn revision(&self) -> Option<u64> {
        self.lock().owners.as_ref().map(Policy::revision)
    }

    /// Gives `bot` of the app `mode`, or takes its rule away, for every call `broker` judges from
    /// now on. A rule that would make the whole policy refused is not taken, and changes nothing.
    pub(crate) fn set<E: Engine>(
        &self,
        broker: &Broker<E>,
        bot: &BotId,
        mode: Option<GitMode>,
    ) -> Result<(), String> {
        {
            let mut state = self.lock();
            let mut app = state.app.clone();
            app.retain(|(held, _)| held != bot);
            app.extend(mode.map(|mode| (bot.clone(), mode)));
            // Without the owner's file the app's rules are judged alone: one refused later would
            // refuse the file too, once it is mended.
            let owners = state.owners.clone().map_or_else(no_bots, Ok);
            owners
                .and_then(|owners| self.join(&owners, state.given, &app))
                .map_err(|e| e.to_string())?;
            state.app = app;
        }
        // Without the owner's file every bot stays with no policy, until a reload succeeds.
        let _ = broker.reload_from(|| {
            let mut state = self.lock();
            let refused = || PolicyError::Refused("its last load failed".into());
            let owners = state.owners.clone().ok_or_else(refused)?;
            state.given += 1;
            self.join(&owners, state.given, &state.app)
        });
        Ok(())
    }

    fn join(
        &self,
        owners: &Policy,
        revision: u64,
        app: &[(BotId, GitMode)],
    ) -> Result<Policy, PolicyError> {
        let joined = owners.joined(revision, app)?;
        let mut with_login = self.with_login.clone();
        if self.app_on_login {
            with_login.extend(app.iter().map(|(bot, _)| bot.clone()));
        }
        match publishes_a_login(&joined, &with_login) {
            Some(why) => Err(PolicyError::Refused(why)),
            None => Ok(joined),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A policy that says nothing of any bot.
fn no_bots() -> Result<Policy, PolicyError> {
    Policy::parse(br#"{"format":1,"revision":1,"bots":{}}"#)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use broker::{EngineError, Launch, ProjectId, Slot, ThreadEntry, ThreadId, ThreadView, Timing};

    use super::*;

    struct NoEngine;

    impl Engine for NoEngine {
        async fn threads(&self, _: &ProjectId, _: Slot) -> Result<Vec<ThreadEntry>, EngineError> {
            Err(EngineError)
        }
        async fn locate(&self, _: &ThreadId, _: Slot) -> Result<Option<ProjectId>, EngineError> {
            Err(EngineError)
        }
        async fn thread(&self, _: &ThreadId, _: Slot) -> Result<Option<ThreadView>, EngineError> {
            Err(EngineError)
        }
        async fn launch(&self, _: &BotId, _: &Launch, _: Slot) -> Result<ThreadId, EngineError> {
            Err(EngineError)
        }
    }

    fn joint(app_on_login: bool) -> (tempfile::TempDir, Arc<Joint>, Broker<NoEngine>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(&path, r#"{"format":1,"revision":4,"bots":{}}"#).unwrap();
        let file = PolicyFile::unjudged(&path);
        let joint = Arc::new(Joint::new(file, Vec::new(), app_on_login, Vec::new()));
        let source = joint.clone();
        let read = move || source.read();
        let (broker, loaded) = Broker::open_reading(read, NoEngine, Timing::default()).unwrap();
        loaded.unwrap();
        (dir, joint, broker)
    }

    fn alone(joint: &Joint) -> Vec<String> {
        let policy = joint.read().unwrap();
        policy
            .publishing_alone()
            .into_iter()
            .map(|bot| bot.as_str().to_owned())
            .collect()
    }

    #[test]
    fn each_bots_rule_is_in_the_policy_from_its_coming_to_its_going() {
        let (_dir, joint, broker) = joint(false);
        let (c, d) = (BotId::new("c"), BotId::new("d"));
        joint.set(&broker, &c, Some(GitMode::OwnBranches)).unwrap();
        joint.set(&broker, &d, Some(GitMode::OwnBranches)).unwrap();
        assert_eq!(alone(&joint), ["c", "d"]);
        joint.set(&broker, &c, Some(GitMode::Approve)).unwrap();
        assert_eq!(alone(&joint), ["d"]);
        joint.set(&broker, &d, None).unwrap();
        assert_eq!(alone(&joint), [""; 0]);
        // Each was given to the broker under a revision of its own, and the file kept its own.
        assert_eq!(joint.revision(), Some(4));
        assert!(broker.reload().unwrap() > 8);
    }

    /// Taken while the owner's file does not load, the pair would refuse that file once it is mended.
    #[test]
    fn a_rule_the_mended_file_would_be_refused_for_is_not_taken() {
        let (dir, joint, broker) = joint(true);
        let path = dir.path().join("policy.json");
        std::fs::write(&path, "{ half an edit").unwrap();
        broker.reload().unwrap_err();
        let (c, d) = (BotId::new("c"), BotId::new("d"));
        joint
            .set(&broker, &c, Some(GitMode::OwnBranches))
            .unwrap_err();
        joint.set(&broker, &d, Some(GitMode::ApprovePush)).unwrap();
        std::fs::write(&path, r#"{"format":1,"revision":5,"bots":{}}"#).unwrap();
        broker.reload().expect("the mended file loads");
        assert_eq!(joint.revision(), Some(5));
    }

    /// The forbidden pair never makes the policy refused for everyone, even past the first look.
    #[test]
    fn a_rule_that_would_refuse_the_whole_policy_is_not_taken() {
        let (_dir, joint, broker) = joint(true);
        let c = BotId::new("c");
        joint.set(&broker, &c, Some(GitMode::ApprovePush)).unwrap();
        joint
            .set(&broker, &c, Some(GitMode::OwnBranches))
            .unwrap_err();
        assert_eq!(alone(&joint), [""; 0]);
        broker.reload().expect("the policy still loads");
    }
}
