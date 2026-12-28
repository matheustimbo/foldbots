//! What the service makes of several answers to the steps left, in every order in which it can hear of them.
//!
//! Here a bot really works: it comes to one turn at a time, does steps, and ends in each way there is. A connector looks
//! at it at some moments, and tells what it sees as the one there is does: first that turns began, then the steps and the
//! ends, a bad end maybe much later, and all once more when it starts again. In the
//! plays by chance the engine also goes on with a turn after its end was told, the owner pauses the bot, somebody deletes
//! the conversation, the service starts again between two reports, and the clock is set back before a new try. The service
//! must have what the bot really did:
//!
//! - no task waits once an answer finished it, or ends as anything but what became of the bot's work;
//! - no new try is sent for what is done, or while the bot is at an answer, and each says what is done already;
//! - the bot is stopped at its work only when all is done;
//! - no more tries are counted than turns ended badly;
//! - a task that waits shows the last steps, and waits for the owner only when the bot came to all that they wrote.

use super::*;
use crate::clock::Clock;
use crate::space::Seed;
use crate::store::Store;
use std::collections::{BTreeMap, BTreeSet};

const STEPS: usize = 4;
const DAY: i64 = 24 * 3600 * 1000;

/// What happens in a play. Every one there is, one after the other, or some by chance, the same in each run.
struct Choices {
    /// What was chosen, and of how many.
    path: Vec<(usize, usize)>,
    at: usize,
    seed: Option<u64>,
    chance: Option<u64>,
}

impl Choices {
    fn all() -> Self {
        Self {
            path: vec![],
            at: 0,
            seed: None,
            chance: None,
        }
    }

    fn by_chance(seed: u64) -> Self {
        Self {
            seed: Some(seed),
            chance: Some(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            ..Self::all()
        }
    }

    fn pick(&mut self, of: usize) -> usize {
        if self.at == self.path.len() {
            let chosen = self.chance.as_mut().map_or(0, |state| {
                *state ^= *state << 13;
                *state ^= *state >> 7;
                *state ^= *state << 17;
                (*state >> 33) as usize % of
            });
            self.path.push((chosen, of));
        }
        self.at += 1;
        self.path[self.at - 1].0
    }

    /// Something that makes too many plays to see each.
    fn sometimes(&mut self) -> bool {
        self.once_in(4)
    }

    fn once_in(&mut self, times: usize) -> bool {
        self.chance.is_some() && self.pick(times) == 0
    }

    /// Goes to the next play. False after the last.
    fn next(&mut self) -> bool {
        self.at = 0;
        while let Some((chosen, of)) = self.path.pop() {
            if chosen + 1 < of {
                self.path.push((chosen + 1, of));
                return true;
            }
        }
        false
    }
}

/// How a piece of work of the bot is over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Over {
    Ended(TurnEnd),
    /// Cut with a question open. The owner's answer goes on with it.
    Asks,
}

const OVERS: [Over; 7] = [
    Over::Ended(TurnEnd::Completed),
    Over::Ended(TurnEnd::Failed),
    Over::Ended(TurnEnd::Cut),
    Over::Ended(TurnEnd::Limit),
    Over::Ended(TurnEnd::LimitHeld),
    Over::Asks,
    Over::Ended(TurnEnd::Stopped),
];

struct Run {
    turn: Turn,
    /// How many steps are done, as the bot gave them in it.
    gave: Option<usize>,
    over: Option<Over>,
    /// The engine's clock was set back before it.
    is_back: bool,
}

/// What the connector told of a turn.
#[derive(Default)]
struct Told {
    began: BeganAt,
    steps: Option<(usize, usize)>,
    /// The run it is over with, or rests with at the limit.
    over: Option<usize>,
    rests: Option<usize>,
    forgotten: bool,
}

struct Play<'a, 'b> {
    tx: &'a mut Tx<'b>,
    choices: &'a mut Choices,
    timing: Timing,
    /// The engine says when the bot came to its work.
    says_when: bool,
    /// The bot's pieces of work, one after the other. When each began is its place here.
    runs: Vec<Run>,
    waits: Vec<Turn>,
    /// The steps that are really done.
    done: usize,
    finished: bool,
    told: BTreeMap<(String, u32), Told>,
    /// The connector looks only from this event on.
    looks_from: usize,
    events: usize,
    /// The end of the first piece of work is told only at last.
    first_is_late: bool,
    /// The pieces of work before this one are in a conversation that was deleted.
    deleted: usize,
    /// The turns that were there and had no end.
    lost: Vec<Turn>,
    /// Those that the bot was at and that ended badly.
    spoiled: BTreeSet<(String, u32)>,
    /// What the owner wrote that is lost, and that the bot is not told once more.
    unheard: BTreeSet<String>,
    /// What each new try says of the owner's.
    says: BTreeMap<u32, String>,
    /// The owner stopped the bot at a turn.
    was_stopped: bool,
    /// How many reports the service still takes before it starts again.
    takes: Option<usize>,
    log: Vec<String>,
}

fn key(turn: &Turn) -> (String, u32) {
    (turn.message.0.clone(), turn.attempt)
}

fn bot() -> BotId {
    BotId("b".into())
}

fn channel() -> ChannelId {
    ChannelId("c".into())
}

impl Play<'_, '_> {
    /// The owner writes, or a task begins.
    fn writes(&mut self, message: &str) -> Turn {
        let sql = "INSERT INTO messages (message_id, channel_id, sent_at, text, length, state)
                   VALUES (?1, 'c', '', ?1, 0, 'complete')";
        self.tx.sql.execute(sql, [message]).expect("written");
        let turn = Turn::first(MessageId(message.into()));
        expect(self.tx, &bot(), &channel(), &turn).expect("expected");
        turn
    }

    fn at(&self, run: usize) -> BeganAt {
        let at = if self.runs[run].is_back {
            -1
        } else {
            run as i64
        };
        self.says_when.then_some(at)
    }

    /// Whether the service is there for one more report.
    fn is_there(&mut self) -> bool {
        match &mut self.takes {
            Some(0) => return false,
            Some(more) => *more -= 1,
            None => {}
        }
        true
    }

    /// Whether the service knows the turn.
    fn hears(&mut self, what: String, taken: Taken) -> bool {
        let known = match taken.expect("the store works") {
            Ok(()) => true,
            Err(Refused::Unknown) => false,
            Err(other) => panic!("{what} is refused: {other:?}"),
        };
        self.log.push(format!(
            "    {what}{}",
            if known { "" } else { ": unknown" }
        ));
        known
    }

    fn says_began(&mut self, turn: &Turn, run: usize) -> bool {
        if !self.is_there() {
            return true;
        }
        let taken = began(self.tx, &bot(), turn, self.at(run));
        self.hears(
            format!("Began({} {}, {run})", turn.message.0, turn.attempt),
            taken,
        )
    }

    fn says_steps(&mut self, turn: &Turn, run: usize, done: usize) -> bool {
        if !self.is_there() {
            return true;
        }
        let step = |n: usize| GivenStep {
            text: format!("step {n}").as_str().into(),
            done: n < done,
        };
        let steps: Vec<_> = (0..STEPS).map(step).collect();
        let taken = gave_steps(self.tx, &bot(), turn, self.at(run), &"Links".into(), &steps);
        self.hears(
            format!("Steps({} {}, {run}, {done})", turn.message.0, turn.attempt),
            taken,
        )
    }

    fn says_ended(&mut self, turn: &Turn, run: Option<usize>, how: TurnEnd) -> bool {
        if !self.is_there() {
            return true;
        }
        let at = run.and_then(|run| self.at(run));
        let taken = ended(self.tx, &self.timing, &bot(), turn, at, how);
        self.hears(
            format!(
                "Ended({} {}, {run:?}, {how:?})",
                turn.message.0, turn.attempt
            ),
            taken,
        )
    }

    /// The connector tells what it sees. `all`: what it may tell late too.
    fn look(&mut self, all: bool) -> Result<(), String> {
        self.log.push("  a look".into());
        if self.choices.once_in(12) {
            self.takes = Some(self.choices.pick(6));
        }
        for turn in self.lost.clone() {
            let told = self.told.entry(key(&turn)).or_default();
            if !told.forgotten && told.over.is_none() {
                // No piece of work is left to name.
                told.over = Some(usize::MAX);
                let known = self.says_ended(&turn, None, TurnEnd::Cut);
                self.told.entry(key(&turn)).or_default().forgotten = !known;
            }
        }
        let mut turns: Vec<(usize, Turn)> = vec![];
        for (at, run) in self.runs.iter().enumerate().skip(self.deleted) {
            turns.retain(|(_, turn)| *turn != run.turn);
            turns.push((at, run.turn.clone()));
        }
        turns.retain(|(_, turn)| !self.told.entry(key(turn)).or_default().forgotten);
        // A new try first, or the service would call it off for an answer without what the bot did in it.
        turns.sort_by_key(|(at, turn)| (turn.attempt == 1, self.at(*at), *at));
        for (last, turn) in &turns {
            let over = self.runs[*last].over;
            let mut told = self.told.remove(&key(turn)).expect("looked at");
            if told.over.or(told.rests).is_some_and(|run| run != *last) {
                told = Told {
                    // With no time to tell them apart, old steps would be taken for new ones.
                    steps: told.steps.filter(|_| !self.says_when),
                    ..Told::default()
                };
            }
            let at = Some(*last as i64);
            let stands_still = matches!(
                over,
                Some(Over::Ended(
                    TurnEnd::Cut | TurnEnd::Limit | TurnEnd::LimitHeld
                ))
            );
            if told.over.is_none() && !stands_still && told.began < at {
                told.began = at;
                told.forgotten = !self.says_began(turn, *last);
            }
            if told.over.is_none() && stands_still && turn.attempt > 1 {
                self.tell_steps(&mut told, turn, *last, all);
            }
            self.told.insert(key(turn), told);
        }
        turns.sort_by_key(|(at, _)| (self.at(*at), *at));
        for tells in [Self::tell_steps, Self::tell_end] {
            for (last, turn) in &turns {
                let mut told = self.told.remove(&key(turn)).expect("looked at");
                if !told.forgotten && told.over.is_none() {
                    tells(self, &mut told, turn, *last, all);
                }
                self.told.insert(key(turn), told);
            }
        }
        if self.takes.take() == Some(0) {
            self.log
                .push("  the service starts again in that look".into());
            self.told.clear();
            listen(self.tx, &self.timing).expect("the store works");
            return self.look(all);
        }
        self.is_handed()
    }

    /// The owner pauses the bot, and has it go on.
    fn is_paused(&mut self) -> Result<(), String> {
        // The service knows of a turn that is stopped with its bot by having heard before that it began.
        self.look(false)?;
        self.sets_paused(true);
        if let Some(run) = self.runs.last_mut().filter(|run| run.over.is_none()) {
            run.over = Some(Over::Ended(TurnEnd::Stopped));
        }
        if !self.choices.sometimes() {
            self.look(false)?;
        }
        for turn in self.waits.clone() {
            self.says_ended(&turn, None, TurnEnd::Held);
        }
        if self.choices.sometimes() {
            self.passes()?;
        }
        self.sets_paused(false);
        self.is_handed()
    }

    fn sets_paused(&mut self, is_paused: bool) {
        self.log.push(format!("  paused: {is_paused}"));
        let set = "UPDATE bots SET paused = ?1";
        self.tx.sql.execute(set, [is_paused]).expect("set");
        paused(self.tx, &bot(), is_paused).expect("the store works");
    }

    /// Somebody deletes the conversation, with all that waits there. What the bot does next is in another one.
    fn is_deleted(&mut self) -> Result<(), String> {
        // What is over and not told is lost for good, and that is no fault of the service.
        self.look(true)?;
        self.log.push("  the conversation is deleted".into());
        if let Some(run) = self.runs.last_mut().filter(|run| run.over.is_none()) {
            run.over = Some(Over::Ended(TurnEnd::Cut));
        }
        for run in &self.runs[self.deleted..] {
            let told = self.told.get(&key(&run.turn));
            if told.is_none_or(|told| !told.forgotten && told.over.is_none()) {
                self.spoiled.insert(key(&run.turn));
                self.lost.push(run.turn.clone());
            }
        }
        for turn in self.waits.iter().filter(|turn| turn.attempt == 1) {
            self.unheard.insert(turn.message.0.clone());
        }
        self.lost.append(&mut self.waits);
        self.deleted = self.runs.len();
        self.look(false)
    }

    fn tell_steps(&mut self, told: &mut Told, turn: &Turn, _: usize, _: bool) {
        let mut runs = self.runs.iter().enumerate().rev();
        let gave = runs.find_map(|(at, run)| Some((at, run.gave.filter(|_| run.turn == *turn)?)));
        if let Some((at, done)) = gave.filter(|gave| told.steps != Some(*gave)) {
            told.steps = gave;
            told.forgotten = !self.says_steps(turn, at, done);
        }
    }

    fn tell_end(&mut self, told: &mut Told, turn: &Turn, last: usize, all: bool) {
        let is_last = last + 1 == self.runs.len();
        let how = match self.runs[last].over {
            None | Some(Over::Asks) => return,
            // The engine goes on after the limit with the last one alone.
            Some(Over::Ended(TurnEnd::LimitHeld)) if !is_last => TurnEnd::Limit,
            Some(Over::Ended(how)) => how,
        };
        // It waits for the engine to go on, or for what the bot wrote.
        let is_late = last == 1 && self.first_is_late || self.choices.sometimes();
        if is_late && !all || how == TurnEnd::LimitHeld && told.rests.is_some() {
            return;
        }
        let known = self.says_ended(turn, Some(last), how);
        match how {
            TurnEnd::LimitHeld if known => told.rests = Some(last),
            TurnEnd::Cut | TurnEnd::Limit if known => told.over = Some(last),
            _ => told.forgotten = true,
        }
    }

    /// The engine takes what the service hands it.
    fn is_handed(&mut self) -> Result<(), String> {
        let sql = "DELETE FROM deliveries RETURNING body";
        let mut handed = self.tx.sql.prepare(sql).expect("deliveries");
        let handed = handed.query_map([], |r| r.get::<_, String>(0));
        let handed = handed.expect("asked").collect::<Sql<Vec<_>>>();
        for body in handed.expect("read") {
            match serde_json::from_str(&body).expect("a delivery") {
                Body::Stop { turn, .. } => {
                    self.log
                        .push(format!("  stop {} {}", turn.message.0, turn.attempt));
                    self.waits.retain(|waits| *waits != turn);
                    let mut last = self.runs.last().into_iter();
                    let is_at_it = last.any(|run| run.over.is_none() && run.turn == turn);
                    if is_at_it && self.done < STEPS && !self.is_over() {
                        return Err("the bot is stopped at its work".into());
                    }
                    for run in self.runs.iter_mut().filter(|run| run.turn == turn) {
                        // It ends there, or goes on no more.
                        run.over = Some(Over::Ended(TurnEnd::Stopped));
                    }
                }
                Body::GoOn(go_on) => {
                    let says = go_on.steps.iter().filter(|step| step.done).count();
                    self.log.push(format!("  a new try, {says} done"));
                    self.says.insert(go_on.turn.attempt, go_on.request);
                    self.waits.push(go_on.turn);
                    if self.is_over() {
                        // This is of another task.
                    } else if self.finished {
                        return Err("a new try of what is finished".into());
                    } else if says != self.done {
                        return Err(format!("the new try says {says} done, not {}", self.done));
                    } else if self.runs.last().is_some_and(|run| run.over.is_none()) {
                        return Err("a new try while the bot is at an answer".into());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Something happened to the bot. The connector may see it, and start again.
    fn happened(&mut self) -> Result<(), String> {
        self.events += 1;
        if self.says_when && self.choices.sometimes() {
            self.log.push("  the connector starts again".into());
            self.told.clear();
        }
        if self.events >= self.looks_from && !(self.says_when && self.choices.sometimes()) {
            self.look(false)?;
        }
        if self.choices.sometimes() {
            self.passes()?;
        }
        if self.choices.once_in(24) {
            self.is_paused()?;
        }
        if self.choices.once_in(24) {
            self.is_deleted()?;
        }
        Ok(())
    }

    /// So long that each end is told, and each new try is due.
    fn passes(&mut self) -> Result<(), String> {
        self.look(true)?;
        self.log.push("  a day goes by".into());
        self.tx.age += DAY;
        go_on(self.tx).expect("the store works");
        self.is_handed()
    }

    /// The bot comes to this turn. `well`: it does all that is left.
    fn works(&mut self, turn: Turn, well: bool) -> Result<(), String> {
        let at = self.runs.len();
        let goes_on = self.runs.iter().any(|run| run.turn == turn);
        self.log.push(format!(
            "{at}: the bot is at {} {}",
            turn.message.0, turn.attempt
        ));
        self.waits.retain(|waits| *waits != turn);
        if let Some(says) = self.says.get(&turn.attempt) {
            self.unheard
                .retain(|lost| !says.split("\n\n").any(|said| said == lost));
        }
        let is_back = turn.attempt > 1 && !goes_on && self.choices.sometimes();
        if is_back {
            self.log.push("  the clock was set back".into());
        }
        self.runs.push(Run {
            turn,
            gave: None,
            over: None,
            is_back,
        });
        self.happened()?;
        if self.runs[at].over.is_some() {
            return Ok(());
        }
        // All ways would be too many for each play there is.
        let few = goes_on && self.choices.chance.is_none();
        let gives = match well {
            true => 2,
            false if few => 2 * self.choices.pick(2),
            false => self.choices.pick(3),
        };
        // Nobody takes back a step that is done.
        let done = [
            None,
            Some((STEPS - 1).min(self.done + 1).max(self.done)),
            Some(STEPS),
        ][gives];
        if let Some(done) = done {
            self.log.push(format!("  gives {done} done"));
            (self.done, self.runs[at].gave) = (done, Some(done));
            self.happened()?;
            if self.runs[at].over.is_some() {
                return Ok(());
            }
        }
        let over = if well {
            OVERS[0]
        } else {
            OVERS[self.choices.pick(if few { 2 } else { OVERS.len() })]
        };
        self.log.push(format!("  is over: {over:?}"));
        self.runs[at].over = Some(over);
        self.was_stopped |= over == Over::Ended(TurnEnd::Stopped);
        if matches!(over, Over::Ended(TurnEnd::Failed | TurnEnd::Cut)) {
            self.spoiled.insert(key(&self.runs[at].turn));
        }
        self.finished |= over == OVERS[0] && self.done == STEPS;
        self.happened()
    }

    /// The turns that the bot can come to now.
    fn ready(&self) -> Vec<Turn> {
        let mut ready = self.waits.clone();
        for (at, run) in self.runs.iter().enumerate().skip(self.deleted) {
            let last = self.runs.iter().rposition(|other| other.turn == run.turn);
            let goes_on = match run.over {
                Some(Over::Asks) => true,
                // The engine goes on after the limit with the last one alone. It may do so later than the connector waited,
                // and then the service heard that it is over.
                Some(Over::Ended(TurnEnd::LimitHeld | TurnEnd::Limit)) => at + 1 == self.runs.len(),
                Some(Over::Ended(TurnEnd::Cut)) => true,
                _ => false,
            };
            if goes_on && last == Some(at) {
                ready.push(run.turn.clone());
            }
        }
        ready
    }

    /// The tasks there are, each with how many of its steps are done and how it ended.
    fn tasks(&self) -> Vec<(Option<TaskOutcome>, usize, Option<Wait>, u32)> {
        let sql = format!("{TASK} ORDER BY tasks.ord");
        let mut tasks = self.tx.sql.prepare(&sql).expect("tasks");
        let tasks = tasks.query_map([], read_held).expect("asked");
        tasks
            .map(|held| held.expect("a task"))
            .map(|held| {
                let done = held.task.steps.iter().filter(|step| step.done_at.is_some());
                (
                    held.task.outcome,
                    done.count(),
                    held.wait,
                    held.task.attempt,
                )
            })
            .collect()
    }

    /// The task ended with a turn that the owner stopped, or with its last try. What comes after is another one.
    fn is_over(&self) -> bool {
        let over = &self.tasks()[0].0;
        matches!(over, Some(TaskOutcome::Cancelled | TaskOutcome::Failed(_)))
    }

    fn play(&mut self, answers: usize) -> Result<(), String> {
        let first = self.writes("first");
        self.runs.push(Run {
            turn: first,
            gave: Some(1),
            over: Some(OVERS[0]),
            is_back: false,
        });
        self.done = 1;
        self.look(true)?;
        self.waits = (0..answers)
            .map(|n| self.writes(["A", "B", "C"][n]))
            .collect();
        // Each answer, what goes on, and some new tries.
        let more = if self.choices.chance.is_some() { 6 } else { 1 };
        while self.runs.len() <= answers + more && !self.is_over() {
            let ready = self.ready();
            // The owner may never reply to a question.
            let ends = usize::from(self.waits.is_empty());
            let next = self.choices.pick(ready.len() + ends);
            let Some(next) = ready.get(next) else { break };
            self.works(next.clone(), false)?;
        }
        self.first_is_late = false;
        self.passes()?;
        while let Some(next) = self.waits.first().cloned() {
            self.works(next, true)?;
            self.passes()?;
        }
        self.is_as_it_was()
    }

    /// The service has what the bot did, once all is told.
    fn is_as_it_was(&self) -> Result<(), String> {
        let tasks = self.tasks();
        let (outcome, done, wait, attempt) = &tasks[0];
        let bad = self.spoiled.len();
        match outcome {
            _ if *attempt as usize > bad + 1 => Err(format!(
                "it is at try {attempt}, and {bad} turns ended badly"
            )),
            Some(TaskOutcome::Failed(_)) if bad < 3 => {
                Err(format!("it failed, and {bad} turns ended badly"))
            }
            Some(TaskOutcome::Cancelled) if !self.was_stopped => {
                Err("it is cancelled, and nobody stopped the bot".into())
            }
            _ if self.is_over() => Ok(()),
            _ if tasks.len() > 1 => Err(format!("a second task: {tasks:?}")),
            Some(TaskOutcome::Done) if self.done == STEPS => Ok(()),
            Some(outcome) => Err(format!("{outcome:?} with {} done", self.done)),
            None if self.finished => Err(format!("it is finished, and waits: {wait:?}")),
            None if *wait == Some(Wait::Steps) && !self.unheard.is_empty() => Err(format!(
                "it waits, and {:?} never reached the bot",
                self.unheard
            )),
            None if *done != self.done => Err(format!("shows {done} done, not {}", self.done)),
            None => Ok(()),
        }
    }
}

/// Plays these at once, each part in a store of its own, and says what went wrong in the shortest bad one.
fn plays(parts: Vec<Part>) {
    let done: Vec<_> = std::thread::scope(|scope| {
        let parts = parts.iter().map(|part| scope.spawn(|| part.plays()));
        let parts: Vec<_> = parts.collect();
        let done = parts.into_iter().map(|part| part.join().expect("played"));
        done.collect()
    });
    let played: usize = done.iter().map(|(played, _)| played).sum();
    let mut bad: Vec<_> = done.into_iter().flat_map(|(_, bad)| bad).collect();
    bad.sort_by_key(|log| log.lines().count());
    println!("{played} plays");
    let shortest = bad.first().map_or("", String::as_str);
    assert!(
        bad.is_empty(),
        "{} of {played} are bad, as {shortest}",
        bad.len()
    );
}

struct Part {
    answers: usize,
    says_when: bool,
    looks_from: usize,
    first_is_late: bool,
    /// Those by chance. Without, every one there is.
    seeds: Option<Vec<u64>>,
}

impl Part {
    fn by_chance(seeds: Vec<u64>) -> Self {
        Self {
            answers: 3,
            says_when: true,
            looks_from: 0,
            first_is_late: false,
            seeds: Some(seeds),
        }
    }

    fn plays(&self) -> (usize, Vec<String>) {
        let lab = tempfile::tempdir().expect("a scratch folder");
        let path = lab.path().join("store/central.db");
        let mut store = Store::open(&path, Clock::system()).expect("a store");
        let name = |name| Text::new(name).expect("short");
        let machine = Text::new("m").expect("short");
        store
            .seed(&Seed::empty(name("s"), machine))
            .expect("seeded");
        // Nothing of it is to stay.
        let quick = "PRAGMA temp_store = MEMORY; PRAGMA cache_spill = FALSE";
        store.sql.execute_batch(quick).expect("quicker");
        let mut facts = store.facts().expect("facts");
        facts.tasks = true;
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        make_bot(&tx);
        let mut seeds = self.seeds.clone().map(Vec::into_iter);
        let mut next = || {
            seeds
                .as_mut()
                .map(|seeds| seeds.next().map(Choices::by_chance))
        };
        let mut choices = next().flatten().unwrap_or_else(Choices::all);
        let (mut played, mut bad) = (0, vec![]);
        loop {
            bad.extend(self.play(&mut tx, &mut choices));
            played += 1;
            match next() {
                Some(Some(by_chance)) => choices = by_chance,
                None if choices.next() => {}
                _ => return (played, bad),
            }
        }
    }

    /// Plays once, and leaves the store as it was. Says what was bad.
    fn play(&self, tx: &mut Tx<'_>, choices: &mut Choices) -> Option<String> {
        let age = tx.age;
        tx.sql.execute_batch("SAVEPOINT play").expect("a savepoint");
        let mut play = Play {
            tx,
            choices,
            timing: Timing::default(),
            says_when: self.says_when,
            runs: vec![],
            waits: vec![],
            done: 0,
            finished: false,
            told: BTreeMap::new(),
            looks_from: self.looks_from,
            events: 0,
            first_is_late: self.first_is_late,
            deleted: 0,
            lost: vec![],
            spoiled: BTreeSet::new(),
            unheard: BTreeSet::new(),
            says: BTreeMap::new(),
            was_stopped: false,
            takes: None,
            log: vec![],
        };
        let went = play.play(self.answers);
        let bad = went.err().map(|why| {
            format!(
                "{why} (seed {:?}):\n{}",
                play.choices.seed,
                play.log.join("\n")
            )
        });
        tx.age = age;
        tx.events.clear();
        let back = "ROLLBACK TO play; RELEASE play";
        tx.sql.execute_batch(back).expect("rolled back");
        bad
    }
}

fn make_bot(tx: &Tx<'_>) {
    let sql = "INSERT INTO bots (bot_id, name, role, look, pinned, activity) VALUES ('b', 'B', '', '{}', FALSE, '\"idle\"');
               INSERT INTO channels (channel_id) VALUES ('c');
               INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES ('c', 0, 'b')";
    tx.sql.execute_batch(sql).expect("a bot");
}

/// Also when the connector looks only once all is over, and when the end of the first is told after all else.
#[test]
fn two_answers_in_every_order() {
    let parts = [(0, false), (0, true), (usize::MAX, false)].into_iter();
    let parts = parts.map(|(looks_from, first_is_late)| Part {
        answers: 2,
        says_when: true,
        looks_from,
        first_is_late,
        seeds: None,
    });
    plays(parts.collect());
}

/// With new tries in between, starts of the connector, and looks that see much at once.
#[test]
fn three_answers_and_new_tries_in_many_orders() {
    let parts = (0..6).map(|part| Part::by_chance((part * 2000..part * 2000 + 2000).collect()));
    plays(parts.collect());
}

/// Those by chance that are bad when one of the rules is not there. Another change of the model makes other plays of them:
/// then take the rule away, play some thousands, and put bad ones here.
const FOUND: [&[u64]; 9] = [
    // An answer that goes on after its end was told is still one.
    &[1009556, 1002141, 1002407],
    // What the bot never came to costs no try.
    &[1001547, 1004104, 1010360],
    // An answer goes on after a pause.
    &[1000877, 1002874, 1003741],
    // A new try is later than all before it.
    &[1001477, 1005275, 1008996],
    // The bot is not stopped at an answer that goes on when it is heard together with the one in between.
    &[1003590],
    // What the bot came to later is later, whenever the service hears of it.
    &[1002920, 1005895, 1010707],
    // So are the steps of it.
    &[1008270, 1011329, 1003495],
    // A turn that counted a try of a task that ended counts none of the next one.
    &[8682],
    // The task does not wait for the owner while what they wrote never reached the bot.
    &[6597],
];

#[test]
fn orders_that_found_a_defect() {
    plays(vec![Part::by_chance(FOUND.concat())]);
}

/// An engine that does not say when the bot came to its work, and tells all as it happens.
#[test]
fn answers_with_no_time_go_by_the_order_they_are_told_in() {
    plays(vec![Part {
        answers: 2,
        says_when: false,
        looks_from: 0,
        first_is_late: false,
        seeds: None,
    }]);
}
