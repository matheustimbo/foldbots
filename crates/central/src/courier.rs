//! Hands the owner's messages and answers to the engine, and the engine's reports to the core.

use crate::core::{Job, Lane, Shared};
use crate::engine::{Asked, Denial, Engine, Refused, Report};
use crate::limits::Bucket;
use client_contract::BotId;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore, oneshot};

/// Where an engine reports what its bots do. Clones share one service.
#[derive(Clone)]
pub struct Reports {
    shared: Arc<Shared>,
    bots: Arc<HashMap<BotId, Gate>>,
}

/// What one bot may have in flight. A bot past it waits, and no other does.
struct Gate {
    room: Semaphore,
    rate: Mutex<Bucket>,
}

impl Reports {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        let bots = shared
            .deliveries
            .keys()
            .map(|bot| {
                let gate = Gate {
                    room: Semaphore::new(shared.limits.reports_in_flight),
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
    /// Waits while the bot is past its rate or its reports in flight. An engine sends a bot's
    /// reports in order, each after the one before it was answered. A report sent again, because
    /// its answer was lost, changes nothing the second time.
    pub async fn report(&self, bot: &BotId, report: Report) -> Result<(), Refused> {
        let gate = self.bots.get(bot).ok_or(Refused::Unknown)?;
        let _room = gate
            .room
            .acquire()
            .await
            .map_err(|_| Refused::Unavailable)?;
        let wait = gate.rate.lock().await.take(1.0);
        tokio::time::sleep(wait).await;
        let report = self.within_size(report)?;
        let (answer, answered) = oneshot::channel();
        let job = Job::Report(bot.clone(), Box::new(report), answer);
        self.shared
            .queue
            .push(Lane::Bot(bot.clone()), job)
            .map_err(|_| Refused::Unavailable)?;
        answered.await.unwrap_or(Err(Refused::Unavailable))
    }

    /// Drops the text of a report past its bound before it is queued, so what waits for the core
    /// is bounded. The core then refuses it as it would the whole: an empty piece past the bound
    /// has no form, so the message fails here.
    fn within_size(&self, report: Report) -> Result<Report, Refused> {
        match report {
            Report::Asked(asked) if oversize(&asked) => Err(Refused::Denied(Denial::PastABound)),
            Report::Wrote {
                channel,
                message,
                offset,
                text,
            } if text.bytes().len() > self.shared.limits.piece_bytes => Ok(Report::Wrote {
                channel,
                message,
                offset,
                // Not Unicode, which the core refuses the same way: the message fails.
                text: vec![0xff].into(),
            }),
            report => Ok(report),
        }
    }
}

fn oversize(asked: &Asked) -> bool {
    crate::admit::weight(asked) > crate::admit::ASKED_BYTES_MAX
}

/// Hands one bot's deliveries over, one at a time and in order, for as long as the service runs.
pub(crate) async fn carry<E: Engine>(shared: Arc<Shared>, engine: Arc<E>, bot: BotId) {
    let Some(waiting) = shared.deliveries.get(&bot) else {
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
        let Some(delivery) = next.await.ok().flatten() else {
            waiting.notified().await;
            continue;
        };
        let id = delivery.id;
        let handed = tokio::time::timeout(shared.timing.delivery, engine.deliver(delivery)).await;
        if matches!(handed, Ok(Ok(()))) && forget(&shared, &bot, id).await {
            wait = shared.timing.retry;
            continue;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2)
            .min(shared.timing.retry * 64)
            .max(Duration::from_millis(1));
    }
}

async fn forget(shared: &Shared, bot: &BotId, id: u64) -> bool {
    let (answer, forgotten) = oneshot::channel();
    let job = Job::Delivered(id, answer);
    shared.queue.push(Lane::Bot(bot.clone()), job).is_ok() && forgotten.await.unwrap_or(false)
}
