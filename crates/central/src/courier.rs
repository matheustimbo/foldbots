//! Hands the owner's messages and answers to the engine, and the engine's reports to the core.

use crate::core::{Job, Lane, Shared};
use crate::engine::{Denial, Engine, Key, Refused, Report, Written};
use crate::limits::Bucket;
use client_contract::bounds::ID_MAX;
use client_contract::{BotId, ChannelId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{Semaphore, oneshot};

/// Where an engine reports what its bots do. Clones share one service.
#[derive(Clone)]
pub struct Reports {
    shared: Arc<Shared>,
    bots: Arc<HashMap<BotId, Gate>>,
}

/// What one bot may have in flight. A bot past it waits, and no other does. It keeps no order: of
/// several reports in flight, the rate may hold back one that came first.
struct Gate {
    room: Arc<Semaphore>,
    /// Not tokio's lock: that one is handed to whoever waited longest, and a caller that left its
    /// future unpolled would keep it from every other for good.
    rate: Mutex<Bucket>,
}

impl Reports {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        let bots = shared
            .served
            .keys()
            .map(|bot| {
                let gate = Gate {
                    room: Arc::new(Semaphore::new(shared.limits.reports_in_flight)),
                    rate: Mutex::new(Bucket::new(shared.limits.reports_per_second)),
                };
                (bot.clone(), gate)
            })
            .collect();
        Self {
            shared,
            bots: Arc::new(bots),
        }
    }

    /// Reports what a bot did. `Ok` means the service recorded it, for good.
    ///
    /// Waits while the bot is past its rate or its reports in flight. **An engine sends a bot's reports
    /// one at a time, each after the one before it was answered**: of several at once, any may come
    /// first. A report sent again, because its answer was lost, changes nothing the second time.
    ///
    /// **Carry each report to its end, or drop it.** One that is dropped was recorded, will be, or never
    /// is: send it again, or ask with [`message`](Self::message). One that is set aside, neither polled
    /// nor dropped, may hold its place among the 16 in flight (`reports_in_flight`), and once 16 do, the
    /// bot's next call waits for one of them.
    pub async fn report(&self, bot: &BotId, report: Report) -> Result<(), Refused> {
        let gate = self.bots.get(bot).ok_or(Refused::Unknown)?;
        let place = gate
            .room
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Refused::Unavailable)?;
        // Only now, with a place: a report dropped while it waited for one costs nothing of the rate.
        let rate = gate.rate.lock();
        let wait = rate.unwrap_or_else(PoisonError::into_inner).take(1.0);
        tokio::time::sleep(wait).await;
        let report = self.within_size(report)?;
        let (answer, answered) = oneshot::channel();
        let job = Job::Report(bot.clone(), Box::new(report), place, answer);
        self.shared
            .queue
            .push(Lane::Bot(bot.clone()), job)
            .map_err(|_| Refused::Unavailable)?;
        answered.await.unwrap_or(Err(Refused::Unavailable))
    }

    /// The bots the engine hears of, each with every channel it is in. They are the same for as long as
    /// the service runs. A bot that is not here gets no delivery, and nothing it reports is taken.
    ///
    /// Nothing tells the engine of a bot that left the configuration, here or in
    /// [`Setup`](crate::Setup). What the engine still runs for one is for it to find and to stop, and a
    /// request that one left open stays open.
    pub fn bots(&self) -> impl Iterator<Item = (&BotId, &[ChannelId])> {
        let served = self.shared.served.iter();
        served.map(|(bot, served)| (bot, &served.channels[..]))
    }

    /// Where the message a bot writes under `key` stands. It changes nothing and does not count in
    /// the bot's rate, so an engine that starts can ask it of every message it finds, and send only
    /// what is missing. It counts among the bot's reports in flight, and waits behind those already
    /// queued, also ones the engine stopped waiting for. A report that the rate still holds back may
    /// come after it. So an engine that asks while a report of the same bot has no answer races with
    /// itself: it first carries that report to its end, or drops it.
    ///
    /// [`Refused::Unknown`] when the engine hears nothing of the bot, [`Refused::Unavailable`] when
    /// the service cannot say now.
    pub async fn message(&self, bot: &BotId, key: &Key) -> Result<Written, Refused> {
        let gate = self.bots.get(bot).ok_or(Refused::Unknown)?;
        let room = gate.room.clone().acquire_owned().await;
        let place = room.map_err(|_| Refused::Unavailable)?;
        let (answer, answered) = oneshot::channel();
        let job = Job::Written(bot.clone(), key.clone(), place, answer);
        let queued = self.shared.queue.push(Lane::Bot(bot.clone()), job);
        queued.map_err(|_| Refused::Unavailable)?;
        answered.await.map_err(|_| Refused::Unavailable)
    }

    /// The bot's requests that are open: neither the owner nor the engine ended them. An engine that
    /// starts, or lost sight of a bot, compares them with what the bot still waits for, and reports the
    /// others as [`Report::RequestEnded`]: nothing else closes them. The same holds for this as for
    /// [`message`](Self::message): it changes nothing, and races with a report that has no answer yet.
    pub async fn open_requests(&self, bot: &BotId) -> Result<Vec<Key>, Refused> {
        let gate = self.bots.get(bot).ok_or(Refused::Unknown)?;
        let room = gate.room.clone().acquire_owned().await;
        let place = room.map_err(|_| Refused::Unavailable)?;
        let (answer, answered) = oneshot::channel();
        let job = Job::OpenRequests(bot.clone(), place, answer);
        let queued = self.shared.queue.push(Lane::Bot(bot.clone()), job);
        queued.map_err(|_| Refused::Unavailable)?;
        answered.await.map_err(|_| Refused::Unavailable)
    }

    /// Refuses a report past its bounds, or drops its text, before it is queued: so what waits for
    /// the core is bounded, and so is what one report costs it.
    fn within_size(&self, report: Report) -> Result<Report, Refused> {
        match report {
            Report::Asked(asked) if !crate::admit::within_size(&asked) => {
                Err(Refused::Denied(Denial::PastABound))
            }
            // No channel has such an id.
            Report::Wrote { channel, .. } if channel.0.len() > ID_MAX => Err(Refused::Unknown),
            Report::Wrote {
                channel,
                message,
                offset,
                text,
            } if text.bytes().len() > self.shared.limits.piece_bytes => Ok(Report::Wrote {
                channel,
                message,
                offset,
                // Not Unicode, which the core refuses as it would the whole: the message fails.
                text: vec![0xff].into(),
            }),
            report => Ok(report),
        }
    }
}

/// Hands one bot's deliveries over, one at a time and in the order [`Engine::deliver`] says, for as
/// long as the service runs.
pub(crate) async fn carry<E: Engine>(shared: Arc<Shared>, engine: Arc<E>, bot: BotId) {
    let Some(served) = shared.served.get(&bot) else {
        return;
    };
    let mut wait = shared.timing.retry;
    loop {
        let (answer, next) = oneshot::channel();
        if shared
            .queue
            .push(
                Lane::Bot(bot.clone()),
                Job::NextDelivery(bot.clone(), answer),
            )
            .is_err()
        {
            return;
        }
        match next.await {
            Ok(Some(delivery)) => {
                let id = delivery.id;
                let handed = engine.deliver(delivery);
                let handed = tokio::time::timeout(shared.timing.delivery, handed).await;
                if matches!(handed, Ok(Ok(()))) && forget(&shared, &bot, id).await {
                    wait = shared.timing.retry;
                    continue;
                }
            }
            Ok(None) => {
                served.waiting.notified().await;
                continue;
            }
            // The store could not be read. There may be a delivery, and no one will say so.
            Err(_) => {}
        }
        // What comes meanwhile does not wait for what failed before: an answer goes before a message.
        tokio::select! {
            () = tokio::time::sleep(wait) => {
                wait = (wait * 2)
                    .min(shared.timing.retry * 64)
                    .max(Duration::from_millis(1));
            }
            () = served.waiting.notified() => wait = shared.timing.retry,
        }
    }
}

async fn forget(shared: &Shared, bot: &BotId, id: u64) -> bool {
    let (answer, forgotten) = oneshot::channel();
    let job = Job::Delivered(id, answer);
    shared.queue.push(Lane::Bot(bot.clone()), job).is_ok() && forgotten.await.unwrap_or(false)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::Served;
    use crate::engine::{Body, Delivery, EngineError, Key};
    use crate::limits::{Limits, Timing};
    use crate::outbox::Total;
    use crate::queue::Queue;
    use client_contract::MessageId;
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::{Notify, mpsc};

    fn bot() -> BotId {
        BotId("b".into())
    }

    /// A service whose core is the test: it takes the jobs itself.
    pub(crate) fn shared() -> Arc<Shared> {
        let timing = Timing {
            retry: Duration::from_millis(1),
            ..Timing::default()
        };
        Arc::new(Shared {
            queue: Queue::new(),
            limits: Limits::default(),
            timing,
            waiting: Total::new(1, &Timing::default()),
            welcomed: AtomicUsize::new(0),
            address: None,
            roll: Arc::default(),
            served: BTreeMap::from([(
                bot(),
                Served {
                    channels: vec![],
                    waiting: Notify::new(),
                },
            )]),
        })
    }

    async fn job(shared: &Shared) -> Job {
        for _ in 0..5_000 {
            if shared.queue.size().1 > 0 {
                return shared.queue.pop().expect("a job");
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("no job came");
    }

    #[tokio::test]
    async fn a_piece_past_its_bound_is_not_queued_whole() {
        let shared = shared();
        let reports = Reports::new(shared.clone());
        let most = shared.limits.piece_bytes;
        for (size, queued) in [(most, most), (most + 1, 1), (64 << 20, 1)] {
            let report = Report::Wrote {
                channel: ChannelId("c".into()),
                message: Key::parse("m").expect("a key"),
                offset: 0,
                text: vec![b'x'; size].into(),
            };
            let reports = reports.clone();
            let asked = tokio::spawn(async move { reports.report(&bot(), report).await });
            let Job::Report(_, report, _place, answer) = job(&shared).await else {
                panic!("not a report");
            };
            let Report::Wrote { text, .. } = *report else {
                panic!("not a piece");
            };
            assert_eq!(text.bytes().len(), queued);
            assert_eq!(text.text().is_some(), size <= most);
            answer.send(Ok(())).ok();
            assert_eq!(asked.await.expect("joined"), Ok(()));
        }
    }

    struct Takes(mpsc::UnboundedSender<u64>);

    impl Engine for Takes {
        async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
            self.0.send(delivery.id).map_err(|_| EngineError)
        }
    }

    #[tokio::test]
    async fn a_delivery_the_store_could_not_give_is_asked_for_again() {
        let shared = shared();
        let (sent, mut taken) = mpsc::unbounded_channel();
        let carrying = tokio::spawn(carry(shared.clone(), Arc::new(Takes(sent)), bot()));
        for _ in 0..3 {
            // The store fails, and nothing wakes the courier.
            assert!(matches!(job(&shared).await, Job::NextDelivery(..)));
        }
        let Job::NextDelivery(_, answer) = job(&shared).await else {
            panic!("not a delivery");
        };
        let delivery = Delivery {
            id: 7,
            bot: bot(),
            body: Body::Message {
                channel: ChannelId("c".into()),
                message: MessageId("m".into()),
                text: "hi".into(),
            },
        };
        answer.send(Some(delivery)).ok();
        assert_eq!(taken.recv().await, Some(7));
        assert!(matches!(job(&shared).await, Job::Delivered(7, _)));
        carrying.abort();
    }
}
