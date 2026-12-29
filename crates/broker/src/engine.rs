//! The engine port: what the broker needs from the system that runs bots' threads, in our own
//! words. An engine lives in a crate of its own, and this crate knows none of its types.

use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use node::BotId;
use serde::{Deserialize, Serialize};
use tokio::sync::OwnedSemaphorePermit;

/// The most bytes a project or thread id may have.
pub const MAX_ID_LEN: usize = 64;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        ///
        /// One to [`MAX_ID_LEN`] bytes of ASCII letters, digits, `-` and `_`, the first a letter
        /// or a digit, so an id never reads as a path, a query, or a command-line option.
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn parse(text: &str) -> Result<Self, InvalidId> {
                let fits = (1..=MAX_ID_LEN).contains(&text.len())
                    && text.as_bytes()[0].is_ascii_alphanumeric()
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                fits.then(|| Self(text.to_owned())).ok_or(InvalidId)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidId;

            fn try_from(text: String) -> Result<Self, InvalidId> {
                Self::parse(&text)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id!(
    /// A project in the engine: a workspace that threads belong to.
    ProjectId
);
id!(
    /// A thread in the engine: one conversation with an agent.
    ThreadId
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not an id")]
pub struct InvalidId;

/// One thread of a project, as a listing shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadEntry {
    pub id: ThreadId,
    pub title: String,
}

/// One thread with the project it lives in, as the engine's own state says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadView {
    pub id: ThreadId,
    pub project: ProjectId,
    pub title: String,
    /// Oldest first. The broker passes on only the newest ones.
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    Other,
}

/// A new thread a bot asks for. It names no provider, workspace, runtime mode or path: where and
/// as whom it runs is the engine's to decide from the bot, never the bot's to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub project: ProjectId,
    /// `None` leaves the title to the engine.
    pub title: Option<String>,
    pub prompt: String,
}

/// An engine call failed. It carries nothing the engine said, so nothing it said can reach a bot
/// or a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the engine call failed")]
pub struct EngineError;

/// One of a bot's [`crate::MAX_ENGINE_CALLS_PER_BOT`] engine slots, taken by one tool call. The
/// broker counts the call against the bot's bound until this slot and every clone of it have
/// dropped. Each engine call gets a clone; an engine whose work for a call can outlive the call's
/// future, such as a request already sent or something it must still stop after the broker
/// dropped the call, keeps that clone with the work until the work has ended. The bound then
/// holds for what the engine does, not only for the futures the broker holds.
///
/// An engine drops its clone once its work for the call has ended, and never keeps one longer. A
/// clone kept past that is a leak the broker cannot see: the bot's slot stays taken, and a bot
/// whose slots have all leaked is refused every engine call as busy for as long as the engine
/// keeps them, across policy reloads too, since a reload does not reset slots.
#[derive(Clone)]
pub struct Slot {
    /// Held, never read: the bot's slot is free once the last clone drops.
    _permit: Option<Arc<OwnedSemaphorePermit>>,
}

impl Slot {
    pub(crate) fn taken(permit: OwnedSemaphorePermit) -> Self {
        Self {
            _permit: Some(Arc::new(permit)),
        }
    }

    /// A slot that counts against no bound, for calling an engine outside a broker, as an
    /// engine's own tests do.
    pub fn untracked() -> Self {
        Self { _permit: None }
    }
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Slot(..)")
    }
}

/// What the broker asks of an engine. The broker decides; the engine only reports its state and
/// carries out a launch the broker already allowed.
///
/// The broker drops a call's future when the bot hangs up or the call's deadline passes, at
/// whatever await it has reached. An implementation must be safe to cancel at any await, must hold
/// the call's [`Slot`] for as long as any work it started for the call goes on, and must drop it
/// once that work has ended.
pub trait Engine: Send + Sync + 'static {
    /// The threads of one project. The broker asks only for projects the bot may read.
    fn threads(
        &self,
        project: &ProjectId,
        slot: Slot,
    ) -> impl Future<Output = Result<Vec<ThreadEntry>, EngineError>> + Send;

    /// The project a thread lives in, from the engine's own state, or `None` when the engine has
    /// no such thread. This is the state the policy is checked against: the broker asks it first
    /// and refuses a thread outside the bot's reach before any of its content is fetched, so a
    /// forbidden thread and a missing one cost the engine the same one lookup.
    fn locate(
        &self,
        thread: &ThreadId,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<ProjectId>, EngineError>> + Send;

    /// One thread with its title and messages, or `None` when the engine has no such thread. The
    /// broker asks only for a thread [`Engine::locate`] placed where the bot may read, and checks
    /// the project in the answer again.
    fn thread(
        &self,
        thread: &ThreadId,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<ThreadView>, EngineError>> + Send;

    /// Starts a thread that runs as `bot`: inside the same confinement, with the same identity,
    /// so delegated work has no more reach than the bot that asked for it.
    fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        slot: Slot,
    ) -> impl Future<Output = Result<ThreadId, EngineError>> + Send;
}

/// How the engine starts a bot's provider: the program it runs in place of the provider's own,
/// with the arguments it would have given the provider. That program confines the provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderStart {
    /// An absolute path the node made, which no bot can write.
    pub program: PathBuf,
}

/// Where a bot works, and what of the owner's it can read there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workplace {
    /// The folder it works in, by its path outside.
    pub folder: PathBuf,
    pub sees: Sight,
}

/// What a bot can read of the owner's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sight {
    /// Its folder alone, which it has at this path. A wall keeps the rest from it.
    Folder(PathBuf),
    /// All that the owner's own user can: nothing confines it.
    All,
}

impl Workplace {
    /// That of a bot with a wall, which has its folder at the path that it has outside.
    pub fn walled(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            sees: Sight::Folder(folder.to_owned()),
        }
    }
}

/// What this project knows of the engine's version, each with the version as the engine says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineVersion {
    /// The engine's contract suite ran confined bots on it.
    Tested(String),
    /// Not one of those, and nothing is known against it.
    Untested(String),
    /// Known not to run a confined bot. `why` is for the owner.
    Incompatible { version: String, why: String },
}

/// How an engine hands its tool servers, and the token each carries, to a provider it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolServerChannel {
    /// Only in the provider's `--mcp-config` argument, which the node's launcher replaces.
    Argument,
    /// On the provider's standard input, as JSON lines, which the node's launcher reads and
    /// writes again without them. Also in the argument, if at all.
    StandardInput,
    /// Some other way, described: a file, the environment. No launcher keeps it from a provider.
    Other(String),
}

/// What a node needs from an engine to run its bots confined: where to start each bot's provider,
/// and how the engine hands a provider the tool servers a confined one must not have.
pub trait Provision: Send + Sync + 'static {
    /// How the engine hands its tool servers to a provider it starts, its own and the owner's.
    /// Each may come with a token whose reach is unknown, so it is treated as everything: the node
    /// keeps every one from a confined provider, whatever its name. It can in an argument and on
    /// standard input, so it runs no bot with an engine that hands them any other way.
    fn tool_server_channel(&self) -> ToolServerChannel;

    /// The version of the engine that runs now, and what this project knows of it. The node shows
    /// the owner a warning for one that was not tested, and runs no bot with one known not to
    /// work, or with an engine that does not say.
    fn version(&self) -> impl Future<Output = Result<EngineVersion, EngineError>> + Send;

    /// The most file descriptors one call of this engine holds open in the node's process while
    /// it runs, such as the pipes of a command it starts. The node counts them for each of a
    /// bot's calls in flight.
    fn descriptors_per_call(&self) -> usize;

    /// Starts `bot`'s threads with `start` from now on, in place of the provider's own program. The bot
    /// works at `place`, and nowhere else.
    /// A registration the engine already holds under `bot`'s name that starts another program is
    /// not the caller's: it stays as it is, and the call fails. A failure leaves the engine as it
    /// was, or with no way to start the bot's provider at all.
    fn register(
        &self,
        bot: &BotId,
        start: &ProviderStart,
        place: &Workplace,
    ) -> impl Future<Output = Result<(), EngineError>> + Send;

    /// Every registration under a name [`Provision::register`] gives that the engine holds, by
    /// any node or by hand: the bot and the program it starts, an empty path when it names none
    /// the engine can read. A registration under a name `register` never gives is not listed.
    fn registered(
        &self,
    ) -> impl Future<Output = Result<Vec<(BotId, ProviderStart)>, EngineError>> + Send;

    /// Withdraws `bot`'s registration when it starts `start`: the engine no longer starts its
    /// threads with that program. A bot with none succeeds. A registration under `bot`'s name
    /// that starts any other program is not the caller's, stays, and fails the call. A failure
    /// may leave the registration in place.
    fn unregister(
        &self,
        bot: &BotId,
        start: &ProviderStart,
    ) -> impl Future<Output = Result<(), EngineError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_a_short_plain_word() {
        assert!(ThreadId::parse("4f1c2a9e-0b7d-4c55-9f3e-1a2b3c4d5e6f").is_ok());
        assert!(ThreadId::parse("a_b-C9").is_ok());
        for bad in [
            "",
            "../x",
            "a/b",
            "a b",
            "a.b",
            "é",
            "-x",
            "--project",
            "_x",
            &"x".repeat(MAX_ID_LEN + 1),
        ] {
            assert_eq!(ThreadId::parse(bad), Err(InvalidId), "{bad:?}");
        }
    }
}
