//! An updater the test plays, by the rules of `docs/update-files.md`: it takes an order whose number is
//! greater than the last, answers each, and does as the test says from there. It keeps what it has while the
//! service stops and starts. [`Desk::sit_at`] puts it behind the two real files instead of the trait.

use super::soon;
use central::updater::{
    Began, Commit, Ended, Heard, Left, Mark, Offer, Order, OrderAnswer, Running, State, Updater,
    Word,
};
use client_contract::{NeedsComputer, Timestamp, UpdatePhase, UpdateProblem, UpdateResult};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// How often a test's service hears it while something is under way.
pub const HEARD: Duration = Duration::from_millis(3);

#[derive(Clone)]
pub struct Desk(Arc<Mutex<Has>>, Arc<AtomicI64>);

struct Has {
    state: State,
    there: bool,
    garbled: bool,
    /// It takes orders the moment they come. If not, they wait for [`Desk::reads`].
    quick: bool,
    /// The folder of the orders is not to be written.
    shut: bool,
    /// Every order it was given, one that came again included.
    orders: Vec<Order>,
    /// The updates it began.
    begun: Vec<Commit>,
    /// How often what it says was read, and how often only whether it is new.
    heard: usize,
    marked: usize,
    written: u64,
}

/// The name of the version called `name`, as git would have it. No frame may hold it.
pub fn commit(name: &str) -> Commit {
    let digits = name.bytes().map(|b| format!("{b:02x}"));
    let one: String = digits.collect::<String>() + "c0ffee";
    Commit(one.repeat(8)[..40].to_owned())
}

pub fn offer(name: &str) -> Offer {
    Offer {
        commit: commit(name),
        made: Timestamp(format!("2026-12-{name}T12:00:00Z")),
        changes: vec!["Os bots aceitam fotos grandes.".into()],
        more: 0,
        needs_computer: None,
        failures: 0,
    }
}

pub fn running(name: &str) -> Running {
    Running {
        number: name.parse().expect("a number"),
        commit: Some(commit(name)),
        made: Some(Timestamp(format!("2026-12-{name}T12:00:00Z"))),
    }
}

fn is_under_way(phase: &UpdatePhase) -> bool {
    !matches!(phase, UpdatePhase::Idle | UpdatePhase::Looking)
}

impl Desk {
    /// One that runs version 23 and knows of version 28, by the test's clock.
    pub fn new(now: &Arc<AtomicI64>) -> Self {
        let desk = Self(
            Arc::new(Mutex::new(Has {
                state: State {
                    phase: UpdatePhase::Idle,
                    since: Timestamp(String::new()),
                    run: None,
                    order: 0,
                    answer: None,
                    running: running("23"),
                    looked: None,
                    offer: Some(offer("28")),
                    ended: None,
                    left: None,
                },
                there: true,
                garbled: false,
                quick: true,
                shut: false,
                orders: vec![],
                begun: vec![],
                heard: 0,
                marked: 0,
                written: 0,
            })),
            now.clone(),
        );
        desk.idles();
        desk
    }

    /// The same one, whose clock says another time than the service's.
    pub fn at(&self, millis: i64) -> Self {
        Self(self.0.clone(), Arc::new(AtomicI64::new(millis)))
    }

    fn has(&self) -> MutexGuard<'_, Has> {
        self.0.lock().unwrap_or_else(|e| panic!("{e}"))
    }

    /// Now, in whole seconds.
    pub fn now(&self) -> Timestamp {
        let seconds = self.1.load(Ordering::SeqCst) / 1000;
        let at = std::time::UNIX_EPOCH + Duration::from_secs(seconds.unsigned_abs());
        let clock = central::Clock::new(move || at, || Duration::ZERO);
        clock.timestamp()
    }

    pub fn state(&self) -> State {
        self.has().state.clone()
    }

    /// Writes another state.
    pub fn says(&self, change: impl FnOnce(&mut State)) {
        let mut has = self.has();
        change(&mut has.state);
        has.written += 1;
    }

    /// Goes to a phase, now. An update that no order began was typed at the computer.
    pub fn goes(&self, phase: UpdatePhase) {
        let now = self.now();
        self.says(|state| {
            if is_under_way(&phase) {
                let typed = || Began {
                    at: now.clone(),
                    order: None,
                };
                state.run.get_or_insert_with(typed);
            }
            (state.phase, state.since) = (phase, now);
        });
    }

    /// Does nothing any more. An update that was under way was left at the computer.
    pub fn idles(&self) {
        self.leaves(None);
    }

    /// Ends the update under way as left by this order, or at the computer.
    pub fn leaves(&self, order: Option<u64>) {
        let at = self.now();
        self.says(|state| {
            (state.phase, state.since) = (UpdatePhase::Idle, at.clone());
            if let Some(run) = state.run.take() {
                state.left = Some(Left { run, at, order });
            }
        });
    }

    /// Puts things right, as when a part of it was gone, or brings an older version back: the phase is that of a
    /// change, and no update is under way.
    pub fn repairs(&self) {
        let now = self.now();
        self.says(|state| (state.phase, state.since) = (UpdatePhase::Changing, now));
    }

    /// It lost what it had to say of the update under way.
    pub fn forgets(&self) {
        let now = self.now();
        self.says(|state| {
            (state.phase, state.since, state.run) = (UpdatePhase::Idle, now, None);
        });
    }

    /// The look ends, and this is the offer there is.
    pub fn found(&self, offer: Option<Offer>) {
        let now = self.now();
        self.says(|state| {
            (state.phase, state.since) = (UpdatePhase::Idle, now.clone());
            (state.looked, state.offer) = (Some((now, false)), offer);
        });
    }

    fn ends(&self, result: UpdateResult, problem: Option<UpdateProblem>) {
        let at = self.now();
        self.says(|state| {
            let offer = state.offer.as_mut().expect("an offer");
            offer.failures += u32::from(result != UpdateResult::Updated);
            if offer.failures >= 3 {
                offer.needs_computer = Some(NeedsComputer::FailedThreeTimes);
            }
            let typed = || Began {
                at: at.clone(),
                order: None,
            };
            let ended = Ended {
                offer: offer.commit.clone(),
                result,
                problem,
                run: state.run.take().unwrap_or_else(typed),
                at: at.clone(),
            };
            (state.phase, state.since) = (UpdatePhase::Idle, at);
            (state.ended, state.left) = (Some(ended), None);
        });
    }

    pub fn fails(&self, problem: UpdateProblem) {
        self.ends(UpdateResult::Failed, Some(problem));
    }

    pub fn goes_back(&self) {
        self.ends(UpdateResult::WentBack, None);
    }

    /// The offer runs.
    pub fn updated(&self) {
        self.ends(UpdateResult::Updated, None);
        self.says(|state| {
            let offer = state.offer.take().expect("an offer");
            state.running = Running {
                number: state.running.number + 5,
                commit: Some(offer.commit),
                made: Some(offer.made),
            };
        });
    }

    pub fn comes(&self, there: bool) {
        self.has().there = there;
    }

    pub fn garbles(&self, garbled: bool) {
        self.has().garbled = garbled;
    }

    pub fn shuts(&self, shut: bool) {
        self.has().shut = shut;
    }

    pub fn is_quick(&self, quick: bool) {
        self.has().quick = quick;
    }

    /// Reads the order that waits.
    pub fn reads(&self) {
        let last = self.has().orders.last().cloned();
        self.takes(&last.expect("an order"));
    }

    /// Reads this order, which another took the place of since.
    pub fn read(&self, number: u64) {
        let orders = self.orders();
        let order = orders.iter().find(|order| order.number == number);
        self.takes(order.expect("an order"));
    }

    /// Answers the order that waits so, and does nothing.
    pub fn answers(&self, answer: OrderAnswer) {
        let last = self.has().orders.last().map(|order| order.number);
        self.says(|state| {
            (state.order, state.answer) = (last.expect("an order"), Some(answer));
        });
    }

    pub fn orders(&self) -> Vec<Order> {
        self.has().orders.clone()
    }

    pub fn begun(&self) -> Vec<Commit> {
        self.has().begun.clone()
    }

    /// How often the service read what it says, and how often it only looked whether that is new.
    pub fn heard(&self) -> (usize, usize) {
        let has = self.has();
        (has.heard, has.marked)
    }

    /// Waits until it was given so many orders.
    pub async fn until_ordered(&self, count: usize) -> Vec<Order> {
        soon(async {
            loop {
                let orders = self.orders();
                if orders.len() >= count {
                    return orders;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
    }

    /// Waits until the service heard it anew this many times.
    pub async fn until_heard(&self, more: usize) {
        let before = self.heard().0;
        soon(async {
            while self.heard().0 < before + more {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    /// Waits until the service asked this many times more whether there is anything new.
    pub async fn until_marked(&self, more: usize) {
        let before = self.heard().1;
        soon(async {
            while self.heard().1 < before + more {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    /// What the page says it does with an order.
    fn takes(&self, order: &Order) {
        let (state, now) = (self.state(), self.now());
        if order.number <= state.order || order.number > state.order + 1_000_000 {
            return;
        }
        let under_way = state.run.is_some();
        // What is typed on the computer, and a repair.
        let is_at_work = is_under_way(&state.phase) && !under_way;
        let offered = state.offer.as_ref();
        let is_offer = |c: &Commit| offered.is_some_and(|offer| offer.commit == *c);
        let minute_ago = self.at(self.1.load(Ordering::SeqCst) - 60_000).now();
        let looked = state.looked.as_ref();
        let recent = looked.is_some_and(|(at, _)| at.0 > minute_ago.0);
        let answer = match &order.word {
            Word::Look | Word::Start(_) if under_way => OrderAnswer::UpdateOpen,
            Word::Look | Word::Start(_) if is_at_work => OrderAnswer::Busy,
            Word::Start(_) if state.phase == UpdatePhase::Looking => OrderAnswer::Busy,
            Word::Leave(_) if !under_way => OrderAnswer::Taken,
            Word::Look if recent => OrderAnswer::TooSoon,
            Word::Look => OrderAnswer::Taken,
            Word::Start(c) | Word::Leave(c) if !is_offer(c) => OrderAnswer::OfferGone,
            Word::Start(_) if offered.is_some_and(|o| o.needs_computer.is_some()) => {
                OrderAnswer::NeedsComputer
            }
            Word::Leave(_) if state.phase == UpdatePhase::Changing => OrderAnswer::TooLate,
            Word::Start(_) | Word::Leave(_) => OrderAnswer::Taken,
        };
        self.says(|state| {
            (state.order, state.answer) = (order.number, Some(answer));
            if answer != OrderAnswer::Taken {
                return;
            }
            match order.word {
                // One that is under way already goes on.
                Word::Look if state.phase == UpdatePhase::Looking => {}
                Word::Look => (state.phase, state.since) = (UpdatePhase::Looking, now),
                Word::Start(_) => {
                    let order = Some(order.number);
                    state.run = Some(Began {
                        at: now.clone(),
                        order,
                    });
                    (state.phase, state.since) = (UpdatePhase::Fetching, now);
                }
                Word::Leave(_) => {
                    if let Some(run) = state.run.take() {
                        let order = Some(order.number);
                        state.left = Some(Left {
                            run,
                            at: now.clone(),
                            order,
                        });
                        (state.phase, state.since) = (UpdatePhase::Idle, now);
                    }
                }
            }
        });
        if let (Word::Start(c), OrderAnswer::Taken) = (&order.word, answer) {
            self.has().begun.push(c.clone());
        }
    }

    /// Plays it behind the two files of `folder`, until the test ends: every order that is there by the page's
    /// rules is taken, and what it says is written anew each time it is another.
    pub fn sit_at(&self, folder: &Path) -> tokio::task::JoinHandle<()> {
        let (desk, folder) = (self.clone(), folder.to_owned());
        lay(&folder, "state", written(&desk.state()).as_bytes());
        tokio::spawn(async move {
            let mut last = (None, desk.has().written);
            loop {
                tokio::time::sleep(Duration::from_millis(2)).await;
                if let Some(order) = asked(&folder)
                    && last.0.as_ref() != Some(&order)
                {
                    desk.order(&order).expect("taken");
                    last.0 = Some(order);
                }
                let (state, written) = {
                    let has = desk.has();
                    (has.state.clone(), has.written)
                };
                if written != last.1 {
                    lay(&folder, "state", self::written(&state).as_bytes());
                    last.1 = written;
                }
            }
        })
    }
}

impl Updater for Desk {
    fn hear(&self) -> Heard {
        let mut has = self.has();
        has.heard += 1;
        let state = Box::new(has.state.clone());
        match (has.there, has.garbled) {
            (true, true) => Heard::Garbled,
            (true, false) => Heard::Here(state),
            (false, true) => Heard::Nobody,
            (false, false) => Heard::Gone(state),
        }
    }

    fn mark(&self) -> Option<Mark> {
        let mut has = self.has();
        has.marked += 1;
        let mark = Mark(format!("{} {}", has.written, has.garbled));
        has.there.then_some(mark)
    }

    fn asked(&self) -> Option<u64> {
        self.has().orders.last().map(|order| order.number)
    }

    fn order(&self, order: &Order) -> std::io::Result<()> {
        if self.has().shut {
            return Err(std::io::Error::other("shut"));
        }
        // Whoever waits for the order goes on once it is there, so what is done with it comes first.
        if self.has().quick {
            self.takes(order);
        }
        self.has().orders.push(order.clone());
        Ok(())
    }
}

// ---------- the two files, by hand from the page ----------

/// Puts a file in the folder as the script does: a new one, renamed.
pub fn lay(folder: &Path, name: &str, bytes: &[u8]) {
    let new = folder.join(format!("{name}.new"));
    std::fs::remove_file(&new).ok();
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new);
    made.and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&new, folder.join(name)))
        .expect("written");
}

/// The order in `asked`, if one is there. It panics when anything about it is not as the page says.
pub fn asked(folder: &Path) -> Option<Order> {
    let path = folder.join("asked");
    let found = std::fs::symlink_metadata(&path).ok()?;
    let mine = std::fs::metadata(folder).expect("the folder").uid();
    assert!(found.is_file(), "no plain file");
    assert_eq!(found.permissions().mode() & 0o7777, 0o600);
    // One that is replaced as it is looked at has no name for a moment.
    assert!(found.uid() == mine && found.nlink() <= 1, "{found:?}");
    assert!(found.len() <= 256, "{} bytes", found.len());
    let text = std::fs::read_to_string(&path).expect("text");
    let mut lines = text.strip_suffix('\n').expect("a last line").split('\n');
    let mut line = |key: &str| {
        let line = lines.next()?;
        let value = line.strip_prefix(key)?.strip_prefix('=')?;
        Some(value.to_owned())
    };
    assert_eq!(line("format").as_deref(), Some("1"), "{text}");
    let number = line("number").expect("a number");
    assert!(!number.starts_with('0'), "{text}");
    let number = number.parse().expect("a number");
    let word = line("word").expect("a word");
    let word = match (word.as_str(), line("offer")) {
        ("look", None) => Word::Look,
        ("start", Some(offer)) => Word::Start(Commit(offer)),
        ("leave", Some(offer)) => Word::Leave(Commit(offer)),
        _ => panic!("{text}"),
    };
    assert_eq!(lines.next(), None, "{text}");
    Some(Order { number, word })
}

/// A `state`, as the page has it.
pub fn written(state: &State) -> String {
    fn word(value: &impl serde::Serialize) -> String {
        let value = serde_json::to_value(value).expect("json");
        value.as_str().expect("a word").to_owned()
    }
    let mut text = String::from("format=1\n");
    let mut line = |key: &str, value: &str| {
        text += &format!("{key}={value}\n");
    };
    let began = |line: &mut dyn FnMut(&str, &str), name: &str, run: &Began| {
        line(&format!("{name}_at"), &run.at.0);
        if let Some(order) = run.order {
            line(&format!("{name}_order"), &order.to_string());
        }
    };
    line("phase", &word(&state.phase));
    line("since", &state.since.0);
    line("order", &state.order.to_string());
    if let Some(answer) = state.answer {
        let answer = match answer {
            OrderAnswer::Taken => "taken",
            OrderAnswer::OfferGone => "offerGone",
            OrderAnswer::NeedsComputer => "needsComputer",
            OrderAnswer::UpdateOpen => "updateOpen",
            OrderAnswer::TooLate => "tooLate",
            OrderAnswer::TooSoon => "tooSoon",
            OrderAnswer::Busy => "busy",
        };
        line("answer", answer);
    }
    line("running", &state.running.number.to_string());
    if let Some(commit) = &state.running.commit {
        line("running_commit", &commit.0);
    }
    if let Some(made) = &state.running.made {
        line("running_made", &made.0);
    }
    if let Some(run) = &state.run {
        began(&mut line, "run", run);
    }
    if let Some((at, failed)) = &state.looked {
        line("looked", &at.0);
        if *failed {
            line("look_failed", "yes");
        }
    }
    if let Some(offer) = &state.offer {
        line("offer", &offer.commit.0);
        line("offer_made", &offer.made.0);
        for (n, change) in (1..).zip(&offer.changes) {
            line(&format!("change{n}"), change);
        }
        line("more_changes", &offer.more.to_string());
        if let Some(why) = &offer.needs_computer {
            line("needs_computer", &word(why));
        }
        if offer.failures > 0 {
            line("failures", &offer.failures.to_string());
        }
    }
    if let Some(ended) = &state.ended {
        line("last_offer", &ended.offer.0);
        line("last_result", &word(&ended.result));
        if let Some(problem) = &ended.problem {
            line("last_problem", &word(problem));
        }
        line("last_at", &ended.at.0);
        began(&mut line, "last_run", &ended.run);
    }
    if let Some(left) = &state.left {
        line("left_at", &left.at.0);
        began(&mut line, "left_run", &left.run);
        if let Some(order) = left.order {
            line("left_order", &order.to_string());
        }
    }
    text
}
