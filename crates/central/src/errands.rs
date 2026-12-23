//! The tasks that ask the computer, so that the core never waits for it. Each answer comes back to the core
//! as a job.

use crate::computer::{Asked, Away, BotAt, Cannot, Computer, Make};
use crate::core::{Job, Lane, Shared};
use crate::making::say;
use client_contract::ReadFolders;
use std::sync::Arc;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

/// What the core wants of the computer, sent once the commit that asks for it is on the disk.
#[derive(Debug, PartialEq)]
pub(crate) enum Errand {
    /// Asked until it answers, or its time is over.
    Make(Box<Make>),
    /// A client's read of folders, by the number the core knows it by.
    Folders(u64, ReadFolders),
    Keep(BotAt),
    TakeBack(BotAt),
    Stop(BotAt),
}

/// Runs the errands, and compares what each side has whenever the computer comes within reach, until the
/// service stops.
pub(crate) async fn run(
    shared: Arc<Shared>,
    computer: Arc<dyn Computer>,
    mut errands: mpsc::UnboundedReceiver<Errand>,
    mut stopped: watch::Receiver<bool>,
) {
    let mut near = computer.near();
    near.mark_changed();
    let mut is_there = true;
    // The core takes it to be out of reach until told otherwise.
    let mut told = false;
    // Those that a client waits for. Each ends in its time.
    let mut asking = JoinSet::new();
    // Those of one meeting. The next one starts them over, by what each side has then.
    let mut settling = JoinSet::new();
    loop {
        tokio::select! {
            errand = errands.recv() => {
                let (shared, computer) = (shared.clone(), computer.clone());
                match errand {
                    None => break,
                    Some(Errand::Make(make)) => drop(asking.spawn(ask_make(shared, computer, *make))),
                    Some(Errand::Folders(number, read)) => {
                        asking.spawn(ask_folders(shared, computer, number, read));
                    }
                    Some(errand) => drop(settling.spawn(settle(shared, computer, errand))),
                }
            }
            changed = near.changed(), if is_there => {
                is_there = changed.is_ok();
                let near = is_there && *near.borrow_and_update();
                settling.abort_all();
                if near != told && shared.queue.push(Lane::House, Job::Near(near)).is_err() {
                    break;
                }
                told = near;
                if near {
                    settling.spawn(meet(shared.clone(), computer.clone()));
                }
            }
            Some(_) = asking.join_next() => {}
            Some(_) = settling.join_next() => {}
            _ = stopped.wait_for(|stop| *stop) => break,
        }
    }
    asking.shutdown().await;
    settling.shutdown().await;
}

/// The computer's answer, however often it takes to ask, or `None` once its time is over.
async fn within<'a, T>(
    shared: &Shared,
    computer: &'a dyn Computer,
    ask: impl Fn() -> Asked<'a, T>,
) -> Option<T> {
    let answer = async {
        let mut near = computer.near();
        loop {
            if near.wait_for(|near| *near).await.is_err() {
                // It is gone for good, and the time runs out.
                std::future::pending::<()>().await;
            }
            let answer = tokio::select! {
                answer = ask() => answer,
                // It went, or went and came back. An answer that was on its way is lost.
                _ = near.changed() => Err(Away),
            };
            if let Ok(answer) = answer {
                return answer;
            }
            sleep(shared.timing.retry).await;
        }
    };
    timeout(shared.timing.computer, answer).await.ok()
}

async fn ask_make(shared: Arc<Shared>, computer: Arc<dyn Computer>, make: Make) {
    let came = within(&shared, &*computer, || computer.make(make.clone())).await;
    // Refused only when the service is stopping. The next one asks again.
    let job = Job::Made(make.at.bot, came);
    shared.queue.push(Lane::House, job).ok();
}

async fn ask_folders(
    shared: Arc<Shared>,
    computer: Arc<dyn Computer>,
    number: u64,
    read: ReadFolders,
) {
    let came = within(&shared, &*computer, || computer.folders(read.clone())).await;
    shared
        .queue
        .push(Lane::House, Job::Folders(number, came))
        .ok();
}

/// Asks until the computer answers. Gives up when it goes out of reach: the next meeting says what is left
/// to ask.
async fn until_told<T>(
    shared: &Shared,
    near: &watch::Receiver<bool>,
    ask: impl Fn() -> Asked<'static, T>,
) -> Option<T> {
    let mut wait = shared.timing.retry;
    while *near.borrow() {
        let answer = timeout(shared.timing.computer, ask()).await;
        if let Ok(Ok(answer)) = answer {
            return Some(answer);
        }
        sleep(wait).await;
        wait = (wait * 2).min(shared.timing.retry * 64);
    }
    None
}

async fn meet(shared: Arc<Shared>, computer: Arc<dyn Computer>) {
    let near = computer.near();
    let asked = until_told(&shared, &near, || {
        let computer = computer.clone();
        Box::pin(async move { computer.list().await })
    });
    if let Some(standing) = asked.await {
        shared.queue.push(Lane::House, Job::Met(standing)).ok();
    }
}

async fn settle(shared: Arc<Shared>, computer: Arc<dyn Computer>, errand: Errand) {
    type Ask = fn(&dyn Computer, BotAt) -> Asked<'_, Result<(), Cannot>>;
    let (bot, ask, refused): (_, Ask, _) = match &errand {
        Errand::Keep(bot) => (bot, |c, bot| c.keep(bot), "the computer does not keep it"),
        Errand::TakeBack(bot) => (
            bot,
            |c, bot| c.take_back(bot),
            "the computer does not take back what it made for it",
        ),
        Errand::Stop(bot) => (bot, |c, bot| c.stop(bot), "the computer does not stop it"),
        Errand::Make(_) | Errand::Folders(..) => return,
    };
    let near = computer.near();
    let asked = until_told(&shared, &near, || {
        let (computer, bot) = (computer.clone(), bot.clone());
        Box::pin(async move { ask(&*computer, bot).await })
    });
    let Some(answer) = asked.await else {
        return;
    };
    if answer.is_err() {
        say(&bot.bot, refused);
    }
    if matches!(errand, Errand::TakeBack(_)) {
        // Also when it will not: the service then has nothing of the bot, and nobody deletes what is kept.
        let job = Job::TakenBack(bot.bot.clone());
        shared.queue.push(Lane::House, job).ok();
    }
}
