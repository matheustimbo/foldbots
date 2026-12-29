//! What the tests of the service share: a service over a scratch store, an engine the test
//! drives by hand, and a client that follows the contract's README.
#![allow(dead_code)] // Each test binary uses its own part.

pub mod client;
pub mod computer;
pub mod device;
pub mod held;
pub mod http;
pub mod process;
pub mod proxy;
pub mod updater;

use central::engine::{
    AppBot, Ask, Asked, Body, Delivery, Engine, EngineError, Key, RawText, Report, Shown,
};
use central::{
    Address, Bots, Central, Clock, Limits, Options, Reports, Seed, SeedChannel, Step, Store,
    Timing, Web, serve,
};
use client_contract::*;
use computer::{Question, Tower};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use tokio::sync::Notify;

pub use client::Client;

/// How long a test waits for what must happen, before it fails instead of hanging. The wait ends
/// when the thing happens, so no test that passes takes longer for it. It says nothing of how
/// fast the service is: several suites at once can keep a process from the disk or a core for
/// more than 20 s. A test that means something to happen in time says so with a bound of its own.
pub const HANG: Duration = Duration::from_secs(75);

/// How long the service may take to stop. It gives a client 2 s to read what is due, whatever
/// the client does, and the rest is for a machine that is busy.
const STOPS_WITHIN: Duration = Duration::from_secs(30);

/// Waits for a future that must end. A test fails here instead of hanging.
pub async fn soon<T>(what: impl std::future::Future<Output = T>) -> T {
    let ended = tokio::time::timeout(HANG, what).await;
    ended.unwrap_or_else(|_| panic!("nothing came for {HANG:?}"))
}

/// Runs `each` for every item, at most [`SIDE_BY_SIDE`] at once, each on a thread and a runtime of its own.
/// A test opens its stores on its own thread, and waits there for the disk. On one thread, what one run
/// waits for in time would wait for the disk of all the others too.
pub fn side_by_side<T: Sync>(items: &[T], each: impl AsyncFn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..SIDE_BY_SIDE.min(items.len()) {
            threads.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut runtime = tokio::runtime::Builder::new_current_thread();
                    let runtime = runtime.enable_all().build().expect("a runtime");
                    runtime.block_on(each(item));
                }
            });
        }
    });
}

const SIDE_BY_SIDE: usize = 8;

pub fn text<const N: usize>(s: &str) -> Text<N> {
    Text::new(s).expect("within its bound")
}

pub fn list<T, const N: usize>(items: Vec<T>) -> List<T, N> {
    List::new(items).expect("within its bound")
}

pub fn key(name: &str) -> Key {
    Key::parse(name).expect("a key")
}

pub fn ch(id: &str) -> ChannelId {
    ChannelId(id.into())
}

pub fn bento() -> BotId {
    BotId("bot_bento".into())
}

pub fn lola() -> BotId {
    BotId("bot_lola".into())
}

/// The engine of a test: keeps what it is handed, and refuses it while told to.
#[derive(Clone, Default)]
pub struct Hand(Arc<HandState>);

#[derive(Default)]
struct HandState {
    taken: Mutex<Vec<Delivery>>,
    tries: Mutex<Vec<u64>>,
    down: AtomicBool,
    hangs: AtomicBool,
    /// The channel it never answers for.
    hangs_in: Mutex<Option<ChannelId>>,
    /// The one channel it takes something for, while it is at work there.
    at_work: Mutex<Option<ChannelId>>,
    slow: AtomicBool,
    breaks: AtomicBool,
    told: Mutex<Vec<(AppBot, usize)>>,
    heard: Mutex<Vec<Word>>,
    /// What it has of each source. Of any other it says that it cannot be had now.
    files: Mutex<BTreeMap<String, Result<Vec<u8>, FileMissing>>>,
    fetched: Mutex<Vec<Shown>>,
    changed: Notify,
}

/// What the engine heard of a bot, but for [`Engine::runs`].
#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    Pauses(BotId, bool),
    Leaves(BotId),
}

impl Engine for Hand {
    fn pauses(&self, bot: BotId, paused: bool) {
        self.hears(Word::Pauses(bot, paused));
    }

    fn leaves(&self, bot: AppBot) {
        self.hears(Word::Leaves(bot.bot));
    }

    fn runs(&self, bot: AppBot) {
        if self.0.slow.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(!self.0.breaks.load(Ordering::SeqCst), "a bug of the engine");
        let tries = self.tries().len();
        let mut told = self.0.told.lock().unwrap_or_else(|e| panic!("{e}"));
        told.push((bot, tries));
    }

    async fn fetch(&self, file: Shown) -> Result<Result<Vec<u8>, FileMissing>, EngineError> {
        let files = self.0.files.lock().unwrap_or_else(|e| panic!("{e}"));
        let found = files.get(&file.source).cloned();
        let mut fetched = self.0.fetched.lock().unwrap_or_else(|e| panic!("{e}"));
        fetched.push(file);
        found.ok_or(EngineError)
    }

    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        self.0
            .tries
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .push(delivery.id);
        self.0.changed.notify_waiters();
        if self.0.down.load(Ordering::SeqCst) {
            return Err(EngineError);
        }
        let at_work = self.0.at_work.lock();
        let at_work = at_work.unwrap_or_else(|e| panic!("{e}")).clone();
        // What ends the work there does not wait for it.
        let ends = matches!(delivery.body, Body::Left { .. });
        if !ends && at_work.is_some() && at_work.as_ref() != delivery.channel() {
            return Err(EngineError);
        }
        let hangs_in = self.0.hangs_in.lock();
        let hangs_in = hangs_in.unwrap_or_else(|e| panic!("{e}")).clone();
        let hangs_here = hangs_in.is_some() && hangs_in.as_ref() == delivery.channel();
        if hangs_here || self.0.hangs.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.0
            .taken
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .push(delivery);
        self.0.changed.notify_waiters();
        Ok(())
    }
}

impl Hand {
    /// It has this of that source from here on.
    pub fn has(&self, source: &str, file: Result<Vec<u8>, FileMissing>) {
        let mut files = self.0.files.lock().unwrap_or_else(|e| panic!("{e}"));
        files.insert(source.into(), file);
    }

    /// Every file it was asked for, in order.
    pub fn fetched(&self) -> Vec<Shown> {
        let fetched = self.0.fetched.lock();
        fetched.unwrap_or_else(|e| panic!("{e}")).clone()
    }

    fn hears(&self, word: Word) {
        let mut heard = self.0.heard.lock().unwrap_or_else(|e| panic!("{e}"));
        heard.push(word);
        self.0.changed.notify_waiters();
    }

    /// Waits until it heard this.
    pub async fn until_heard(&self, word: &Word) {
        self.until(|hand| hand.heard().contains(word)).await;
    }

    pub fn heard(&self) -> Vec<Word> {
        let heard = self.0.heard.lock();
        heard.unwrap_or_else(|e| panic!("{e}")).clone()
    }

    /// Waits until the last it was told of this bot of the app is so.
    pub async fn until_runs(&self, bot: &BotId, so: impl Fn(&AppBot) -> bool) {
        let last = |hand: &Self| hand.told().into_iter().rfind(|(told, _)| told.bot == *bot);
        self.until(|hand| last(hand).is_some_and(|(told, _)| so(&told)))
            .await;
    }

    async fn until(&self, there: impl Fn(&Self) -> bool) {
        soon(async {
            while !there(self) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    /// The bots of the app it was told of, each with how many deliveries it had been handed before.
    pub fn told(&self) -> Vec<(AppBot, usize)> {
        let told = self.0.told.lock();
        told.unwrap_or_else(|e| panic!("{e}")).clone()
    }

    pub fn down(&self, down: bool) {
        self.0.down.store(down, Ordering::SeqCst);
    }

    /// It takes only what is for this channel, or everything again.
    pub fn busy_but_for(&self, channel: Option<ChannelId>) {
        *self.0.at_work.lock().unwrap_or_else(|e| panic!("{e}")) = channel;
    }

    /// It never answers for what is for this channel, or answers for everything again.
    pub fn hangs_in(&self, channel: Option<ChannelId>) {
        *self.0.hangs_in.lock().unwrap_or_else(|e| panic!("{e}")) = channel;
    }

    /// Whether it takes a while to hear of a bot of the app.
    pub fn slow(&self, slow: bool) {
        self.0.slow.store(slow, Ordering::SeqCst);
    }

    /// It panics when it hears of a bot of the app.
    pub fn breaks(&self) {
        self.0.breaks.store(true, Ordering::SeqCst);
    }

    /// Whether it takes deliveries and never answers for them.
    pub fn hangs(&self, hangs: bool) {
        self.0.hangs.store(hangs, Ordering::SeqCst);
    }

    pub fn tries(&self) -> Vec<u64> {
        self.0
            .tries
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .clone()
    }

    pub fn taken(&self) -> Vec<Delivery> {
        self.0
            .taken
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .clone()
    }

    /// Waits until the engine holds `count` deliveries.
    pub async fn wait(&self, count: usize) -> Vec<Delivery> {
        soon(async {
            loop {
                let changed = self.0.changed.notified();
                let taken = self.taken();
                if taken.len() >= count {
                    return taken;
                }
                changed.await;
            }
        })
        .await
    }

    pub async fn wait_tries(&self, count: usize) {
        soon(async {
            loop {
                let changed = self.0.changed.notified();
                if self.tries().len() >= count {
                    return;
                }
                changed.await;
            }
        })
        .await;
    }
}

struct Frozen {
    /// At each step when `None`.
    at: Option<Step>,
    /// A unit of work began since the test asked for this. The core answers a client before it passes the
    /// last step, so the step of a unit whose answer the test has may still be to come, and is not meant.
    begun: bool,
    /// Where the core stands, when each step holds it.
    stands: Option<Step>,
}

/// Holds the core's thread at one step of its next unit of work, the start of it unless the test says
/// another, so what a test queues meanwhile waits together.
#[derive(Default)]
pub struct Gate {
    frozen: Mutex<Option<Frozen>>,
    changed: Condvar,
    /// The core stands at the gate.
    holds: AtomicBool,
    witness: Mutex<Option<Witness>>,
}

/// Looks at each step of the core, on its thread: nothing goes on meanwhile.
type Witness = Box<dyn FnMut(Step) + Send>;

impl Gate {
    pub fn freeze(&self) {
        self.freeze_at(Step::Begun);
    }

    pub fn freeze_at(&self, step: Step) {
        *self.frozen.lock().unwrap_or_else(|e| panic!("{e}")) = Some(Frozen {
            at: Some(step),
            begun: false,
            stands: None,
        });
    }

    /// Holds the core at each step from here on, until [`Gate::on`] lets it go to the next.
    pub fn walk(&self) {
        *self.frozen.lock().unwrap_or_else(|e| panic!("{e}")) = Some(Frozen {
            at: None,
            begun: false,
            stands: None,
        });
    }

    /// The step that holds the core on its walk.
    async fn stands(&self) -> Step {
        let stands = || {
            let frozen = self.frozen.lock().unwrap_or_else(|e| panic!("{e}"));
            frozen.as_ref().and_then(|frozen| frozen.stands)
        };
        soon(async {
            loop {
                if let Some(step) = stands() {
                    return step;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
    }

    fn on(&self) {
        if let Some(frozen) = &mut *self.frozen.lock().unwrap_or_else(|e| panic!("{e}")) {
            frozen.stands = None;
        }
        self.changed.notify_all();
    }

    pub fn thaw(&self) {
        *self.frozen.lock().unwrap_or_else(|e| panic!("{e}")) = None;
        self.changed.notify_all();
    }

    /// Has every step from here on looked at.
    pub fn show(&self, witness: impl FnMut(Step) + Send + 'static) {
        *self.witness.lock().unwrap_or_else(|e| panic!("{e}")) = Some(Box::new(witness));
    }

    pub fn is_frozen(&self) -> bool {
        let frozen = self.frozen.lock().unwrap_or_else(|e| panic!("{e}"));
        frozen.is_some()
    }

    /// Whether a unit of work came to that step, and waits here.
    pub fn holds(&self) -> bool {
        self.holds.load(Ordering::SeqCst)
    }

    fn pass(&self, step: Step) {
        if let Some(witness) = &mut *self.witness.lock().unwrap_or_else(|e| panic!("{e}")) {
            witness(step);
        }
        let mut frozen = self.frozen.lock().unwrap_or_else(|e| panic!("{e}"));
        if let Some(walk) = frozen.as_mut().filter(|frozen| frozen.at.is_none()) {
            walk.stands = Some(step);
        }
        while let Some(Frozen { at, begun, stands }) = frozen.as_mut() {
            *begun |= step == Step::Begun;
            let held = match at {
                Some(at) => *begun && *at == step,
                None => stands.is_some(),
            };
            if !held {
                break;
            }
            self.holds.store(true, Ordering::SeqCst);
            frozen = self.changed.wait(frozen).unwrap_or_else(|e| panic!("{e}"));
        }
        self.holds.store(false, Ordering::SeqCst);
    }
}

/// A service in this process, over a store in a scratch folder, that a test can stop and start.
pub struct World {
    dir: tempfile::TempDir,
    pub hand: Hand,
    pub limits: Limits,
    pub timing: Timing,
    /// Milliseconds since 1970, which only the test moves.
    pub now: Arc<AtomicI64>,
    /// How far someone set the wall clock from it.
    pub set_by: Arc<AtomicI64>,
    pub gate: Arc<Gate>,
    /// The folder of the web app, read at each start.
    pub web: Option<PathBuf>,
    /// The outside address of the configuration, read at each start.
    pub address: Option<Address>,
    /// The bots of the configuration, read at each start.
    pub bots: Option<Bots>,
    /// The updater it asks, at each start. Without one it has none, as a configuration without the section.
    pub desk: Option<updater::Desk>,
    /// The folder of the two files, in place of the desk.
    pub update_folder: Option<PathBuf>,
    /// The computer it asks, at each start. Without one it has none, as the program has.
    pub tower: Option<Tower>,
    /// Whether the engine tells of turns, so that the service keeps tasks.
    pub tasks: bool,
    /// Whether it keeps routines, at each start.
    pub routines: bool,
    central: Option<Central>,
}

/// A file far past what the kernels at both ends hold, in which no piece is like another.
pub fn big() -> Vec<u8> {
    (0..1_u32 << 20).flat_map(u32::to_le_bytes).collect()
}

/// The devices most tests need, each by its name. There are at most 32.
pub const GUESTS: [&str; 31] = [
    "web", "phone", "watcher", "new", "old", "third", "seated", "a", "b", "c", "d", "deaf",
    "greedy", "healthy", "late", "other", "quiet", "stays", "steady", "writes", "next", "half",
    "one", "owner", "reads", "slow", "rude", "dropping", "fresh", "again", "two",
];

pub const START: i64 = 1_797_839_100_000;

impl World {
    pub async fn new() -> Self {
        // A test that means a client to be late for its `hello` sets its own limit.
        let limits = Limits {
            hello_within: HANG,
            ..Limits::default()
        };
        Self::with(seed(), limits, Timing::default()).await
    }

    /// One that authorised [`GUESTS`] before it started: they are the clients of most tests.
    pub async fn with(seed: Seed, limits: Limits, timing: Timing) -> Self {
        let mut world = Self::over(seed, limits, timing);
        device::authorise(&world.path(), &GUESTS);
        world.start().await;
        world
    }

    /// One that authorised no device.
    pub async fn alone(seed: Seed, limits: Limits, timing: Timing) -> Self {
        let mut world = Self::over(seed, limits, timing);
        world.start().await;
        world
    }

    fn over(seed: Seed, limits: Limits, timing: Timing) -> Self {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let world = Self {
            dir,
            hand: Hand::default(),
            limits,
            timing,
            now: Arc::new(AtomicI64::new(START)),
            set_by: Arc::default(),
            gate: Arc::default(),
            web: None,
            address: None,
            bots: None,
            desk: None,
            update_folder: None,
            tower: None,
            tasks: false,
            routines: false,
            central: None,
        };
        world.store().seed(&seed).expect("seeded");
        world
    }

    /// One whose engine tells of turns, over the space of [`seed`]. With a computer when there is a tower.
    pub async fn with_tasks(tower: Option<&Tower>) -> Self {
        Self::of_turns(seed(), tower, false).await
    }

    /// One that keeps routines too, over this space.
    pub async fn with_routines(seed: Seed, tower: Option<&Tower>) -> Self {
        Self::of_turns(seed, tower, true).await
    }

    async fn of_turns(seed: Seed, tower: Option<&Tower>, routines: bool) -> Self {
        let limits = Limits {
            hello_within: HANG,
            ..Limits::default()
        };
        let timing = Timing {
            computer: HANG * 2,
            retry: Duration::from_millis(5),
            tick: Duration::from_millis(10),
            // The test's clock jumps hours ahead.
            silence: Duration::from_secs(1 << 30),
            ..Timing::default()
        };
        let mut world = Self::over(seed, limits, timing);
        device::authorise(&world.path(), &GUESTS);
        world.tower = tower.cloned();
        world.tasks = true;
        world.routines = routines;
        world.start().await;
        world
    }

    /// A service that has a computer to ask, over a space with no bots.
    pub async fn with_tower(tower: &Tower, timing: Timing) -> Self {
        let mut world = Self::empty();
        world.timing = timing;
        world.tower = Some(tower.clone());
        world.start().await;
        world
    }

    /// A service that has an updater to ask, which runs version 23 and offers version 28.
    pub async fn with_desk(limits: Limits) -> (Self, updater::Desk) {
        let limits = Limits {
            hello_within: HANG,
            ..limits
        };
        let mut world = Self::over(seed(), limits, updating());
        device::authorise(&world.path(), &GUESTS);
        let desk = updater::Desk::new(&world.now);
        world.desk = Some(desk.clone());
        world.start().await;
        (world, desk)
    }

    /// A stopped service over a space with no bots.
    pub fn empty() -> Self {
        let none = Seed::empty(text("Casa"), text("torre"));
        // As in `new`: no test here means a client to be late for its `hello`.
        let limits = Limits {
            hello_within: HANG,
            ..Limits::default()
        };
        let world = Self::over(none, limits, Timing::default());
        device::authorise(&world.path(), &GUESTS);
        world
    }

    /// A service that serves a small build of the web app too: a page, a script, and a file of
    /// `BIG` bytes. A file beside the folder is none of its own. The guest `web` is its one device.
    pub async fn with_web(limits: Limits, timing: Timing) -> Self {
        let mut world = Self::over(seed(), limits, timing);
        device::authorise(&world.path(), &["web"]);
        let above = std::fs::canonicalize(world.dir.path()).expect("there");
        let web = above.join("web");
        std::fs::create_dir_all(web.join("assets")).expect("made");
        let page = r#"<html><meta name="foldbots-service" content="" /></html>"#;
        for (name, bytes) in [
            ("secret.txt", b"secret".to_vec()),
            ("web/index.html", page.into()),
            ("web/assets/index-8lZb2NOX.js", b"let a = 1;".to_vec()),
            ("web/big.bin", big()),
        ] {
            std::fs::write(above.join(name), bytes).expect("written");
        }
        for name in ["web", "web/assets", "web/index.html", "web/big.bin"] {
            let shut = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(above.join(name), shut).expect("chmod");
        }
        let script = web.join("assets/index-8lZb2NOX.js");
        let shut = std::os::unix::fs::PermissionsExt::from_mode(0o644);
        std::fs::set_permissions(script, shut).expect("chmod");
        world.web = Some(web);
        world.start().await;
        world
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("store/central.db")
    }

    /// Where the computer's own command calls the service.
    pub fn socket(&self) -> PathBuf {
        self.dir.path().join("store/control.sock")
    }

    /// Lets a device in by a link of the computer's own command.
    pub async fn let_in(&self, name: &str) -> device::Machine {
        device::let_in(self.addr(), &self.socket(), name).await
    }

    pub fn store(&self) -> Store {
        Store::open(&self.path(), self.clock()).expect("the store opens")
    }

    fn clock(&self) -> Clock {
        let (now, steady) = (self.now.clone(), self.now.clone());
        let set_by = self.set_by.clone();
        let millis = |ms: i64| Duration::from_millis(ms.unsigned_abs());
        Clock::new(
            move || UNIX_EPOCH + millis(now.load(Ordering::SeqCst) + set_by.load(Ordering::SeqCst)),
            move || millis(steady.load(Ordering::SeqCst)),
        )
    }

    /// A service that has not started, over a copy of the store as it is on the disk now: what a process killed
    /// now leaves.
    pub fn as_killed(&self) -> Self {
        let mut new = Self::empty();
        for end in ["", "-wal", "-shm"] {
            let named = |world: &World| {
                let mut name = world.path().into_os_string();
                name.push(end);
                std::path::PathBuf::from(name)
            };
            std::fs::remove_file(named(&new)).ok();
            // The index of the log is made again from the log.
            if end != "-shm" && named(self).exists() {
                std::fs::copy(named(self), named(&new)).expect("copied");
            }
        }
        new.timing = self.timing.clone();
        new.tower = self.tower.clone();
        new.tasks = self.tasks;
        new.routines = self.routines;
        for (new, now) in [(&new.now, &self.now), (&new.set_by, &self.set_by)] {
            new.store(now.load(Ordering::SeqCst), Ordering::SeqCst);
        }
        new
    }

    /// What a process killed at this step of one unit of work leaves: the unit after which the store first has
    /// what `wrote` counts. The service comes by itself to others meanwhile, as when it notes that the owner is
    /// here, and those are let by. The test begins the walk of the gate, and then has the unit come.
    pub async fn killed_at(&self, step: Step, wrote: &str) -> Self {
        let (mut left, mut written) = (None, false);
        loop {
            let at = self.gate.stands().await;
            if at == Step::Begun {
                left = None;
            }
            if at == step {
                left = Some(self.as_killed());
            }
            written = written || (at == Step::Committed && self.as_killed().count(wrote) > 0);
            match left.take() {
                Some(left) if written => return left,
                still => left = still,
            }
            self.gate.on();
        }
    }

    pub fn connected(&self) -> usize {
        self.central.as_ref().expect("running").connected()
    }

    /// Bytes waiting for all connections.
    pub fn waiting(&self) -> usize {
        self.central.as_ref().expect("running").waiting()
    }

    /// How many lanes wait for the core, and the jobs in them.
    pub fn queued(&self) -> (usize, usize) {
        self.central.as_ref().expect("running").queued()
    }

    /// Someone sets the wall clock this far ahead. No time passes.
    pub fn set_ahead(&self, by: Duration) {
        self.set_by
            .fetch_add(by.as_millis() as i64, Ordering::SeqCst);
    }

    /// Someone sets the wall clock this far back. No time passes.
    pub fn set_back(&self, by: Duration) {
        self.set_by
            .fetch_sub(by.as_millis() as i64, Ordering::SeqCst);
    }

    /// Waits until the service noticed that its last client left.
    pub async fn gone(&self) {
        soon(async {
            while self.connected() > 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    pub fn pass(&self, time: Duration) {
        self.now
            .fetch_add(time.as_millis() as i64, Ordering::SeqCst);
    }

    pub async fn start(&mut self) {
        let mut options = Options::new(([127, 0, 0, 1], 0).into());
        let web = self.web.as_deref();
        options.web = web.map(|web| Web::read(web, &self.limits).expect("a build"));
        options.address = self.address.clone();
        options.bots = self.bots.clone();
        if let Some(tower) = &self.tower {
            options.computer = Arc::new(tower.clone());
        }
        if let Some(desk) = &self.desk {
            options.updater = Some(Box::new(desk.clone()));
        }
        if let Some(folder) = &self.update_folder {
            options.updater = Some(Box::new(central::UpdateFiles::new(folder.clone())));
        }
        options.tasks = self.tasks;
        options.routines = self.routines;
        options.limits = self.limits.clone();
        options.timing = self.timing.clone();
        let gate = self.gate.clone();
        options.on_step = Some(Box::new(move |step| gate.pass(step)));
        let hand = self.hand.clone();
        let asked = |tower: &Tower| {
            tower
                .asked()
                .iter()
                .filter(|q| **q == Question::List)
                .count()
        };
        let before = self.tower.as_ref().map(asked);
        self.central = Some(
            serve(self.store(), options, |_| hand)
                .await
                .expect("it starts"),
        );
        // No test means to be there before the service met a computer that is near.
        if let (Some(tower), Some(before)) = (&self.tower, before)
            && tower.is_near()
        {
            tower.until_asked(&Question::List, before + 1).await;
        }
    }

    pub async fn stop(&mut self) {
        if let Some(central) = self.central.take() {
            let stopped = tokio::time::timeout(STOPS_WITHIN, central.stop()).await;
            stopped.expect("the service waited for something as it stopped");
        }
    }

    pub fn addr(&self) -> std::net::SocketAddr {
        self.central.as_ref().expect("running").addr()
    }

    pub fn reports(&self) -> Reports {
        self.central.as_ref().expect("running").reports()
    }

    /// A client that said `hello`.
    pub async fn client(&self, name: &str) -> Client {
        let mut client = self.stranger(name).await;
        client.hello().await;
        client
    }

    /// A client that did not say `hello` yet. It is one of the guests.
    pub async fn stranger(&self, name: &str) -> Client {
        Client::connect(self.addr(), name).await
    }

    /// Waits until the service failed on its own.
    pub async fn until_failed(&mut self) {
        let central = self.central.as_mut().expect("it runs");
        soon(central.failed()).await;
    }

    pub async fn report(&self, report: Report) -> Result<(), central::engine::Refused> {
        soon(self.reports().report(&bento(), report)).await
    }

    pub async fn wrote(&self, message: &str, offset: u64, piece: &str) {
        self.report(piece_of(message, offset, piece))
            .await
            .expect("taken");
    }

    pub async fn finished(&self, message: &str) {
        let report = Report::Finished {
            message: key(message),
        };
        self.report(report).await.expect("taken");
    }

    pub async fn asks(&self, asked: Asked) {
        self.report(Report::Asked(Box::new(asked)))
            .await
            .expect("taken");
    }

    /// Runs a query on the store of a stopped service.
    pub fn count(&self, sql: &str) -> i64 {
        assert!(self.central.is_none(), "the service holds the store");
        count(&self.path(), sql)
    }
}

/// The times of a service that hears its updater without a wait.
pub fn updating() -> Timing {
    Timing {
        updater_heard: updater::HEARD,
        tick: Duration::from_millis(20),
        // The test's clock jumps days ahead.
        silence: Duration::from_secs(1 << 30),
        ..Timing::default()
    }
}

/// The time of the test's clock, as the service writes it.
pub fn timestamp(world: &World) -> Timestamp {
    world.clock().timestamp()
}

/// Counts the command among those that were answered.
pub fn answered(sent: &CommandEnvelope) -> String {
    let id = &sent.command_id.0;
    format!("SELECT count(*) FROM commands WHERE command_id = '{id}'")
}

pub fn count(path: &std::path::Path, sql: &str) -> i64 {
    rusqlite::Connection::open(path)
        .and_then(|c| c.query_row(sql, [], |r| r.get(0)))
        .expect("a count")
}

pub fn piece_of(message: &str, offset: u64, piece: impl Into<RawText>) -> Report {
    Report::Wrote {
        channel: ch("ch_bento"),
        message: key(message),
        offset,
        text: piece.into(),
    }
}

/// A command to run, as the contract's sequences have it.
pub fn push_request(name: &str) -> Asked {
    Asked {
        request: key(name),
        channel: ch("ch_bento"),
        summary: "May I push the HEIC fix?".into(),
        reason: None,
        ask: Ask::RunCommand {
            command: "git push origin fix/heic-tile-stack".into(),
            directory: None,
            destination: vec![],
        },
        approvals: vec![Approval::ApproveOnce],
        refusals: vec![Refusal::Deny],
        recommended: None,
    }
}

/// The answer in a delivery, with the key of its request.
pub fn answer_in(delivery: &Delivery) -> (String, central::engine::Answer) {
    match &delivery.body {
        Body::Answer {
            request, answer, ..
        } => (request.as_str().to_owned(), answer.clone()),
        other => panic!("not an answer: {other:?}"),
    }
}

/// Every recorded command of each of the `count` kinds that `version` added to the one before it, in the
/// order of the files' names: a kind has more than one recording, and the order a folder is listed in is
/// not the same everywhere.
pub fn commands_added_by(version: u32, count: usize) -> Vec<Command> {
    let kinds = |version: u32| {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../client-contract/golden")
            .join(format!("v{version}"));
        let files = std::fs::read_dir(folder).expect("the fixtures");
        let mut paths: Vec<_> = files.map(|file| file.expect("a fixture").path()).collect();
        paths.sort();
        let mut found = std::collections::BTreeMap::<String, Vec<Command>>::new();
        for path in paths {
            let text = std::fs::read_to_string(path).expect("the fixture");
            if let Ok(envelope) = CommandEnvelope::from_text(&text) {
                let written = serde_json::to_value(&envelope.command).expect("json");
                let kind = written["type"].to_string();
                found.entry(kind).or_default().push(envelope.command);
            }
        }
        found
    };
    let before = kinds(version - 1);
    let mut new = kinds(version);
    new.retain(|kind, _| !before.contains_key(kind));
    assert_eq!(new.len(), count, "{:?}", new.keys());
    new.into_values().flatten().collect()
}

pub fn a_bot(id: &str, name: &str, activity: BotActivity) -> Bot {
    Bot {
        bot_id: BotId(id.into()),
        name: text(name),
        role: text("Keeps the release green"),
        job: None,
        look: Look {
            shape: Shape::Cat,
            color: BotColor::Peach,
            eyes: Eyes::Sparkle,
            mouth: Mouth::Double,
            cheek: Cheek::Freckles,
            temperament: Temperament::Calm,
        },
        pinned: false,
        activity,
        space_id: None,
        paused: Some(false),
        made_in_file: Some(true),
        trouble: None,
        folder_notice: None,
    }
}

pub fn a_message(id: &str, bot: Option<&str>, body: &str) -> Message {
    Message {
        message_id: MessageId(id.into()),
        channel_id: ch("ch_bento"),
        author: match bot {
            Some(bot) => Author::Bot(BotAuthor {
                bot_id: BotId(bot.into()),
            }),
            None => Author::Person(PersonAuthor {
                person_id: PersonId("p_owner".into()),
            }),
        },
        sent_at: Timestamp("2026-12-21T07:40:00Z".into()),
        text: text(body),
        attachments: list(vec![]),
        reply_to: None,
        command_id: None,
        state: MessageState::Complete,
        failure: None,
        routine: None,
        file_count: None,
    }
}

/// The space of the contract's sequences: one bot, one channel, one message from the owner. A
/// second bot has a channel of its own.
pub fn seed() -> Seed {
    Seed {
        space: text("Lume"),
        owner: PersonId("p_owner".into()),
        machine: text("torre"),
        seq: 100,
        bots: vec![
            a_bot("bot_bento", "Bento", BotActivity::Idle),
            a_bot("bot_lola", "Lola", BotActivity::Idle),
        ],
        channels: vec![
            SeedChannel {
                channel_id: ch("ch_bento"),
                name: None,
                bots: vec![bento()],
                history: vec![a_message("m_1", None, "Can you fix the HEIC test?")],
                read_up_to: Some(MessageId("m_1".into())),
            },
            SeedChannel {
                channel_id: ch("ch_lola"),
                name: None,
                bots: vec![lola()],
                history: vec![],
                read_up_to: None,
            },
        ],
    }
}

/// Node, with nothing of this process's environment but the way to Node itself.
pub fn node() -> tokio::process::Command {
    let mut node = tokio::process::Command::new("node");
    node.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .kill_on_drop(true);
    node
}
