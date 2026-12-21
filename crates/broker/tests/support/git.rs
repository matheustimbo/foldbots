//! A git port that records every effect and answers from a small table.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use broker::{
    BranchName, Charge, CommitId, Git, GitError, Import, Imported, Namespace, ProjectId, Publish,
    Published, Slot,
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
    fail: Option<GitError>,
    /// The namespace the port reports; a branch in `imported` counts as there.
    refs: usize,
    unseen: Vec<String>,
    bytes: u64,
    touched: Vec<String>,
    remote_said: String,
    /// How long an import takes once through its gate.
    import_takes: Duration,
    /// The deadline the last call was given.
    deadline: Option<Instant>,
    tip_gate: Option<Gate>,
    import_gate: Option<Gate>,
}

#[derive(Clone)]
pub struct FakeGit {
    world: Arc<Mutex<World>>,
}

impl Default for FakeGit {
    fn default() -> Self {
        let world = World {
            touched: vec![".husky/pre-commit".into()],
            remote_said: "REMOTE-CANARY says hello".into(),
            ..World::default()
        };
        Self {
            world: Arc::new(Mutex::new(world)),
        }
    }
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
        self.fail_with(GitError::Failed);
    }

    /// Every import and publish fails with `error`.
    pub fn fail_with(&self, error: GitError) {
        self.world().fail = Some(error);
    }

    /// The bot has `refs` refs in its namespace.
    pub fn set_refs(&self, refs: usize) {
        self.world().refs = refs;
    }

    /// A publish's commit brings these protected changes the owner's branches lack.
    pub fn set_unseen(&self, paths: &[&str]) {
        self.world().unseen = paths.iter().map(|p| (*p).to_owned()).collect();
    }

    /// Each import brings `bytes`.
    pub fn set_bytes(&self, bytes: u64) {
        self.world().bytes = bytes;
    }

    /// What an import reports and a remote says.
    pub fn set_words(&self, touched: &[&str], remote_said: &str) {
        let mut world = self.world();
        world.touched = touched.iter().map(|p| (*p).to_owned()).collect();
        world.remote_said = remote_said.into();
    }

    /// Each import takes `time` before it answers.
    pub fn imports_take(&self, time: Duration) {
        self.world().import_takes = time;
    }

    /// The deadline the last call was given.
    pub fn last_deadline(&self) -> Option<Instant> {
        self.world().deadline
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
        deadline: Instant,
        _: Slot,
    ) -> Result<CommitId, GitError> {
        let gate = self.world().tip_gate.clone();
        Gate::pass(gate).await;
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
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
        deadline: Instant,
        _: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
        Ok(world
            .imported
            .get(branch.as_str())
            .cloned()
            .unwrap_or_else(|| Some(commit(Self::TIP))))
    }

    async fn namespace(
        &self,
        _: &BotId,
        _: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        _: Slot,
    ) -> Result<Namespace, GitError> {
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
        Ok(Namespace {
            refs: world.refs,
            has_branch: world
                .imported
                .get(branch.as_str())
                .is_some_and(Option::is_some),
        })
    }

    async fn unseen(
        &self,
        _: &BotId,
        _: &ProjectId,
        _: &CommitId,
        deadline: Instant,
        _: Slot,
    ) -> Result<Vec<String>, GitError> {
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
        Ok(world.unseen.clone())
    }

    async fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        charge: Charge,
        deadline: Instant,
        _: Slot,
    ) -> Result<Imported, GitError> {
        let gate = self.world().import_gate.clone();
        Gate::pass(gate).await;
        let takes = self.world().import_takes;
        tokio::time::sleep(takes).await;
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
        world
            .imports
            .push((bot.clone(), project.clone(), import.clone()));
        // The pack lands before anything that can still fail.
        if world.bytes > 0 {
            charge.landed(world.bytes);
        }
        if let Some(error) = world.fail {
            return Err(error);
        }
        Ok(Imported {
            touched_protected: world.touched.clone(),
        })
    }

    async fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        deadline: Instant,
        _: Slot,
    ) -> Result<Published, GitError> {
        let mut world = self.world();
        world.calls += 1;
        world.deadline = Some(deadline);
        world
            .publishes
            .push((bot.clone(), project.clone(), publish.clone()));
        if let Some(error) = world.fail {
            return Err(error);
        }
        Ok(Published {
            accepted: !world.reject,
            remote_said: world.remote_said.clone(),
        })
    }
}
