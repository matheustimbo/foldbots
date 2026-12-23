//! The one thread that owns the store. Every command, report, and tick is a job it runs alone,
//! in one transaction, and only after the commit does an event or a reply leave.
//!
//! That order is the contract's rule for `position`. The events of a commit go to every
//! connection before the next job runs, and a reply goes out after the events its command caused.
//! So on one connection everything before a state read or a page is at or below its position, and
//! everything after is above.

use crate::bots::Bots;
use crate::clock::millis;
use crate::commands::{self, Answered, Sender};
use crate::devices::{self, Asks, NewLink, NoLink, Paired, Removal};
use crate::engine::{Body, Delivery, Key, Refused, Report, Written};
use crate::limits::{Limits, Timing};
use crate::origin::Address;
use crate::outbox::{Ending, Outbox, Total};
use crate::queue::Queue;
use crate::reports;
use crate::roll::{Authorised, Roll};
use crate::server::Seat;
use crate::space::{Done, Facts, Tx, fits, is_full, parse};
use crate::store::{Store, StoreError};
use client_contract::{
    BotActivity, BotId, ChannelId, ClientId, CloseReason, CommandEnvelope, CommandId,
    CommandRejected, CommandRejection, Device, DeviceLinkId, EntryRefusal, List, Reply,
    ReplyEnvelope, ServiceFrame, bounds::DEVICES_MAX,
};
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::sync::{Notify, OwnedSemaphorePermit, oneshot};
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
    /// A device asks to be let in with a code the door took for a right one. No answer when the store
    /// fails.
    Pair(Box<Asks>, oneshot::Sender<Result<Paired, EntryRefusal>>),
    /// The service heard from a device over HTTP. By the answer the roll knows of all that came before.
    Seen(Authorised, oneshot::Sender<()>),
    Control(Control),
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
    /// The bots the engine hears of. Neither they nor their channels change while the store is open.
    pub served: BTreeMap<BotId, Served>,
}

/// A bot the engine hears of.
pub(crate) struct Served {
    pub channels: Vec<ChannelId>,
    /// Told when it has a new delivery.
    pub waiting: Notify,
}

pub(crate) struct Core {
    pub store: Store,
    pub facts: Facts,
    pub shared: Arc<Shared>,
    /// The connections that were welcomed.
    conns: HashMap<u64, Arc<Conn>>,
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
        address: Option<Address>,
        limits: Limits,
        timing: Timing,
        on_step: Option<OnStep>,
    ) -> Result<Self, StoreError> {
        let mut facts = store.facts()?;
        facts.address.clone_from(&address);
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
                    let at_work = tx.bot(&bot)?.is_some_and(|b| {
                        matches!(
                            b.activity,
                            BotActivity::Thinking | BotActivity::Working | BotActivity::Writing
                        )
                    });
                    if at_work {
                        reports::set_activity(tx, &bot, &BotActivity::Paused)?;
                    }
                    if bots.is_none_or(|bots| bots.iter().any(|declared| declared.id == bot)) {
                        let channels = tx.channels_of(&bot)?;
                        let waiting = Notify::new();
                        served.insert(bot, Served { channels, waiting });
                    }
                }
                tx.full = is_full(&tx.sql, limits.stored_bytes, false)?;
                tx.credentials = Some(devices::credentials(tx)?);
                Ok((Ok((served, left)), true))
            },
        );
        // No client is connected yet, so only the door has to hear of what this did.
        let (started, done) = started?;
        let (served, left) = started?;
        let now = store.clock.steady();
        facts
            .roll
            .publish(done.links, done.credentials, now, &limits);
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
            served,
        });
        Ok(Self {
            store,
            facts,
            shared,
            conns: HashMap::new(),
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
                if !conn.out.is_ending() {
                    self.command(&conn, &envelope);
                }
                conn.in_flight.fetch_sub(1, Ordering::Relaxed);
            }
            Job::End(conn, why) => {
                conn.out.end(why);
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

    fn command(&mut self, conn: &Arc<Conn>, envelope: &CommandEnvelope) {
        let busy = Answered {
            reply: busy(),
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
                let keep = answered.reply != self::busy();
                Ok((answered, keep))
            })
            .unwrap_or(busy)
        };
        if answered.welcomed {
            self.conns.insert(conn.id, conn.clone());
            conn.greeted.store(true, Ordering::Relaxed);
            self.count();
        }
        let refused = answered.reply
            == Reply::CommandRejected(CommandRejected {
                reason: CommandRejection::UnsupportedVersion,
                folder_problem: None,
                bot_id: None,
            });
        conn.out.push(reply_frame(
            &self.store.clock,
            &envelope.command_id,
            answered.reply,
        ));
        if refused {
            conn.out
                .end(Ending::Closed(CloseReason::UnsupportedVersion));
        }
        self.step(Step::Told);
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
        for event in done.events {
            let frame = frame(ServiceFrame::Event(event));
            for conn in self.conns.values() {
                conn.out.push(frame.clone());
            }
        }
        for bot in done.wake {
            if let Some(served) = self.shared.served.get(&bot) {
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

/// How the store writes a [`Body::Answer`].
const ANSWER: &str = r#"{"Answer":"#;

/// The bot's oldest answer, and with none its oldest message: see [`Engine::deliver`].
///
/// [`Engine::deliver`]: crate::engine::Engine::deliver
fn next_delivery(store: &Store, bot: &BotId) -> rusqlite::Result<Option<Delivery>> {
    store
        .sql
        .query_row(
            "SELECT id, body FROM deliveries WHERE bot_id = ?1
             ORDER BY substr(body, 1, length(?2)) != ?2, id LIMIT 1",
            [&bot.0, ANSWER],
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

pub(crate) fn busy() -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason: CommandRejection::Busy,
        folder_problem: None,
        bot_id: None,
    })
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
