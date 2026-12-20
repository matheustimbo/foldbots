//! The engine port: what the broker needs from the system that runs bots' threads, in our own
//! words. T3 Code is the first engine. Its implementation lives in `t3-adapter`, and this crate
//! knows no T3 Code type.

use std::fmt;
use std::future::Future;

use node::BotId;
use serde::{Deserialize, Serialize};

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

/// What the broker asks of an engine. The broker decides; the engine only reports its state and
/// carries out a launch the broker already allowed.
///
/// The broker drops a call's future when the bot hangs up or the call's deadline passes, at
/// whatever await it has reached. An implementation must be safe to cancel at any await.
pub trait Engine: Send + Sync + 'static {
    /// The threads of one project. The broker asks only for projects the bot may read.
    fn threads(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<ThreadEntry>, EngineError>> + Send;

    /// The project a thread lives in, from the engine's own state, or `None` when the engine has
    /// no such thread. This is the state the policy is checked against: the broker asks it first
    /// and refuses a thread outside the bot's reach before any of its content is fetched, so a
    /// forbidden thread and a missing one cost the engine the same one lookup.
    fn locate(
        &self,
        thread: &ThreadId,
    ) -> impl Future<Output = Result<Option<ProjectId>, EngineError>> + Send;

    /// One thread with its title and messages, or `None` when the engine has no such thread. The
    /// broker asks only for a thread [`Engine::locate`] placed where the bot may read, and checks
    /// the project in the answer again.
    fn thread(
        &self,
        thread: &ThreadId,
    ) -> impl Future<Output = Result<Option<ThreadView>, EngineError>> + Send;

    /// Starts a thread that runs as `bot`: inside the same confinement, with the same identity,
    /// so delegated work has no more reach than the bot that asked for it.
    fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
    ) -> impl Future<Output = Result<ThreadId, EngineError>> + Send;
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
