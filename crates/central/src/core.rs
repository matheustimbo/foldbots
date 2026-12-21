//! The one thread that owns the store. Every command, report, and tick is a job it runs alone,
//! in one transaction, and only after the commit does an event or a reply leave.
//!
//! That order is the contract's rule for `position`. The events of a commit go to every
//! connection before the next job runs, and a reply goes out after the events its command caused.
//! So on one connection everything before a state read or a page is at or below its position, and
//! everything after is above.

use crate::commands::{self, Answered, Sender};
use crate::engine::{Body, Delivery, Refused, Report};
use crate::limits::{Limits, Timing};
use crate::outbox::{CloseReason, Outbox};
use crate::queue::Queue;
use crate::reports;
use crate::space::{Done, Facts, Tx, parse};
use crate::store::{Store, StoreError};
use client_contract::{
    BotActivity, BotId, CommandEnvelope, CommandId, CommandRejected, CommandRejection, Reply,
    ReplyEnvelope, ServiceFrame,
};
use rusqlite::OptionalExtension;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{Notify, oneshot};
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

/// One client's connection, as the core sees it.
pub(crate) struct Conn {
    pub id: u64,
    pub key_hash: [u8; 32],
    pub out: Outbox,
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
}

pub(crate) enum Job {
    Command(Arc<Conn>, Box<CommandEnvelope>),
    /// The connection ends once every command before this one is answered.
    End(Arc<Conn>, CloseReason),
    Report(BotId, Box<Report>, oneshot::Sender<Result<(), Refused>>),
    /// The bot's oldest delivery.
    NextDelivery(BotId, oneshot::Sender<Option<Delivery>>),
    /// The engine has this delivery for good.
    Delivered(u64, oneshot::Sender<bool>),
    Tick,
}

/// What the tasks around the core share with it.
pub(crate) struct Shared {
    pub queue: Queue<Lane, Job>,
    pub limits: Limits,
    pub timing: Timing,
    /// Bytes waiting for every connection.
    pub waiting: Arc<AtomicUsize>,
    /// Connections welcomed and not ended.
    pub welcomed: AtomicUsize,
    /// Told when a bot has a new delivery. The bots never change while the store is open.
    pub deliveries: HashMap<BotId, Notify>,
}

pub(crate) struct Core {
    pub store: Store,
    pub facts: Facts,
    pub shared: Arc<Shared>,
    /// The connections that were welcomed.
    conns: HashMap<u64, Arc<Conn>>,
    on_step: Option<OnStep>,
    last_here: i64,
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// How often the store notes that the owner is still here, for a crash.
const HERE_EVERY: i64 = 60_000;

impl Core {
    /// Takes the store over from the last process: what was being written then has no one
    /// writing it now, so it ends as failed, and a bot that was at work is paused until its
    /// engine says otherwise.
    pub fn start(
        store: Store,
        limits: Limits,
        timing: Timing,
        on_step: Option<OnStep>,
    ) -> Result<Self, StoreError> {
        let facts = store.facts()?;
        let bots: Vec<BotId> = store
            .sql
            .prepare("SELECT bot_id FROM bots ORDER BY ord")?
            .query_map([], |r| Ok(BotId(r.get(0)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let shared = Arc::new(Shared {
            queue: Queue::new(),
            limits,
            timing,
            waiting: Arc::new(AtomicUsize::new(0)),
            welcomed: AtomicUsize::new(0),
            deliveries: bots.iter().map(|b| (b.clone(), Notify::new())).collect(),
        });
        let mut core = Self {
            store,
            facts,
            shared,
            conns: HashMap::new(),
            on_step,
            last_here: 0,
        };
        core.run_tx(|tx, _| {
            reports::fail_silent(tx, None)?;
            for bot in &bots {
                let at_work = tx.bot(bot)?.is_some_and(|b| {
                    matches!(
                        b.activity,
                        BotActivity::Thinking | BotActivity::Working | BotActivity::Writing
                    )
                });
                if at_work {
                    reports::set_activity(tx, bot, &BotActivity::Paused)?;
                }
            }
            Ok(((), true))
        })?;
        Ok(core)
    }

    /// Serves jobs until the queue closes.
    pub fn run(mut self) {
        while let Some(job) = self.shared.queue.pop() {
            self.serve(job);
        }
        if !self.conns.is_empty() {
            self.note_here();
        }
    }

    fn serve(&mut self, job: Job) {
        match job {
            Job::Command(conn, envelope) => {
                self.command(&conn, &envelope);
                conn.in_flight.fetch_sub(1, Ordering::Relaxed);
            }
            Job::End(conn, why) => {
                conn.out.end(why);
                if self.conns.remove(&conn.id).is_some() && self.conns.is_empty() {
                    self.note_here();
                }
                self.count();
            }
            Job::Report(bot, report, answer) => {
                let taken =
                    self.run_tx(|tx, limits| Ok((reports::take(tx, limits, &bot, &report)?, true)));
                let taken = taken.unwrap_or(Err(Refused::Unavailable));
                self.step(Step::Told);
                // An engine that stopped waiting for the answer changes nothing.
                answer.send(taken).ok();
            }
            Job::NextDelivery(bot, answer) => {
                let next = next_delivery(&self.store, &bot).unwrap_or_else(|e| {
                    log(&e);
                    None
                });
                answer.send(next).ok();
            }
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
                key_hash: conn.key_hash,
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
            });
        conn.out.push(reply_frame(
            &self.store.clock,
            &envelope.command_id,
            answered.reply,
        ));
        if refused {
            conn.out.end(CloseReason::UnsupportedVersion);
        }
        self.keep_total();
        self.step(Step::Told);
    }

    fn count(&self) {
        let welcomed = &self.shared.welcomed;
        welcomed.store(self.conns.len(), Ordering::Relaxed);
    }

    fn tick(&mut self) {
        let now = self.store.clock.now().0;
        let silent = now.saturating_sub(millis(self.shared.timing.silence));
        let old = now.saturating_sub(millis(self.shared.timing.remember_commands));
        let here = !self.conns.is_empty() && now.saturating_sub(self.last_here) >= HERE_EVERY;
        let due = self.store.sql.query_row(
            "SELECT EXISTS (SELECT 1 FROM writings WHERE touched <= ?1)
                 OR EXISTS (SELECT 1 FROM commands WHERE at < ?2)",
            [silent, old],
            |r| r.get(0),
        );
        // Nothing to do costs no write.
        if !here && matches!(due, Ok(false)) {
            return;
        }
        let done = self.run_tx(|tx, _| {
            reports::fail_silent(tx, Some(silent))?;
            commands::forget(tx, old)?;
            if here {
                tx.here()?;
            }
            Ok(((), true))
        });
        if done.is_ok() && here {
            self.last_here = now;
        }
    }

    fn note_here(&mut self) {
        // A failure is logged. The next connection then counts from a little earlier.
        self.run_tx(|tx, _| Ok((tx.here()?, true))).ok();
    }

    /// Runs one unit of work. When `work` says to keep it, commits it and tells every client;
    /// otherwise, or on an error, nothing of it stays.
    fn run_tx<T>(
        &mut self,
        work: impl FnOnce(&mut Tx<'_>, &Limits) -> rusqlite::Result<(T, bool)>,
    ) -> rusqlite::Result<T> {
        let Self {
            store,
            facts,
            shared,
            on_step,
            ..
        } = self;
        let on_step = on_step.as_ref();
        let step = |s| {
            if let Some(on_step) = on_step {
                on_step(s);
            }
        };
        let ran = (|| {
            let mut tx = Tx::begin(store, facts)?;
            step(Step::Begun);
            let (out, keep) = work(&mut tx, &shared.limits)?;
            if !keep {
                return Ok((out, Done::default()));
            }
            step(Step::Applied);
            let done = tx.commit()?;
            step(Step::Committed);
            Ok((out, done))
        })();
        let (out, done) = ran.inspect_err(log)?;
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
        self.keep_total();
        for bot in done.wake {
            if let Some(waiting) = self.shared.deliveries.get(&bot) {
                waiting.notify_one();
            }
        }
    }

    /// Past the total bound, cuts the connection with the most waiting, until it holds. A client
    /// that reads what it is sent has little waiting, so it is not the one.
    fn keep_total(&self) {
        while self.shared.waiting.load(Ordering::Relaxed) > self.shared.limits.bytes_in_total {
            let most = self
                .conns
                .values()
                .map(|conn| (conn.out.queued(), conn))
                .filter(|(queued, _)| *queued > 0)
                .max_by_key(|(queued, _)| *queued);
            let Some((_, conn)) = most else {
                return;
            };
            conn.out.cut(CloseReason::SlowReader);
        }
    }

    fn step(&self, step: Step) {
        if let Some(on_step) = &self.on_step {
            on_step(step);
        }
    }
}

fn next_delivery(store: &Store, bot: &BotId) -> rusqlite::Result<Option<Delivery>> {
    store
        .sql
        .query_row(
            "SELECT id, body FROM deliveries WHERE bot_id = ?1 ORDER BY id LIMIT 1",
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

pub(crate) fn busy() -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason: CommandRejection::Busy,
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
