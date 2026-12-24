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

    /// The number of the order that was given last, as it stands there now. A copy of the store that is older
    /// than this one, or newer, may have given it.
    fn asked(&self) -> Option<u64>;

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
/// The updater takes no order whose number is more than this above the last it answered.
pub const ORDERS_AHEAD: u64 = 1_000_000;

impl State {
    /// The same, with nothing of it after `now`: this is all that is told of a time that the updater took from a
    /// clock that was ahead. When a run began stays as it is said, because that names the run.
    pub fn no_later_than(mut self, now: &Timestamp) -> Self {
        let looked = self.looked.as_mut().map(|(at, _)| at);
        let ended = self.ended.as_mut().map(|ended| &mut ended.at);
        let left = self.left.as_mut().map(|left| &mut left.at);
        let times = [Some(&mut self.since), looked, ended, left];
        for at in times.into_iter().flatten() {
            if at.0 > now.0 {
                at.clone_from(now);
            }
        }
        self
    }

    /// The number of the next order: greater than the last one answered, than `given`, the greatest that the
    /// store knows, and than `asked`, which stands at the updater. `None` when the updater takes none that is.
    pub fn next_order(&self, given: u64, asked: Option<u64>) -> Option<u64> {
        // The service gave no such order, in any copy of its store. To go on from there would use the numbers
        // up, and the store would keep one that the updater never takes once its file is put right.
        if self.order > given.saturating_add(ORDERS_AHEAD) {
            return None;
        }
        let within = self.order.saturating_add(ORDERS_AHEAD).min(ORDER_MAX);
        let asked = asked.filter(|asked| *asked <= within).unwrap_or(0);
        let next = self.order.max(given).max(asked) + 1;
        (next <= within).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use client_contract::Timestamp;

    #[test]
    fn a_number_is_greater_than_every_one_before_and_one_that_the_updater_takes() {
        let next = |order, given, asked| {
            let at = Timestamp("2026-12-23T14:20:00Z".into());
            let state = State {
                phase: UpdatePhase::Idle,
                since: at,
                run: None,
                order,
                answer: None,
                running: Running {
                    number: 1,
                    commit: None,
                    made: None,
                },
                looked: None,
                offer: None,
                ended: None,
                left: None,
            };
            state.next_order(given, asked)
        };
        assert_eq!(next(0, 0, None), Some(1));
        assert_eq!(next(7, 3, Some(5)), Some(8));
        assert_eq!(next(3, 7, Some(5)), Some(8));
        assert_eq!(next(3, 5, Some(7)), Some(8));
        // One that the updater ignores for its number does not count.
        assert_eq!(next(3, 5, Some(1_000_003)), None);
        assert_eq!(next(3, 5, Some(1_000_002)), Some(1_000_003));
        assert_eq!(next(3, 5, Some(1_000_004)), Some(6));
        // What the file says out of nowhere is not gone on from.
        assert_eq!(next(1_000_005, 5, None), Some(1_000_006));
        assert_eq!(next(1_000_006, 5, None), None);
        assert_eq!(next(ORDER_MAX, 5, None), None);
        // And no number is out of its form.
        assert_eq!(next(ORDER_MAX - 1, ORDER_MAX - 1, None), Some(ORDER_MAX));
        assert_eq!(next(ORDER_MAX, ORDER_MAX, None), None);
    }
}
