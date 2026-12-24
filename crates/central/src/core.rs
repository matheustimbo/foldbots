//! The one thread that owns the store. Every command, report, and tick is a job it runs alone,
//! in one transaction, and only after the commit does an event or a reply leave.
//!
//! That order is the contract's rule for `position`. The events of a commit go to every
//! connection before the next job runs, and a reply goes out after the events its command caused.
//! So on one connection everything before a state read or a page is at or below its position, and
//! everything after is above.

use crate::bots::Bots;
use crate::changing;
use crate::clock::millis;
use crate::commands::{self, Answer, Answered, Sender, rejected};
use crate::computer::Standing;
use crate::devices::{self, Asks, NewLink, NoLink, Paired, Removal};
use crate::engine::{AppBot, Body, Delivery, Key, Refused, Report, Written};
use crate::errands::Errand;
use crate::limits::{Bucket, Limits, Timing};
use crate::making::{self, Came};
use crate::origin::Address;
use crate::outbox::{Ending, Outbox, Total};
use crate::queue::Queue;
use crate::removed;
use crate::reports;
use crate::roll::{Authorised, Roll};
use crate::server::Seat;
use crate::space::{Done, Facts, Tx, fits, is_full, parse};
use crate::store::{Store, StoreError};
use client_contract::{
    Ability, BotActivity, BotId, ChannelId, ClientId, CloseReason, CommandEnvelope, CommandId,
    CommandRejection, ComputerChanged, ComputerState, Device, DeviceLinkId, EntryRefusal, Event,
    FolderProblem, FolderState, FoldersRead, List, Reply, ReplyEnvelope, ServiceFrame, Text,
    bounds::DEVICES_MAX,
};
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// Where the service is in one unit of work. A test stops the process at each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The transaction began and holds nothing.
    Begun,
    /// The transaction holds everything, not committed.
    Applied,
    /// The commit is on the disk, and no one was told.
    Committed,
    /// Every event and the reply are on their way.
    Told,
}

pub(crate) type OnStep = Box<dyn Fn(Step) + Send>;

/// One client's connection, as the core sees it. Its own task holds it, and every job it queued,
/// so its seat is free again only when that task is over and the core has seen the last of its
/// jobs.
pub(crate) struct Conn {
    pub id: u64,
    pub seat: Seat,
    pub out: Arc<Outbox>,
    /// Commands queued and not answered.
    pub in_flight: AtomicUsize,
    /// It said `hello` and was welcomed.
    pub greeted: AtomicBool,
}

/// Whose turn a job takes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Lane {
    Conn(u64),
    Bot(BotId),
    House,
    /// The requests of devices over HTTP.
    Entry,
    /// The computer's own command.
    Control,
}

/// The devices of the list.
pub(crate) type Devices = List<Device, DEVICES_MAX>;

/// What the computer's own command asks. The answer is never sent when the store fails.
pub(crate) enum Control {
    Link(oneshot::Sender<Result<NewLink, NoLink>>),
    /// Whoever asked for this link is gone.
    DropLink(DeviceLinkId),
    Devices(oneshot::Sender<Devices>),
    /// With the devices that left.
    Remove(ClientId, oneshot::Sender<(Removal, Devices)>),
    RemoveAll(oneshot::Sender<Devices>),
}

pub(crate) enum Job {
    Command(Arc<Conn>, Box<CommandEnvelope>),
    /// The connection ends once every command before this one is answered.
    End(Arc<Conn>, Ending),
    /// A report, with its place among those the bot may have in flight.
    Report(
        BotId,
        Box<Report>,
        OwnedSemaphorePermit,
        oneshot::Sender<Result<(), Refused>>,
    ),
    /// Where a message of the bot stands, with the question's place among its reports. No answer when
    /// the store cannot be read.
    Written(BotId, Key, OwnedSemaphorePermit, oneshot::Sender<Written>),
    /// The bot's open requests, with the question's place among its reports. No answer when the store
    /// cannot be read.
    OpenRequests(BotId, OwnedSemaphorePermit, oneshot::Sender<Vec<Key>>),
    /// The bot's next delivery. No answer when the store cannot be read.
    NextDelivery(BotId, oneshot::Sender<Option<Delivery>>),
    /// The engine has this delivery for good.
    Delivered(u64, oneshot::Sender<bool>),
    Tick,
    /// The computer came within reach, or went out of it.
    Near(bool),
    /// The two met again, and the computer said what it has. With the bots there were when it was asked.
    Met(Vec<Standing>, BTreeSet<BotId>),
    /// What the computer said of a bot it was asked to make. The answer is whether that is written.
    Made(BotId, Came, oneshot::Sender<bool>),
    /// The computer took back what it did for a bot.
    TakenBack(BotId),
    /// What the computer said of a bot it was asked to change or to stop. The answer is as that of `Made`.
    Changed(BotId, changing::Came, oneshot::Sender<bool>),
    /// The computer went back to how it was before the change of this number.
    Undone(i64),
    /// The computer has nothing of a removed bot any more.
    LetGo(BotId),
    /// What the computer said to a read of folders, by its number. `None` when it said nothing in time.
    Folders(u64, Option<Result<FoldersRead, FolderProblem>>),
    /// A device asks to be let in with a code the door took for a right one. No answer when the store
    /// fails.
    Pair(Box<Asks>, oneshot::Sender<Result<Paired, EntryRefusal>>),
    /// The service heard from a device over HTTP. By the answer the roll knows of all that came before.
    Seen(Authorised, oneshot::Sender<()>),
    Control(Control),
}

/// What the engine hears of a bot, in the order the space came to it.
#[derive(Debug, PartialEq)]
pub(crate) enum News {
    /// A new one of the app: its deliveries begin.
    Joins(AppBot),
    /// How one of the app is to run now.
    Runs(AppBot),
    /// One of the file was paused, or resumed.
    Pauses(BotId, bool),
    /// One was removed. Its deliveries are over.
    Leaves(AppBot),
}

/// What the tasks around the core share with it.
pub(crate) struct Shared {
    pub queue: Queue<Lane, Job>,
    pub limits: Limits,
    pub timing: Timing,
    /// What waits for every connection.
    pub waiting: Arc<Total>,
    /// Connections welcomed and not ended.
    pub welcomed: AtomicUsize,
    /// The address other devices call the service by.
    pub address: Option<Address>,
    /// The devices and links, for the door.
    pub roll: Arc<Roll>,
    /// The bots the engine hears of. One the owner makes joins them, and one the owner removes leaves. The
    /// channels of each stay the same while the store is open.
    pub served: RwLock<BTreeMap<BotId, Arc<Served>>>,
}

impl Shared {
    pub fn served(&self, bot: &BotId) -> Option<Arc<Served>> {
        let served = self.served.read().unwrap_or_else(PoisonError::into_inner);
        served.get(bot).cloned()
    }

    pub fn all_served(&self) -> BTreeSet<BotId> {
        let served = self.served.read().unwrap_or_else(PoisonError::into_inner);
        served.keys().cloned().collect()
    }
}

/// A bot the engine hears of.
pub(crate) struct Served {
    pub channels: Vec<ChannelId>,
    /// Told when it has a new delivery.
    pub waiting: Notify,
    /// The places of its reports in flight. A bot past them waits, and no other does. It keeps no order:
    /// of several reports in flight, the rate may hold back one that came first.
    pub room: Arc<Semaphore>,
    /// Not tokio's lock: that one is handed to whoever waited longest, and a caller that left its
    /// future unpolled would keep it from every other for good.
    pub rate: Mutex<Bucket>,
}

impl Served {
    pub fn new(channels: Vec<ChannelId>, limits: &Limits) -> Arc<Self> {
        Arc::new(Self {
            channels,
            waiting: Notify::new(),
            room: Arc::new(Semaphore::new(limits.reports_in_flight)),
            rate: Mutex::new(Bucket::new(limits.reports_per_second)),
        })
    }
}

/// Where the core sends what the tasks around it do.
pub(crate) struct Around {
    pub errands: mpsc::UnboundedSender<Errand>,
    /// What the engine is to hear: of the bots there are at the start, and then of each change.
    pub news: mpsc::UnboundedSender<News>,
}

/// A command answered once the computer has.
struct Waits {
    conn: Arc<Conn>,
    command: CommandId,
    on: On,
}

#[derive(Clone, PartialEq)]
enum On {
    Bot(BotId),
    Folders(u64),
}

pub(crate) struct Core {
    pub store: Store,
    pub facts: Facts,
    pub shared: Arc<Shared>,
    /// The connections that were welcomed.
    conns: HashMap<u64, Arc<Conn>>,
    around: Around,
    waits: Vec<Waits>,
    /// The number of the last read of folders.
    last_read: u64,
    /// The reads the computer did not answer yet, each with whose it is. Its connection may have ended.
    reads: BTreeMap<u64, ClientId>,
    on_step: Option<OnStep>,
    /// The space's age when the store last noted that the owner is here.
    last_here: i64,
    /// Whether the clients know the space as full: what the state says, and the last event did.
    full: bool,
    /// Said once on the standard error that the space is full.
    said_full: bool,
}

/// How often the store notes that the owner is still here, for a crash.
const HERE_EVERY: i64 = 60_000;

impl Core {
    /// Takes the store over from the last process: what was being written then has no one
    /// writing it now, so it ends as failed, and a bot that was at work is paused until its
    /// engine says otherwise. The bots of the space become those of the configuration in the same
    /// unit of work.
    pub fn start(
        mut store: Store,
        bots: Option<&Bots>,
        abilities: Vec<Ability>,
        address: Option<Address>,
        (limits, timing): (Limits, Timing),
        around: Around,
        on_step: Option<OnStep>,
    ) -> Result<Self, StoreError> {
        let mut facts = store.facts()?;
        facts.address.clone_from(&address);
        facts.abilities = abilities;
        let mut full = false;
        let started = unit(
            &mut store,
            &facts,
            &limits,
            on_step.as_ref(),
            &mut full,
            |tx, limits| {
                let left = match bots.map_or(Ok(0), |bots| bots.apply(tx)) {
                    Err(StoreError::Sql(e)) => return Err(e),
                    Err(refused) => return Ok((Err(refused), false)),
                    Ok(left) => left,
                };
                reports::fail_silent(tx, None)?;
                let mut served = BTreeMap::new();
                for bot in tx.bot_ids()? {
                    let at_work = matches!(
                        reports::activity(tx, &bot)?,
                        BotActivity::Thinking | BotActivity::Working | BotActivity::Writing
                    );
                    if at_work {
                        reports::set_activity(tx, &bot, &BotActivity::Paused)?;
                    }
                    let app = making::app_bot(tx, &bot)?;
                    if app.is_some()
                        || bots.is_none_or(|bots| bots.iter().any(|declared| declared.id == bot))
                    {
                        match app {
                            Some(app) => tx.news.push(News::Runs(app)),
                            None if changing::is_paused(tx, &bot)? => {
                                tx.news.push(News::Pauses(bot.clone(), true));
                            }
                            None => {}
                        }
                        let channels = tx.channels_of(&bot)?;
                        served.insert(bot, Served::new(channels, limits));
                    }
                }
                for gone in removed::held(tx)? {
                    let app = making::app_bot(tx, &gone.bot)?;
                    tx.news.extend(app.map(News::Leaves));
                }
                making::go_on(tx)?;
                changing::end_those_of_the_gone(tx)?;
                changing::go_on(tx)?;
                tx.full = is_full(&tx.sql, limits.stored_bytes, false)?;
                tx.credentials = Some(devices::credentials(tx)?);
                Ok((Ok((served, left)), true))
            },
        );
        // No client is connected yet, so only the door and the computer have to hear of what this did.
        let (started, done) = started?;
        let (served, left) = started?;
        let now = store.clock.steady();
        facts
            .roll
            .publish(done.links, done.credentials, now, &limits);
        around.send(done.errands);
        for news in done.news {
            around.news.send(news).ok();
        }
        if left > 0 {
            eprintln!(
                "foldbots-central: bots of the space that the configuration does not name: {left}. They are paused, and keep their history"
            );
        }
        let shared = Arc::new(Shared {
            queue: Queue::new(),
            waiting: Total::new(limits.bytes_in_total, &timing),
            limits,
            timing,
            welcomed: AtomicUsize::new(0),
            address,
            roll: facts.roll.clone(),
            served: RwLock::new(served),
        });
        Ok(Self {
            store,
            facts,
            shared,
            conns: HashMap::new(),
            around,
            waits: vec![],
            last_read: 0,
            reads: BTreeMap::new(),
            on_step,
            last_here: i64::MIN,
            full,
            said_full: false,
        })
    }

    /// Serves jobs until the queue closes.
    pub fn run(mut self) {
        while let Some(job) = self.shared.queue.pop() {
            self.serve(job);
        }
        let here = !self.conns.is_empty();
        // A failure is logged. The space is then a little younger, and remembers for longer.
        self.run_tx(|tx, _| {
            if here {
                tx.here()?;
            }
            Ok((tx.grow()?, true))
        })
        .ok();
    }

    fn serve(&mut self, job: Job) {
        match job {
            Job::Command(conn, envelope) => {
                if let Some(why) = self.shared.roll.ends(&conn.seat.device) {
                    // Its credential ended before its `hello`, and its own task did not cut it yet.
                    conn.out.cut(Ending::Closed(why));
                }
                // The one rule for a connection that is ending, whoever ends it: what it still had
                // queued is dropped, and nothing of it applies. Nothing it sent now could be
                // answered, so its client sends it again on its next connection.
                if conn.out.is_ending() || self.command(&conn, &envelope) {
                    conn.in_flight.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Job::End(conn, why) => {
                conn.out.end(why);
                // It would hear no answer, and its seat is another's now.
                self.waits.retain(|waits| waits.conn.id != conn.id);
                if self.conns.remove(&conn.id).is_some() && self.conns.is_empty() {
                    self.note_here();
                }
                self.count();
            }
            Job::Report(bot, report, _place, answer) => {
                let taken = self.run_tx(|tx, limits| {
                    let taken = reports::take(tx, limits, &bot, &report)?;
                    tx.tell_full(limits.stored_bytes)?;
                    Ok((taken, true))
                });
                let taken = taken.unwrap_or(Err(Refused::Unavailable));
                if taken == Err(Refused::Full) && !self.said_full {
                    self.said_full = true;
                    eprintln!(
                        "foldbots-central: the space is full: its store holds {} bytes, and no more text is taken",
                        self.shared.limits.stored_bytes
                    );
                }
                self.step(Step::Told);
                // An engine that stopped waiting for the answer changes nothing.
                answer.send(taken).ok();
            }
            Job::Written(bot, key, _place, answer) => {
                match reports::written(&self.store.sql, &bot, &key) {
                    // An engine that stopped waiting for the answer needs none.
                    Ok(written) => drop(answer.send(written)),
                    Err(e) => log(&e),
                }
            }
            Job::OpenRequests(bot, _place, answer) => {
                match reports::open_requests(&self.store.sql, &bot) {
                    Ok(open) => drop(answer.send(open)),
                    Err(e) => log(&e),
                }
            }
            Job::NextDelivery(bot, answer) => match next_delivery(&self.store, &bot) {
                Ok(next) => drop(answer.send(next)),
                Err(e) => log(&e),
            },
            Job::Delivered(id, answer) => {
                let forgotten = self.run_tx(|tx, _| {
                    tx.sql.execute(
                        "DELETE FROM deliveries WHERE id = ?1",
                        [crate::space::signed(id)],
                    )?;
                    Ok(((), true))
                });
                self.step(Step::Told);
                answer.send(forgotten.is_ok()).ok();
            }
            Job::Tick => self.tick(),
            Job::Near(near) => self.near(near),
            Job::Met(standing, known) => {
                // A failure is logged. The next meeting compares again.
                self.run_tx(|tx, _| Ok((making::compare(tx, &standing, &known)?, true)))
                    .ok();
                self.step(Step::Told);
            }
            Job::Made(bot, came, answer) => {
                let written = self.run_tx(|tx, _| Ok((making::finish(tx, &bot, came)?, true)));
                self.came(bot, written, answer);
            }
            Job::Changed(bot, came, answer) => {
                let written = self.run_tx(|tx, _| Ok((changing::finish(tx, &bot, came)?, true)));
                self.came(bot, written, answer);
            }
            Job::Undone(change) => {
                // A failure is logged, and the next meeting asks for it again.
                self.run_tx(|tx, _| Ok(((), changing::undone(tx, change)?)))
                    .ok();
                self.step(Step::Told);
            }
            Job::LetGo(bot) => {
                // The same.
                self.run_tx(|tx, _| Ok((removed::let_go(tx, &bot)?, true)))
                    .ok();
                self.step(Step::Told);
            }
            Job::TakenBack(bot) => {
                // A failure is logged, and the next meeting asks for it again.
                self.run_tx(|tx, _| Ok(((), making::forget(tx, &bot)?)))
                    .ok();
                self.step(Step::Told);
            }
            Job::Folders(number, came) => {
                self.reads.remove(&number);
                let reply = self.run_tx(|tx, _| Ok((folders(tx, came)?, false)));
                let reply = reply.unwrap_or_else(|_| busy());
                self.answer_waiting(&On::Folders(number), &reply);
                self.step(Step::Told);
            }
            Job::Pair(asks, answer) => {
                let paired =
                    self.run_tx(|tx, limits| Ok((devices::pair(tx, &asks, limits)?, true)));
                self.answer(paired, answer);
            }
            Job::Seen(device, answer) => {
                let seen =
                    self.run_tx(|tx, limits| Ok((devices::seen(tx, &device, limits)?, true)));
                self.answer(seen, answer);
            }
            Job::Control(order) => self.control(order),
        }
    }

    /// Hands a result to whoever waits for it. A failure is logged, and drops the answer. One that no
    /// longer waits changes nothing.
    fn answer<T>(&self, result: rusqlite::Result<T>, answer: oneshot::Sender<T>) {
        if let Ok(result) = result {
            answer.send(result).ok();
        }
        self.step(Step::Told);
    }

    fn control(&mut self, order: Control) {
        match order {
            Control::Link(answer) => {
                let made = self.run_tx(|tx, limits| {
                    let made = devices::make_link(tx, None, limits)?;
                    let keep = made.is_ok();
                    Ok((made, keep))
                });
                self.answer(made, answer);
            }
            Control::DropLink(link) => {
                // A failure is logged, and the link lives for its time.
                self.run_tx(|tx, limits| Ok((devices::drop_link(tx, &link, limits)?, true)))
                    .ok();
            }
            Control::Devices(answer) => {
                let devices = self.run_tx(|tx, _| Ok((devices::list(tx)?, false)));
                self.answer(devices, answer);
            }
            Control::Remove(client, answer) => {
                let removed = self.run_tx(|tx, limits| {
                    let named = |d: &Device| d.client_id == client;
                    let leaves = devices::list(tx)?
                        .iter()
                        .filter(|d| named(d))
                        .cloned()
                        .collect();
                    let removal = devices::remove(tx, &client, limits)?;
                    Ok((
                        (removal, fits(List::new(leaves))?),
                        removal == Removal::Done,
                    ))
                });
                self.answer(removed, answer);
            }
            Control::RemoveAll(answer) => {
                let removed = self.run_tx(|tx, limits| {
                    Ok((fits(List::new(devices::remove_all(tx, limits)?))?, true))
                });
                self.answer(removed, answer);
            }
        }
    }

    fn near(&mut self, near: bool) {
        // One there is no computer behind has nothing to say of it.
        if self.facts.abilities.is_empty() {
            return;
        }
        self.facts.near = near;
        let computer = if near {
            ComputerState::Reachable
        } else {
            ComputerState::Unreachable
        };
        // A failure is logged. A client then hears of it with its next state.
        self.run_tx(|tx, _| {
            tx.emit(Event::ComputerChanged(ComputerChanged { computer }))?;
            Ok(((), true))
        })
        .ok();
        self.step(Step::Told);
    }

    /// What the computer said of a bot is written, or could not be.
    fn came(
        &mut self,
        bot: BotId,
        written: rusqlite::Result<Option<Reply>>,
        answer: oneshot::Sender<bool>,
    ) {
        // When it is not, what was asked for stands and its errand goes on, so whoever waits may send it again.
        answer.send(written.is_ok()).ok();
        if let Some(reply) = written.unwrap_or_else(|_| Some(busy())) {
            self.answer_waiting(&On::Bot(bot), &reply);
        }
        self.step(Step::Told);
    }

    /// Answers every command that waits for this.
    fn answer_waiting(&mut self, on: &On, reply: &Reply) {
        let clock = &self.store.clock;
        self.waits.retain(|waits| {
            let is_due = waits.on == *on;
            if is_due {
                let frame = reply_frame(clock, &waits.command, reply.clone());
                waits.conn.out.push(frame);
                waits.conn.in_flight.fetch_sub(1, Ordering::Relaxed);
            }
            !is_due
        });
    }

    /// Whether the client has its answer. Otherwise it waits for the computer's.
    fn command(&mut self, conn: &Arc<Conn>, envelope: &CommandEnvelope) -> bool {
        let busy = Answered {
            reply: Answer::Now(Box::new(busy())),
            welcomed: false,
        };
        let answered = if conn.out.waiting() > self.shared.limits.busy_past_bytes {
            busy
        } else {
            let sender = Sender {
                device: conn.seat.device.clone(),
                greeted: self.conns.contains_key(&conn.id),
            };
            let first = self.conns.is_empty();
            let away = millis(self.shared.timing.away);
            self.run_tx(|tx, limits| {
                let answered = commands::answer(tx, &sender, limits, envelope)?;
                if answered.welcomed {
                    if first {
                        tx.came_back(away)?;
                    }
                    tx.here()?;
                }
                let keep = answered.reply != Answer::Now(Box::new(self::busy()));
                Ok((answered, keep))
            })
            .unwrap_or(busy)
        };
        if answered.welcomed {
            self.conns.insert(conn.id, conn.clone());
            conn.greeted.store(true, Ordering::Relaxed);
            self.count();
        }
        let reply = match answered.reply {
            Answer::Now(reply) => *reply,
            Answer::WithBot(bot) => return self.wait(conn, envelope, On::Bot(bot)),
            Answer::WithFolders(read) => {
                let (client, limits) = (&conn.seat.device.client, &self.shared.limits);
                let own = self.reads.values().filter(|of| *of == client).count();
                if self.reads.len() < limits.folder_reads && own < limits.folder_reads_per_device {
                    self.last_read += 1;
                    self.reads.insert(self.last_read, client.clone());
                    self.around
                        .send(vec![Errand::Folders(self.last_read, read)]);
                    return self.wait(conn, envelope, On::Folders(self.last_read));
                }
                self::busy()
            }
        };
        let refused = reply == rejected(CommandRejection::UnsupportedVersion);
        conn.out
            .push(reply_frame(&self.store.clock, &envelope.command_id, reply));
        if refused {
            conn.out
                .end(Ending::Closed(CloseReason::UnsupportedVersion));
        }
        self.step(Step::Told);
        true
    }

    fn wait(&mut self, conn: &Arc<Conn>, envelope: &CommandEnvelope, on: On) -> bool {
        self.waits.push(Waits {
            conn: conn.clone(),
            command: envelope.command_id.clone(),
            on,
        });
        self.step(Step::Told);
        false
    }

    fn count(&self) {
        let welcomed = &self.shared.welcomed;
        welcomed.store(self.conns.len(), Ordering::Relaxed);
    }

    fn tick(&mut self) {
        // By the space's age, never by the wall clock: someone may set that one, or the machine
        // may sleep, and neither makes a bot silent or a command old.
        let age = self.facts.age(&self.store);
        let silent = age.saturating_sub(millis(self.shared.timing.silence));
        let old = age.saturating_sub(millis(self.shared.timing.remember_commands));
        let here = !self.conns.is_empty() && age.saturating_sub(self.last_here) >= HERE_EVERY;
        let due = self.store.sql.query_row(
            "SELECT EXISTS (SELECT 1 FROM writings WHERE touched <= ?1)
                 OR EXISTS (SELECT 1 FROM commands WHERE at < ?2)",
            [silent, old],
            |r| r.get(0),
        );
        // What was let go since the last report may have made room.
        let most = self.shared.limits.stored_bytes;
        let full = is_full(&self.store.sql, most, self.full);
        let limits = &self.shared.limits;
        let link = self
            .shared
            .roll
            .links()
            .is_due(self.store.clock.moment(), limits);
        let device = devices::is_due(&self.store.sql, age, limits);
        // Nothing to do costs no write.
        if !here
            && !link
            && matches!(device, Ok(false))
            && matches!(due, Ok(false))
            && matches!(full, Ok(full) if full == self.full)
        {
            return;
        }
        let connected: Vec<Authorised> =
            self.conns.values().map(|c| c.seat.device.clone()).collect();
        let done = self.run_tx(|tx, limits| {
            reports::fail_silent(tx, Some(silent))?;
            commands::forget(tx, old)?;
            devices::tick(tx, &connected, limits)?;
            tx.tell_full(limits.stored_bytes)?;
            if here {
                tx.here()?;
            }
            Ok((tx.grow()?, true))
        });
        if done.is_ok() && here {
            self.last_here = age;
        }
    }

    fn note_here(&mut self) {
        // A failure is logged. The next connection then counts from a little earlier.
        self.run_tx(|tx, _| Ok((tx.here()?, true))).ok();
    }

    /// Runs one unit of work, and tells every client what it did.
    fn run_tx<T>(
        &mut self,
        work: impl FnOnce(&mut Tx<'_>, &Limits) -> rusqlite::Result<(T, bool)>,
    ) -> rusqlite::Result<T> {
        let Self {
            store,
            facts,
            shared,
            on_step,
            full,
            ..
        } = self;
        let (out, mut done) = unit(store, facts, &shared.limits, on_step.as_ref(), full, work)?;
        // First of all the door forgets a credential, then its connections end, then the others hear.
        let (links, credentials) = (done.links.take(), done.credentials.take());
        if links.is_some() || credentials.is_some() {
            let roll = &self.shared.roll;
            let now = self.store.clock.steady();
            roll.publish(links, credentials, now, &self.shared.limits);
            for conn in self.conns.values() {
                if let Some(why) = roll.ends(&conn.seat.device) {
                    conn.out.cut(Ending::Closed(why));
                }
            }
        }
        self.tell(done);
        Ok(out)
    }

    fn tell(&self, done: Done) {
        for news in done.news {
            let all = self.shared.served.write();
            let mut all = all.unwrap_or_else(PoisonError::into_inner);
            match &news {
                News::Joins(bot) => {
                    let served = Served::new(bot.channels.clone(), &self.shared.limits);
                    all.insert(bot.bot.clone(), served);
                }
                News::Leaves(bot) => {
                    if let Some(served) = all.remove(&bot.bot) {
                        // Whoever carries its deliveries sees that it left.
                        served.waiting.notify_one();
                    }
                }
                News::Runs(_) | News::Pauses(..) => {}
            }
            // Refused only when the service is stopping.
            self.around.news.send(news).ok();
        }
        self.around.send(done.errands);
        for event in done.events {
            let frame = frame(ServiceFrame::Event(event));
            for conn in self.conns.values() {
                conn.out.push(frame.clone());
            }
        }
        for bot in done.wake {
            if let Some(served) = self.shared.served(&bot) {
                served.waiting.notify_one();
            }
        }
    }

    fn step(&self, step: Step) {
        if let Some(on_step) = &self.on_step {
            on_step(step);
        }
    }
}

/// One unit of work: when `work` says to keep it, commits it; otherwise, or on an error, nothing of
/// it stays.
fn unit<T>(
    store: &mut Store,
    facts: &Facts,
    limits: &Limits,
    on_step: Option<&OnStep>,
    full: &mut bool,
    work: impl FnOnce(&mut Tx<'_>, &Limits) -> rusqlite::Result<(T, bool)>,
) -> rusqlite::Result<(T, Done)> {
    let step = |s| {
        if let Some(on_step) = on_step {
            on_step(s);
        }
    };
    let ran = (|| {
        let mut tx = Tx::begin(store, facts, *full)?;
        step(Step::Begun);
        let (out, keep) = work(&mut tx, limits)?;
        if !keep {
            return Ok((out, Done::default()));
        }
        step(Step::Applied);
        let done = tx.commit()?;
        *full = done.full;
        step(Step::Committed);
        Ok((out, done))
    })();
    ran.inspect_err(log)
}

/// The word that the bot was resumed, with none its oldest answer, and with none its oldest message. Nothing
/// while it is paused. See [`Engine::deliver`].
///
/// [`Engine::deliver`]: crate::engine::Engine::deliver
fn next_delivery(store: &Store, bot: &BotId) -> rusqlite::Result<Option<Delivery>> {
    store
        .sql
        .query_row(
            &format!(
                "SELECT id, body FROM deliveries JOIN bots USING (bot_id)
                 WHERE bot_id = ?1 AND NOT paused ORDER BY {}, id LIMIT 1",
                changing::ORDER
            ),
            [&bot.0],
            |r| {
                let body: Body = parse(&r.get::<_, String>(1)?)?;
                Ok(Delivery {
                    id: r.get::<_, i64>(0)?.unsigned_abs(),
                    bot: bot.clone(),
                    body,
                })
            },
        )
        .optional()
}

/// Says that the store failed. SQLite's message names a table or a file, never a row's content.
fn log(error: &rusqlite::Error) {
    eprintln!("foldbots-central: the store failed: {error}");
}

impl Around {
    fn send(&self, errands: Vec<Errand>) {
        for errand in errands {
            // Refused only when the service is stopping, and the next one compares what is left.
            self.errands.send(errand).ok();
        }
    }
}

/// What the computer said to a read of folders, as the client hears it.
fn folders(
    tx: &Tx<'_>,
    came: Option<Result<FoldersRead, FolderProblem>>,
) -> rusqlite::Result<Reply> {
    Ok(match came {
        Some(Ok(read)) if is_readable(&read) => {
            let folders = read.folders.iter().map(|folder| {
                let mut folder = folder.clone();
                let bot = folder.bot_id.take();
                match folder.state {
                    FolderState::TakenByBot => {
                        folder.bot_id = making::nameable(tx, bot)?;
                        if folder.bot_id.is_none() {
                            // It is taken, by one no client may hear of.
                            folder.state = FolderState::OpenOnly;
                        }
                    }
                    FolderState::Unknown(_) => {
                        folder.state = FolderState::Unknown(fits(Text::new("unknown"))?);
                    }
                    _ => {}
                }
                Ok(folder)
            });
            let folders = folders.collect::<rusqlite::Result<Vec<_>>>()?;
            Reply::FoldersRead(FoldersRead {
                folders: fits(List::new(folders))?,
                ..read
            })
        }
        Some(Err(problem)) => making::folder_refused(tx, problem, None)?,
        // One with a name that no client reads is no answer.
        _ => rejected(CommandRejection::ComputerUnreachable),
    })
}

fn is_readable(read: &FoldersRead) -> bool {
    let text = serde_json::to_string(read).unwrap_or_default();
    serde_json::from_str::<FoldersRead>(&text).is_ok()
}

pub(crate) fn busy() -> Reply {
    rejected(CommandRejection::Busy)
}

pub(crate) fn reply_frame(clock: &crate::Clock, id: &CommandId, reply: Reply) -> Utf8Bytes {
    frame(ServiceFrame::Reply(ReplyEnvelope {
        command_id: id.clone(),
        at: clock.now().timestamp(),
        reply,
    }))
}

/// Writes a frame. serde_json escapes only what JSON requires, as the contract asks of a writer.
fn frame(frame: ServiceFrame) -> Utf8Bytes {
    let text = serde_json::to_string(&frame)
        .unwrap_or_else(|e| unreachable!("a contract type is always JSON: {e}"));
    debug_assert_eq!(ServiceFrame::from_text(&text).as_ref(), Ok(&frame));
    text.into()
}
