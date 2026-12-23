//! The tasks that ask the computer, so that the core never waits for it. Each answer comes back to the core
//! as a job.

use crate::computer::{Asked, Away, BotAt, Cannot, Computer, Make};
use crate::core::{Job, Lane, Shared};
use crate::making::say;
use client_contract::{BotId, ReadFolders};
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
    /// The bot is in the space, so it is for good.
    Keep(BotAt),
    /// The bot is in the space, and the computer has it on the way out.
    BringBack(BotAt),
    /// There is no such bot in the space, and the computer holds what it did for one, if anything.
    TakeBack(BotAt),
    /// The computer keeps a bot that the space does not have.
    Stop {
        at: BotAt,
        /// It is on the way to other places, which is closed first: until then it is not stopped.
        changing: bool,
    },
    /// Something the owner's terminal is told of a bot.
    Say(BotId, &'static str),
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
                    Some(Errand::Say(bot, what)) => say(&bot, what),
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
    // Those the computer had before it was asked. It may answer before it has one that is made meanwhile.
    let known = shared.all_served();
    let asked = until_told(&shared, &near, || {
        let computer = computer.clone();
        Box::pin(async move { computer.list().await })
    });
    if let Some(standing) = asked.await {
        let job = Job::Met(standing, known);
        shared.queue.push(Lane::House, job).ok();
    }
}

async fn settle(shared: Arc<Shared>, computer: Arc<dyn Computer>, errand: Errand) {
    let Some(what) = settled(&shared, &computer, &errand).await else {
        return;
    };
    let (Errand::Keep(at) | Errand::BringBack(at) | Errand::TakeBack(at) | Errand::Stop { at, .. }) =
        &errand
    else {
        return;
    };
    if let Some(what) = what {
        say(&at.bot, what);
    }
    if matches!(errand, Errand::TakeBack(_)) {
        // Also when it will not: the service then has nothing of the bot, and nobody deletes what is kept.
        let job = Job::TakenBack(at.bot.clone());
        shared.queue.push(Lane::House, job).ok();
    }
}

/// Asks what the errand asks, and gives what the owner's terminal is to hear of the answer, which is
/// mostly nothing. `None` when the computer went out of reach first.
async fn settled(
    shared: &Shared,
    computer: &Arc<dyn Computer>,
    errand: &Errand,
) -> Option<Option<&'static str>> {
    type Ask = fn(&dyn Computer, BotAt) -> Asked<'_, Result<(), Cannot>>;
    let near = computer.near();
    let does = async |at: &BotAt, ask: Ask| {
        let asked = until_told(shared, &near, || {
            let (computer, at) = (computer.clone(), at.clone());
            Box::pin(async move { ask(&*computer, at).await })
        });
        asked.await.map(|answer| answer.is_ok())
    };
    let refused = |done: bool, what| (!done).then_some(what);
    Some(match errand {
        Errand::Keep(at) => refused(
            does(at, |c, at| c.keep(at)).await?,
            "the computer refuses to keep it, so it may not work",
        ),
        Errand::BringBack(at) => refused(
            does(at, |c, at| c.take_back(at)).await?,
            "the computer was taking it out and refuses to bring it back, so it cannot work",
        ),
        Errand::TakeBack(at) => refused(
            does(at, |c, at| c.take_back(at)).await?,
            "the computer refuses to take back what it made for it",
        ),
        Errand::Stop { at, changing } => {
            let closed = !changing || does(at, |c, at| c.keep(at)).await?;
            Some(if closed && does(at, |c, at| c.stop(at)).await? {
                "the computer has it and the space does not, as after an old copy of the store came \
                 back. It is stopped, and nothing of it is deleted"
            } else {
                "the computer has it and the space does not, as after an old copy of the store came \
                 back. The computer refuses to stop it, so it may still work"
            })
        }
        Errand::Make(_) | Errand::Folders(..) | Errand::Say(..) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::{Made, NotMade, OutOfReach, Standing};
    use client_contract::{Ability, FolderProblem, FoldersRead};
    use std::future::ready;

    /// A computer that says yes to these questions, and no to the others.
    struct Says(&'static [&'static str]);

    impl Says {
        fn to(&self, question: &str) -> Asked<'_, Result<(), Cannot>> {
            let yes = self.0.contains(&question);
            Box::pin(ready(Ok(if yes { Ok(()) } else { Err(Cannot) })))
        }
    }

    impl Computer for Says {
        fn abilities(&self) -> Vec<Ability> {
            vec![]
        }
        fn near(&self) -> watch::Receiver<bool> {
            watch::Sender::new(true).subscribe()
        }
        fn list(&self) -> Asked<'_, Vec<Standing>> {
            Box::pin(ready(Err(Away)))
        }
        fn folders(&self, _: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>> {
            Box::pin(ready(Err(Away)))
        }
        fn make(&self, _: Make) -> Asked<'_, Result<Made, NotMade>> {
            Box::pin(ready(Err(Away)))
        }
        fn keep(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
            self.to("keep")
        }
        fn take_back(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
            self.to("take back")
        }
        fn stop(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
            self.to("stop")
        }
    }

    #[tokio::test]
    async fn the_terminal_is_told_what_the_computer_did_and_not_what_was_asked() {
        let shared = crate::courier::tests::shared();
        let at = BotAt {
            bot: BotId("b".into()),
            generation: 1,
        };
        let stop = |changing| {
            let at = at.clone();
            Errand::Stop { at, changing }
        };
        let (keep, back) = (Errand::Keep(at.clone()), Errand::BringBack(at.clone()));
        let undo = Errand::TakeBack(at.clone());
        for (errand, yes, told) in [
            (&keep, &["keep"][..], None),
            (&keep, &[], Some("refuses to keep it")),
            (&back, &["take back"], None),
            (&back, &[], Some("refuses to bring it back")),
            (&undo, &["take back"], None),
            (&undo, &[], Some("refuses to take back")),
            (&stop(false), &["stop"], Some("It is stopped")),
            (&stop(false), &["keep"], Some("refuses to stop it")),
            (&stop(true), &["keep", "stop"], Some("It is stopped")),
            (&stop(true), &["stop"], Some("refuses to stop it")),
            (&stop(true), &["keep"], Some("refuses to stop it")),
        ] {
            let computer: Arc<dyn Computer> = Arc::new(Says(yes));
            let said = settled(&shared, &computer, errand).await;
            let said = said.expect("it was within reach");
            assert_eq!(said.is_some(), told.is_some(), "{errand:?} {yes:?}");
            let (said, told) = (said.unwrap_or_default(), told.unwrap_or_default());
            assert!(said.contains(told), "{errand:?} {yes:?}: {said}");
        }
        let away: Arc<dyn Computer> = Arc::new(OutOfReach);
        assert_eq!(settled(&shared, &away, &keep).await, None);
    }
}
