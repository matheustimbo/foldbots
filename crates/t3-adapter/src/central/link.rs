//! What the connector asks of T3 Code: one connection for all bots, and the calls that make a
//! bot's thread and send it what its owner wrote.
//!
//! **A bot's text reaches only that bot's confined instance.** Every message names the bot's own
//! instance, whatever the thread says, and is sent only after T3 Code's settings showed that
//! instance there, on, and starting the program the node service made for the bot.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex as StdMutex, PoisonError};
use std::time::Duration;

use broker::EngineVersion;
use client_contract::{BotId, ChannelId, MessageId as OwnerMessage};
use serde_json::Value;
use tokio::sync::{Mutex, Notify};

use super::ids::{self, Does};
use super::say::{Said, clean, quotes, say};
use crate::client::{environment, projects, session_scopes};
use crate::command::{
    Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode,
    ThreadCreate,
};
use crate::engine::{BOT_DRIVER, known, program_of, thread_not_found};
use crate::ids::{CommandId, ProjectId, ThreadId};
use crate::model::{Actor, CreationSource, ThreadSummary};
use crate::requests::refused_before;
use crate::rpc::{CreateProject, DispatchCommand, GetSettings, GetThreadSummary};
use crate::secret::SessionToken;
use crate::{Endpoint, T3Client, T3Error};

/// What the session may do, and no more: with less the bots do not work, and with more the token
/// that lies on the disk could change T3 Code's settings.
const SCOPES: [&str; 2] = ["orchestration:operate", "orchestration:read"];

/// How long T3 Code may take to answer one call.
const CALL: Duration = Duration::from_secs(10);

/// How many ids one command goes through at once, past those T3 Code refused before.
const ATTEMPTS: u32 = 64;

/// What stands in the way of a bot, in words for its owner.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum Trouble {
    #[error("T3 Code cannot be reached: {0}")]
    Unreachable(String),
    #[error(
        "the session may do {0}, and the connector takes only one that may do \
         `orchestration:operate` and `orchestration:read` alone"
    )]
    Scopes(String),
    #[error("T3 Code {0} does not work with this program")]
    Incompatible(String),
    #[error(
        "its provider instance is not registered, or is off, or starts another program than its \
         own. Nothing is sent to it, and what you write waits. Is `foldbots-node` running?"
    )]
    NotRegistered,
    #[error("its thread in T3 Code is archived or deleted. What you write waits until it is back")]
    ThreadPutAway,
    #[error("its thread in T3 Code does not take the mode `full-access`, so nothing is sent")]
    Mode,
    #[error("T3 Code refused {what}: {why}")]
    Refused { what: &'static str, why: String },
    #[error("T3 Code said something this program does not read: {0}")]
    Unreadable(String),
}

impl Trouble {
    /// `what` names the call. T3 Code's reason is left out when it repeats `words`, which are what
    /// the owner wrote.
    pub fn of(what: &'static str, error: &T3Error, words: &str) -> Self {
        match error {
            T3Error::Rejected { cause, .. } => {
                let error = cause.as_array().and_then(|parts| {
                    let mut parts = parts.iter();
                    parts.find(|part| part["_tag"] == "Fail")
                });
                let error = error.map_or(&Value::Null, |part| &part["error"]);
                let said = error["detail"].as_str().or(error["message"].as_str());
                let why = match said {
                    Some(said) if !quotes(said, words) => clean(said),
                    _ => "it gave no reason that can be shown".to_owned(),
                };
                Self::Refused { what, why }
            }
            T3Error::Decode { .. } => Self::Unreadable(clean(&error.to_string())),
            T3Error::Defect { .. } => Self::Unreadable(format!("a defect in {what}")),
            other => Self::Unreachable(clean(&other.to_string())),
        }
    }

    /// Whether the connection itself may be at fault, so that another should be made.
    fn is_of_the_connection(&self) -> bool {
        matches!(self, Self::Unreachable(_))
    }
}

/// One bot: where T3 Code runs it and where its owner reads it.
#[derive(Debug)]
pub(super) struct Place {
    pub bot: BotId,
    /// The bot's name, for the title of its thread.
    pub name: String,
    pub channel: ChannelId,
    pub thread: ThreadId,
    pub folder: PathBuf,
    /// The bot's own instance, and the model it runs.
    pub selection: ModelSelection,
    /// The program the node service made to start this bot confined.
    pub program: PathBuf,
    /// The bot's thread may have come to be.
    pub nudge: Notify,
    /// What stands in the way of a delivery, and of following the thread.
    pub delivering: Said,
    pub following: Said,
    /// The next attempt of a command whose ids T3 Code refused so far.
    refused: StdMutex<HashMap<CommandId, u32>>,
}

impl Place {
    pub fn new(
        bot: BotId,
        name: String,
        channel: ChannelId,
        folder: PathBuf,
        selection: ModelSelection,
        program: PathBuf,
    ) -> Self {
        Self {
            thread: ids::thread(&channel, &bot),
            bot,
            name,
            channel,
            folder,
            selection,
            program,
            nudge: Notify::new(),
            delivering: Said::default(),
            following: Said::default(),
            refused: StdMutex::default(),
        }
    }

    pub fn say(&self, line: &str) {
        say(&self.line(line));
    }

    pub fn line(&self, line: &str) -> String {
        format!("bot {}: {line}", self.bot.0)
    }

    fn attempts(&self) -> std::sync::MutexGuard<'_, HashMap<CommandId, u32>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The connection to T3 Code, made when it is first needed and again after it closed.
#[derive(Debug)]
pub(super) struct Link {
    endpoint: Endpoint,
    token: SessionToken,
    client: Mutex<Option<T3Client>>,
    /// An untested version was said once.
    untested: Said,
}

impl Link {
    pub fn new(endpoint: Endpoint, token: SessionToken) -> Self {
        Self {
            endpoint,
            token,
            client: Mutex::default(),
            untested: Said::default(),
        }
    }

    pub async fn client(&self) -> Result<T3Client, Trouble> {
        let mut held = self.client.lock().await;
        if let Some(client) = held.as_ref().filter(|client| client.is_open()) {
            return Ok(client.clone());
        }
        *held = None;
        let connected = tokio::time::timeout(2 * CALL, self.connect()).await;
        let client = connected.unwrap_or_else(|_| Err(Trouble::Unreachable("no answer".into())))?;
        Ok(held.insert(client).clone())
    }

    async fn connect(&self) -> Result<T3Client, Trouble> {
        let trouble = |error| Trouble::of("the connection", &error, "");
        let environment = environment(&self.endpoint).await.map_err(trouble)?;
        match known(&environment) {
            EngineVersion::Tested(_) => {}
            EngineVersion::Untested(version) => self.untested.once(format!(
                "T3 Code {} was not tested with this program",
                clean(&version)
            )),
            EngineVersion::Incompatible { version, .. } => {
                return Err(Trouble::Incompatible(clean(&version)));
            }
        }
        let mut scopes = session_scopes(&self.endpoint, &self.token)
            .await
            .map_err(trouble)?;
        scopes.sort();
        if scopes != SCOPES {
            let scopes = match clean(&scopes.join(", ")) {
                none if none.is_empty() => "nothing".to_owned(),
                scopes => scopes,
            };
            return Err(Trouble::Scopes(scopes));
        }
        T3Client::connect_with_timeout(&self.endpoint, &self.token, CALL)
            .await
            .map_err(trouble)
    }

    /// Lets the connection go after a trouble that may be its own.
    pub async fn after(&self, trouble: &Trouble) {
        if trouble.is_of_the_connection() {
            *self.client.lock().await = None;
        }
    }

    /// Whether the bot's own instance is there, on, and starts the bot confined.
    pub async fn is_registered(&self, client: &T3Client, place: &Place) -> Result<bool, Trouble> {
        let settings = client.call(GetSettings {}).await;
        let settings = settings.map_err(|error| Trouble::of("its settings", &error, ""))?;
        let instance = settings
            .provider_instances
            .get(&place.selection.instance_id);
        Ok(instance.is_some_and(|instance| {
            instance["enabled"] == true
                && instance["driver"] == BOT_DRIVER
                && program_of(instance).as_ref() == Some(&place.program)
        }))
    }

    /// The bot's thread, or `None` before there is one.
    pub async fn thread(
        &self,
        client: &T3Client,
        place: &Place,
    ) -> Result<Option<ThreadSummary>, Trouble> {
        let request = GetThreadSummary::new(place.thread.clone());
        match client.call(request).await {
            Ok(answer) => Ok(Some(answer.thread)),
            Err(T3Error::Rejected { cause, .. }) if thread_not_found(&cause) => Ok(None),
            Err(error) => Err(Trouble::of("to read the thread", &error, "")),
        }
    }

    /// Has T3 Code take what the owner wrote. It returns once T3 Code has it for good, and not when
    /// the bot answered. Again for the same message, it changes nothing.
    pub async fn send(
        &self,
        place: &Place,
        message: &OwnerMessage,
        text: &str,
    ) -> Result<(), Trouble> {
        let client = self.client().await?;
        if !self.is_registered(&client, place).await? {
            return Err(Trouble::NotRegistered);
        }
        let thread = match self.thread(&client, place).await? {
            Some(thread) => thread,
            None => {
                self.make_thread(&client, place).await?;
                place.nudge.notify_one();
                let made = self.thread(&client, place).await?;
                made.ok_or(Trouble::ThreadPutAway)?
            }
        };
        if thread.archived_at.is_some() || thread.deleted_at.is_some() {
            return Err(Trouble::ThreadPutAway);
        }
        self.set_mode(&client, place, message, &thread).await?;
        let command = Command::MessageDispatch(MessageDispatch {
            thread_id: place.thread.clone(),
            message_id: ids::message(message),
            text: text.to_owned(),
            attachments: Vec::new(),
            created_by: Actor::User,
            creation_source: CreationSource::Web,
            dispatch_mode: DispatchMode::StartImmediately,
            fresh_context: None,
            model_selection: Some(place.selection.clone()),
        });
        let id = ids::command(Does::Send, &message.0);
        self.dispatch(&client, place, id, command, "the message", text)
            .await
    }

    /// Stops what the bot does. `of` is why, as [`ids`] says.
    pub async fn stop(&self, client: &T3Client, place: &Place, of: &str) -> Result<(), Trouble> {
        let id = ids::command(Does::Stop, of);
        let command = Command::ThreadStop {
            thread_id: place.thread.clone(),
        };
        self.dispatch(client, place, id, command, "to stop the bot", "")
            .await
    }

    async fn make_thread(&self, client: &T3Client, place: &Place) -> Result<(), Trouble> {
        let project = self.project(client, place).await?;
        let command = Command::ThreadCreate(ThreadCreate {
            thread_id: place.thread.clone(),
            project_id: project,
            title: place.name.clone(),
            model_selection: place.selection.clone(),
            runtime_mode: RuntimeMode::FullAccess,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        });
        let id = ids::command(Does::MakeThread, place.thread.as_str());
        self.dispatch(client, place, id, command, "to make the thread", "")
            .await
    }

    /// The project of the bot's folder. T3 Code has one project for a folder, and the owner may
    /// have made it.
    async fn project(&self, client: &T3Client, place: &Place) -> Result<ProjectId, Trouble> {
        const WHAT: &str = "a project for the bot's folder";
        let trouble = |error| Trouble::of(WHAT, &error, "");
        let listed = projects(&self.endpoint, &self.token)
            .await
            .map_err(trouble)?;
        let of_the_folder = listed
            .into_iter()
            .find(|project| project.deleted_at.is_none() && project.workspace_root == place.folder);
        if let Some(project) = of_the_folder {
            return Ok(project.id);
        }
        let project_id = ids::project(&place.thread);
        let made = client
            .call(CreateProject {
                command_id: ids::command(Does::MakeProject, place.thread.as_str()),
                project_id,
                title: place.name.clone(),
                workspace_root: place.folder.clone(),
                create_workspace_root_if_missing: false,
                default_model_selection: place.selection.clone(),
            })
            .await;
        Ok(made.map_err(trouble)?.id)
    }

    /// Sees that the thread's next turn runs in `full-access`: the confinement is the only wall,
    /// and a bot that asked would wait for an answer nobody can give.
    async fn set_mode(
        &self,
        client: &T3Client,
        place: &Place,
        message: &OwnerMessage,
        thread: &ThreadSummary,
    ) -> Result<(), Trouble> {
        const MODE: RuntimeMode = RuntimeMode::FullAccess;
        if thread.runtime_mode == MODE.as_str() {
            return Ok(());
        }
        // An id T3 Code took once does nothing again, so a mode that someone set back since needs
        // the next one.
        let first = ids::command(Does::SetMode, &message.0);
        for n in 1..=3 {
            let set = client.call(DispatchCommand {
                command_id: ids::attempt(&first, n),
                command: Command::ThreadRuntimeModeSet {
                    thread_id: place.thread.clone(),
                    runtime_mode: MODE,
                },
            });
            match set.await {
                Ok(_) => {}
                Err(T3Error::Rejected { cause, .. }) if is_refused_before(&cause) => continue,
                Err(error) => return Err(Trouble::of("the mode `full-access`", &error, "")),
            }
            let now = self.thread(client, place).await?;
            if now.is_some_and(|thread| thread.runtime_mode == MODE.as_str()) {
                return Ok(());
            }
        }
        Err(Trouble::Mode)
    }

    /// Sends one command under the id made for it, or under the next of its chain when T3 Code
    /// refused it before. After any other error the same id goes again: T3 Code may have taken the
    /// command and failed only to say so.
    async fn dispatch(
        &self,
        client: &T3Client,
        place: &Place,
        first: CommandId,
        command: Command,
        what: &'static str,
        words: &str,
    ) -> Result<(), Trouble> {
        for _ in 0..ATTEMPTS {
            let n = place.attempts().get(&first).copied().unwrap_or(1);
            let sent = client.call(DispatchCommand {
                command_id: ids::attempt(&first, n),
                command: command.clone(),
            });
            match sent.await {
                Ok(_) => {
                    place.attempts().remove(&first);
                    return Ok(());
                }
                Err(T3Error::Rejected { cause, .. }) if is_refused_before(&cause) => {
                    place.attempts().insert(first.clone(), n + 1);
                }
                Err(error) => return Err(Trouble::of(what, &error, words)),
            }
        }
        Err(Trouble::Refused {
            what,
            why: "again and again".into(),
        })
    }
}

fn is_refused_before(cause: &Value) -> bool {
    let parts = cause.as_array().map(Vec::as_slice).unwrap_or_default();
    parts
        .iter()
        .any(|part| part["_tag"] == "Fail" && refused_before(&part["error"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_t3_code_refuses_is_said_without_the_owners_words() {
        let refused = |detail: &str| T3Error::Rejected {
            tag: "orchestration.dispatchCommand",
            cause: json!([{ "_tag": "Fail", "error": { "detail": detail } }]),
        };
        let words = "my very private words of today";
        for (detail, shown) in [
            ("The run\nis busy", "T3 Code refused it: The run is busy"),
            (
                "cannot take 'very private words of today'",
                "T3 Code refused it: it gave no reason that can be shown",
            ),
        ] {
            let trouble = Trouble::of("it", &refused(detail), words);
            assert_eq!(trouble.to_string(), shown);
        }
    }

    #[test]
    fn the_link_shows_no_token() {
        let endpoint = Endpoint::parse("http://127.0.0.1:1").expect("an endpoint");
        let link = Link::new(endpoint, SessionToken::new("tok-secret-1"));
        assert!(!format!("{link:?}").contains("tok-secret-1"));
    }
}
