//! The port to the computer the bots work on: what the service asks of it, and what it may answer.
//!
//! The service asks it for folders, and to make, change, stop and remove a bot of the app. Its answers
//! may be long in coming, or never come, so nothing that serves the owner waits for one: see the crate's
//! docs for what is written before and after.
//!
//! # What a computer promises
//!
//! - It takes what it is asked about one bot in the order it was asked.
//! - Every question names the bot and its generation, and is safe to repeat: what is done already is
//!   answered as done. A bot it does not have is taken back already.
//! - A bot it made is `held` until it is told to [`keep`](Computer::keep) it. A held bot runs, and can be
//!   taken back with nothing left behind.
//! - It never undoes a bot it was told to keep.
//! - A refusal to make a bot leaves nothing new behind but what it cannot remove at once, as while a session
//!   of the bot runs. The bot is then `Undoing`, and **has its folder until it is gone**. Nobody waits for
//!   that to end by itself: the computer may go on with it only when it is asked to take the bot back again.
//!   [`IsThere`](NotMade::IsThere) is of a bot that was there before the question, and that one stays.
//! - A folder that was there before the bot is the owner's. Nothing here removes it, or anything in it.
//!
//! What it does with a bot depends on the state it has it in, and it refuses ([`Cannot`]) the rest:
//!
//! | It has the bot | `make` | `keep` | `take_back` | `stop` | `change` | `forget` |
//! |---|---|---|---|---|---|---|
//! | Not at all | `Held` | Refused | Done | Refused | Refused | Done |
//! | `Held` | Done, or [`IsThere`](NotMade::IsThere) if it is asked for another way | `Kept` | Goes, or refused while something of it stays: it is then `Undoing` | Refused | Refused | Refused |
//! | `Kept` | Done if it runs and is asked for as it is, else [`IsThere`](NotMade::IsThere) | Done | Done, **and it stays** | `Leaving` | `Changing` | Refused |
//! | `Changing` | [`IsThere`](NotMade::IsThere) | `Kept`, as changed | `Kept`, as before, or refused | Refused | Done if it is the same change, else refused | Refused |
//! | `Leaving` | [`IsThere`](NotMade::IsThere) | Refused | `Kept`, or refused once it is removed for good | Done | Refused | Goes for good, and its folder stays |
//! | `Undoing` | [`IsThere`](NotMade::IsThere) | Refused | Goes, or refused while something of it stays | Refused | Refused | Refused |
//!
//! It refuses all of them of a bot it has in another generation, but for two. `go_to` is a `change` that names the
//! generation after the one the bot has, and `take_back` of one that is `Changing` names the one it goes back to.

use client_contract::{
    Ability, BotId, FolderChoice, FolderPath, FolderProblem, FoldersRead, Publishes, ReadFolders,
};
use std::future::{Future, ready};
use std::pin::Pin;
use tokio::sync::watch;

/// The computer did not answer: it is out of reach, or went out of it on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Away;

/// What a question comes to, once the computer answers.
pub type Asked<'a, T> = Pin<Box<dyn Future<Output = Result<T, Away>> + Send + 'a>>;

/// The computer the bots work on.
pub trait Computer: Send + Sync + 'static {
    /// The parts of the contract this computer can do, the same for as long as the service runs. The
    /// service lists those of them that it does itself.
    fn abilities(&self) -> Vec<Ability>;

    /// Whether it is within reach. Each change is a new value. Each time it says `true` the two met again,
    /// and the service compares what each has.
    fn near(&self) -> watch::Receiver<bool>;

    /// Every bot of the app that it has. Those written by hand are not among them.
    fn list(&self) -> Asked<'_, Vec<Standing>>;

    /// The folders inside one. A refusal says why it cannot be opened.
    fn folders(&self, read: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>>;

    /// Makes a bot, and holds it.
    fn make(&self, make: Make) -> Asked<'_, Result<Made, NotMade>>;

    /// What was held is now for good.
    fn keep(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>>;

    /// Undoes what was last done to a bot and not kept: one it holds goes, with what was made for it, and
    /// one on the way out comes back. One it keeps stays as it is, so a yes does not say that it is gone.
    fn take_back(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>>;

    /// Stops a bot, which can come back. Nothing of it is deleted.
    fn stop(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>>;

    /// Changes what a kept bot publishes by itself, and holds the change until it is told to
    /// [`keep`](Self::keep) it.
    fn change(&self, bot: BotAt, publishes: Publishes) -> Asked<'_, Result<(), NotChanged>>;

    /// Has a kept bot work in another folder, with nothing of what it remembered, and holds that until it is
    /// told to [`keep`](Self::keep) it. `to` names the generation the bot is to be in, one more than it has, and
    /// what it publishes by itself there. The computer may take the folder or not as at [`make`](Self::make).
    /// [`take_back`](Self::take_back) names the generation the bot goes back to: that is right also when the
    /// question never came. Refused, the bot is as it was, in its folder, and works. That folder stays, with
    /// all that is in it.
    fn go_to(&self, to: Make) -> Asked<'_, Result<Made, NotChanged>>;

    /// Removes a stopped bot for good, with what the computer made for it. The folder it worked in stays,
    /// with all that is in it. [`Away`] while something of it does not go yet: asked again, it goes on.
    fn forget(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>>;
}

/// A bot, and which of its places are meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotAt {
    pub bot: BotId,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Make {
    pub at: BotAt,
    pub folder: FolderChoice,
    pub publishes: Publishes,
}

/// A bot the computer made, or had made already. Where its folder and its program are is for the engine
/// alone, which finds them by itself ([`engine::AppBot`](crate::engine::AppBot)): this service never has a
/// real path of either.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The folder it got, from the owner's home on. It is all a client is told.
    ///
    /// **Whoever implements this holds that.** The service refuses one with a leading `/`, a `.` or a `..`, as
    /// the contract does, and cannot tell `home/ana/Projetos` from a folder of the home: a real path that
    /// lost its first `/` goes to every client. So it is with the names in [`FoldersRead`].
    pub folder: FolderPath,
}

/// Why the computer did not make a bot.
#[derive(Clone, Debug, PartialEq)]
pub enum NotMade {
    /// It does not take the folder. `bot` is the one in the way, with
    /// [`TakenByBot`](FolderProblem::TakenByBot).
    Folder {
        problem: FolderProblem,
        bot: Option<BotId>,
    },
    /// The bot would work on the owner's own login, and may then not publish by itself.
    LoginMayNotPublish,
    /// It has no memory, or no open files, for one bot more.
    Full,
    /// It has the bot already, in this state, and makes nothing of it: it is [`Kept`](State::Kept) and does
    /// not run, or it is `Changing`, `Leaving` or `Undoing`, or it has another generation, folder or rule
    /// for what it publishes than this question says. The bot stays as it is. Why names places of the
    /// owner's, so it stays with the computer, which says it on its own terminal.
    IsThere(State),
}

/// The computer will not do that to this bot in the state it has it in. It says why on its own terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cannot;

/// Why the computer did not change a bot, which is as it was.
#[derive(Clone, Debug, PartialEq)]
pub enum NotChanged {
    /// As [`NotMade::Folder`].
    Folder {
        problem: FolderProblem,
        bot: Option<BotId>,
    },
    /// As [`NotMade::Full`].
    Full,
    /// The bot works on the owner's own login, and may then not publish by itself.
    LoginMayNotPublish,
    /// As [`Cannot`].
    Cannot,
}

/// A bot of the app, as the computer has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub at: BotAt,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Made, and not told to be kept yet.
    Held,
    /// There for good.
    Kept,
    /// Kept, and on the way to other places.
    Changing,
    /// Kept, and on the way out.
    Leaving,
    /// Its making is being undone, and something of it stays. To take it back goes on with that.
    Undoing,
}

/// No computer to ask. A service with this one makes no bot, and lists no ability that needs it to.
pub struct OutOfReach;

fn away<'a, T: Send + 'a>() -> Asked<'a, T> {
    Box::pin(ready(Err(Away)))
}

impl Computer for OutOfReach {
    fn abilities(&self) -> Vec<Ability> {
        vec![]
    }

    fn near(&self) -> watch::Receiver<bool> {
        watch::Sender::new(false).subscribe()
    }

    fn list(&self) -> Asked<'_, Vec<Standing>> {
        away()
    }

    fn folders(&self, _: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>> {
        away()
    }

    fn make(&self, _: Make) -> Asked<'_, Result<Made, NotMade>> {
        away()
    }

    fn keep(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
        away()
    }

    fn take_back(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
        away()
    }

    fn stop(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
        away()
    }

    fn change(&self, _: BotAt, _: Publishes) -> Asked<'_, Result<(), NotChanged>> {
        away()
    }

    fn go_to(&self, _: Make) -> Asked<'_, Result<Made, NotChanged>> {
        away()
    }

    fn forget(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
        away()
    }
}
