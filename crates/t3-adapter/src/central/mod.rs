//! The central service's engine port over T3 Code: what `foldbots-server` runs. What the owner
//! writes to a bot in the app goes to the bot's own thread, and what the bot writes and does there
//! comes back.
//!
//! ```json
//! "engine": {
//!   "node": "/home/owner/.config/foldbots/node.json",
//!   "asksFirst": ["lia"]
//! }
//! ```
//!
//! `node` is the node service's file. The connector reads there each bot's folder, the model
//! and where the node service's gate is, so that nothing is written down twice, and it refuses that file
//! for the reasons the node service does.
//!
//! **This program holds no session of T3 Code's**, and speaks to T3 Code by that gate alone (`gate.rs`),
//! which lets through what is said to a bot and nothing else. That holds for what this program is made to ask, and not
//! for code that runs in it: it is not confined, and can read the file of the node's session. `session` named one before. A file that
//! still names it is read, what it names is not, and the terminal says that it can go.
//!
//! **A bot made from the app** is in neither file. The central service tells of it, at its start and when
//! the owner makes one: its folder, whether it asks first, and which of the two models of the node
//! service's file it has (`app.models`). Its thread is then made and followed as any other's, with nothing
//! started again. What the files name is read when this program starts, and what the central service says
//! of one bot disturbs no other.
//!
//! `asksFirst` may be left out. It names the bots, by the `id` of the file's `bots`, that ask their
//! owner before they act; every other one of the file acts at once. A name that is no bot of the file refuses the
//! whole file. This program reads it when it starts, and what it says holds from then on: a turn of
//! such a bot that runs without asking is stopped and told, and its thread is put right before
//! another begins. Of what the bot asks, what T3 Code does not tell whole is refused, and the bot is
//! told to go another way. So a bot that asks first cannot use the tools that edit a file, and
//! changes one with a command, which the owner reads whole.
//!
//! - **One thread for each bot in each of its channels**, made when the owner first writes to it there, in the
//!   project of the bot's folder. Only the bot's confined instance answers there: see `link.rs`. So what is
//!   said in one channel is not put in the thread of another. That is no wall between them: the bot has one
//!   folder and one home, where Claude Code keeps what was said in every thread, and its tools can read both.
//! - **A bot is at work in one of its threads at a time.** It is confined in one session at once, and Claude
//!   Code has one for each thread. What goes to one channel is given back to the central service while the bot
//!   is at work in another, and once it is not, T3 Code ends that session first: see `Link::let_go`.
//! - **In a channel with others** the bot reads with the owner's message what the others said there since its
//!   last turn, marked as theirs: see `hear.rs`. Nothing is written in the thread of one bot for another.
//! - **A bot that goes to another folder** knows no word of before, so it goes on in threads of its own there.
//!   What it did not answer yet goes with it, without what others had said, and T3 Code puts the threads it
//!   was in in its archive: see [`Connector::moved`].
//! - **A bot that leaves a channel** stops there, and T3 Code keeps that thread. It goes on in it when it comes
//!   to the channel again.
//! - **T3 Code begins turns by itself** too, and other clients can write in the thread. One on an
//!   instance that is not the bot's is ended and told, whatever began it: see `follow.rs`.
//! - **Every id is made** from one the store keeps: see `ids.rs`.
//! - **A bot acts without asking**, unless `asksFirst` names it. Its thread then runs in T3 Code's
//!   `approval-required`, and else in `full-access`: see `follow.rs`. In both its confinement is the
//!   only wall: to ask is the provider's own courtesy, and what the bot does without asking, as to
//!   read, is never seen here.
//! - **What a bot asks goes to its owner**, in either mode: see `desk.rs`. What cannot be shown whole
//!   and exactly is refused, and the bot is told why: see `refuse.rs`.
//! - **T3 Code may come and go**, and so may this program. The bot is `paused` while T3 Code cannot
//!   be reached or the bot is not registered, and what the owner writes waits in the store.
//! - **A picture that a bot shows** with `![what it shows](/its/path)` is told apart from the words, and the owner sees
//!   the picture there: see `teller.rs`. The node service reads it, and says what the bot may show (`gate/file.rs`). This
//!   program opens no file that a bot names.
//! - **What the app has no place for** goes to the terminal: of what kind a failed turn is, a message
//!   T3 Code holds back, a request that was refused, an answer that came too late. No word T3 Code
//!   says goes there, since it can quote the owner.

mod answer;
mod ask;
mod desk;
mod doing;
mod follow;
mod hear;
mod ids;
mod link;
mod refuse;
mod say;
mod sight;
mod story;
mod teller;
mod turns;

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use central::engine::{
    Answer, AppBot, Body, Delivery, Engine, EngineError, Key, Moved, Refused, Report, Seat, Turn,
    TurnEnd,
};
use central::node::NodeAt;
use central::{Pictures, Prepared, Reports, Setup};
use client_contract::{Acts, BotActivity, BotId, ChannelId, FileMissing, MessageId, Strength};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all};
use serde::Deserialize;
use service::config::{Config, Models};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::command::{ModelSelection, RuntimeMode};
use crate::engine::instance_for;
use crate::gate;
use crate::node;
use desk::Came;
use doing::Doing;
use follow::Order;
use link::{Held, Link, Place, Trouble};
use say::say;
#[doc(hidden)]
pub use turns::Hears;
use turns::{Closed, Names, Stands, Turns};

/// The `engine` section of the central service's file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionFile {
    node: PathBuf,
    /// Of files written before the node service had a gate.
    session: Option<PathBuf>,
    /// The bots that ask their owner before they act. The others act at once.
    #[serde(default, rename = "asksFirst")]
    asks_first: Vec<BotId>,
}

/// Reads the `engine` section and the node service's file, and gives back what makes the engine, and where
/// the node service is asked for bots, when it takes any from the app. It connects to nothing, so T3 Code
/// and the node service may start later.
pub async fn engine(setup: Setup) -> Result<Prepared<impl FnOnce(Reports) -> Connector>, String> {
    let mut plan = Plan::read(setup)?;
    let node = plan.node.take();
    let engine = |reports: Reports| {
        let service = Arc::new(turns::Service(reports.clone()));
        plan.connect(reports, service)
    };
    Ok(Prepared {
        engine,
        node,
        tasks: true,
    })
}

/// The same, with `hears` told of the bots' turns in place of the service.
#[doc(hidden)]
pub async fn engine_heard_by(
    setup: Setup,
    hears: Arc<dyn Hears>,
) -> Result<Prepared<impl FnOnce(Reports) -> Connector>, String> {
    let mut plan = Plan::read(setup)?;
    let node = plan.node.take();
    let engine = |reports| plan.connect(reports, hears);
    Ok(Prepared {
        engine,
        node,
        tasks: true,
    })
}

/// What the files say, all of it checked.
struct Plan {
    gate: PathBuf,
    /// Those of the file. `None` for one the node service refuses.
    bots: HashMap<BotId, Option<Planned>>,
    app: Option<AppHome>,
    node: Option<NodeAt>,
}

/// What the node service's file says of every bot made from the app. The rest of one the central service
/// tells ([`Engine::runs`]). This is the one place that says where the node service has such a bot, which its
/// socket does not tell.
struct AppHome {
    /// The owner's home, with every link in it followed.
    home: PathBuf,
    run: PathBuf,
    models: Models,
}

impl AppHome {
    fn planned(&self, app: &AppBot) -> Planned {
        let id = app.bot.0.as_str();
        let model = match app.strength {
            Strength::Fastest => &self.models.fastest,
            _ => &self.models.strongest,
        };
        Planned {
            name: app.name.clone(),
            folder: self.home.join(&app.folder.0),
            selection: ModelSelection {
                instance_id: instance_for(&broker::BotId::new(id)),
                model: model.clone(),
            },
            program: service::bot::program(&self.run, id),
            mode: match app.acts {
                Acts::Directly => RuntimeMode::FullAccess,
                _ => RuntimeMode::ApprovalRequired,
            },
            generation: app.generation,
        }
    }
}

#[derive(Clone)]
struct Planned {
    name: String,
    folder: PathBuf,
    selection: ModelSelection,
    program: PathBuf,
    mode: RuntimeMode,
    /// In which of its folders it is, from 1.
    generation: u64,
}

impl Plan {
    fn read(setup: Setup) -> Result<Self, String> {
        let section = setup.section.into_value();
        if section.is_null() {
            return Err(
                "the configuration has no `engine` section: it names `node`, the node service's \
                 file"
                    .into(),
            );
        }
        let section: SectionFile =
            serde_json::from_value(section).map_err(|e| format!("the engine section: {e}"))?;
        let file = section.node.display();
        let of_node = |e: String| format!("the node service's file {file}: {e}");
        let config = Config::load(&section.node).map_err(|e| of_node(e.to_string()))?;
        let engine = node::Section::check(config.engine, &config.owner).map_err(of_node)?;
        if let Some(session) = &section.session {
            say(&format!(
                "engine.session is not read any more: this program holds no session of T3 Code's. \
                 Take it out of the file, take the session back in T3 Code, and delete {}",
                session.display()
            ));
        }
        let refused: HashMap<_, _> = config
            .refused
            .iter()
            .chain(&engine.refused)
            .map(|refusal| (refusal.bot.as_str(), refusal.reason.as_str()))
            .collect();
        let known = |id: &&BotId| setup.bots.iter().any(|bot| bot.id == **id);
        if let Some(BotId(id)) = section.asks_first.iter().find(|id| !known(id)) {
            return Err(format!(
                "engine.asksFirst names {id}, and there is no such bot"
            ));
        }
        let mut bots = HashMap::new();
        for bot in setup.bots.iter() {
            let id = bot.id.0.as_str();
            if let Some(reason) = refused.get(id) {
                say(&format!("bot {id}: the node service refuses it: {reason}"));
                bots.insert(bot.id.clone(), None);
                continue;
            }
            let known = config.bots.iter().find(|known| known.id.as_str() == id);
            let known = known.ok_or_else(|| of_node(format!("it has no bot {id}")))?;
            let planned = Planned {
                name: bot.name.to_string(),
                folder: known.launch.project.clone(),
                selection: ModelSelection {
                    instance_id: instance_for(&known.id),
                    model: engine.model.clone(),
                },
                program: service::bot::program(config.run.path(), id),
                mode: if section.asks_first.contains(&bot.id) {
                    RuntimeMode::ApprovalRequired
                } else {
                    RuntimeMode::FullAccess
                },
                generation: 1,
            };
            bots.insert(bot.id.clone(), Some(planned));
        }
        let app = config.app.as_ref();
        Ok(Self {
            gate: gate::socket_in(config.run.path()),
            bots,
            node: app.map(|app| NodeAt {
                socket: app.socket(),
                home: app.owners_home().to_owned(),
                // One that is still there is no bot's to read.
                closed: section.session.into_iter().collect(),
            }),
            app: app.map(|app| AppHome {
                home: app.owners_home().to_owned(),
                run: config.run.path().to_owned(),
                models: app.models.clone(),
            }),
        })
    }

    fn connect(mut self, reports: Reports, hears: Arc<dyn Hears>) -> Connector {
        let connector = Connector {
            link: Arc::new(Link::new(self.gate, hears)),
            app: self.app,
            bots: Mutex::default(),
            reports,
        };
        // One the file does not name is of the app, and the service tells of it by itself.
        for (bot, channels) in connector.reports.bots() {
            if let Some(planned) = self.bots.remove(&bot) {
                connector.puts(bot, None, planned, &channels, false);
            }
        }
        connector
    }
}

/// Says that a bot this program does not run is paused.
async fn pause(bot: BotId, reports: Reports) {
    let paused = || central::engine::Report::Activity(BotActivity::Paused);
    while reports.report(&bot, paused()).await == Err(central::engine::Refused::Unavailable) {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// T3 Code as the central service's engine.
pub struct Connector {
    link: Arc<Link>,
    reports: Reports,
    app: Option<AppHome>,
    bots: Mutex<HashMap<BotId, Bot>>,
}

/// The bytes of a file, or why it cannot be had.
type Fetched = Result<Vec<u8>, FileMissing>;

/// Something that goes on until this is dropped.
struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Task {
    fn new(what: impl Future<Output = ()> + Send + 'static) -> Self {
        Self(tokio::spawn(what))
    }

    /// Ends it, and waits until nothing of it runs any more.
    async fn ended(mut self) {
        self.0.abort();
        (&mut self.0).await.ok();
    }
}

/// The end of all that went on for a bot before.
type Ended = Shared<BoxFuture<'static, ()>>;

/// A bot of the space, and what goes on for it, which ends when this is dropped.
struct Bot {
    /// What the service said of it last, when it is of the app.
    told: Option<AppBot>,
    /// `None` for one that this program does not run.
    runs: Option<Runs>,
    /// What goes on for one that is not run: it is said to be paused, or stopped for good.
    other: Option<Task>,
}

/// How a bot runs, and where.
struct Runs {
    planned: Planned,
    paused: bool,
    doing: Arc<Doing>,
    /// Where it goes on. A channel that it came to since gets its room with the first delivery there.
    rooms: HashMap<ChannelId, Room>,
    /// Where it is being stopped, since it left.
    leaving: HashMap<ChannelId, Arc<Place>>,
    /// Where it was in another folder, by the generation, while what it left there is seen to.
    behind: HashMap<(u64, ChannelId), Arc<Place>>,
    /// Nothing begins in a room before this: two that follow one thread would each answer for the bot.
    before: Ended,
}

/// One channel of a bot, with what follows its thread.
struct Room {
    place: Arc<Place>,
    orders: mpsc::UnboundedSender<Order>,
    task: Task,
}

/// A place of a bot that is planned so.
fn place(planned: Planned, bot: &BotId, channel: &ChannelId) -> Place {
    Place::new(
        bot.clone(),
        planned.name,
        channel.clone(),
        planned.folder,
        planned.selection,
        planned.program,
        planned.mode,
    )
    .in_generation(planned.generation)
}

/// Where a delivery goes, and the other places of its bot.
struct At {
    place: Arc<Place>,
    orders: mpsc::UnboundedSender<Order>,
    others: Vec<Arc<Place>>,
}

impl Runs {
    fn place(&self, bot: &BotId, channel: &ChannelId) -> Arc<Place> {
        let place = place(self.planned.clone(), bot, channel).of(self.doing.clone());
        place.pause(self.paused);
        Arc::new(place)
    }

    fn pause(&mut self, paused: bool) {
        self.paused = paused;
        self.rooms
            .values()
            .for_each(|room| room.place.pause(paused));
    }

    fn rename(&mut self, name: &str) {
        self.planned.name = name.to_owned();
        let rooms = self.rooms.values();
        rooms.for_each(|room| room.place.rename(name.to_owned()));
    }
}

impl Bot {
    /// Ends all that goes on for it. From here on nothing goes to it as it was, also what is on its way.
    fn end(mut self) -> Ended {
        let mut tasks = Vec::from_iter(self.other.take());
        if let Some(mut runs) = self.runs.take() {
            runs.rooms.values().for_each(|room| room.place.ends());
            runs.pause(true);
            tasks.extend(runs.rooms.into_values().map(|room| room.task));
            tasks.iter().for_each(|task| task.0.abort());
            let before = runs.before;
            return async move {
                before.await;
                join_all(tasks.into_iter().map(Task::ended)).await;
            }
            .boxed()
            .shared();
        }
        async move {
            join_all(tasks.into_iter().map(Task::ended)).await;
        }
        .boxed()
        .shared()
    }
}

impl Engine for Connector {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        let bot = delivery.bot.clone();
        let taken = AssertUnwindSafe(self.take(delivery)).catch_unwind();
        taken.await.unwrap_or_else(|_| {
            let line = "this program made a mistake with what you wrote, which waits";
            say(&format!("bot {}: {line}", bot.0));
            Err(EngineError)
        })
    }

    /// The bot may be paused, or in another folder by now: what it showed is asked of the node all the same.
    async fn fetch(&self, file: central::engine::Shown) -> Result<Fetched, EngineError> {
        // One of another version of this program, or no path.
        let Ok(source) = serde_json::from_str::<teller::Source>(&file.source) else {
            return Ok(Err(FileMissing::NotFound));
        };
        let Some(path) = source.path else {
            return Ok(Err(FileMissing::NotShown));
        };
        match self.link.file(source.thread, source.message, path).await {
            Ok(fetched) => Ok(fetched),
            // The bot does not show it any more, by what T3 Code has now.
            Err(Trouble::NotLet(_)) => Ok(Err(FileMissing::NotFound)),
            Err(trouble) => {
                self.link.after(&trouble).await;
                Err(EngineError)
            }
        }
    }

    fn runs(&self, app: AppBot) {
        if let Some(bot) = self.all().get_mut(&app.bot)
            && bot.told.as_ref().is_some_and(|told| goes_on(told, &app))
        {
            if let Some(runs) = &mut bot.runs {
                runs.rename(&app.name);
                runs.pause(app.paused);
            }
            bot.told = Some(app);
            return;
        }
        let planned = self.app.as_ref().map(|home| home.planned(&app));
        if planned.is_none() {
            say(&format!(
                "bot {}: it was made from the app, and the node service's file has no `app` section \
                 any more. It gets nothing, and what you write to it waits",
                app.bot.0
            ));
        }
        let (bot, channels, paused) = (app.bot.clone(), app.channels.clone(), app.paused);
        self.puts(bot, Some(app), planned, &channels, paused);
    }

    fn pauses(&self, bot: BotId, paused: bool) {
        if let Some(runs) = self.all().get_mut(&bot).and_then(|bot| bot.runs.as_mut()) {
            runs.pause(paused);
        }
    }

    fn leaves(&self, app: AppBot) {
        let mut all = self.all();
        let before = all.remove(&app.bot);
        let mut channels = app.channels.clone();
        if let Some(runs) = before.as_ref().and_then(|bot| bot.runs.as_ref()) {
            // Also where it was with others. The service took it out of those.
            let more = runs.rooms.keys().chain(runs.leaving.keys());
            channels.extend(more.cloned());
        }
        channels.sort_by(|a, b| a.0.cmp(&b.0));
        channels.dedup();
        let before = before.map_or_else(nothing, Bot::end);
        let Some(home) = &self.app else { return };
        let runs = runs(home.planned(&app), before.clone());
        let link = self.link.clone();
        let places: Vec<_> = channels.iter().map(|c| runs.place(&app.bot, c)).collect();
        let task = Task::new(async move {
            before.await;
            join_all(places.into_iter().map(|p| follow::leave(link.clone(), p))).await;
        });
        let bot = Bot {
            told: Some(app.clone()),
            runs: None,
            other: Some(task),
        };
        all.insert(app.bot, bot);
    }
}

fn nothing() -> Ended {
    std::future::ready(()).boxed().shared()
}

fn runs(planned: Planned, before: Ended) -> Runs {
    Runs {
        planned,
        paused: false,
        doing: Arc::default(),
        rooms: HashMap::new(),
        leaving: HashMap::new(),
        behind: HashMap::new(),
        before,
    }
}

/// Whether what the service says of a bot now leaves it where it goes on: its name and whether it is paused
/// change there. That it came to a channel shows with the first message there, and that it left is told as
/// [`Body::Left`].
fn goes_on(before: &AppBot, now: &AppBot) -> bool {
    let AppBot {
        name,
        paused,
        channels,
        ..
    } = now.clone();
    let before = AppBot {
        name,
        paused,
        channels,
        ..before.clone()
    };
    before == *now
}

impl Connector {
    fn all(&self) -> MutexGuard<'_, HashMap<BotId, Bot>> {
        self.bots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the bot go on in these channels, or be paused when there is nothing to run it by.
    fn puts(
        &self,
        bot: BotId,
        told: Option<AppBot>,
        planned: Option<Planned>,
        channels: &[ChannelId],
        paused: bool,
    ) {
        let mut all = self.all();
        let before = all.remove(&bot).map_or_else(nothing, Bot::end);
        let runs = planned.map(|planned| {
            let mut runs = runs(planned, before.clone());
            runs.pause(paused);
            for channel in channels {
                self.room(&bot, &mut runs, channel);
            }
            runs
        });
        let other = runs.is_none().then(|| {
            let (reports, id) = (self.reports.clone(), bot.clone());
            Task::new(async move {
                before.await;
                pause(id, reports).await;
            })
        });
        all.insert(bot, Bot { told, runs, other });
    }

    /// The bot's room in this channel, which is made when there is none.
    fn room<'a>(&self, bot: &BotId, runs: &'a mut Runs, channel: &ChannelId) -> &'a Room {
        if !runs.rooms.contains_key(channel) {
            let place = runs.place(bot, channel);
            let (orders, taken) = mpsc::unbounded_channel();
            let (link, reports) = (self.link.clone(), self.reports.clone());
            let (follows, before) = (place.clone(), runs.before.clone());
            let task = Task::new(async move {
                before.await;
                follow::follow(link, follows, reports, taken).await;
            });
            let room = Room {
                place,
                orders,
                task,
            };
            runs.rooms.insert(channel.clone(), room);
        }
        &runs.rooms[channel]
    }

    /// Where something for the bot in this channel goes. Nowhere when the bot is paused.
    fn at(&self, bot: &BotId, channel: &ChannelId) -> Result<At, EngineError> {
        let mut all = self.all();
        let runs = all.get_mut(bot).and_then(|bot| bot.runs.as_mut());
        let runs = runs.filter(|runs| !runs.paused).ok_or(EngineError)?;
        let room = self.room(bot, runs, channel);
        let (place, orders) = (room.place.clone(), room.orders.clone());
        let others = runs.rooms.iter().filter(|(at, _)| *at != channel);
        Ok(At {
            place,
            orders,
            others: others.map(|(_, room)| room.place.clone()).collect(),
        })
    }

    async fn take(&self, Delivery { id, bot, body }: Delivery) -> Result<(), EngineError> {
        match body {
            Body::Message {
                channel,
                message,
                text,
                shared,
            } => {
                let at = self.at(&bot, &channel)?;
                let turn = Turn::first(message.clone());
                let images = self
                    .reports
                    .pictures(&message)
                    .await
                    .map_err(|_| EngineError)?;
                let Some(shared) = shared else {
                    return self.begin(&at, turn, &message, &text, &images).await;
                };
                at.place.is_among(&shared.name);
                let text = hear::words(&shared, &text);
                let message = ids::to_one(&message, &bot);
                self.begin(&at, turn, &message, &text, &images).await
            }
            Body::Answer {
                channel,
                request,
                answer,
            } => {
                let at = self.at(&bot, &channel)?;
                self.answer(&at, request, answer).await
            }
            Body::GoOn(task) => {
                let at = self.at(&bot, &task.channel)?;
                let text = hear::go_on(&task);
                let message = ids::new_try(&task.turn, &bot);
                self.begin(&at, task.turn, &message, &text, &[]).await
            }
            Body::Stop { channel, turn } => {
                let at = self.at(&bot, &channel)?;
                if self.is_to_come(&bot, &channel) {
                    // Its message may be about to come here. The stop is handed over again once that is done.
                    let place = &at.place;
                    place.turns().stop(&turn, &bot, place.generation);
                    return Err(EngineError);
                }
                let (done, came) = oneshot::channel();
                let order = Order::Stop { turn, done };
                at.orders.send(order).map_err(|_| EngineError)?;
                came.await.map_err(|_| EngineError)
            }
            Body::Left { channel } => self.left(&bot, &channel).await,
            Body::Resumed => self.resumed(&bot, id).await,
            Body::Moved(moved) => self.moved(&bot, &moved).await,
        }
    }

    /// Sends the message that begins this turn.
    async fn begin(
        &self,
        at: &At,
        turn: Turn,
        message: &MessageId,
        text: &str,
        images: &[Vec<u8>],
    ) -> Result<(), EngineError> {
        // Until T3 Code answered, or this is given up.
        let _sending = at.place.sends(ids::message(message, at.place.generation));
        // Before it goes: its run may be read before T3 Code answered.
        let generation = at.place.generation;
        at.place.turns().add(&turn, &at.place.bot, generation);
        if self.send(at, message, text, images).await? {
            return Ok(());
        }
        // The thread it went to is no more, and what came of it there cannot be read.
        self.is_over(&at.place.bot, turn, TurnEnd::Cut).await
    }

    /// `false` when T3 Code had it already in a thread that was deleted.
    async fn send(
        &self,
        at: &At,
        message: &MessageId,
        text: &str,
        images: &[Vec<u8>],
    ) -> Result<bool, EngineError> {
        self.is_free(at).await?;
        let sent = self.link.send(&at.place, message, text, images).await;
        let here = *sent.as_ref().unwrap_or(&true);
        self.after(&at.place, sent.map(drop)).await?;
        Ok(here)
    }

    async fn answer(&self, at: &At, request: Key, answer: Answer) -> Result<(), EngineError> {
        // The answer to a question that no turn waits for begins one.
        self.is_free(at).await?;
        at.place.stir();
        // Again for the same request, it is the same message.
        let message = ids::answer(&request);
        match self.hand_over(at, &request, &answer, false).await? {
            Came::TooLate => match answer::in_words(&answer) {
                Some(words) => self.send(at, &message, &words, &[]).await.map(drop),
                None => Ok(()),
            },
            Came::AsMessage(text) => {
                // The message first: a question put aside whose answer was lost would never come again.
                self.send(at, &message, &text, &[]).await?;
                self.hand_over(at, &request, &answer, true).await.map(drop)
            }
            Came::Done | Came::Again => Ok(()),
        }
    }

    /// Has what follows the thread take the answer, which was `sent` as a message or not.
    async fn hand_over(
        &self,
        at: &At,
        request: &Key,
        answer: &Answer,
        sent: bool,
    ) -> Result<Came, EngineError> {
        let (done, came) = oneshot::channel();
        let order = Order::Answer {
            request: request.clone(),
            answer: answer.clone(),
            sent,
            done,
        };
        at.orders.send(order).map_err(|_| EngineError)?;
        came.await.map_err(|_| EngineError)
    }

    /// Sees that the bot is at work nowhere else, and lets go of where it was.
    async fn is_free(&self, at: &At) -> Result<(), EngineError> {
        for other in &at.others {
            let gone = self.link.let_go(other).await;
            if gone.is_err() {
                return self.after(&at.place, gone).await;
            }
        }
        Ok(())
    }

    /// Lets go on what T3 Code holds for the bot, one of its channels after the other.
    async fn resumed(&self, bot: &BotId, id: u64) -> Result<(), EngineError> {
        let mut channels: Vec<_> = match self.all().get(bot).and_then(|bot| bot.runs.as_ref()) {
            Some(runs) => runs.rooms.keys().cloned().collect(),
            None => return Err(EngineError),
        };
        channels.sort_by(|a, b| a.0.cmp(&b.0));
        let alone = channels.len() == 1;
        for channel in channels {
            let at = self.at(bot, &channel)?;
            let waits = match alone {
                true => Ok(true),
                false => self.link.waits(&at.place).await,
            };
            match waits {
                Ok(true) => {}
                Ok(false) => continue,
                Err(trouble) => return self.after(&at.place, Err(trouble)).await,
            }
            self.is_free(&at).await?;
            let gone_on = self.link.go_on(&at.place, id).await;
            self.after(&at.place, gone_on).await?;
        }
        Ok(())
    }

    /// Ends all that the bot does in a channel it is in no longer.
    async fn left(&self, bot: &BotId, channel: &ChannelId) -> Result<(), EngineError> {
        let (place, doing, room) = {
            let mut all = self.all();
            let runs = all.get_mut(bot).and_then(|bot| bot.runs.as_mut());
            let runs = runs.filter(|runs| !runs.paused).ok_or(EngineError)?;
            let room = runs.rooms.remove(channel);
            if !runs.leaving.contains_key(channel) {
                let place = runs.place(bot, channel);
                runs.leaving.insert(channel.clone(), place);
            }
            let place = runs.leaving[channel].clone();
            (place, runs.doing.clone(), room)
        };
        if let Some(room) = room {
            // Nothing that is on its way goes there any more.
            room.place.pause(true);
            room.task.ended().await;
        }
        if !doing.left(&self.reports, bot, channel).await {
            return Err(EngineError);
        }
        let left = self.link.leave(&place).await;
        self.after(&place, left).await?;
        if let Some(runs) = self.all().get_mut(bot).and_then(|bot| bot.runs.as_mut()) {
            runs.leaving.remove(channel);
        }
        Ok(())
    }

    /// Ends all that the bot did in the folder it was in. What the owner wrote to it there and it did not answer
    /// goes to its threads here, as they wrote it, and then the old thread goes to the archive: that it is there
    /// says that all of this was done. It begins again from any point, since each step looks what is so.
    async fn moved(&self, bot: &BotId, moved: &Moved) -> Result<(), EngineError> {
        // Each is known before the first is seen to: a stop asks whether what it is for is still to come.
        let seats = moved
            .channels
            .iter()
            .map(|seat| (&seat.channel, Some(seat)));
        let left = moved.left.iter().map(|channel| (channel, None));
        let mut all = Vec::new();
        for (channel, seat) in seats.chain(left) {
            all.push((channel, seat, self.behind(bot, channel, moved)?));
        }
        // What followed the old threads tells nothing more after this.
        let before = {
            let bots = self.all();
            let runs = bots.get(bot).and_then(|bot| bot.runs.as_ref());
            runs.ok_or(EngineError)?.before.clone()
        };
        before.await;
        for (channel, seat, was) in all {
            let goes_on = seat.map(|seat| (seat, moved.since));
            self.over_from(bot, &was, goes_on).await?;
            if let Some(runs) = self.all().get_mut(bot).and_then(|bot| bot.runs.as_mut()) {
                runs.behind.remove(&(moved.generation, channel.clone()));
            }
        }
        Ok(())
    }

    /// Whether what the bot was asked in this channel in another folder may still come to where it is.
    fn is_to_come(&self, bot: &BotId, channel: &ChannelId) -> bool {
        let all = self.all();
        let runs = all.get(bot).and_then(|bot| bot.runs.as_ref());
        runs.is_some_and(|runs| runs.behind.keys().any(|(_, at)| at == channel))
    }

    /// Where the bot was in this channel. Nowhere yet when the bot is paused, or when nobody said here that it
    /// went.
    fn behind(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        moved: &Moved,
    ) -> Result<Arc<Place>, EngineError> {
        let home = self.app.as_ref().ok_or(EngineError)?;
        let mut all = self.all();
        let runs = all.get_mut(bot).and_then(|bot| bot.runs.as_mut());
        let here = |runs: &&mut Runs| !runs.paused && runs.planned.generation > moved.generation;
        let runs = runs.filter(here).ok_or(EngineError)?;
        let planned = Planned {
            folder: home.home.join(&moved.folder.0),
            generation: moved.generation,
            ..runs.planned.clone()
        };
        let key = (moved.generation, channel.clone());
        let new = || Arc::new(place(planned, bot, channel));
        Ok(runs.behind.entry(key).or_insert_with(new).clone())
    }

    /// Ends what goes on at this place the bot was at, and has it go on where the bot is now when it is still in
    /// the channel, as this seat. What ended before the moment was no work of the move, and stays so.
    async fn over_from(
        &self,
        bot: &BotId,
        was: &Place,
        goes_on: Option<(&Seat, i64)>,
    ) -> Result<(), EngineError> {
        let held = match self.link.held(was).await {
            Ok(held) => held,
            Err(trouble) => return self.after(was, Err(trouble)).await,
        };
        let is_there = match held {
            Held::Here(thread) if thread.archived_at.is_some() => return Ok(()),
            Held::Here(_) => true,
            Held::Deleted | Held::Never => false,
        };
        let open = match self.link.hears.open_turns(bot, &was.channel).await {
            Err(Refused::Unavailable | Refused::TooMany) => return Err(EngineError),
            open => open.unwrap_or_default(),
        };
        let mut went = Vec::new();
        if is_there {
            let halted = self.link.end_all(was).await;
            self.after(was, halted).await?;
            if let Some((seat, since)) = goes_on {
                went = self.goes_along(bot, was, seat, since, &open).await?;
            }
        }
        let closed = goes_on.map_or(Closed::Left, |(_, since)| Closed::Since(since));
        let sent = |turn: &Turn| ids::of_turn(turn, bot, was.generation);
        let stay = |turn: &Turn| !sent(turn).iter().any(|id| went.contains(id));
        let mut stay: Vec<_> = open.into_iter().filter(stay).collect();
        if let Some((seat, _)) = goes_on {
            // One that went along before this began again may be in the old thread no more.
            let place = self.at(bot, &seat.channel)?.place;
            let mut here = Vec::new();
            for turn in &stay {
                here.push(self.had(&place, turn).await?);
            }
            let mut here = here.into_iter();
            stay.retain(|_| here.next() == Some(false));
        }
        self.end_turns(bot, was, is_there, closed, stay).await?;
        if !is_there {
            return Ok(());
        }
        let left = self.link.leave(was).await;
        self.after(was, left).await?;
        let done = self.link.archive(was).await;
        self.after(was, done).await
    }

    /// Sends what the bot did not answer there to where it is now, and gives back which messages those were. Each
    /// begins the turn there that it began before.
    async fn goes_along(
        &self,
        bot: &BotId,
        was: &Place,
        seat: &Seat,
        since: i64,
        open: &[Turn],
    ) -> Result<Vec<crate::ids::MessageId>, EngineError> {
        let unanswered = match self.link.unanswered(was, since).await {
            Ok(unanswered) => unanswered,
            Err(trouble) => {
                self.after(was, Err(trouble)).await?;
                return Err(EngineError);
            }
        };
        let mut went = Vec::new();
        for message in unanswered {
            let at = self.at(bot, &seat.channel)?;
            let place = &at.place;
            let id = ids::moved(&message.id, place.generation - was.generation);
            if place.turns().is_to_end(&id) {
                continue;
            }
            let text = match &seat.name {
                Some(name) => {
                    place.is_among(name);
                    hear::alone(name, &message.text)
                }
                None => message.text,
            };
            self.is_free(&at).await?;
            let _sending = place.sends(id.clone());
            let begins = |turn: &&Turn| ids::of_turn(turn, bot, place.generation).contains(&id);
            let turn = open.iter().find(begins);
            if let Some(turn) = turn {
                place.turns().add(turn, bot, place.generation);
            }
            let images = match turn {
                Some(turn) if !message.attachments.is_empty() => self
                    .reports
                    .pictures(&turn.message)
                    .await
                    .map_err(|_| EngineError)?,
                _ => Pictures::default(),
            };
            let sent = self.link.send_moved(place, id, &text, &images).await;
            let here = *sent.as_ref().unwrap_or(&true);
            self.after(place, sent.map(drop)).await?;
            if let Some(turn) = turn.filter(|_| !here) {
                self.is_over(bot, turn.clone(), TurnEnd::Cut).await?;
            }
            went.push(message.id);
        }
        Ok(went)
    }

    /// Tells how each of these turns is over that was open where the bot was and does not go along: nothing
    /// follows the thread there any more. What T3 Code never had there is still to come, and is not over.
    async fn end_turns(
        &self,
        bot: &BotId,
        was: &Place,
        is_there: bool,
        closed: Closed,
        open: Vec<Turn>,
    ) -> Result<(), EngineError> {
        if open.is_empty() {
            return Ok(());
        }
        let is_stopped = |turn: &Turn| {
            let all = self.all();
            let runs = all.get(bot).and_then(|bot| bot.runs.as_ref());
            let room = runs.and_then(|runs| runs.rooms.get(&was.channel));
            room.is_some_and(|room| room.place.turns().is_stopped(turn))
        };
        let names = Mutex::new(Names::default());
        for turn in &open {
            let mut names = names.lock().unwrap_or_else(PoisonError::into_inner);
            if is_stopped(turn) {
                names.stop(turn, bot, was.generation);
            } else {
                names.add(turn, bot, was.generation);
            }
        }
        let mut in_thread = Vec::new();
        if is_there {
            let story = match follow::look(&self.link, was).await {
                Ok(story) => story,
                Err(trouble) => return self.after(was, Err(trouble)).await,
            };
            let chains = story.chains(&names.lock().unwrap_or_else(PoisonError::into_inner));
            in_thread.extend(chains.into_iter().map(|chain| chain.turn));
            let hears = &*self.link.hears;
            let (mut turns, stands) = (Turns::default(), Stands::closed(&story, closed));
            turns.begin(hears, bot, &names, &stands).await;
            turns.end(hears, bot, &names, &stands, |_| false).await;
            if turns.owes(&names, &story) {
                return Err(EngineError);
            }
        }
        for turn in open {
            if in_thread.contains(&turn) {
                continue;
            }
            // It was in one that was deleted.
            let how = match closed {
                Closed::Since(_) if !is_stopped(&turn) => TurnEnd::Cut,
                _ => TurnEnd::Stopped,
            };
            if self.had(was, &turn).await? {
                self.is_over(bot, turn, how).await?;
            }
        }
        Ok(())
    }

    /// Whether T3 Code took what began this turn at this place.
    async fn had(&self, place: &Place, turn: &Turn) -> Result<bool, EngineError> {
        let had = match self.link.client().await {
            Ok(client) => self.link.had(&client, place, turn).await,
            Err(trouble) => Err(trouble),
        };
        match had {
            Ok(had) => Ok(had),
            Err(trouble) => {
                self.after(place, Err(trouble)).await?;
                Err(EngineError)
            }
        }
    }

    async fn is_over(&self, bot: &BotId, turn: Turn, how: TurnEnd) -> Result<(), EngineError> {
        let ended = Report::Ended {
            turn,
            at: None,
            how,
        };
        match self.link.hears.report(bot, ended).await {
            Err(Refused::Unavailable | Refused::TooMany) => Err(EngineError),
            _ => Ok(()),
        }
    }

    /// What became of something for the bot. One that is paused has nothing in its way, nor has one that is at
    /// work elsewhere.
    async fn after(&self, place: &Place, sent: Result<(), Trouble>) -> Result<(), EngineError> {
        match sent {
            Err(Trouble::Paused | Trouble::AtWork) => Err(EngineError),
            Ok(()) => {
                place.delivering.well();
                place.halted.store(false, Ordering::SeqCst);
                Ok(())
            }
            Err(trouble) => {
                self.link.after(&trouble).await;
                trouble.tell(&place.delivering, place);
                place.halted.store(true, Ordering::SeqCst);
                Err(EngineError)
            }
        }
    }
}
