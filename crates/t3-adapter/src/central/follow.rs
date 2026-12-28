//! Follows one thread of a bot, of which it has one for each of its channels, for as long as the program runs:
//! what the bot writes, does and asks goes to its owner, and what the owner answers to a request goes back.
//!
//! **The wall.** The bot's confinement is that of its own instance. T3 Code lets any client with a
//! session of `orchestration:operate` write in the thread for another instance, which then has the
//! whole conversation and no confinement. Nothing here prevents that. What is done:
//!
//! | The turn | What this program does |
//! |---|---|
//! | waits | takes it back: that instance got nothing. This comes before any interrupt, which lets what waits begin |
//! | began | interrupts it, and only it. That instance may still have got nothing: what is told is what T3 Code says became of it |
//! | ended without having begun, and not by this program | nothing, and tells nothing: that instance got nothing of the conversation |
//! | ended before this program looked, as while it was off or reconnecting | nothing is left to stop but what it left in the background |
//!
//! Each other is told on the terminal, once, unless its thread was deleted before this program looked:
//! no turn of it can be read then, and only the deletion is told. A turn is judged by the instance it
//! names, so one that names none, or does not read, is not taken for the bot's. What it said is not
//! shown in the app. While what names no instance waits, as a notice of T3 Code's own, it is judged by
//! the instance the thread is on: T3 Code begins it there.
//!
//! **The mode.** A bot that the owner has ask first, in the file (`asksFirst`) or in the app, asks before it
//! acts, in T3 Code's `approval-required`. T3 Code begins turns in the mode the thread is in, some by itself,
//! so the thread is put in the owner's as soon as this program sees it in another, and not only before a
//! message of the owner. A turn found running in a mode in which that bot does not ask is ended and
//! told, as one on another instance is.
//!
//! It is ended with a stop of the thread, so that nothing begins behind it in that mode. Then the mode is set,
//! and what the owner wrote goes on: first the message of that turn, once more, when the bot's provider got
//! nothing of it, and then what waited. When the provider may have got it, it never goes again, and the app says
//! that the task was cut. T3 Code keeps the reason of the stop at the turn that it ended, so all of this is
//! read from there, and a start of this program goes on with it.
//!
//! **A pause.** While the owner has the bot paused nothing works in its thread: this program stops the thread
//! once when it hears of the pause, also when no turn is under way, since a command can run in the background,
//! and again as soon as anything begins there. T3 Code holds what the owner wrote and no turn began, until this
//! program lets it go on: see [`Link::go_on`]. What the bot asks meanwhile gets no card and no answer. A bot
//! that was removed is stopped so too, and then nothing follows it: see [`leave`].
//!
//! After a start of this program, a turn that ended before is told again unless the app has something
//! the bot said in a later one: nothing keeps what the terminal said.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use central::Reports;
use central::engine::{Answer, Key, Turn};
use client_contract::BotActivity;
use futures_util::FutureExt;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::desk::{self, At, Came, Desk, Waits};
use super::ids;
use super::link::{Held, Link, Place, Trouble, View};
use super::sight::{Sight, SubscribeSight};
use super::story::{Note, Stands, Story, Stranger};
use super::teller::Teller;
use super::turns::{self, Chain, Turns};
use crate::T3Error;
use crate::client::Connection;
use crate::client::Subscription;
use crate::ids::{RunId, ThreadId};
use crate::model::ThreadSummary;
use crate::requests::ResponseCapability;
use crate::turn::{FailureClass, RunStatus, TurnWatch};

/// How often the connector looks again at what no stream tells: whether the bot is registered, a
/// thread that may have come to be, and a report the service did not take.
const LOOK: Duration = Duration::from_secs(5);

/// The first wait after a trouble, twice as long each time, up to the last.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LAST_WAIT: Duration = Duration::from_secs(8);

/// The longest wait between two tries to put a thread back on the bot's instance.
const LAST_PUT_BACK: Duration = Duration::from_secs(60);

/// The most stream items taken together. A text that grew several times since the last look is
/// then told once.
const AT_ONCE: usize = 256;

/// What goes through what follows the thread, which knows its requests and its turns. Each `done` is told once
/// nothing is left to do with it. Dropped, it comes again.
#[derive(Debug)]
pub(super) enum Order {
    /// The owner's answer to a request, and what became of it.
    Answer {
        request: Key,
        answer: Answer,
        /// It went as a message.
        sent: bool,
        done: oneshot::Sender<Came>,
    },
    /// This turn is to end.
    Stop {
        turn: Turn,
        done: oneshot::Sender<()>,
    },
}

/// Whether this program sent a message for this turn and did not see its run end. T3 Code may never have got it.
fn is_sent(place: &Place, turn: &Turn) -> bool {
    let awaited = place.awaited();
    let mut ids = ids::of_turn(turn, &place.bot, place.generation).into_iter();
    ids.any(|id| awaited.contains(&id))
}

/// Tells of the turns that were in the thread that was deleted while this program did not follow it. What T3 Code
/// did not get yet is not among them: it goes to the next thread.
async fn cut_lost_turns(
    link: &Link,
    client: &Connection,
    place: &Place,
    turns: &mut Turns,
    deleted: &ThreadId,
) -> Result<(), Trouble> {
    let hears = &*link.hears;
    // Asked again at the next look.
    let open = hears.open_turns(&place.bot, &place.channel).await;
    for turn in open.unwrap_or_default() {
        if turns.is_settled(&turn) || place.is_sending(&turn) {
            continue;
        }
        let had = link.had(client, place, &turn).await?;
        if place.thread() != *deleted {
            // The next one was made meanwhile, and may be where T3 Code has it.
            return Ok(());
        }
        if had {
            turns.is_lost(hears, &place.bot, &place.turns, turn).await;
        } else {
            turns.is_unsent(turn);
        }
    }
    Ok(())
}

/// What comes of an order while there is no thread.
fn with_no_thread(place: &Place, order: Order) {
    match order {
        Order::Answer { answer, done, .. } => {
            done.send(Came::with_no_request(&answer)).ok();
        }
        // It may be made at this moment.
        Order::Stop { turn, .. } if place.is_sending(&turn) => {}
        Order::Stop { done, turn } => {
            place.turns().stop(&turn, &place.bot, place.generation);
            done.send(()).ok();
        }
    }
}

/// Stops all that a bot does that the owner removed, and tells nothing of it. Once more after a while: what T3
/// Code was about to begin can begin just after the first.
pub(super) async fn leave(link: Arc<Link>, place: Arc<Place>) {
    let mut wait = FIRST_WAIT;
    let mut left = 2;
    while left > 0 {
        match stop_all(&link, &place).await {
            Ok(()) => {
                left -= 1;
                wait = LOOK;
            }
            Err(trouble) => {
                link.after(&trouble).await;
                trouble.tell(&place.following, &place);
                wait = (wait * 2).min(LAST_PUT_BACK);
            }
        }
        tokio::time::sleep(wait).await;
    }
}

async fn stop_all(link: &Link, place: &Place) -> Result<(), Trouble> {
    let client = link.client().await?;
    link.find(&client, place).await?;
    let id = place.thread();
    match link.thread(&client, &id).await? {
        Held::Here(_) => link.hush(&client, place, &id).await,
        Held::Deleted | Held::Never => Ok(()),
    }
}

/// The thread of this place as it stands now, for one that nothing follows any more.
pub(super) async fn look(link: &Link, place: &Place) -> Result<Story, Trouble> {
    let client = link.client().await?;
    let id = place.thread();
    let thread_id = id.clone();
    let mut stream = client
        .subscribe(SubscribeSight { thread_id })
        .await
        .map_err(broken)?;
    let mut story = Story::new(place.selection.instance_id.clone());
    loop {
        let ended = Trouble::Unreachable("the thread's stream ended");
        let sight = stream.next().await.ok_or(ended)?.map_err(broken)?;
        if !sight.snapshot {
            continue;
        }
        let unreadable = || Trouble::Unreadable("the thread");
        story.sees(&sight);
        let turns = sight.turns.as_ref().ok_or_else(unreadable)?;
        story.asks(&id, place.generation, turns);
        let changes = TurnWatch::new(id).apply(turns).map_err(|_| unreadable())?;
        for change in changes {
            story.take(change);
        }
        story.read();
        return Ok(story);
    }
}

/// Follows the bot, and begins again after a panic: one bug must not silence a bot.
pub(super) async fn follow(
    link: Arc<Link>,
    place: Arc<Place>,
    reports: Reports,
    mut orders: mpsc::UnboundedReceiver<Order>,
) {
    loop {
        let following =
            AssertUnwindSafe(keep_on(&link, &place, &reports, &mut orders)).catch_unwind();
        if following.await.is_err() {
            place.say("this program made a mistake while it read the bot, and begins again");
        }
        tokio::time::sleep(LAST_WAIT).await;
    }
}

async fn keep_on(
    link: &Link,
    place: &Place,
    reports: &Reports,
    orders: &mut mpsc::UnboundedReceiver<Order>,
) {
    let mut teller = Teller::new(reports, place);
    let mut turns = Turns::default();
    let mut wait = FIRST_WAIT;
    loop {
        let begun = tokio::time::Instant::now();
        let Err(trouble) = read(link, place, reports, &mut teller, &mut turns, orders).await;
        // One that is not of the connection comes again: T3 Code is there, and this program does
        // not understand it.
        place.view.send_replace(match trouble {
            Trouble::Unreadable(_) | Trouble::Refused(_) => View::Blind,
            _ => View::NotYet,
        });
        link.after(&trouble).await;
        trouble.tell(&place.following, place);
        teller.activity(BotActivity::Paused).await;
        if begun.elapsed() > 2 * LAST_WAIT {
            wait = FIRST_WAIT;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LAST_WAIT);
    }
}

/// Reads the bot's thread until something stands in the way.
async fn read(
    link: &Link,
    place: &Place,
    reports: &Reports,
    teller: &mut Teller<'_>,
    turns: &mut Turns,
    orders: &mut mpsc::UnboundedReceiver<Order>,
) -> Result<std::convert::Infallible, Trouble> {
    let own = || place.selection.instance_id.clone();
    let client = link.client().await?;
    turns.connected();
    let mut registered = link.is_registered(&client, place).await?;
    let mut pauses = place.pauses();
    link.find(&client, place).await?;
    let id = loop {
        let id = place.thread();
        match link.thread(&client, &id).await? {
            Held::Here(_) => break id,
            Held::Deleted => {
                place.say_deleted(&id);
                cut_lost_turns(link, &client, place, turns, &id).await?;
            }
            Held::Never => {}
        }
        // What was open in one that was deleted ends here.
        teller.tell(&Story::over(own())).await;
        place.limited.store(false, Ordering::SeqCst);
        place.unsettled.send_replace(false);
        place.view.send_replace(View::Clear);
        said_registered(place, registered);
        let halted = place.halted.load(Ordering::SeqCst) || place.is_paused();
        let activity = if registered && !halted {
            BotActivity::Idle
        } else {
            BotActivity::Paused
        };
        teller.activity(activity).await;
        // The next look closes what the service does not take now.
        desk::close_all(place, reports).await.ok();
        tokio::select! {
            Some(order) = orders.recv() => with_no_thread(place, order),
            () = place.nudge.notified() => {}
            Ok(()) = pauses.changed() => {}
            () = tokio::time::sleep(LOOK) => {}
        }
        registered = link.is_registered(&client, place).await?;
    };
    turns.has_thread();
    let mut stream = client
        .subscribe(SubscribeSight {
            thread_id: id.clone(),
        })
        .await
        .map_err(broken)?;
    let mut thread = Thread {
        link,
        place,
        client: &client,
        reports,
        id: &id,
        watch: TurnWatch::new(id.clone()),
        about: None,
        story: Story::new(own()),
        desk: Desk::default(),
        full: None,
        ended: HashMap::new(),
        let_go: HashSet::new(),
        put_back_at: None,
        hushed: None,
        turns,
        asked: false,
    };
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    look.tick().await;
    loop {
        tokio::select! {
            item = stream.next() => thread.take(item, &mut stream, teller)?,
            _ = look.tick() => registered = link.is_registered(&client, place).await?,
            Some(order) = orders.recv() => thread.order(order).await?,
            Ok(()) = pauses.changed() => {}
        }
        thread.guard(registered, teller).await?;
        said_registered(place, registered);
        thread.pass_on(registered, teller).await?;
        // Once it was told, and with each look too: what is sent once more may have had its turn long ago, and
        // nothing comes for it.
        let story = &thread.story;
        place.awaited().retain(|sent| !story.has_ended(sent));
    }
}

fn said_registered(place: &Place, registered: bool) {
    if registered {
        place.following.well();
    } else {
        Trouble::NotRegistered.tell(&place.following, place);
    }
}

fn broken(error: T3Error) -> Trouble {
    Trouble::of("to follow the thread", &error)
}

struct Thread<'a> {
    link: &'a Link,
    place: &'a Place,
    client: &'a Connection,
    reports: &'a Reports,
    id: &'a ThreadId,
    /// The thread itself, as it last stood.
    about: Option<ThreadSummary>,
    watch: TurnWatch,
    story: Story,
    desk: Desk,
    /// The turn whose text found the space full, while it is not stopped.
    full: Option<RunId>,
    /// The turns this program had T3 Code end, by how each stood: whether T3 Code took that, and
    /// when.
    ended: HashMap<(RunId, Option<String>), (bool, Instant)>,
    /// The stopped turns behind which T3 Code let go on what it held.
    let_go: HashSet<RunId>,
    /// When the thread may be put back on the bot's instance again, and how long to wait then.
    put_back_at: Option<(Instant, Duration)>,
    /// The last stop of this thread for a pause of the bot.
    hushed: Option<Hushed>,
    /// What was told of the bot's turns.
    turns: &'a mut Turns,
    /// Whether the service was asked, on this connection, which turns it heard no end of.
    asked: bool,
}

/// What is still to be done after a turn was stopped for its mode.
enum Way {
    Settled,
    /// T3 Code did not say yet how the turn ended.
    Waits,
    /// The message of this turn goes once more.
    Again(RunId),
    /// What waits behind this turn goes on.
    LetGo(RunId),
}

struct Hushed {
    /// Which pause it was for.
    pause: Option<Instant>,
    /// What worked in the thread then.
    run: Option<RunId>,
    at: Instant,
}

impl<'a> Thread<'a> {
    /// Takes an item of the stream, and those that came with it.
    fn take(
        &mut self,
        item: Option<Result<Sight, T3Error>>,
        stream: &mut Subscription<Sight>,
        teller: &mut Teller<'_>,
    ) -> Result<(), Trouble> {
        let mut next = Some(item);
        for _ in 0..AT_ONCE {
            let Some(item) = next else { break };
            let ended = Trouble::Unreachable("the thread's stream ended");
            let sight = item.ok_or(ended)?.map_err(broken)?;
            self.story.sees(&sight);
            self.story.awaits(&self.place.awaited());
            if let Some(about) = sight.thread {
                self.about = Some(about);
            }
            if let Some(turns) = &sight.turns {
                for (request, run) in turns.asked_in() {
                    self.desk.asked_in(self.id, request, run);
                }
                for ended in turns.ended_requests() {
                    self.desk.ended(self.id, ended);
                }
                self.story.asks(self.id, self.place.generation, turns);
            }
            let unreadable = Trouble::Unreadable("the thread");
            let changes = match &sight.turns {
                Some(turns) => self.watch.apply(turns).map_err(|_| unreadable)?,
                // One record of an event, which the story knows of.
                None if !sight.snapshot => Vec::new(),
                None => return Err(unreadable),
            };
            for change in changes {
                for message in self.story.take(change) {
                    teller.keep(message);
                }
            }
            self.story.read();
            next = stream.next().now_or_never();
        }
        Ok(())
    }

    /// Sees that nothing works for this bot but the bot, and that it waits for nothing that cannot
    /// come.
    async fn guard(&mut self, registered: bool, teller: &Teller<'_>) -> Result<(), Trouble> {
        self.hush().await?;
        self.end_foreign_turns(teller).await?;
        self.end_stopped_turns().await?;
        self.end_unasked_turn().await?;
        self.end_vain_turns().await?;
        let blind = self.story.is_blind();
        if !blind && self.about.is_none() {
            // Nothing was read yet.
            return Ok(());
        }
        // Of a thread that cannot be read, or that takes nothing, nothing comes. It keeps the bot from no other
        // channel.
        let about = self.about.as_ref();
        let shut = about.is_some_and(|it| it.archived_at.is_some() || it.deleted_at.is_some());
        let way = if blind || shut {
            Way::Settled
        } else {
            self.way()
        };
        let unsettled = !matches!(way, Way::Settled);
        let limited = self.story.at_the_limit().is_some();
        self.place.limited.store(limited, Ordering::SeqCst);
        self.place.unsettled.send_replace(unsettled);
        let view = if blind { View::Blind } else { View::Clear };
        self.place.view.send_replace(view);
        if blind {
            self.place
                .following
                .once(self.place.line(&Trouble::Unseen.to_string()));
        }
        if registered && !self.story.is_at_work() {
            self.put_back().await?;
            self.settle(way).await?;
        }
        Ok(())
    }

    /// What is to be done next after a turn that was stopped for its mode.
    fn way(&mut self) -> Way {
        for run in self.story.unbegun() {
            if self.story.asked(&run).is_some() && !self.is_stopped(&run) {
                return Way::Again(run);
            }
            self.story.is_cut(&run);
        }
        let unasked = self.unasked().is_some();
        let Some(latest) = self.story.latest() else {
            return Way::Settled;
        };
        let stopped = self.story.was_stopped(&latest.id);
        if !latest.status.ended() {
            let waits = stopped || unasked;
            return if waits { Way::Waits } else { Way::Settled };
        }
        if !stopped {
            return Way::Settled;
        }
        let run = latest.id.clone();
        let let_go = self.let_go.contains(&run) || self.story.went_again(latest);
        if latest.status != RunStatus::Completed {
            self.story.is_cut(&run);
        }
        if self.story.is_held() && !let_go {
            Way::LetGo(run)
        } else {
            Way::Settled
        }
    }

    /// Whether this is of a turn that is to end.
    fn is_stopped(&self, run: &RunId) -> bool {
        let names = self.place.turns();
        let run = self.story.run(run);
        let turn = run.and_then(|run| names.of(&run.message_id));
        turn.is_some_and(|turn| names.is_stopped(turn))
    }

    /// Goes one step on that way, once the thread is as the owner has the bot.
    async fn settle(&mut self, way: Way) -> Result<(), Trouble> {
        let (link, client, place) = (self.link, self.client, self.place);
        let fits = |about: &ThreadSummary| {
            place.owns(Some(&about.model_selection.instance_id))
                && place.in_its_mode(about)
                && about.archived_at.is_none()
                && about.deleted_at.is_none()
        };
        if place.is_paused() || !self.about.as_ref().is_some_and(fits) {
            return Ok(());
        }
        let done = match &way {
            Way::Settled | Way::Waits => return Ok(()),
            Way::Again(run) => {
                let Some(message) = self.story.asked(run) else {
                    return Ok(());
                };
                link.send_again(client, place, self.id, message).await
            }
            Way::LetGo(run) => link.go_on_behind(client, place, self.id, run).await,
        };
        match (done, way) {
            (Ok(()), Way::LetGo(run)) => {
                self.let_go.insert(run);
            }
            (Ok(()), _) => {}
            // It is tried again at the next look.
            (Err(trouble @ (Trouble::Refused(_) | Trouble::AtTheLimit)), _) => {
                trouble.tell(&place.delivering, place);
            }
            (Err(trouble), _) => return Err(trouble),
        }
        Ok(())
    }

    /// Stops a turn for its mode, and has T3 Code hold what waits. `false` when T3 Code refuses. While the turn
    /// goes on it is stopped again at each look: T3 Code also takes a stop with which it did not reach the
    /// provider.
    async fn cut(&mut self, run: &RunId) -> Result<bool, Trouble> {
        let status = self.story.status(run);
        let stands = (run.clone(), status.map(|s| s.as_str().to_owned()));
        if let Some((taken, at)) = self.ended.get(&stands)
            && at.elapsed() < LOOK / 2
        {
            return Ok(*taken);
        }
        // What the owner writes from now on goes after what the stop leaves.
        self.place.unsettled.send_replace(true);
        let cut = self.link.cut(self.client, self.place, self.id).await?;
        self.ended.insert(stands, (cut, Instant::now()));
        Ok(cut)
    }

    /// While the bot is paused: stops its thread once for each pause, and whenever something works there.
    async fn hush(&mut self) -> Result<(), Trouble> {
        let (paused, pause) = self.place.stands_still();
        if !paused {
            return Ok(());
        }
        let run = self.story.works_on();
        if let Some(last) = self.hushed.as_ref().filter(|last| last.pause == pause) {
            let waits = last.run == run && last.at.elapsed() < LOOK / 2;
            if run.is_none() || waits {
                return Ok(());
            }
        }
        let at = Instant::now();
        match self.link.hush(self.client, self.place, self.id).await {
            // One of another instance was ended by this program too.
            Ok(()) => {
                if let Some(run) = &run {
                    let status = self.story.status(run);
                    let stands = (run.clone(), status.map(|s| s.as_str().to_owned()));
                    self.ended.insert(stands, (true, at));
                }
            }
            Err(trouble @ Trouble::Refused(_)) => trouble.tell(&self.place.delivering, self.place),
            Err(trouble) => return Err(trouble),
        }
        self.hushed = Some(Hushed { pause, run, at });
        Ok(())
    }

    /// The bot's turn under way that began in a mode in which it does not ask, when the owner has it ask first.
    /// T3 Code does not let the mode be changed while a turn runs, so the thread's is that of the turn.
    fn unasked(&self) -> Option<RunId> {
        let about = self.about.as_ref()?;
        if !self.place.asks_first() || self.place.in_its_mode(about) {
            return None;
        }
        let run = self.story.under_way();
        run.filter(|run| self.story.is_the_bots(run))
    }

    /// Stops that turn.
    async fn end_unasked_turn(&mut self) -> Result<(), Trouble> {
        let Some(run) = self.unasked() else {
            return Ok(());
        };
        if self.cut(&run).await? {
            let line = "a turn ran in its thread in a mode in which it acts without asking you, \
                        though your file has it ask first. This program stopped it. Before that the \
                        bot may have acted without asking, inside its confinement. In T3 Code, leave \
                        the mode of its thread as it is";
            self.place
                .tell_once(format!("unasked {}", run.as_str()), line);
        }
        Ok(())
    }

    /// Stops each turn of the bot that waits for an answer which cannot come.
    async fn end_vain_turns(&mut self) -> Result<(), Trouble> {
        for (request, run) in self.story.unread_requests() {
            if let Some(run) = run.filter(|run| self.story.is_open(run)) {
                if !self.end(&run).await? {
                    continue;
                }
                self.place.tell_once(
                    format!("request {request}"),
                    "it asked its owner something this program does not read, so its turn was \
                     stopped",
                );
            }
            self.story.settle(&request);
        }
        for (request, run) in self.story.unconfirmed() {
            let about = format!("request {}", request.as_str());
            if !self.end(&run).await? || self.place.was_told(&about) {
                continue;
            }
            let line = self.desk.unheard(self.id, &request);
            self.place.tell_once(about, line);
        }
        Ok(())
    }

    fn at(&self) -> At<'a> {
        At {
            link: self.link,
            client: self.client,
            place: self.place,
            thread: self.id,
            reports: self.reports,
        }
    }

    async fn order(&mut self, order: Order) -> Result<(), Trouble> {
        // The service gave up on one that is closed, and hands it over again. To a bot that is paused it hands
        // none.
        let paused = self.place.is_paused();
        match order {
            Order::Answer { done, .. } if done.is_closed() || paused => {}
            Order::Stop { done, .. } if done.is_closed() || paused => {}
            Order::Answer {
                request,
                answer,
                sent,
                done,
            } => {
                let at = self.at();
                match self
                    .desk
                    .answer(&at, &request, &answer, sent, &self.story)
                    .await?
                {
                    Came::Again => {}
                    came => drop(done.send(came)),
                }
            }
            Order::Stop { turn, done } => {
                if self.stop(&turn).await? {
                    done.send(()).ok();
                }
            }
        }
        Ok(())
    }

    /// Ends this turn, and whatever T3 Code begins to go on with it. `false` when that is to come again.
    async fn stop(&mut self, turn: &Turn) -> Result<bool, Trouble> {
        if self.about.is_none() || self.story.is_blind() {
            return Ok(false);
        }
        let place = self.place;
        place.turns().stop(turn, &place.bot, place.generation);
        let chains = self.story.chains(&self.place.turns());
        if chains.iter().any(|chain| chain.turn == *turn) {
            return self.end_stopped_turns().await;
        }
        if self.place.is_sending(turn) {
            return Ok(false);
        }
        if is_sent(self.place, turn) {
            // It may be on its way here, or the connection went before T3 Code got it. Then it does not come, and
            // the turn stays among those that are to end, should it come after all.
            let has = self.link.has(self.client, self.place, self.id, turn);
            return Ok(!has.await?);
        }
        self.place.turns().forget(turn);
        Ok(true)
    }

    /// Whether T3 Code may go on by itself with this turn, which is over: its restart cut it, or it met the usage
    /// limit. Not once this program kept it from that.
    fn may_go_on(&self, id: &RunId) -> bool {
        let story = &self.story;
        let Some(run) = story.run(id) else {
            return false;
        };
        let last = story.latest().is_some_and(|last| last.id == *id);
        let over = match run.status {
            RunStatus::Failed => last && story.limited_until(id).is_some(),
            // `latest` leaves out one that did not begin, and that the restart can have cut all the same.
            RunStatus::Cancelled => last || run.started_at.is_none(),
            _ => false,
        };
        over && !story.is_gone() && story.under_way().is_none() && !self.was_ended(id)
    }

    /// Keeps T3 Code from going on with it. `false` when that is to come again.
    async fn keep(&mut self, run: &RunId) -> Result<bool, Trouble> {
        let status = self.story.status(run);
        let stands = (run.clone(), status.map(|s| s.as_str().to_owned()));
        if let Some((false, at)) = self.ended.get(&stands)
            && at.elapsed() < LOOK / 2
        {
            return Ok(false);
        }
        let (link, client, place) = (self.link, self.client, self.place);
        let kept = match self.story.limited_until(run) {
            Some(until) => {
                let next = self.about.as_ref();
                let next = next.and_then(|about| about.goes_on_after_limit.as_ref());
                let planned = next == Some(run);
                let stays = link.stay_after_limit(client, place, self.id, run, until);
                // What T3 Code refuses here it does not plan by itself either.
                stays.await? || !planned
            }
            None => link.halt(client, place, self.id).await?,
        };
        self.ended.insert(stands, (kept, Instant::now()));
        Ok(kept)
    }

    /// The turns that are to end.
    fn stopped(&self) -> Vec<Chain> {
        let names = self.place.turns();
        if !names.has_stopped() {
            return Vec::new();
        }
        let mut chains = self.story.chains(&names);
        chains.retain(|chain| names.is_stopped(&chain.turn));
        chains
    }

    /// Ends what goes on of the turns that are to end. `false` when T3 Code refuses.
    async fn end_stopped_turns(&mut self) -> Result<bool, Trouble> {
        let mut all = true;
        for Chain { runs, .. } in self.stopped() {
            for run in &runs {
                if self.story.is_open(run) {
                    all &= self.end(run).await?;
                }
            }
            if let Some(last) = runs.last().filter(|run| self.may_go_on(run)) {
                all &= self.keep(last).await?;
            }
        }
        Ok(all)
    }

    /// Takes what the bot asks to its owner. What a turn on another instance asks never gets there,
    /// and ends with its turn.
    async fn attend(&mut self) -> Result<(), Trouble> {
        if self.about.is_none() || self.place.is_paused() {
            // Nothing was read yet, so it is not known what waits. Of a paused bot the service closed the
            // cards, and its turn is being stopped.
            return Ok(());
        }
        let under_way = self.story.under_way();
        let waits = self.watch.pending().iter().filter_map(|request| {
            let tool = self.watch.tool_of(request);
            let named = request.run_id().or(tool.and_then(|tool| tool.run_id()));
            // One that no turn waits for may be left from any turn before.
            let left = *request.response_capability() == ResponseCapability::Message;
            let run = named.or(under_way.as_ref().filter(|_| !left))?;
            let run = self.story.is_the_bots(run).then(|| run.clone())?;
            let named = named.is_some();
            Some(Waits {
                request,
                tool,
                run,
                named,
            })
        });
        let waits: Vec<_> = waits.collect();
        self.desk.attend(&self.at(), &waits, &self.story).await
    }

    /// Ends each turn on an instance that is not the bot's own, whatever began it, and tells of it
    /// once. One that waits is taken back, before anything else is done: as soon as the turn before
    /// it is stopped, it begins. One that ended while this program did not look is told all the same:
    /// the wall was open.
    ///
    /// What stands in the way of one does not keep the others from being ended: to leave the one that
    /// runs would be worse than to let one that waits begin, which is then stopped.
    async fn end_foreign_turns(&mut self, teller: &Teller<'_>) -> Result<(), Trouble> {
        let about = self.about.as_ref();
        let on = about.map(|about| about.model_selection.instance_id.clone());
        let mut all = Ok(());
        for stranger in self.story.strangers(on.as_ref()) {
            all = all.and(self.end_foreign_turn(stranger, teller).await);
        }
        all
    }

    async fn end_foreign_turn(
        &mut self,
        stranger: Stranger,
        teller: &Teller<'_>,
    ) -> Result<(), Trouble> {
        let over = stranger.stands == Stands::Over;
        let Some(run) = stranger.id else {
            if stranger.stands != Stands::Never {
                self.end_nameless(over).await?;
            }
            return Ok(());
        };
        let about = format!("turn {}", run.as_str());
        if over && self.place.was_told(&about) {
            return Ok(());
        }
        if over && self.is_old(stranger.ended_at.as_deref(), teller).await {
            self.place.count_as_told(about);
            return Ok(());
        }
        let line = match stranger.stands {
            Stands::Waits if self.end(&run).await? => if stranger.names_none {
                "a message sent with no provider instance picked, or a notice of T3 Code's own, as \
                 that a task the bot gave away is over, waited in its thread for another instance \
                 than its own, outside its confinement, and was taken back. The bot does not hear \
                 of it from T3 Code: write to it if it should go on"
            } else {
                "a message in its thread waited for another provider instance than its own, \
                 outside its confinement, and was taken back. In T3 Code, write in its thread \
                 only with its own instance picked"
            }
            .to_owned(),
            Stands::Begins => {
                // Whether that instance got anything of it shows when it ended.
                self.end(&run).await?;
                return Ok(());
            }
            Stands::Never if self.was_ended(&run) => {
                "a message in its thread was for another provider instance than its own, \
                 outside its confinement, and was stopped before it began: that instance got \
                 nothing of the conversation. In T3 Code, write in its thread only with its own \
                 instance picked"
                    .to_owned()
            }
            Stands::Runs if self.end(&run).await? => ran_elsewhere(true),
            Stands::Over => ran_elsewhere(self.was_ended(&run) || self.end(&run).await?),
            Stands::Waits | Stands::Runs | Stands::Never => return Ok(()),
        };
        self.place.tell_once(about, &line);
        Ok(())
    }

    /// Whether T3 Code took it that this program ended the turn, on this connection.
    fn was_ended(&self, run: &RunId) -> bool {
        let mut ended = self.ended.iter();
        ended.any(|((of, _), (taken, _))| of == run && *taken)
    }

    /// The same for a turn T3 Code gives no id of, once for each connection. All of the thread is
    /// stopped then.
    async fn end_nameless(&mut self, over: bool) -> Result<(), Trouble> {
        let nameless = (RunId::new(""), None);
        if self.ended.contains_key(&nameless) {
            return Ok(());
        }
        if !over {
            let since = self.about.as_ref().map(|about| about.updated_at.as_str());
            let of = format!("{} {}", self.id.as_str(), since.unwrap_or_default());
            let (link, client) = (self.link, self.client);
            link.stop(client, self.place, self.id, &of).await?;
        }
        self.ended.insert(nameless, (true, Instant::now()));
        let about = format!("a turn of {}", self.id.as_str());
        self.place.tell_once(about, &ran_elsewhere(!over));
        Ok(())
    }

    /// Whether this program told of what ended `then` before it started now. It tells of that before
    /// it passes on anything the bot says in a later turn.
    async fn is_old(&self, then: Option<&str>, teller: &Teller<'_>) -> bool {
        let since = then.map(|then| self.story.said_since(then));
        for message in since.unwrap_or_default() {
            if teller.told(&message).await {
                return true;
            }
        }
        false
    }

    /// Ends one turn: takes it back while it waits, else interrupts it. `false` when T3 Code refuses,
    /// as for one that is over or changed meanwhile. It is asked again when the turn stands
    /// otherwise, and else at the next look.
    async fn end(&mut self, run: &RunId) -> Result<bool, Trouble> {
        let status = self.story.status(run);
        let stands = (run.clone(), status.as_ref().map(|s| s.as_str().to_owned()));
        match self.ended.get(&stands) {
            Some((true, _)) => return Ok(true),
            Some((false, at)) if at.elapsed() < LOOK / 2 => return Ok(false),
            _ => {}
        }
        let (link, client, place) = (self.link, self.client, self.place);
        let ended = if status == Some(RunStatus::Queued) {
            link.take_back(client, place, self.id, run).await?
        } else {
            link.interrupt(client, place, self.id, run, run.as_str())
                .await?
        };
        self.ended.insert(stands, (ended, Instant::now()));
        Ok(ended)
    }

    /// Puts the thread on the bot's own instance again when someone picked another, and in the mode of
    /// the owner's choice when it is in another. T3 Code runs there what it begins by itself.
    async fn put_back(&mut self) -> Result<(), Trouble> {
        let Some(about) = &mut self.about else {
            return Ok(());
        };
        let place = self.place;
        let gone = about.archived_at.is_some() || about.deleted_at.is_some();
        let own = |about: &ThreadSummary| place.owns(Some(&about.model_selection.instance_id));
        if gone || own(about) && place.in_its_mode(about) {
            self.put_back_at = None;
            place.away.well();
            return Ok(());
        }
        let now = Instant::now();
        if self.put_back_at.is_some_and(|(at, _)| now < at) {
            return Ok(());
        }
        let elsewhere = !own(about);
        let (link, client) = (self.link, self.client);
        let mut put = Ok(());
        if elsewhere {
            put = link.put_instance(client, place, about).await;
            if put.is_ok() {
                about.model_selection.instance_id = place.selection.instance_id.clone();
                place.say(
                    "someone picked another provider instance for its thread in T3 Code. The thread \
                     was put back on its own, the confined one",
                );
            }
        }
        // Only on its own instance: `full-access` is for no other.
        if put.is_ok() && !place.in_its_mode(about) {
            put = link.put_mode(client, place, about).await;
            if put.is_ok() {
                about.runtime_mode = place.mode.as_str().to_owned();
                place.say(if place.asks_first() {
                    "its thread in T3 Code was in a mode in which it acts without asking you. It is \
                     now in the one your file gives it, and asks first. What it did before that, it \
                     may have done without asking you, inside its confinement"
                } else {
                    "its thread in T3 Code was in another mode than your file gives it. It is now in \
                     that one, and acts without asking you first"
                });
            }
        }
        match put {
            Ok(()) => {
                self.put_back_at = None;
                place.away.well();
                Ok(())
            }
            Err(Trouble::Busy(_)) => {
                let wait = next_wait(self.put_back_at.map(|(_, wait)| wait));
                self.put_back_at = Some((now + wait, wait));
                // T3 Code tells of a turn only after the change it began with, so it can be in the way before
                // this program knows of it. It is waited for in silence, as every turn is.
                if link.is_at_work(client, self.id).await? {
                    return Ok(());
                }
                place.away.once(place.line(if !own(about) {
                    "its thread in T3 Code is on another provider instance than its own, and T3 \
                     Code does not let this program put it back now. What T3 Code begins there by \
                     itself runs outside the bot's confinement, and is stopped once this program \
                     sees it. This program tries again and again. If that does not end, stop what \
                     runs in the thread in T3 Code, or delete the thread: what you write then \
                     begins another, where the bot remembers nothing of this one"
                } else if place.asks_first() {
                    "your file has it ask you first, and T3 Code does not let the mode of its thread \
                     be set now. What the bot begins there meanwhile does not ask, and is stopped \
                     once this program sees it. What you write and answer to a question it left \
                     waits, and this program tries again and again. If that does not end, stop what \
                     runs in the thread in T3 Code"
                } else {
                    "your file has it act without asking you first, and T3 Code does not let the \
                     mode of its thread be set now. What you write and answer to a question it left \
                     waits, and this program tries again and again. If that does not end, stop what \
                     runs in the thread in T3 Code"
                }));
                Ok(())
            }
            Err(trouble) => Err(trouble),
        }
    }

    /// How the thread stands, when it can be read: what cannot be may be of any turn.
    fn stands(&self) -> Option<turns::Stands<'_>> {
        let about = self.about.as_ref()?;
        if self.story.is_blind() {
            return None;
        }
        let latest = self.story.latest().map(|run| run.id.clone());
        let waits = self
            .watch
            .pending()
            .iter()
            .filter(|request| *request.response_capability() == ResponseCapability::Message);
        let asking = waits.filter_map(|request| request.run_id().cloned().or(latest.clone()));
        let ended = self.ended.iter().filter(|(_, (taken, _))| *taken);
        let stopped = self.stopped().into_iter();
        let lasts = stopped.filter_map(|mut chain| chain.runs.pop());
        let loose = lasts.filter(|run| self.may_go_on(run));
        Some(turns::Stands {
            story: &self.story,
            paused: self.place.is_paused(),
            asking: asking.collect(),
            goes_on_after_limit: about.goes_on_after_limit.as_ref(),
            ended: ended.map(|((run, _), _)| run.clone()).collect(),
            unsettled: *self.place.unsettled.borrow(),
            loose: loose.collect(),
            closed: None,
        })
    }

    async fn begin_turns(&mut self) {
        let (hears, bot) = (&*self.link.hears, &self.place.bot);
        if !self.asked {
            let Ok(open) = hears.open_turns(bot, &self.place.channel).await else {
                // At the next look. A turn this program did not send has no name until then.
                return;
            };
            let mut names = self.place.turns();
            let generation = self.place.generation;
            open.iter()
                .for_each(|turn| names.add(turn, bot, generation));
            self.asked = true;
        }
        let mut turns = std::mem::take(self.turns);
        if let Some(stands) = self.stands() {
            turns.begin(hears, bot, &self.place.turns, &stands).await;
        }
        *self.turns = turns;
    }

    async fn end_turns(&mut self, teller: &Teller<'_>) {
        let (hears, bot) = (&*self.link.hears, &self.place.bot);
        let mut turns = std::mem::take(self.turns);
        if let Some(stands) = self.stands() {
            let owes = |run: &RunId| teller.owes(run);
            turns
                .end(hears, bot, &self.place.turns, &stands, owes)
                .await;
        }
        *self.turns = turns;
    }

    /// Tells the owner what is new, and asks what the bot asks.
    async fn pass_on(&mut self, registered: bool, teller: &mut Teller<'_>) -> Result<(), Trouble> {
        let paused = self.place.is_paused();
        if paused {
            self.story.is_stopped();
        }
        let unsettled = *self.place.unsettled.borrow();
        if unsettled {
            self.story.holds_for_us();
        }
        for note in self.story.notes() {
            self.place.say(&words(&note));
        }
        let about = self.about.as_ref();
        if about.is_some_and(|about| about.deleted_at.is_some()) {
            self.story.end();
            self.begin_turns().await;
            teller.tell(&self.story).await;
            self.end_turns(teller).await;
            self.place.say_deleted(self.id);
            return Err(Trouble::Deleted);
        }
        let archived = about.is_some_and(|about| about.archived_at.is_some());
        let next = about.and_then(|about| about.goes_on_after_limit.as_ref());
        let limited = self.story.waits_for_the_limit(next);
        let halted = self.place.halted.load(Ordering::SeqCst);
        let waits = !registered || archived || halted || paused;
        let at_work = self.story.is_at_work();
        if at_work {
            self.place.is_stirred();
        }
        let activity = if self.story.is_blind() || waits && !at_work {
            BotActivity::Paused
        } else if unsettled && !at_work {
            // What the owner wrote goes on in a moment.
            BotActivity::Thinking
        } else if limited && !at_work {
            BotActivity::RateLimited
        } else {
            let waits = self.desk.activity(at_work);
            waits.unwrap_or_else(|| self.story.activity())
        };
        let paused = activity == BotActivity::Paused;
        // What a bot begins comes before its words, and that it is done after them.
        self.begin_turns().await;
        if at_work {
            teller.activity(activity).await;
            teller.tell(&self.story).await;
            self.end_turns(teller).await;
        } else {
            teller.tell(&self.story).await;
            self.end_turns(teller).await;
            teller.activity(activity).await;
        }
        self.full = teller.found_full().or(self.full.take());
        if let Some(run) = self.full.clone()
            && (!self.story.is_open(&run) || self.end(&run).await?)
        {
            self.full = None;
        }
        // The owner reads what the bot said before it asked, then the request.
        self.attend().await?;
        if let Some(waits) = self.desk.activity(at_work).filter(|_| !paused) {
            teller.activity(waits).await;
        }
        Ok(())
    }
}

/// How long to wait after T3 Code refused once more to put a thread back.
fn next_wait(last: Option<Duration>) -> Duration {
    last.map_or(LOOK, |last| (last * 2).min(LAST_PUT_BACK))
}

/// What the terminal says of a turn on another instance. `stopped` is whether something of it still
/// ran.
fn ran_elsewhere(stopped: bool) -> String {
    let end = if stopped {
        "This program stopped what still ran of it"
    } else {
        "It ended before this program could stop it"
    };
    format!(
        "a turn ran in its thread on another provider instance than its own, outside its \
         confinement. {end}. Before that, the whole conversation may have gone to that instance, \
         and the turn may have acted outside the confinement. The app does not show what it said. \
         In T3 Code, write in its thread only with its own instance picked"
    )
}

/// What the terminal says of something the app has no place for.
fn words(note: &Note) -> String {
    match note {
        Note::Failed(class) => {
            let class = match class {
                FailureClass::Other(_) => FailureClass::Unknown,
                known => known.clone(),
            };
            format!(
                "its turn failed ({}). Its thread in T3 Code says why",
                class.as_str()
            )
        }
        Note::Held => {
            "T3 Code holds a message you wrote, as it does when it or the thread is stopped, \
            until you write another. The bot then answers both"
                .to_owned()
        }
        Note::Missed => {
            "this program could not read a part of what it said or did, so the app does \
            not have it. Its thread in T3 Code does"
                .to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_is_put_back_at_least_once_a_minute() {
        let waits =
            std::iter::successors(Some(next_wait(None)), |last| Some(next_wait(Some(*last))));
        let seconds: Vec<_> = waits.take(6).map(|wait| wait.as_secs()).collect();
        assert_eq!(seconds, [5, 10, 20, 40, 60, 60]);
    }
}
