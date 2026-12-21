//! What a judging budget's queue holds, counted for tests, and a gate that holds each judgment on
//! the blocking pool until a test lets it go.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use super::BotId;

pub(crate) struct Probe {
    state: Mutex<State>,
    let_go: Condvar,
    gated: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    /// Calls that came to judging with their body read.
    pub(crate) arrived: usize,
    /// Calls that left judging, answered or dropped.
    pub(crate) left: usize,
    /// For each exit, the places it holds in the queue now and the most it held at once: a
    /// place is taken with the exit's turn and given back when its judgment ends.
    pub(crate) places: Vec<(BotId, usize, usize)>,
    /// Judgments running on the blocking pool now, and the most at once.
    pub(crate) judging: usize,
    pub(crate) most_judging: usize,
    /// Judgments the gate still lets through.
    passes: usize,
}

impl State {
    /// The most places `bot` held at once.
    pub(crate) fn most_places(&self, bot: &BotId) -> usize {
        self.places
            .iter()
            .find(|(held_by, ..)| held_by == bot)
            .map_or(0, |(.., most)| *most)
    }
}

impl Probe {
    /// Counts and never holds a judgment.
    pub(crate) const fn open() -> Self {
        Self::new(false)
    }

    /// Counts and holds each judgment until [`Probe::let_through`] lets it go.
    pub(crate) const fn gated() -> Self {
        Self::new(true)
    }

    const fn new(gated: bool) -> Self {
        Self {
            state: Mutex::new(State {
                arrived: 0,
                left: 0,
                places: Vec::new(),
                judging: 0,
                most_judging: 0,
                passes: 0,
            }),
            let_go: Condvar::new(),
            gated,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn state(&self) -> State {
        self.lock().clone()
    }

    pub(crate) fn let_through(&self, judgments: usize) {
        let mut state = self.lock();
        state.passes = state.passes.saturating_add(judgments);
        drop(state);
        self.let_go.notify_all();
    }

    pub(crate) fn arrive(&self) -> Arrived<'_> {
        self.lock().arrived += 1;
        Arrived(self)
    }

    pub(crate) fn place(&'static self, bot: &BotId) -> Place {
        let mut state = self.lock();
        match state.places.iter_mut().find(|(held_by, ..)| held_by == bot) {
            Some((_, now, most)) => {
                *now += 1;
                *most = (*most).max(*now);
            }
            None => state.places.push((bot.clone(), 1, 1)),
        }
        Place {
            probe: self,
            bot: bot.clone(),
        }
    }

    /// Counts a judgment as running, then waits at the gate.
    pub(crate) fn judgment(&self) -> Judgment<'_> {
        let mut state = self.lock();
        state.judging += 1;
        state.most_judging = state.most_judging.max(state.judging);
        while self.gated && state.passes == 0 {
            state = self
                .let_go
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if self.gated {
            state.passes -= 1;
        }
        Judgment(self)
    }
}

pub(crate) struct Arrived<'a>(&'a Probe);

impl Drop for Arrived<'_> {
    fn drop(&mut self) {
        self.0.lock().left += 1;
    }
}

pub(crate) struct Place {
    probe: &'static Probe,
    bot: BotId,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut state = self.probe.lock();
        if let Some((_, now, _)) = state.places.iter_mut().find(|(b, ..)| *b == self.bot) {
            *now -= 1;
        }
    }
}

pub(crate) struct Judgment<'a>(&'a Probe);

impl Drop for Judgment<'_> {
    fn drop(&mut self) {
        self.0.lock().judging -= 1;
    }
}
