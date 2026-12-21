//! A git port that records every effect and answers from a small table.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Semaphore;

use broker::{
    BranchName, CommitId, Git, GitError, Import, Imported, ProjectId, Publish, Published, Slot,
};
use node::BotId;

/// A commit id made of one repeated hex digit.
pub fn commit(digit: char) -> CommitId {
    CommitId::parse(&digit.to_string().repeat(40)).expect("commit id")
}

/// Holds every call of one kind until opened, counting the calls it holds.
#[derive(Clone)]
pub struct Gate {
    permits: Arc<Semaphore>,
    arrived: Arc<AtomicUsize>,
}

impl Gate {
    fn new() -> Self {
        Self {
            permits: Arc::new(Semaphore::new(0)),
            arrived: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// How many calls have reached the gate.
    pub fn arrived(&self) -> usize {
        self.arrived.load(Ordering::SeqCst)
    }

    /// Lets every call held, and every later one, through.
    pub fn open(&self) {
        self.permits.add_permits(Semaphore::MAX_PERMITS / 2);
    }

    async fn pass(gate: Option<Gate>) {
        if let Some(gate) = gate {
            gate.arrived.fetch_add(1, Ordering::SeqCst);
            let _ = gate.permits.acquire().await;
        }
    }
}

#[derive(Default)]
struct World {
    /// A branch's tip in the bot's own git directory; [`FakeGit::TIP`] when not set.
    tips: HashMap<String, CommitId>,
    /// A branch's imported value; [`FakeGit::TIP`] when not set.
    imported: HashMap<String, Option<CommitId>>,
    imports: Vec<(BotId, ProjectId, Import)>,
    publishes: Vec<(BotId, ProjectId, Publish)>,
    calls: usize,
    reject: bool,
    fail: bool,
    tip_gate: Option<Gate>,
    import_gate: Option<Gate>,
}

#[derive(Clone, Default)]
pub struct FakeGit {
    world: Arc<Mutex<World>>,
}

impl FakeGit {
    pub const TIP: char = '1';

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_tip(&self, branch: &str, commit: CommitId) {
        self.world().tips.insert(branch.into(), commit);
    }

    pub fn set_imported(&self, branch: &str, commit: Option<CommitId>) {
        self.world().imported.insert(branch.into(), commit);
    }

    pub fn reject_pushes(&self) {
        self.world().reject = true;
    }

    /// Every import and publish fails as if it may have happened.
    pub fn fail(&self) {
        self.world().fail = true;
    }

    pub fn imports(&self) -> Vec<(BotId, ProjectId, Import)> {
        self.world().imports.clone()
    }

    pub fn publishes(&self) -> Vec<(BotId, ProjectId, Publish)> {
        self.world().publishes.clone()
    }

    /// Holds every reading of a tip from now on until the gate opens.
    pub fn hold_tips(&self) -> Gate {
        let gate = Gate::new();
        self.world().tip_gate = Some(gate.clone());
        gate
    }

    /// Holds every import from now on until the gate opens.
    pub fn hold_imports(&self) -> Gate {
        let gate = Gate::new();
        self.world().import_gate = Some(gate.clone());
        gate
    }

    /// Calls of any kind the port answered.
    pub fn calls(&self) -> usize {
        self.world().calls
    }
}

impl Git for FakeGit {
    async fn tip(
        &self,
        _: &BotId,
        _: &ProjectId,
        branch: &BranchName,
        _: Slot,
    ) -> Result<CommitId, GitError> {
        let gate = self.world().tip_gate.clone();
        Gate::pass(gate).await;
        let mut world = self.world();
        world.calls += 1;
        Ok(world
            .tips
            .get(branch.as_str())
            .cloned()
            .unwrap_or_else(|| commit(Self::TIP)))
    }

    async fn imported(
        &self,
        _: &BotId,
        _: &ProjectId,
        branch: &BranchName,
        _: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        let mut world = self.world();
        world.calls += 1;
        Ok(world
            .imported
            .get(branch.as_str())
            .cloned()
            .unwrap_or_else(|| Some(commit(Self::TIP))))
    }

    async fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        _: Slot,
    ) -> Result<Imported, GitError> {
        let gate = self.world().import_gate.clone();
        Gate::pass(gate).await;
        let mut world = self.world();
        world.calls += 1;
        world
            .imports
            .push((bot.clone(), project.clone(), import.clone()));
        if world.fail {
            return Err(GitError::Failed);
        }
        Ok(Imported {
            touched_protected: vec![".husky/pre-commit".into()],
        })
    }

    async fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        _: Slot,
    ) -> Result<Published, GitError> {
        let mut world = self.world();
        world.calls += 1;
        world
            .publishes
            .push((bot.clone(), project.clone(), publish.clone()));
        if world.fail {
            return Err(GitError::Failed);
        }
        Ok(Published {
            accepted: !world.reject,
            remote_said: "REMOTE-CANARY says hello".into(),
        })
    }
}
