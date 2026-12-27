//! The tasks that ask the computer, so that the core never waits for it. Each answer comes back to the core
//! as a job.

use crate::computer::{Asked, Away, BotAt, Cannot, Computer, Make, NotChanged, State};
use crate::core::{Job, Lane, Shared};
use crate::making::say;
use client_contract::{BotId, FolderPath, Publishes, ReadFolders};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until, timeout, timeout_at};

/// What the core wants of the computer, sent once the commit that asks for it is on the disk.
#[derive(Debug, PartialEq)]
pub(crate) enum Errand {
    /// Asked until what came of it is written: an answer, or that its time is over.
    Make(Box<Make>),
    /// A client's read of folders, by the number the core knows it by.
    Folders(u64, ReadFolders),
    /// The bot is in the space, so it is for good.
    Keep(BotAt),
    /// The bot is in the space, and the computer has it on the way out.
    BringBack(BotAt),
    /// There is no such bot in the space, and the computer holds what it did for one, if anything.
    TakeBack(BotAt),
    /// The computer keeps a bot that the space does not have, or not there.
    Stop {
        at: BotAt,
        /// It is on the way to other places, which is closed first: until then it is not stopped.
        changing: bool,
        /// The space has it in another folder.
        elsewhere: bool,
    },
    /// The owner edits or removes a bot, and hears of it once the computer did its part. Asked until what
    /// came of it is written, as [`Make`](Self::Make).
    Change(BotAt, Change),
    /// The computer is to have a bot of the space, or one that was removed from it, as the space does.
    Step(BotAt, Step),
    /// Something the owner's terminal is told of a bot.
    Say(BotId, &'static str),
}

/// What an edit or a removal takes of the computer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    /// The bot publishes this by itself. The computer holds the change until it is told to keep it.
    Publishes(Publishes),
    /// The bot goes to another folder, in the generation this names, and the computer holds that too.
    Goes(Box<Make>),
    /// The bot is stopped, and can come back.
    Stops,
}

/// How the computer is to have a bot. Each ends the same from every state the computer may have it in, so it
/// can be asked again, and the last one asked for holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    /// Stopped: it is paused.
    Rest,
    /// Running, with what was changed.
    Wake,
    /// As before the change of this number, which came to nothing.
    Undo { change: i64, paused: bool },
    /// Gone for good: it was removed.
    Forget,
}

impl Errand {
    /// The bot it is about, when it asks the computer for something of one.
    fn bot(&self) -> Option<&BotId> {
        match self {
            Self::Make(make) => Some(&make.at.bot),
            Self::Keep(at)
            | Self::BringBack(at)
            | Self::TakeBack(at)
            | Self::Stop { at, .. }
            | Self::Change(at, _)
            | Self::Step(at, _) => Some(&at.bot),
            Self::Folders(..) | Self::Say(..) => None,
        }
    }
}

/// What the computer is asked about one bot now. There is one such errand at a time: a newer one says what the
/// space wants since, so it ends the one before it.
struct About {
    asks: JoinHandle<()>,
    /// It goes on when the computer goes out of reach, because a client waits for its answer.
    lasts: bool,
    /// Held by whoever asks. An errand that was ended lets go of it once it asks nothing any more.
    turn: Arc<Mutex<()>>,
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
    // Those of the folders a client waits for. Each ends in its time.
    let mut asking = JoinSet::new();
    let mut about = HashMap::<BotId, About>::new();
    let mut meeting = JoinSet::new();
    loop {
        tokio::select! {
            errand = errands.recv() => {
                let (shared, computer) = (shared.clone(), computer.clone());
                match errand {
                    None => break,
                    Some(Errand::Folders(number, read)) => {
                        asking.spawn(ask_folders(shared, computer, number, read));
                    }
                    Some(Errand::Say(bot, what)) => say(&bot, what),
                    Some(errand) => {
                        let Some(bot) = errand.bot().cloned() else {
                            continue;
                        };
                        about.retain(|_, one| {
                            !one.asks.is_finished() || Arc::strong_count(&one.turn) > 1
                        });
                        let turn = about.remove(&bot).map(|before| {
                            before.asks.abort();
                            before.turn
                        });
                        let turn = turn.unwrap_or_default();
                        let lasts = matches!(errand, Errand::Make(_) | Errand::Change(..));
                        let own = turn.clone();
                        let asks = tokio::spawn(async move {
                            let _turn = own.lock().await;
                            match errand {
                                Errand::Make(make) => ask_make(shared, computer, *make).await,
                                Errand::Change(at, change) => {
                                    ask_change(shared, computer, at, change).await;
                                }
                                errand => settle(shared, computer, errand).await,
                            }
                        });
                        about.insert(bot, About { asks, lasts, turn });
                    }
                }
            }
            changed = near.changed(), if is_there => {
                is_there = changed.is_ok();
                let near = is_there && *near.borrow_and_update();
                meeting.abort_all();
                // What was asked in one meeting ends with it: the next one starts over, by what each has then.
                about.values().filter(|one| !one.lasts).for_each(|one| one.asks.abort());
                if near != told && shared.queue.push(Lane::House, Job::Near(near)).is_err() {
                    break;
                }
                told = near;
                if near {
                    meeting.spawn(meet(shared.clone(), computer.clone()));
                }
            }
            Some(_) = asking.join_next() => {}
            Some(_) = meeting.join_next() => {}
            _ = stopped.wait_for(|stop| *stop) => break,
        }
    }
    asking.shutdown().await;
    meeting.shutdown().await;
    for one in about.into_values() {
        one.asks.abort();
        one.asks.await.ok();
    }
}

/// The computer's answer, however often it takes to ask, or `None` once it is `until`.
async fn within<'a, T>(
    shared: &Shared,
    computer: &'a dyn Computer,
    until: Instant,
    ask: impl Fn() -> Asked<'a, T>,
) -> Option<T> {
    if Instant::now() >= until {
        return None;
    }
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
    timeout_at(until, answer).await.ok()
}

/// Asks until the core wrote what came of it, so that nothing a client waits for is left with nobody at work
/// on it. While the store fails it asks again, each time after a longer wait, because the answer may be
/// another by then. Once the computer's time is over it says so, and the core ends what was asked for.
async fn until_written<'a, T>(
    shared: &Shared,
    computer: &'a dyn Computer,
    ask: impl Fn() -> Asked<'a, T>,
    job: impl Fn(Option<T>, oneshot::Sender<bool>) -> Job,
) {
    let until = Instant::now() + shared.timing.computer;
    let mut wait = shared.timing.retry;
    loop {
        let came = within(shared, computer, until, &ask).await;
        let (answer, written) = oneshot::channel();
        // Refused only when the service is stopping. The next one asks again.
        if shared.queue.push(Lane::House, job(came, answer)).is_err()
            || written.await.unwrap_or(false)
        {
            return;
        }
        let now = Instant::now();
        let again = now + wait;
        sleep_until(if now < until { again.min(until) } else { again }).await;
        wait = (wait * 2)
            .min(shared.timing.retry * 64)
            .max(Duration::from_millis(1));
    }
}

async fn ask_make(shared: Arc<Shared>, computer: Arc<dyn Computer>, make: Make) {
    let ask = || computer.make(make.clone());
    let job = |came, answer| Job::Made(make.at.bot.clone(), came, answer);
    until_written(&shared, &*computer, ask, job).await;
}

async fn ask_change(shared: Arc<Shared>, computer: Arc<dyn Computer>, at: BotAt, change: Change) {
    let ask = || -> Asked<'_, _> { Box::pin(changed(&*computer, &at, &change)) };
    let job = |came, answer| Job::Changed(at.bot.clone(), came, answer);
    until_written(&shared, &*computer, ask, job).await;
}

/// What came of a change: the folder the bot is in, when it went to another.
pub(crate) type Changed = Result<Option<FolderPath>, NotChanged>;

/// Has the computer do its part of a change, from whichever state it has the bot in. Asked again, it goes on
/// where it stopped.
async fn changed(computer: &dyn Computer, at: &BotAt, change: &Change) -> Result<Changed, Away> {
    match change {
        Change::Goes(to) => {
            let ask = || computer.go_to(Make::clone(to));
            let answer = match ask().await? {
                // It is not kept yet, or it is stopped, or it is on its way to another folder still.
                Err(NotChanged::Cannot) => {
                    wake(computer, at).await?.ok();
                    ask().await?
                }
                answer => answer,
            };
            Ok(answer.map(|made| Some(made.folder)))
        }
        Change::Publishes(publishes) => {
            let ask = || computer.change(at.clone(), publishes.clone());
            match ask().await? {
                // It is not kept yet, or it is stopped.
                Err(NotChanged::Cannot) => {
                    wake(computer, at).await?.ok();
                    Ok(ask().await?.map(|()| None))
                }
                answer => Ok(answer.map(|()| None)),
            }
        }
        Change::Stops => {
            let stopped = rest(computer, at).await?.is_ok()
                // One that is not there runs nowhere.
                || matches!(state(computer, at).await?, None | Some(State::Undoing));
            Ok(if stopped {
                Ok(None)
            } else {
                Err(NotChanged::Cannot)
            })
        }
    }
}

type Done = Result<Result<(), Cannot>, Away>;

/// Stops the bot. What was to be kept is kept first: until then it cannot be stopped.
async fn rest(computer: &dyn Computer, at: &BotAt) -> Done {
    if computer.stop(at.clone()).await?.is_ok() {
        return Ok(Ok(()));
    }
    computer.keep(at.clone()).await?.ok();
    computer.stop(at.clone()).await
}

/// Has the bot run. It is brought back only once the computer refuses to keep it: one it was not told to keep
/// yet would go for good.
async fn wake(computer: &dyn Computer, at: &BotAt) -> Done {
    if computer.keep(at.clone()).await?.is_ok() {
        return Ok(Ok(()));
    }
    computer.take_back(at.clone()).await
}

/// Has the bot as it was before a change that came to nothing.
async fn undo(computer: &dyn Computer, at: &BotAt, paused: bool) -> Done {
    match state(computer, at).await? {
        None | Some(State::Undoing) => return Ok(Ok(())),
        // It was made just now, and taken back it would go for good.
        Some(State::Held) => computer.keep(at.clone()).await?.ok(),
        Some(_) => None,
    };
    // Also of one that is kept as it was: a change that was given up may still come to it before this does.
    let back = computer.take_back(at.clone()).await?;
    if paused {
        return rest(computer, at).await;
    }
    Ok(back)
}

/// Lets go of a bot that was removed, for good.
async fn let_go(computer: &dyn Computer, at: &BotAt) -> Done {
    if computer.forget(at.clone()).await?.is_ok() {
        return Ok(Ok(()));
    }
    rest(computer, at).await?.ok();
    computer.forget(at.clone()).await
}

async fn state(computer: &dyn Computer, at: &BotAt) -> Result<Option<State>, Away> {
    let bots = computer.list().await?;
    let own = bots.iter().find(|has| has.at.bot == at.bot);
    Ok(own.map(|has| has.state))
}

async fn ask_folders(
    shared: Arc<Shared>,
    computer: Arc<dyn Computer>,
    number: u64,
    read: ReadFolders,
) {
    let until = Instant::now() + shared.timing.computer;
    let came = within(&shared, &*computer, until, || {
        computer.folders(read.clone())
    })
    .await;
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
    let Some(bot) = errand.bot() else {
        return;
    };
    if let Some(what) = what {
        say(bot, what);
    }
    let job = match errand {
        // Also when it will not. What it has is then a bot the service has nothing of: the next meeting asks
        // again, by the state it is in, and nobody deletes one that was kept.
        Errand::TakeBack(_) => Job::TakenBack(bot.clone()),
        // The same: the next meeting asks for what the space has.
        Errand::Step(_, Step::Undo { change, .. }) => Job::Undone(change),
        Errand::Step(_, Step::Forget) if what.is_none() => Job::LetGo(bot.clone()),
        _ => return,
    };
    shared.queue.push(Lane::House, job).ok();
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
        Errand::Stop {
            at,
            changing,
            elsewhere,
        } => {
            let closed = !changing || does(at, |c, at| c.keep(at)).await?;
            let stopped = closed && does(at, |c, at| c.stop(at)).await?;
            Some(if *elsewhere && stopped {
                "the computer has it in another folder than the space, as after an old copy of the store or \
                 of the node service's records came back. It is stopped and cannot work, and nothing of it is \
                 deleted"
            } else if *elsewhere {
                "the computer has it in another folder than the space, as after an old copy of the store or \
                 of the node service's records came back. The computer refuses to stop it, so it may still work \
                 there"
            } else if stopped {
                "the computer has it and the space does not, as after an old copy of the store came \
                 back. It is stopped, and nothing of it is deleted"
            } else {
                "the computer has it and the space does not, as after an old copy of the store came \
                 back. The computer refuses to stop it, so it may still work"
            })
        }
        Errand::Step(at, step) => {
            let asked = until_told(shared, &near, || {
                let (computer, at, step) = (computer.clone(), at.clone(), *step);
                Box::pin(async move {
                    match step {
                        Step::Rest => rest(&*computer, &at).await,
                        Step::Wake => wake(&*computer, &at).await,
                        Step::Undo { paused, .. } => undo(&*computer, &at, paused).await,
                        Step::Forget => let_go(&*computer, &at).await,
                    }
                })
            });
            let what = match step {
                Step::Rest => "the computer refuses to stop it. It is paused, and gets no message",
                Step::Wake => "the computer refuses to start it again, so it cannot work",
                Step::Undo { .. } => "the computer refuses to undo a change that came to nothing",
                Step::Forget => "it was removed, and the computer refuses to let go of what it had",
            };
            refused(asked.await?.is_ok(), what)
        }
        Errand::Make(_) | Errand::Folders(..) | Errand::Change(..) | Errand::Say(..) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timing;
    use crate::computer::{Made, NotMade, OutOfReach, Standing};
    use client_contract::{Ability, FolderProblem, FoldersRead};
    use std::future::ready;

    /// A computer that says yes to these questions, and no to the others. It has no room for a bot.
    struct Says(&'static [&'static str], watch::Sender<bool>);

    impl Says {
        fn yes(to: &'static [&'static str]) -> Arc<dyn Computer> {
            Arc::new(Self(to, watch::Sender::new(true)))
        }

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
            self.1.subscribe()
        }
        fn list(&self) -> Asked<'_, Vec<Standing>> {
            Box::pin(ready(Err(Away)))
        }
        fn folders(&self, _: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>> {
            Box::pin(ready(Err(Away)))
        }
        fn make(&self, _: Make) -> Asked<'_, Result<Made, NotMade>> {
            Box::pin(ready(Ok(Err(NotMade::Full))))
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
        fn change(&self, _: BotAt, _: Publishes) -> Asked<'_, Result<(), NotChanged>> {
            Box::pin(ready(Ok(Err(NotChanged::Cannot))))
        }
        fn go_to(&self, _: Make) -> Asked<'_, Result<Made, NotChanged>> {
            Box::pin(ready(Ok(Err(NotChanged::Cannot))))
        }
        fn forget(&self, _: BotAt) -> Asked<'_, Result<(), Cannot>> {
            self.to("forget")
        }
    }

    /// Not even the end of a wish can be written, and still somebody is at work on it.
    #[tokio::test(start_paused = true)]
    async fn a_wish_is_never_left_alone_while_the_store_fails() {
        let mut shared = crate::courier::tests::shared();
        Arc::get_mut(&mut shared)
            .expect("nobody else has it")
            .timing = Timing::default();
        let make = Make {
            at: BotAt {
                bot: BotId("b".into()),
                generation: 1,
            },
            folder: serde_json::from_value(serde_json::json!({ "kind": "fresh", "name": "a" }))
                .expect("a folder"),
            publishes: client_contract::Publishes::AsksToSend,
        };
        let computer = Says::yes(&[]);
        let asking = tokio::spawn(ask_make(shared.clone(), computer, make));
        let began = Instant::now();
        let mut came = vec![];
        for written in [false, false, false, false, false, false, false, false, true] {
            while shared.queue.size().1 == 0 {
                sleep(Duration::from_millis(1)).await;
            }
            let Some(Job::Made(_, said, answer)) = shared.queue.pop() else {
                panic!("not what came of a bot");
            };
            came.push((began.elapsed().as_millis() / 100, said.is_some()));
            answer.send(written).expect("it waits for that");
        }
        asking.await.expect("it ends once that is written");
        // In tenths of a second, with whether the computer was asked.
        let asked = [0, 5, 15, 35, 75, 155].map(|at| (at, true));
        let over = [200, 520, 840].map(|at| (at, false));
        assert_eq!(came, [&asked[..], &over].concat());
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
            Errand::Stop {
                at,
                changing,
                elsewhere: false,
            }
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
            let computer = Says::yes(yes);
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
