//! What is asked of the node about the bots from the app, and what it answers, over the socket
//! [`SOCKET_NAME`].
//!
//! # On the wire
//!
//! A caller sends one line of JSON, a [`Question`], and reads one line, its [`Answer`]. It may then
//! send the next on the same connection. It may also leave the connection open and idle: its end
//! says that the node went. The node answers one question at a time, in the order they reached it. A
//! list of folders that has begun holds up no other question.
//!
//! - A question is at most [`QUESTION_MAX`] bytes with its line end, and an answer
//!   [`ANSWER_MAX`]. A question that is longer, or whose line does not end within
//!   [`QUESTION_WITHIN`], closes the connection.
//! - A line that is no question of this page is answered [`No::NotUnderstood`].
//! - Every question is answered within [`ANSWER_WITHIN`] of its line, the wait for its turn
//!   included.
//! - At most [`CONNECTIONS_MAX`] connections are open at a time. One more is closed at once.
//! - A caller that leaves does not end what it asked for. It asks again to learn how it went.
//!
//! # The questions
//!
//! | Question | What it does | Answers besides [`Answer::No`] |
//! |---|---|---|
//! | [`forbid`](Question::Forbid) | Says which places of the caller's own no bot may touch | `done` |
//! | [`list`](Question::List) | | `bots` |
//! | [`folders`](Question::Folders) | Lists one folder of the owner's home | `folders` |
//! | [`make`](Question::Make) | Makes a bot, starts it, and holds it | `placed` |
//! | [`change`](Question::Change) | Changes a kept bot, and holds the change | `placed` |
//! | [`stop`](Question::Stop) | Ends a kept bot's work. It can come back | `done` |
//! | [`keep`](Question::Keep) | What was made or changed is for good | `done` |
//! | [`takeBack`](Question::TakeBack) | Undoes the last `make`, `change` or `stop` | `done` |
//! | [`forget`](Question::Forget) | Removes a stopped bot for good, and not the folder it worked in | `done` |
//!
//! Each names the bot and its generation, and is safe to repeat: what is done already is answered as
//! done. `forbid` comes first: until one came since the node started, `folders` and `make` are
//! answered [`No::ForbidFirst`].
//!
//! # What a step does in each state
//!
//! | The node has the bot | `make` | `keep` | `takeBack` | `stop` | `change` | `forget` |
//! |---|---|---|---|---|---|---|
//! | Not at all | `held` | `noSuchBot` | done | `noSuchBot` | `noSuchBot` | done |
//! | `held` | done | `kept` | goes | refused | refused | refused |
//! | `kept` | done if it runs, else refused | done | done, **and it stays** | `leaving` | `changing` | refused |
//! | `changing` | refused | `kept`, as changed | `kept`, as before | refused | refused, but the same change is done | refused |
//! | `leaving` | refused | refused | `kept` | done | refused | goes |
//! | `forgetting` | refused | refused | refused | done | refused | goes |
//! | `undoing` | refused | refused | goes | refused | refused | refused |
//!
//! "Refused" is [`No::InState`] with that state, and the bot stays as it is. While the bots are on
//! the owner's own login, what would leave one of them publishing by itself is refused in any state,
//! `keep` and `takeBack` too, with [`No::LoginMayNotPublish`] or [`No::CannotGoBack`]. For a `kept` bot that
//! does not run, `list` says why. What the node has begun to remove (`forgetting`, `undoing`) it
//! goes on with by itself.
//!
//! **Another folder.** A `change` with a `folder` names the generation the bot is to be in: one more than
//! the one it has, as `make` names the first. Any other is [`No::OtherGeneration`]. The bot is then `changing`
//! in the new one, with nothing of what it remembered, and `keep` names that one. `takeBack` names the one the
//! bot goes back to, so it is right also when the `change` never came: a bot that is still there is answered
//! as done. Refused, the bot is as it was, in its folder, and runs. The old folder and what is in it stay.
//!
//! # What no answer holds
//!
//! No real path of the computer, no credential, and no words of the node's: a refusal is one of
//! [`No`], and the sentence that names places is on the node's own terminal. A folder is named from
//! the owner's home on, with `/` between: `Projetos/cartazes`.
//!
//! # For whoever joins this to the port of the app's service
//!
//! The service of the app asks a computer through a port of its own (`crates/central/src/computer.rs`),
//! which has fewer words than this page. There, `Cannot` and `NotMade` are **final**: the service tells
//! the owner, ends what it wanted, and asks no more until the two meet again. `Away` is the one answer
//! after which it asks again by itself. So:
//!
//! 1. **`forbid` goes first, with the real places, each time the node comes back.** The port has no
//!    question for it, so the adapter sends it by itself on every new connection, before anything else,
//!    and says that the computer is near only once it is answered `done`. Any other answer is asked again,
//!    with the computer still away. The places are at least the folder of the service's store, and
//!    whatever else of its own a bot must not write. An empty list unlocks the node and forbids
//!    nothing: a bot can then be put in the folder of the store.
//! 2. **The node keeps no `forbid` across its own restart**, and starts the kept bots before one comes. A
//!    kept bot whose folder is now forbidden **runs until `forbid` arrives**, and is stopped by it. So the
//!    adapter must see each restart, by the end of its connection, take the computer to be away at once,
//!    and do rule 1 again: the port's `near` goes to `false` and back to `true`.
//! 3. **`tooLong`, `unfinished` and `forbidFirst` are `Away`**, never `Cannot` or a `NotMade`. The first
//!    two say that the step may be half done, and that asking again goes on with it. After `forbidFirst`,
//!    rule 1 is done again too. As a `Cannot`, a `keep` that a slow disk held up would be told to the owner
//!    as refused.
//!    A `make` that ended so may leave its bot `undoing`, and the next `make` then hears `inState` with that
//!    state: the adapter asks `takeBack`, which goes on with the undoing, and says `Away`. As an `IsThere`, one
//!    moment in which the engine failed would end what the service goes on asking for.
//! 4. **`otherSettings` and `otherGeneration` do not say the state**, and the port's `IsThere` wants one.
//!    The adapter asks `list` and gives the state that is there. When `list` has the bot no more, or
//!    cannot say its state, the answer is `Away`. A state is never made up: for a bot said to be `Kept`
//!    that it has nothing of, the service sends `stop`, and one said to be `Held` it takes back.
//! 5. **A bot whose record is unreadable comes in `list` with no generation and no state**, and the port
//!    has no place for one. Left out in silence, the service concludes that the computer does not have
//!    the bot, and says so. The adapter leaves it out, and says on the terminal that the computer has it
//!    and cannot read its record. The node says why on its own.
//! 6. **`forgetting` is the port's `Leaving`**: `stop` is answered as done, and it cannot come back.
//! 7. **What the port has no word for, at `make` and at `folders`.** `Away` has the service ask again for
//!    as long as it gives the computer, and then tell the owner that the computer cannot be reached.
//!    Final is `NotMade::Folder` with `CannotWork` at `make`, and `CannotWork` at `folders`: the owner
//!    reads that no bot can work there, which is what the service says of an `IsThere` of a held or kept bot
//!    too. With each, the adapter says the node's word on the terminal.
//!
//!    | The node answers | At `make` | At `folders` | Why |
//!    |---|---|---|---|
//!    | `notStarted` | `Away` | `Away` | It is undone, and most of what stops a start passes: the engine or a disk that was busy. The folder is not to blame, and one that lasts ends as a computer out of reach, which the owner may try again. It is asked for no more than once in 2 seconds, for each time the node makes the bot and undoes it |
//!    | `inFile` | Final | Does not come | The owner's file has the id, and will the next time too. It is no `IsThere`: the service would send `stop` for the file's bot |
//!    | `unreadable` | Final | Does not come | The same until the owner mends the record, and it says no state for an `IsThere` |
//!    | `noApp` | `Away` | `Away` | This node takes no bot at all. `forbid` is answered so already, so the computer never comes near |
//!    | `notOffered` | Final | Does not come | It lasts as long as this node runs. No question of this page gets it today |
//!    | `notUnderstood` | Final | Final | The same line is not understood the next time. The adapter keeps a generation over 9999 from being asked for |
//!
//!    At `keep`, `takeBack` and `stop` each of these but `notStarted` and `noApp` is `Cannot`.
//! 8. **The bot's real folder and its program are not sent, and the port has no place for them.** The engine
//!    alone needs the two, and its connector builds them, in one place, from the configuration file the node
//!    was started with. The folder is `app.bot.launch.home`, with every link in it followed,
//!    and [`Placed::folder`] below it. The program is `run` and below it `<bot>/provider`. Nothing else tells
//!    where they are, and neither goes to a client.
//! 9. **A folder that was listed as [`Free`](FolderIs::Free) may be refused at `make`**, with `notAllowed`:
//!    a list does not look inside the folders it shows, and `make` does, for a copy of a home. The refusal
//!    is shown to the owner as any other, on the folder they chose.
//! 10. **A bot whose `stands` is `tooLong` comes up by itself, or `stands` becomes why it does not**: the
//!     node did not know yet where the owner's settings are linked from, or was cut while it started the
//!     bot. One whose `stands` is `notStarted` may come up too, when the node could not find that out: it
//!     tries again in a while. Such a bot is `held`, `kept` or `changing`, and nothing is asked for it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// The socket's file name, in the folder `node` of the node's home for the bots from the app.
pub const SOCKET_NAME: &str = "bots.sock";

/// The most bytes of a question's line.
pub const QUESTION_MAX: usize = 64 * 1024;

/// The most bytes of an answer's line.
pub const ANSWER_MAX: usize = 1024 * 1024;

/// The most connections open at a time.
pub const CONNECTIONS_MAX: usize = 16;

/// How long the line of a question may take, from its first byte.
pub const QUESTION_WITHIN: Duration = Duration::from_secs(5);

/// How long the node takes to answer, at most.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(18);

/// The most folders in one answer.
pub const FOLDERS_MAX: usize = 96;

/// The most characters of a folder's path from the home on.
pub const FOLDER_PATH_MAX: usize = 1024;

/// The highest [generation](BotAt::generation) a bot may have. The first is 1.
pub const GENERATION_MAX: u32 = 9999;

/// The most places one [`Question::Forbid`] names.
pub const FORBIDDEN_MAX: usize = 16;

/// What the node is asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "camelCase", deny_unknown_fields)]
pub enum Question {
    /// Absolute paths of the caller's own that no bot may work in, below or above. It only
    /// forbids: they join those told before, and none is ever taken off while the node runs. A bot
    /// from the app that works in one stops running, and stays. When one of them could not be stopped
    /// whole the others are stopped all the same, and the answer is the first failure: ask again. An
    /// empty list is of a caller with no place of its own on this computer.
    Forbid {
        places: Vec<String>,
    },
    List,
    /// The folders inside `path`, or of the home itself without one, after the name `after`.
    Folders {
        path: Option<String>,
        after: Option<String>,
    },
    Make {
        #[serde(flatten)]
        at: BotAt,
        folder: Choice,
        publishes: Publishes,
    },
    /// What is absent stays as it is. With a `folder` the bot goes there, in the generation `at` names: see
    /// "Another folder" above.
    Change {
        #[serde(flatten)]
        at: BotAt,
        folder: Option<Choice>,
        publishes: Option<Publishes>,
    },
    Stop(BotAt),
    Keep(BotAt),
    TakeBack(BotAt),
    Forget(BotAt),
}

impl Question {
    /// The question `line` is. None when it is none, or has a field no question of its kind has: what
    /// the node does not know it does not leave out in silence.
    pub fn read(line: &[u8]) -> Option<Question> {
        let line: Value = serde_json::from_slice(line).ok()?;
        let question = Question::deserialize(&line).ok()?;
        let known = serde_json::to_value(&question).ok()?;
        let known = known.as_object()?;
        let all_known = line
            .as_object()?
            .keys()
            .all(|name| known.contains_key(name));
        all_known.then_some(question)
    }
}

/// A bot, and which of its places are meant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotAt {
    /// Up to 32 lower case letters, digits, `-` and `_`.
    pub bot: String,
    /// 1 to [`GENERATION_MAX`].
    pub generation: u32,
}

/// Where a bot is to work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Choice {
    /// A new, empty folder in the owner's `FoldBots`, named after `name`: in lower case, without
    /// accents, and with a number when there is one of that name.
    Fresh { name: String },
    /// A new, empty folder. It must not be there, and the one that is to hold it must.
    Make { path: String },
    /// A folder that is there.
    Use { path: String },
}

/// The owner's choice of what one bot may publish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Publishes {
    AsksAlways,
    AsksToSend,
    OnItsOwn,
}

/// What the node answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "camelCase")]
pub enum Answer {
    Done,
    /// Every bot from the app.
    Bots {
        bots: Vec<Standing>,
    },
    /// Sorted by name, letter case set aside, with `FoldBots` first in the home. `more` when others
    /// follow the last one.
    Folders {
        folders: Vec<Folder>,
        more: bool,
    },
    Placed(Placed),
    No {
        why: No,
    },
}

/// Where a bot works, for the owner to be told of a folder that was there before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// From the home on. Its last name is the one a notice shows.
    pub folder: String,
    /// It was there before the bot, with whatever is in it.
    pub existed: bool,
    /// It is a git project.
    pub git: bool,
}

/// One bot from the app, as the node has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub bot: String,
    /// Absent when the node cannot read its record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<Recorded>,
    /// Why it does not run. Absent when it does. With [`No::TooLong`] the node goes on with it by itself:
    /// the bot comes up, or this becomes why it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands: Option<No>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    pub generation: u32,
    pub state: State,
    /// Absent when it is in no folder of the home.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub publishes: Publishes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Made, and not kept yet.
    Held,
    /// For good.
    Kept,
    /// Changed, and not kept yet.
    Changing,
    /// Stopped. It can come back.
    Leaving,
    /// Being removed for good.
    Forgetting,
    /// Its making is being undone.
    Undoing,
}

/// One folder in a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    #[serde(flatten)]
    pub is: FolderIs,
    /// It is a git project.
    pub git: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum FolderIs {
    /// It can be opened, and chosen for a bot. What only a look inside it tells is told by `make`.
    Free,
    /// It can be opened and not chosen: a bot works inside it.
    HoldsBot,
    /// It can be opened and not chosen, for any other reason.
    OpenOnly,
    /// `bot` works in it. It can be neither opened nor chosen.
    TakenByBot { bot: String },
}

/// Why the node did not do what it was asked. Nothing changed, unless the variant says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "no", rename_all = "camelCase")]
pub enum No {
    /// The line is no question the node knows, or names a bot, a generation or a place that cannot
    /// be.
    NotUnderstood,
    /// The node takes no bot from the app.
    NoApp,
    /// The caller has not said yet which places are its own.
    ForbidFirst,
    /// The node cannot do that yet.
    NotOffered,
    /// The node has no such bot.
    NoSuchBot,
    /// The owner's own file has a bot of this name, and that one stays.
    InFile,
    /// It cannot read the bot's record.
    Unreadable,
    /// It has the bot in this other generation.
    OtherGeneration { generation: u32 },
    /// `make` for a bot that is there with another folder or publishing rule.
    OtherSettings,
    /// It has the bot in this state, and the step does not follow from there.
    InState { state: State },
    /// The folder will not do. `bot` is the one in the way, with
    /// [`TakenByBot`](FolderProblem::TakenByBot).
    Folder {
        problem: FolderProblem,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bot: Option<String>,
    },
    /// The bots are on the owner's own login, and one that is may not publish by itself.
    LoginMayNotPublish,
    /// `takeBack` of a change from a rule the bot may no longer have. `keep` is the way out.
    CannotGoBack,
    /// No memory, or no open files, for one bot more.
    Full,
    /// It passed, or something of the computer's stands in its way, and it did not start.
    NotStarted,
    /// It did not end in time. A bot that was to be made is `undoing`, or gone. Anything else is as
    /// `list` says. Also when the node still looks for the folders that the owner's settings are linked
    /// from, as in the first question about a large home. Ask again.
    TooLong,
    /// Something of it could not be removed or written yet. The bot is as `list` says. Ask again.
    Unfinished,
}

/// Why a folder will not do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderProblem {
    /// It is not there, or the one that is to hold it is not.
    Missing,
    /// A folder is there, and a new one was asked for.
    Exists,
    /// It is a folder of the first level of the home.
    TopFolder,
    /// A bot has it, or has one inside it or around it.
    TakenByBot,
    /// The node gives it to no bot, or what is there is no folder. A hidden name gets this whether it is
    /// there or not.
    NotAllowed,
    /// It, or one around it, is another user's or can be written by one.
    OthersCanWrite,
    /// No bot can work in it, for any other reason. Every folder gets this in a home with more hidden
    /// files than the node looks through. The node's terminal says where they are.
    CannotWork,
}

#[cfg(test)]
mod tests;
