//! The port to the updater: what brings a newer version of FoldBots when the service asks for it. This is
//! all the service knows of it. [`UpdateFiles`](crate::UpdateFiles) is the one there is, over two files.
//!
//! The service asks and reads, and nothing else: it runs no program, names no place a version comes from,
//! and an order holds nothing that a client wrote. Every call is made on the thread that owns the store, so
//! an updater answers at once, from what it has at hand.

use client_contract::{NeedsComputer, Timestamp, UpdatePhase, UpdateProblem, UpdateResult};
use std::io;

/// What brings a newer version.
pub trait Updater: Send + 'static {
    /// What it knows now.
    fn hear(&self) -> Heard;

    /// Another one than before when there is something new to [hear](Self::hear), and none while nobody is
    /// there. It costs less than to hear it.
    fn mark(&self) -> Option<Mark>;

    /// Gives it an order, in place of the one before. It holds once this is `Ok`, also when both sides stop.
    /// The same order again changes nothing.
    fn order(&self, order: &Order) -> io::Result<()>;
}

/// Tells one state of the updater from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark(pub String);

/// What was heard of the updater.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// It is there, and says this.
    Here(Box<State>),
    /// It said this, and is there no more.
    Gone(Box<State>),
    /// It is there, and what it says cannot be read now.
    Garbled,
    /// There is none.
    Nobody,
}

/// The name of a version, as the updater knows it. No client hears it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit(pub String);

/// What the updater says, in the contract's words: one that the contract does not have is `Unknown`, and holds
/// nothing that the updater wrote. Its times are of whole seconds, in UTC, so they sort as text.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// What is being done. The service says `Leaving` by itself, once the updater took the order to leave.
    pub phase: UpdatePhase,
    /// When this phase began.
    pub since: Timestamp,
    /// The update under way. Without one there is none, whatever the phase: `Changing` is then the updater
    /// that puts things right, or an older version that somebody brings back at the computer.
    pub run: Option<Began>,
    /// The number of the last order that got an answer. 0 before the first.
    pub order: u64,
    pub answer: Option<OrderAnswer>,
    pub running: Running,
    /// When the last look ended, and whether it got no answer.
    pub looked: Option<(Timestamp, bool)>,
    /// The newer version there is. One is always there while an update is under way.
    pub offer: Option<Offer>,
    /// How the last update ended that was not left. It stays while another is under way, and after one that
    /// was left, so one that was told before is no news.
    pub ended: Option<Ended>,
    /// The last update, when it was left.
    pub left: Option<Left>,
}

/// How an update began. It tells one update from another: a device's by its order, and one of the computer
/// by the time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Began {
    pub at: Timestamp,
    /// The number of the order that began it. `None` when that was typed at the computer.
    pub order: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub run: Began,
    pub at: Timestamp,
    /// The number of the order that left it. `None` when it was left at the computer.
    pub order: Option<u64>,
}

/// The version that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    /// It can come again with another commit.
    pub number: u16,
    pub commit: Option<Commit>,
    pub made: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub commit: Commit,
    pub made: Timestamp,
    /// What changed, a sentence each.
    pub changes: Vec<String>,
    /// How many more there are.
    pub more: u32,
    pub needs_computer: Option<NeedsComputer>,
    /// How many updates to it ended badly.
    pub failures: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub offer: Commit,
    pub result: UpdateResult,
    /// There when it failed, and only then.
    pub problem: Option<UpdateProblem>,
    pub at: Timestamp,
    pub run: Began,
}

/// What became of an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderAnswer {
    /// It is being done, or it is done. To leave: no update is open any more, or none was.
    Taken,
    OfferGone,
    NeedsComputer,
    /// An update is under way already.
    UpdateOpen,
    /// To leave: the change began.
    TooLate,
    /// To look: the last one ended just now.
    TooSoon,
    /// Not now. What the service does not know counts as this.
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// Greater than that of every order before, and than the [`State::order`] there is.
    pub number: u64,
    pub word: Word,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    /// Look for a newer version.
    Look,
    /// Bring this one, which is the offer the updater said, all the way.
    Start(Commit),
    /// Leave the update that brings this one.
    Leave(Commit),
}

/// The greatest number of an order.
pub const ORDER_MAX: u64 = 999_999_999_999_999_999;
