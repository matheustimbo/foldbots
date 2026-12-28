//! The closed list: all that the central service may ask of T3 Code, each call and each command with
//! every field it may have. What is not written here is refused.
//!
//! The list is types. What was asked is read into them, a field they do not name fails the read, and what
//! goes on to T3 Code is written anew from them, so nothing passes that was not understood. What a type
//! cannot tell is asked of [`Bots`] after: whether the instance is a bot's, and the folder that bot's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Bots;
use crate::turn::RunStatus;

/// A call that passed, with what goes on to T3 Code.
#[derive(Debug, PartialEq)]
pub(super) enum Passed {
    /// Answered by the gate, from what T3 Code says: see [`super::answers`].
    Environment,
    Instances,
    Projects,
    Name {
        instance: String,
        name: String,
    },
    /// Goes on to T3 Code, and its answer comes back whole.
    Once {
        tag: &'static str,
        payload: Value,
        first: First,
    },
    /// The same, for a stream.
    Follow {
        tag: &'static str,
        payload: Value,
    },
}

/// What T3 Code is asked before a command goes there.
#[derive(Debug, PartialEq)]
pub(super) enum First {
    Nothing,
    /// The project is one of this folder.
    ProjectIsOf {
        project: String,
        folder: PathBuf,
    },
    /// The session is one of this thread.
    SessionIsOf {
        session: String,
        thread: String,
    },
    /// Nothing goes on in the thread, and nothing waits there.
    IsOver {
        thread: String,
    },
    /// What this comes to in the thread is a bot's: see [`is_a_bots`].
    IsABots {
        thread: String,
        of: Of,
    },
}

/// What a command comes to in a thread.
#[derive(Debug, PartialEq)]
pub(super) enum Of {
    /// What asked with this request, or the turn that its answer begins.
    Request {
        id: String,
        /// The answer is a no without a word.
        only_no: bool,
    },
    /// Whatever runs there next.
    Next,
}

/// Whether an instance of a bot has what a command comes to. Someone can pick an instance of the owner's own in
/// a bot's thread, and what runs there then has the owner's power, outside every jail. `now` is what T3 Code
/// says of the thread. What it does not say, or not so that it is understood, is no bot's.
pub(super) fn is_a_bots(now: &Value, of: &Of, bots: &Bots) -> bool {
    let own = |instance: &Value| instance.as_str().is_some_and(|id| bots.get(id).is_some());
    let list = |what: &str| now[what].as_array().map(Vec::as_slice);
    let Some(runs) = list("runs") else {
        return false;
    };
    let open = |run: &&Value| {
        let status = serde_json::from_value::<RunStatus>(run["status"].clone());
        match status {
            Ok(status) if status.ended() => false,
            // One that waits has asked nothing yet.
            Ok(RunStatus::Queued) => *of == Of::Next,
            _ => true,
        }
    };
    let turns = runs.iter().filter(open);
    if !own(&now["thread"]["modelSelection"]["instanceId"])
        || !{ turns }.all(|run| own(&run["providerInstanceId"]))
    {
        return false;
    }
    let Of::Request { id, only_no } = of else {
        return true;
    };
    let mut asked = list("runtimeRequests").unwrap_or_default().iter();
    let Some(asked) = asked.find(|asked| asked["id"] == **id) else {
        return false;
    };
    let way = &asked["responseCapability"];
    match way["type"].as_str() {
        Some("live") => {
            let mut sessions = list("providerSessions").unwrap_or_default().iter();
            let session = sessions.find(|session| session["id"] == way["providerSessionId"]);
            session.is_some_and(|session| own(&session["providerInstanceId"]))
        }
        // The answer begins a turn on the thread's own instance, or nothing takes it any more.
        Some("message" | "not_resumable") => true,
        // A way that came to T3 Code later. The turn must not wait for ever, so a no passes.
        Some(_) => *only_no,
        None => false,
    }
}

/// Why something does not pass, for the log: a kind, and never a word of what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Refused {
    /// No such call is on the list.
    Call,
    /// The call is, and not what it holds: a thread that is not a bot's, a field or a command that is not
    /// on the list.
    Shape(&'static str),
    /// It names an instance that is no bot's of this node.
    Instance,
    /// It names a folder, a project or a session that is not the bot's.
    Place,
    /// The thread, or what asks or waits there, is on an instance that is no bot's of this node.
    Elsewhere,
    /// Something goes on in the thread, or waits there.
    AtWork,
    /// `/logout` signs the provider out, and only the node's session may.
    SignOut,
    /// Not a call but a caller: as many as there is room for are heard.
    Caller,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Call => f.write_str("a call that is not on the list"),
            Self::Shape(call) => write!(f, "`{call}` with something that is not on the list"),
            Self::Instance => f.write_str("a provider instance that is no bot's of this node"),
            Self::Place => f.write_str("a folder, a project or a session that is not the bot's"),
            Self::Elsewhere => f.write_str(
                "a command for a thread that is on another provider instance than a bot's",
            ),
            Self::AtWork => f.write_str("to put a thread away in which something goes on"),
            Self::Caller => f.write_str("a caller, since it hears as many as it can"),
            Self::SignOut => f.write_str("a message that signs the provider out"),
        }
    }
}

pub(super) const ENVIRONMENT: &str = "foldbots.environment";
pub(super) const PROJECTS: &str = "foldbots.projects";
pub(super) const NAME: &str = "foldbots.nameInstance";
pub(super) const SETTINGS: &str = "server.getSettings";
pub(super) const READ: &str = "orchestration.getThreadProjection";
const FOLLOW: &str = "orchestration.subscribeThread";
const PROJECT: &str = "projects.mutate";
const COMMAND: &str = "orchestration.dispatchCommand";

// ---------- the calls ----------

/// Judges one call.
pub(super) fn judge(tag: &str, payload: Value, bots: &Bots) -> Result<Passed, Refused> {
    match tag {
        // T3 Code's version.
        ENVIRONMENT => read::<Empty>(ENVIRONMENT, payload).map(|_| Passed::Environment),
        // The bots' own instances, and no other: whether each is on, and the program it starts.
        SETTINGS => read::<Empty>(SETTINGS, payload).map(|_| Passed::Instances),
        // The projects of the bots' own folders, and no other.
        PROJECTS => read::<Empty>(PROJECTS, payload).map(|_| Passed::Projects),
        // How the instance of a bot shows in T3 Code.
        NAME => {
            let Name { instance_id, name } = read(NAME, payload)?;
            bots.folder(&instance_id).ok_or(Refused::Instance)?;
            Ok(Passed::Name {
                instance: instance_id,
                name,
            })
        }
        // How a thread of a bot stands. With its messages, for what goes along to the bot's next folder: the
        // call below gives those too.
        READ => {
            let asked: ReadThread = read(READ, payload)?;
            let fields: Vec<_> = asked.fields.iter().map(String::as_str).collect();
            match fields[..] {
                [] | ["runs", "providerSessions"] | ["runs", "messages"] => {
                    once(READ, &asked, First::Nothing)
                }
                _ => Err(Refused::Shape(READ)),
            }
        }
        // All of a thread of a bot, and what comes to it.
        FOLLOW => {
            let asked: FollowThread = read(FOLLOW, payload)?;
            Ok(Passed::Follow {
                tag: FOLLOW,
                payload: written(&asked),
            })
        }
        // A project for a bot's folder that has none.
        PROJECT => {
            let asked: Project = read(PROJECT, payload)?;
            let Project::Create {
                default_model_selection: of,
                workspace_root,
                create_workspace_root_if_missing: makes,
                ..
            } = &asked;
            if *makes {
                return Err(Refused::Shape(PROJECT));
            }
            let folder = bots.folder(&of.instance_id).ok_or(Refused::Instance)?;
            if *workspace_root != folder {
                return Err(Refused::Place);
            }
            once(PROJECT, &asked, First::Nothing)
        }
        COMMAND => {
            let asked: Command = read(COMMAND, payload)?;
            let first = asked.judge(bots)?;
            once(COMMAND, &asked, first)
        }
        _ => Err(Refused::Call),
    }
}

// ---------- the commands ----------

/// Each is for a thread whose id begins with `foldbots-`, under a command id that does too.
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all_fields = "camelCase", deny_unknown_fields)]
enum Command {
    /// A thread in the project of the bot's own folder, on the bot's own instance.
    #[serde(rename = "thread.create")]
    CreateThread {
        command_id: Ours,
        thread_id: Ours,
        project_id: String,
        title: String,
        /// Else T3 Code asks a title of an instance of its own choice, which no jail confines.
        title_renamed: bool,
        model_selection: Selection,
        runtime_mode: Mode,
        interaction_mode: Usual,
        branch: (),
        worktree_path: (),
        created_by: User,
        creation_source: Web,
    },
    /// What the owner wrote, to the bot's own instance.
    #[serde(rename = "message.dispatch")]
    Send {
        command_id: Ours,
        thread_id: Ours,
        message_id: Ours,
        text: String,
        attachments: [(); 0],
        created_by: User,
        creation_source: Web,
        dispatch_mode: AtOnce,
        model_selection: Selection,
    },
    #[serde(rename = "thread.model-selection.set")]
    SetInstance {
        command_id: Ours,
        thread_id: Ours,
        model_selection: Selection,
    },
    #[serde(rename = "thread.runtime-mode.set")]
    SetMode {
        command_id: Ours,
        thread_id: Ours,
        runtime_mode: Mode,
    },
    /// Its title, or that its last turn does not go on by itself after the usage limit: one of the two.
    #[serde(rename = "thread.metadata.update")]
    Set {
        command_id: Ours,
        thread_id: Ours,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit_recovery: Option<StayAtLimit>,
    },
    #[serde(rename = "thread.stop")]
    Stop {
        command_id: Ours,
        thread_id: Ours,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    #[serde(rename = "queue.resume")]
    GoOn { command_id: Ours, thread_id: Ours },
    #[serde(rename = "run.interrupt")]
    EndTurn {
        command_id: Ours,
        thread_id: Ours,
        run_id: String,
    },
    #[serde(rename = "queued-run.cancel")]
    TakeBack {
        command_id: Ours,
        thread_id: Ours,
        run_id: String,
    },
    #[serde(rename = "provider-session.detach")]
    EndSession {
        command_id: Ours,
        thread_id: Ours,
        provider_session_id: String,
    },
    /// Puts away a thread that the bot left with its folder. The owner can take it out again.
    #[serde(rename = "thread.archive")]
    PutAway { command_id: Ours, thread_id: Ours },
    /// The owner's answer to what the bot asked. None lets a tool run for the rest of the session.
    #[serde(rename = "runtime-request.respond")]
    Answer {
        command_id: Ours,
        thread_id: Ours,
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<Decision>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<BTreeMap<String, Said>>,
    },
    #[serde(rename = "thread.user-input.dismiss")]
    PutAside {
        command_id: Ours,
        thread_id: Ours,
        request_id: String,
    },
}

impl Command {
    /// What its fields cannot tell by themselves.
    fn judge(&self, bots: &Bots) -> Result<First, Refused> {
        let folder = |of: &Selection| bots.folder(&of.instance_id).ok_or(Refused::Instance);
        match self {
            Self::CreateThread {
                title_renamed: false,
                ..
            } => Err(Refused::Shape(COMMAND)),
            Self::CreateThread {
                model_selection,
                project_id,
                ..
            } => Ok(First::ProjectIsOf {
                project: project_id.clone(),
                folder: folder(model_selection)?,
            }),
            Self::Send {
                model_selection,
                text,
                ..
            } => {
                folder(model_selection)?;
                match signs_out(text) {
                    true => Err(Refused::SignOut),
                    false => Ok(First::Nothing),
                }
            }
            Self::SetInstance {
                model_selection, ..
            } => folder(model_selection).map(|_| First::Nothing),
            Self::EndSession {
                thread_id,
                provider_session_id,
                ..
            } => Ok(First::SessionIsOf {
                session: provider_session_id.clone(),
                thread: thread_id.0.clone(),
            }),
            // On whatever instance it is: the owner may have picked one of their own there.
            Self::PutAway { thread_id, .. } => Ok(First::IsOver {
                thread: thread_id.0.clone(),
            }),
            Self::Answer {
                decision, answers, ..
            } if decision.is_some() == answers.is_some() => Err(Refused::Shape(COMMAND)),
            // What a stop, an interrupt and the like come to is an end, and those are free.
            Self::Answer {
                thread_id,
                request_id,
                decision,
                feedback,
                ..
            } => Ok(First::IsABots {
                thread: thread_id.0.clone(),
                of: Of::Request {
                    id: request_id.clone(),
                    only_no: feedback.is_none()
                        && matches!(decision, Some(Decision::Decline | Decision::Cancel)),
                },
            }),
            Self::PutAside {
                thread_id,
                request_id,
                ..
            } => Ok(First::IsABots {
                thread: thread_id.0.clone(),
                of: Of::Request {
                    id: request_id.clone(),
                    only_no: false,
                },
            }),
            Self::SetMode { thread_id, .. } | Self::GoOn { thread_id, .. } => Ok(First::IsABots {
                thread: thread_id.0.clone(),
                of: Of::Next,
            }),
            Self::Set {
                title,
                limit_recovery,
                ..
            } if title.is_some() == limit_recovery.is_some() => Err(Refused::Shape(COMMAND)),
            _ => Ok(First::Nothing),
        }
    }
}

/// T3 Code asks `providers:manage` for a message that is `/logout`, and takes it from the node's session.
fn signs_out(text: &str) -> bool {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    let text = text.trim_start_matches(blank).to_lowercase();
    text.starts_with("/logout")
}

// ---------- the fields ----------

/// An id the connector made: `foldbots-`, and then letters, digits, `.` and `-`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(try_from = "String")]
struct Ours(String);

impl TryFrom<String> for Ours {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
        let ours = id
            .strip_prefix("foldbots-")
            .is_some_and(|rest| (1..=64).contains(&rest.len()) && rest.bytes().all(plain));
        ours.then_some(Self(id)).ok_or("not an id of a bot's")
    }
}

/// Another option of T3 Code's for a selection fails the read.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    instance_id: String,
    model: String,
}

/// Whether the bot asks first. Its jail is the wall in both.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    FullAccess,
    ApprovalRequired,
}

/// The turn that met the usage limit, and when T3 Code says that the limit is over.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StayAtLimit {
    run_id: String,
    reset_at: String,
    auto_resume: Never,
}

/// `false`, and nothing else.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(try_from = "bool", into = "bool")]
struct Never;

impl TryFrom<bool> for Never {
    type Error = &'static str;

    fn try_from(value: bool) -> Result<Self, Self::Error> {
        (!value).then_some(Self).ok_or("not `false`")
    }
}

impl From<Never> for bool {
    fn from(_: Never) -> Self {
        false
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Decision {
    Accept,
    Decline,
    Cancel,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum Said {
    One(String),
    Some(Vec<String>),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", tag = "type", deny_unknown_fields)]
enum AtOnce {
    StartImmediately {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Usual {
    Default,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum User {
    User,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Web {
    Web,
}

// ---------- the other calls ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Name {
    instance_id: String,
    name: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadThread {
    thread_id: Ours,
    fields: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FollowThread {
    thread_id: Ours,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all_fields = "camelCase", deny_unknown_fields)]
enum Project {
    #[serde(rename = "project.create")]
    Create {
        command_id: Ours,
        project_id: Ours,
        title: String,
        workspace_root: PathBuf,
        create_workspace_root_if_missing: bool,
        default_model_selection: Selection,
    },
}

fn read<T: serde::de::DeserializeOwned>(call: &'static str, payload: Value) -> Result<T, Refused> {
    serde_json::from_value(payload).map_err(|_| Refused::Shape(call))
}

fn written(asked: &impl Serialize) -> Value {
    serde_json::to_value(asked).expect("what was read from JSON is JSON")
}

fn once(tag: &'static str, asked: &impl Serialize, first: First) -> Result<Passed, Refused> {
    Ok(Passed::Once {
        tag,
        payload: written(asked),
        first,
    })
}

#[cfg(test)]
#[path = "list/tests.rs"]
mod tests;
