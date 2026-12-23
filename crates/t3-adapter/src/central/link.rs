//! What the connector asks of T3 Code: one connection for all bots, and the calls that make a
//! bot's thread and send it what its owner wrote.
//!
//! **A bot's text reaches only that bot's confined instance.** Every message names the bot's own
//! instance, whatever the thread says, and is sent only after T3 Code's settings showed that
//! instance there, on, and starting the program the node service made for the bot. The thread itself
//! is put on that instance too, for the turns T3 Code begins without a message of ours, and T3 Code
//! is told to write no title from its messages, which it would ask of an instance of its choice.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex as StdMutex, PoisonError};
use std::time::Duration;

use broker::EngineVersion;
use client_contract::{BotId, ChannelId, MessageId as OwnerMessage};
use serde_json::Value;
use tokio::sync::{Mutex, Notify, watch};

use super::ids::{self, Does};
use super::say::{Said, clean, say};
use crate::client::{environment, projects, session_scopes};
use crate::command::{
    Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode,
    ThreadCreate,
};
use crate::engine::{BOT_DRIVER, known, program_of, thread_deleted, thread_not_found};
use crate::ids::{CommandId, ProjectId, ProviderInstanceId, RunId, ThreadId};
use crate::model::{Actor, CreationSource, ListedProject, ThreadSummary};
use crate::requests::refused_before;
use crate::rpc::{CreateProject, DispatchCommand, GetSettings, GetThreadSummary, Rpc};
use crate::secret::SessionToken;
use crate::{Endpoint, T3Client, T3Error};

/// What the session may do, and no more: with less the bots do not work, and with more the token
/// that lies on the disk could change T3 Code's settings.
const SCOPES: [&str; 2] = ["orchestration:operate", "orchestration:read"];

/// How long T3 Code may take to answer one call.
const CALL: Duration = Duration::from_secs(10);

/// How many ids one command goes through at once, past those T3 Code refused before.
const ATTEMPTS: u32 = 64;

/// How many threads past the bot's last one are looked for at each start. Past as many that were
/// deleted, the next message finds the thread.
const AHEAD: u32 = 8;

/// What every bot's thread runs in.
const MODE: RuntimeMode = RuntimeMode::FullAccess;

/// How many times the connector looks whether what it set on a thread is so.
const ROUNDS: u32 = 8;

/// What stands in the way of a bot, in words for its owner. None of them holds a word T3 Code said:
/// its reasons can quote what the owner wrote, now or before.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum Trouble {
    #[error("T3 Code cannot be reached ({0})")]
    Unreachable(&'static str),
    #[error(
        "T3 Code does not take the session in the file that `engine.session` names: it ended, was \
         taken back, or is of another T3 Code. Make another, put it in that file, and start this \
         program again"
    )]
    Session,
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
    #[error(
        "its thread in T3 Code is archived. Nothing is sent to it, and what you write waits until \
         you take the thread out of the archive there"
    )]
    Archived,
    #[error(
        "its thread in T3 Code was deleted, with what the bot remembered. Your next message begins \
         another"
    )]
    Deleted,
    #[error(
        "its thread in T3 Code works in another folder than the one the node service gives it. \
         Nothing is sent to it, and what you write waits. Give the bot its old folder back, or \
         delete the thread in T3 Code: what you wrote then begins another, where the bot remembers \
         nothing of this one"
    )]
    Folder,
    #[error(
        "T3 Code does not let {0} of its thread be set now, as while a turn or a command in the \
         background runs there. What you write waits, and goes by itself once that is over. To go \
         on at once, stop it in T3 Code"
    )]
    Busy(&'static str),
    #[error(
        "its thread in T3 Code does not keep what this program sets, so nothing is sent to it. \
         What you write waits"
    )]
    NotKept,
    #[error(
        "this program cannot read all that T3 Code tells of it, so nothing is sent to it, and what \
         you write waits. If that does not end, delete its thread in T3 Code: what you wrote then \
         begins another, where the bot remembers nothing of this one"
    )]
    Unseen,
    #[error("T3 Code refused {0}. Its own log says why")]
    Refused(&'static str),
    #[error("T3 Code said something this program does not read, on {0}")]
    Unreadable(&'static str),
}

impl Trouble {
    /// `what` names the call.
    pub fn of(what: &'static str, error: &T3Error) -> Self {
        match error {
            T3Error::Rejected { .. } => Self::Refused(what),
            T3Error::Decode { .. } | T3Error::Defect { .. } => Self::Unreadable(what),
            T3Error::Auth { .. } => Self::Session,
            T3Error::Timeout { .. } => Self::Unreachable("it does not answer"),
            _ => Self::Unreachable("no connection"),
        }
    }

    /// Whether the connection itself may be at fault, so that another should be made.
    fn is_of_the_connection(&self) -> bool {
        matches!(self, Self::Unreachable(_))
    }
}

/// Whether the connector sees what the bot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    /// Its thread was not read yet, or not since the connection was lost.
    NotYet,
    Clear,
    /// T3 Code tells something of it that this program cannot read.
    Blind,
}

/// One bot: where T3 Code runs it and where its owner reads it.
#[derive(Debug)]
pub(super) struct Place {
    pub bot: BotId,
    /// The bot's name, for the title of its thread.
    pub name: String,
    pub channel: ChannelId,
    pub folder: PathBuf,
    /// The bot's own instance, and the model it runs.
    pub selection: ModelSelection,
    /// The program the node service made to start this bot confined.
    pub program: PathBuf,
    /// The bot's thread may have come to be.
    pub nudge: Notify,
    pub view: watch::Sender<View>,
    /// What the owner wrote waits for something.
    pub halted: AtomicBool,
    /// What stands in the way of a delivery, and of following the thread.
    pub delivering: Said,
    pub following: Said,
    /// Which of its threads the bot is in, from 1.
    nth: AtomicU32,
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
            bot,
            name,
            channel,
            folder,
            selection,
            program,
            nudge: Notify::new(),
            view: watch::Sender::new(View::NotYet),
            halted: AtomicBool::new(false),
            delivering: Said::default(),
            following: Said::default(),
            nth: AtomicU32::new(1),
            refused: StdMutex::default(),
        }
    }

    pub fn thread(&self) -> ThreadId {
        self.nth_thread(self.nth())
    }

    fn nth(&self) -> u32 {
        self.nth.load(Ordering::SeqCst)
    }

    fn nth_thread(&self, n: u32) -> ThreadId {
        ids::thread(&self.channel, &self.bot, n)
    }

    /// Whether this is the bot's own instance, and no other.
    pub fn owns(&self, instance: Option<&ProviderInstanceId>) -> bool {
        instance == Some(&self.selection.instance_id)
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
        let client = connected.unwrap_or(Err(Trouble::Unreachable("it does not answer")))?;
        Ok(held.insert(client).clone())
    }

    async fn connect(&self) -> Result<T3Client, Trouble> {
        let trouble = |error| Trouble::of("the connection", &error);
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
        if scopes.is_empty() {
            // So T3 Code tells of a session it does not know.
            return Err(Trouble::Session);
        }
        if scopes != SCOPES {
            return Err(Trouble::Scopes(clean(&scopes.join(", "))));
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
        let settings = settings.map_err(|error| Trouble::of("its settings", &error))?;
        let instance = settings
            .provider_instances
            .get(&place.selection.instance_id);
        Ok(instance.is_some_and(|instance| {
            instance["enabled"] == true
                && instance["driver"] == BOT_DRIVER
                && program_of(instance).as_ref() == Some(&place.program)
        }))
    }

    /// The thread, or `None` when T3 Code has none of this id, as before it is made and after it was
    /// deleted.
    pub async fn thread(
        &self,
        client: &T3Client,
        id: &ThreadId,
    ) -> Result<Option<ThreadSummary>, Trouble> {
        match client.call(GetThreadSummary::new(id.clone())).await {
            Ok(answer) => Ok(Some(answer.thread).filter(|thread| thread.deleted_at.is_none())),
            Err(T3Error::Rejected { cause, .. })
                if thread_not_found(&cause) || thread_deleted(&cause) =>
            {
                Ok(None)
            }
            Err(error) => Err(Trouble::of("to read the thread", &error)),
        }
    }

    /// Looks for the thread the bot goes on in, among those after the one it was in last. Without
    /// one the bot stays where it is: the next message says where that is.
    pub async fn find(&self, client: &T3Client, place: &Place) -> Result<(), Trouble> {
        let from = place.nth();
        for n in from..from + AHEAD {
            if self.thread(client, &place.nth_thread(n)).await?.is_some() {
                place.nth.fetch_max(n, Ordering::SeqCst);
                break;
            }
        }
        Ok(())
    }

    /// Has T3 Code take what the owner wrote. It returns once T3 Code has it for good, and not when
    /// the bot answered. Again for the same message, it changes nothing.
    ///
    /// The order matters. The thread is on the bot's own instance before it is in `full-access`, so
    /// that no thread is ever left in that mode on another. All that T3 Code begins there on its own
    /// then runs where this message does.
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
        let mut view = place.view.subscribe();
        let seen = tokio::time::timeout(CALL, view.wait_for(|view| *view != View::NotYet));
        match seen.await.map(|view| view.map(|view| *view)) {
            Ok(Ok(View::Clear)) => {}
            Ok(Ok(_)) => return Err(Trouble::Unseen),
            _ => return Err(Trouble::Unreachable("its thread was not read yet")),
        }
        let thread = self.current(&client, place).await?;
        if thread.archived_at.is_some() {
            return Err(Trouble::Archived);
        }
        self.check_folder(place, &thread).await?;
        self.put_right(&client, place, thread).await?;
        let command = Command::MessageDispatch(MessageDispatch {
            thread_id: place.thread(),
            message_id: ids::message(message),
            text: words(text),
            attachments: Vec::new(),
            created_by: Actor::User,
            creation_source: CreationSource::Web,
            dispatch_mode: DispatchMode::StartImmediately,
            fresh_context: None,
            model_selection: Some(place.selection.clone()),
        });
        let id = ids::command(Does::Send, &message.0);
        self.dispatch(&client, place, id, command, "the message")
            .await
    }

    /// Stops what the bot does in the thread. `of` is why, as [`ids`] says.
    pub async fn stop(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadId,
        of: &str,
    ) -> Result<(), Trouble> {
        let id = ids::command(Does::Stop, of);
        let command = Command::ThreadStop {
            thread_id: thread.clone(),
        };
        self.dispatch(client, place, id, command, "to stop the bot")
            .await
    }

    /// Takes a turn back that waits to begin. `false` when T3 Code refuses, as for one that began.
    pub async fn take_back(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadId,
        run: &RunId,
    ) -> Result<bool, Trouble> {
        let id = ids::command(Does::TakeBack, run.as_str());
        let command = Command::QueuedRunCancel {
            thread_id: thread.clone(),
            run_id: run.clone(),
        };
        let what = "to take a turn back";
        match self.dispatch(client, place, id, command, what).await {
            Ok(()) => Ok(true),
            Err(Trouble::Refused(_)) => Ok(false),
            Err(trouble) => Err(trouble),
        }
    }

    /// The thread the bot is in, made when there is none. One that T3 Code says was made and does
    /// not have was deleted, and the bot goes on in the next.
    async fn current(&self, client: &T3Client, place: &Place) -> Result<ThreadSummary, Trouble> {
        for _ in 0..ATTEMPTS {
            let nth = place.nth();
            let id = place.nth_thread(nth);
            if let Some(thread) = self.thread(client, &id).await? {
                return Ok(thread);
            }
            self.make_thread(client, place, &id).await?;
            place.nudge.notify_one();
            if let Some(thread) = self.thread(client, &id).await? {
                return Ok(thread);
            }
            place.nth.fetch_max(nth + 1, Ordering::SeqCst);
        }
        Err(Trouble::Deleted)
    }

    async fn make_thread(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadId,
    ) -> Result<(), Trouble> {
        let project = self.project(client, place, thread).await?;
        let command = Command::ThreadCreate(ThreadCreate {
            thread_id: thread.clone(),
            project_id: project,
            title: place.name.clone(),
            title_renamed: true,
            model_selection: place.selection.clone(),
            runtime_mode: RuntimeMode::FullAccess,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        });
        let id = ids::command(Does::MakeThread, thread.as_str());
        self.dispatch(client, place, id, command, "to make the thread")
            .await
    }

    async fn projects(&self) -> Result<Vec<ListedProject>, Trouble> {
        let listed = projects(&self.endpoint, &self.token).await;
        listed.map_err(|error| Trouble::of("to list the projects", &error))
    }

    /// The project of the bot's folder. T3 Code has one project for a folder, and the owner may
    /// have made it.
    async fn project(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadId,
    ) -> Result<ProjectId, Trouble> {
        let first = ids::command(Does::MakeProject, thread.as_str());
        for _ in 0..ATTEMPTS {
            let mut listed = self.projects().await?.into_iter();
            let of_the_folder = listed.find(|project| {
                project.deleted_at.is_none() && project.workspace_root == place.folder
            });
            if let Some(project) = of_the_folder {
                return Ok(project.id);
            }
            let make = |command_id, n| CreateProject {
                command_id,
                project_id: ids::project(thread, n),
                title: place.name.clone(),
                workspace_root: place.folder.clone(),
                create_workspace_root_if_missing: false,
                default_model_selection: place.selection.clone(),
            };
            let what = "to make a project for the bot's folder";
            let n = self.chain(client, place, &first, what, make).await?;
            // One that was made and is not there was deleted.
            place.attempts().insert(first.clone(), n + 1);
        }
        Err(Trouble::NotKept)
    }

    /// Sees that the thread works in the bot's folder. The launcher refuses every turn elsewhere,
    /// and the owner would never have an answer.
    async fn check_folder(&self, place: &Place, thread: &ThreadSummary) -> Result<(), Trouble> {
        let mut listed = self.projects().await?.into_iter();
        let project = listed.find(|project| project.id == thread.project_id);
        let folder = |folder: &PathBuf| *folder == place.folder;
        let here = project.is_some_and(|project| folder(&project.workspace_root))
            && thread.worktree_path.as_ref().is_none_or(folder);
        if here { Ok(()) } else { Err(Trouble::Folder) }
    }

    /// Sees that the thread itself is on the bot's instance, since T3 Code begins turns there that
    /// no message of the connector names one for; that its next turn runs in `full-access`: the
    /// confinement is the only wall, and a bot that asked would wait for an answer nobody can give;
    /// and that T3 Code writes no title from what the owner wrote.
    async fn put_right(
        &self,
        client: &T3Client,
        place: &Place,
        mut thread: ThreadSummary,
    ) -> Result<(), Trouble> {
        for _ in 0..ROUNDS {
            if !place.owns(Some(&thread.model_selection.instance_id)) {
                self.put_instance(client, place, &thread).await?;
            } else if thread.runtime_mode != MODE.as_str() {
                let command = Command::ThreadRuntimeModeSet {
                    thread_id: thread.id.clone(),
                    runtime_mode: MODE,
                };
                self.put(client, place, &thread, Does::SetMode, command, "the mode")
                    .await?;
            } else if !thread.title_renamed {
                let command = Command::ThreadRename {
                    thread_id: thread.id.clone(),
                    title: thread.title.clone(),
                };
                self.put(
                    client,
                    place,
                    &thread,
                    Does::KeepTitle,
                    command,
                    "the title",
                )
                .await?;
            } else {
                return Ok(());
            }
            let now = self.thread(client, &thread.id).await?;
            thread = now.ok_or(Trouble::Deleted)?;
        }
        Err(Trouble::NotKept)
    }

    /// Puts the thread back on the bot's own instance.
    pub async fn put_instance(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadSummary,
    ) -> Result<(), Trouble> {
        let command = Command::ThreadModelSelectionSet {
            thread_id: thread.id.clone(),
            model_selection: place.selection.clone(),
        };
        let does = Does::SetSelection;
        self.put(client, place, thread, does, command, "the provider")
            .await
    }

    /// Sets something of the thread as it is since it last changed. An id T3 Code took once does
    /// nothing again, so the next try goes under another.
    async fn put(
        &self,
        client: &T3Client,
        place: &Place,
        thread: &ThreadSummary,
        does: Does,
        command: Command,
        what: &'static str,
    ) -> Result<(), Trouble> {
        let since = format!("{} {}", thread.id.as_str(), thread.updated_at);
        let first = ids::command(does, &since);
        let make = |command_id, _| DispatchCommand {
            command_id,
            command: command.clone(),
        };
        match self.chain(client, place, &first, what, make).await {
            Ok(n) => {
                place.attempts().insert(first, n + 1);
                Ok(())
            }
            Err(Trouble::Refused(what)) => Err(Trouble::Busy(what)),
            Err(trouble) => Err(trouble),
        }
    }

    async fn dispatch(
        &self,
        client: &T3Client,
        place: &Place,
        first: CommandId,
        command: Command,
        what: &'static str,
    ) -> Result<(), Trouble> {
        let make = |command_id, _| DispatchCommand {
            command_id,
            command: command.clone(),
        };
        self.chain(client, place, &first, what, make).await?;
        place.attempts().remove(&first);
        Ok(())
    }

    /// Sends one command under the id made for it, or under the next of its chain when T3 Code
    /// refused it before, and says which one T3 Code took. After any other error the same id goes
    /// again: T3 Code may have taken the command and failed only to say so.
    async fn chain<R: Rpc>(
        &self,
        client: &T3Client,
        place: &Place,
        first: &CommandId,
        what: &'static str,
        make: impl Fn(CommandId, u32) -> R,
    ) -> Result<u32, Trouble> {
        for _ in 0..ATTEMPTS {
            let n = place.attempts().get(first).copied().unwrap_or(1);
            match client.call(make(ids::attempt(first, n), n)).await {
                Ok(_) => return Ok(n),
                Err(T3Error::Rejected { cause, .. }) if is_refused_before(&cause) => {
                    place.attempts().insert(first.clone(), n + 1);
                }
                Err(error) => return Err(Trouble::of(what, &error)),
            }
        }
        // The next call goes on from here.
        Err(Trouble::Refused(what))
    }
}

/// What the owner wrote, as words. T3 Code reads some messages as commands of its own, by how they
/// begin: `/compact` and `/goal` act on the thread, and `/logout` signs the provider out. The
/// provider reads others, which T3 Code then knows nothing of. A mark that nobody sees goes before
/// the slash, the one T3 Code itself puts in for this.
fn words(text: &str) -> String {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    if text.trim_start_matches(blank).starts_with('/') {
        format!("\u{2060}{text}")
    } else {
        text.to_owned()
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

    /// Its reason can quote this message or one before it, so no word of it is shown.
    #[test]
    fn nothing_t3_code_says_is_in_a_trouble() {
        let secret = "4711";
        for error in [
            T3Error::Rejected {
                tag: "orchestration.dispatchCommand",
                cause: json!([{ "_tag": "Fail", "error": { "detail": secret } }]),
            },
            T3Error::Decode {
                tag: "orchestration.getThreadProjection",
                detail: secret.into(),
            },
            T3Error::Defect {
                tag: "orchestration.getThreadProjection",
                defect: json!(secret),
            },
            T3Error::Connection {
                context: "websocket",
                detail: secret.into(),
            },
        ] {
            let trouble = Trouble::of("the message", &error);
            assert!(!trouble.to_string().contains(secret), "{trouble}");
        }
    }

    #[test]
    fn what_begins_like_a_command_goes_as_words() {
        for (text, changed) in [
            ("hello", false),
            ("and/or", false),
            ("", false),
            ("/compact", true),
            (" \n/LOGOUT ", true),
            ("\u{feff}/goal eat", true),
            ("/home/lia is full", true),
        ] {
            let sent = words(text);
            assert_eq!(sent != text, changed, "{text:?}");
            assert!(sent.ends_with(text));
            let read = sent.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            assert!(!read.starts_with('/'), "{text:?}");
        }
    }

    #[test]
    fn the_link_shows_no_token() {
        let endpoint = Endpoint::parse("http://127.0.0.1:1").expect("an endpoint");
        let link = Link::new(endpoint, SessionToken::new("tok-secret-1"));
        assert!(!format!("{link:?}").contains("tok-secret-1"));
    }
}
