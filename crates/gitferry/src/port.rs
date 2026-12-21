//! This crate behind the broker's git port: each call runs on tokio's blocking threads, holding
//! the broker's slot until the git work has ended, also when the broker dropped the call.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use broker::{
    BranchName, CommitId, Git, GitError, Import, Imported, ProjectId, Publish, Published, Slot,
};
use node::BotId;

use crate::error::Error;
use crate::ferry::{self, Settings};

/// Where one bot's git work for one project happens.
#[derive(Clone, Debug)]
pub struct Place {
    /// The bot's own git directory on the host, in the stored form.
    pub bot_git_dir: PathBuf,
    /// The owner's git directory: the repository's common one.
    pub owner_git_dir: PathBuf,
    /// The work-tree paths the owner's git config names as programs, which an import reports.
    pub protected: Vec<String>,
    /// What the owner's settings name for a push: variables put on top of the cleared
    /// environment, such as the one that reaches an SSH agent. Never read or logged here.
    pub push_env: Vec<(OsString, OsString)>,
}

/// The git port: [`Place`]s by bot and project, and how to run git. A bot and project it has no
/// place for get [`GitError::Unavailable`].
#[derive(Clone)]
pub struct Ferry {
    settings: Arc<Settings>,
    places: Arc<HashMap<(BotId, ProjectId), Place>>,
}

impl Ferry {
    pub fn new(settings: Settings, places: HashMap<(BotId, ProjectId), Place>) -> Self {
        Self {
            settings: Arc::new(settings),
            places: Arc::new(places),
        }
    }

    /// Runs `work` for the bot's place on a blocking thread that holds `slot` until it ends.
    async fn blocking<T: Send + 'static>(
        &self,
        bot: &BotId,
        project: &ProjectId,
        slot: Slot,
        work: impl FnOnce(&Settings, &BotId, &Place) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, GitError> {
        let place = self
            .places
            .get(&(bot.clone(), project.clone()))
            .cloned()
            .ok_or(GitError::Unavailable)?;
        let settings = self.settings.clone();
        let bot = bot.clone();
        let task = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            work(&settings, &bot, &place)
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
        slot: Slot,
    ) -> Result<CommitId, GitError> {
        let branch = branch.clone();
        self.blocking(bot, project, slot, move |settings, _, place| {
            ferry::tip(settings, &place.bot_git_dir, &place.owner_git_dir, &branch)
        })
        .await
    }

    async fn imported(
        &self,
        bot: &BotId,
        project: &ProjectId,
        branch: &BranchName,
        slot: Slot,
    ) -> Result<Option<CommitId>, GitError> {
        let branch = branch.clone();
        self.blocking(bot, project, slot, move |settings, bot, place| {
            ferry::imported(settings, bot, &place.owner_git_dir, &branch)
        })
        .await
    }

    async fn import(
        &self,
        bot: &BotId,
        project: &ProjectId,
        import: &Import,
        slot: Slot,
    ) -> Result<Imported, GitError> {
        let import = import.clone();
        self.blocking(bot, project, slot, move |settings, bot, place| {
            ferry::import(
                settings,
                bot,
                &place.bot_git_dir,
                &place.owner_git_dir,
                &place.protected,
                &import,
            )
        })
        .await
    }

    async fn publish(
        &self,
        bot: &BotId,
        project: &ProjectId,
        publish: &Publish,
        slot: Slot,
    ) -> Result<Published, GitError> {
        let publish = publish.clone();
        self.blocking(bot, project, slot, move |settings, bot, place| {
            ferry::publish(
                settings,
                bot,
                &place.owner_git_dir,
                &place.push_env,
                &publish,
            )
        })
        .await
    }
}
