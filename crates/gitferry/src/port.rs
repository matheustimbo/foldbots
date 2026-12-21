//! This crate behind the broker's git port: each call runs on tokio's blocking threads, holding
//! the broker's slot until the git work has ended, also when the broker dropped the call. A
//! dropped call sets its [`Caller`]'s flag, so work not yet carried to the owner's repository or
//! the remote stops there.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use broker::{
    BranchName, Charge, CommitId, Git, GitError, Import, Imported, Namespace, ProjectId, Publish,
    Published, Slot,
};
use node::BotId;

use crate::error::Error;
use crate::ferry::{self, Caller, Settings};

/// Where one bot's git work for one project happens.
#[derive(Clone)]
pub struct Place {
    /// The bot's own git directory on the host, in the stored form.
    pub bot_git_dir: PathBuf,
    /// The owner's git directory: the repository's common one.
    pub owner_git_dir: PathBuf,
    /// The work-tree paths the owner's git config names as programs, which a report includes
    /// besides the paths it always reports.
    pub protected: Vec<String>,
    /// What the owner's settings name for a push: variables put on top of the cleared
    /// environment, such as the one that reaches an SSH agent or names a credential helper's
    /// socket. Never read or logged here.
    pub push_env: Vec<(OsString, OsString)>,
}

impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.push_env.iter().map(|(name, _)| name).collect();
        f.debug_struct("Place")
            .field("bot_git_dir", &self.bot_git_dir)
            .field("owner_git_dir", &self.owner_git_dir)
            .field("protected", &self.protected)
            .field("push_env", &format_args!("{names:?} (values redacted)"))
            .finish()
    }
}

/// The git port: [`Place`]s by bot and project, and how to run git. A bot and project it has no
/// place for get [`GitError::Unavailable`].
#[derive(Clone)]
pub struct Ferry {
    settings: Arc<Settings>,
    places: Arc<HashMap<(BotId, ProjectId), Place>>,
}

/// Sets the caller's flag when the call is dropped before its work ended.
struct Leaving(Arc<AtomicBool>);

impl Drop for Leaving {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Why a port is not built for the settings and places it was given.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    /// The broker's deadline for a git call leaves an import no time for its checks before the
    /// owner's window ([`crate::Limits::owner_time`] and [`crate::limits::CHECKS_MARGIN`]): every
    /// import would end with [`GitError::Deadline`].
    #[error("a git call's deadline of {given:?} is shorter than the {needed:?} an import needs")]
    ShortDeadline { given: Duration, needed: Duration },
    /// The time an import may take is not longer than the part of it kept for the owner's
    /// repository ([`crate::Limits::import_time`], [`crate::Limits::owner_time`]): no import
    /// would have time for its checks.
    #[error("an import's {import_time:?} is not longer than the {owner_time:?} kept for the owner")]
    ShortImport {
        import_time: Duration,
        owner_time: Duration,
    },
    /// A place's protected path has a part that climbs (`..`): it names no path of the work
    /// tree, and every report would be refused.
    #[error("the protected path {path:?} has a part that climbs (..)")]
    Climbs { path: String },
    /// A place's protected path is absolute, or has no part once its `.` and empty parts are
    /// dropped (`.`, `/`): it names no path of the work tree, and would match none.
    #[error("the protected path {path:?} is absolute or has no part")]
    MatchesNothing { path: String },
}

impl Ferry {
    /// The port, for a broker whose deadline for a git call is `call_deadline`
    /// (`broker::Timing::git_deadline`). A deadline that does not exceed the owner's window by
    /// [`crate::limits::CHECKS_MARGIN`] is refused, and so is a protected path that climbs or
    /// matches nothing ([`Unfit::MatchesNothing`]).
    pub fn new(
        settings: Settings,
        places: HashMap<(BotId, ProjectId), Place>,
        call_deadline: Duration,
    ) -> Result<Self, Unfit> {
        let limits = settings.limits;
        if limits.import_time <= limits.owner_time {
            return Err(Unfit::ShortImport {
                import_time: limits.import_time,
                owner_time: limits.owner_time,
            });
        }
        let needed = limits
            .owner_time
            .saturating_add(crate::limits::CHECKS_MARGIN);
        if call_deadline < needed {
            return Err(Unfit::ShortDeadline {
                given: call_deadline,
                needed,
            });
        }
        for path in places.values().flat_map(|place| &place.protected) {
            if crate::fold::climbs(path) {
                return Err(Unfit::Climbs { path: path.clone() });
            }
            if crate::fold::matches_nothing(path) {
                return Err(Unfit::MatchesNothing { path: path.clone() });
            }
        }
        Ok(Self {
            settings: Arc::new(settings),
            places: Arc::new(places),
        })
    }

    /// Runs `work` for the bot's place on a blocking thread that holds `slot` until it ends.
    async fn blocking<T: Send + 'static>(
        &self,
        bot: &BotId,
        project: &ProjectId,
        deadline: Instant,
        slot: Slot,
        work: impl FnOnce(&Settings, &Caller, &BotId, &Place) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, GitError> {
        let place = self
            .places
            .get(&(bot.clone(), project.clone()))
            .cloned()
            .ok_or(GitError::Unavailable)?;
        let settings = self.settings.clone();
        let bot = bot.clone();
        let caller = Caller::until(deadline);
        let _leaving = Leaving(caller.cancel.clone());
        let task = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            work(&settings, &caller, &bot, &place)
        });
        match task.await {
            Ok(result) => result.map_err(GitError::from),
            Err(_) => Err(GitError::Failed),
        }
    }
}

impl Git for Ferry {
    async fn tip(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> Result<CommitId, GitError> {
        let branch = branch.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, _, place| {
                ferry::tip(
                    settings,
                    caller,
                    &place.bot_git_dir,
                    &place.owner_git_dir,
                    &branch,
                )
            },
        )
        .await
    }

    async fn imported(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        let branch = branch.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, bot, place| {
                ferry::imported(settings, caller, bot, &place.owner_git_dir, &branch)
            },
        )
        .await
    }

    async fn namespace(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        deadline: Instant,
        slot: Slot,
    ) -> Result<Namespace, GitError> {
        let branch = branch.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, bot, place| {
                ferry::namespace(settings, caller, bot, &place.owner_git_dir, &branch)
            },
        )
        .await
    }

    async fn unseen(
        &self,
        bot: &BotId,
        project: &ProjectId,
        commit: &CommitId,
        deadline: Instant,
        slot: Slot,
    ) -> Result<Vec<String>, GitError> {
        let commit = commit.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, _, place| {
                ferry::unseen(
                    settings,
                    caller,
                    &place.owner_git_dir,
                    &place.protected,
                    &commit,
                )
            },
        )
        .await
    }

    async fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        charge: Charge,
        deadline: Instant,
        slot: Slot,
    ) -> Result<Imported, GitError> {
        let import = import.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, bot, place| {
                ferry::import(
                    settings,
                    caller,
                    bot,
                    &place.bot_git_dir,
                    &place.owner_git_dir,
                    &place.protected,
                    &import,
                    &charge,
                )
            },
        )
        .await
    }

    async fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        deadline: Instant,
        slot: Slot,
    ) -> Result<Published, GitError> {
        let publish = publish.clone();
        self.blocking(
            bot,
            project,
            deadline,
            slot,
            move |settings, caller, bot, place| {
                ferry::publish(
                    settings,
                    caller,
                    bot,
                    &place.owner_git_dir,
                    &place.push_env,
                    &publish,
                )
            },
        )
        .await
    }
}
