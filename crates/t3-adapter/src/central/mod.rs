//! The central service's engine port over T3 Code: what `foldbots-server` runs. What the owner
//! writes to a bot in the app goes to the bot's own thread, and what the bot writes and does there
//! comes back.
//!
//! ```json
//! "engine": {
//!   "node": "/home/owner/.config/foldbots/node.json",
//!   "session": "/home/owner/.config/foldbots/central-session",
//!   "asksFirst": ["lia"]
//! }
//! ```
//!
//! `node` is the node service's file. The connector reads there each bot's folder, T3 Code's
//! address and the model, so that nothing is written down twice, and it refuses that file for the
//! reasons the node service does. `session` is a file of the same kind as the node's own
//! ([`crate::node`]), with a session that may do `orchestration:read` and `orchestration:operate`
//! and nothing else: with more, the bots stay paused.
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

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use central::engine::{Answer, AppBot, Body, Delivery, Engine, EngineError, Key, Moved, Seat};
use central::node::NodeAt;
use central::{Prepared, Reports, Setup};
use client_contract::{Acts, BotActivity, BotId, ChannelId, MessageId, Strength};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all};
use serde::Deserialize;
use service::config::{Config, Models, OwnerKind};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::Endpoint;
use crate::command::{ModelSelection, RuntimeMode};
use crate::engine::instance_for;
use crate::node;
use crate::secret::SessionToken;
use desk::Came;
use doing::Doing;
use follow::Order;
use link::{Link, Place, Trouble};
use say::say;

/// The `engine` section of the central service's file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionFile {
    node: PathBuf,
    session: PathBuf,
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
    let engine = |reports| plan.connect(reports);
    Ok(Prepared { engine, node })
}

/// What the files say, all of it checked.
struct Plan {
    endpoint: Endpoint,
    token: SessionToken,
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
                 file, and `session`, a file with a session of T3 Code"
                    .into(),
            );
        }
        let section: SectionFile =
            serde_json::from_value(section).map_err(|e| format!("the engine section: {e}"))?;
        let file = section.node.display();
        let of_node = |e: String| format!("the node service's file {file}: {e}");
        let config = Config::load(&section.node).map_err(|e| of_node(e.to_string()))?;
        let engine = node::Section::check(config.engine, &config.owner).map_err(of_node)?;
        let session = config
            .owner
            .check("engine.session", &section.session, OwnerKind::Secret)?;
        if session.path() == engine.session.path() {
            return Err(
                "engine.session is the node service's own session, which may change T3 Code's \
                 settings. The connector takes one of its own"
                    .into(),
            );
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
            endpoint: engine.endpoint,
            token: node::session(session.path())?,
            bots,
            node: app.map(|app| NodeAt {
                socket: app.socket(),
                home: app.owners_home().to_owned(),
                closed: vec![session.path().to_owned()],
            }),
            app: app.map(|app| AppHome {
                home: app.owners_home().to_owned(),
                run: config.run.path().to_owned(),
                models: app.models.clone(),
            }),
        })
    }

    fn connect(mut self, reports: Reports) -> Connector {
        let connector = Connector {
            link: Arc::new(Link::new(self.endpoint, self.token)),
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
                let Some(shared) = shared else {
                    return self.send(&at, &message, &text).await;
                };
                at.place.is_among(&shared.name);
                let text = hear::words(&shared, &text);
                self.send(&at, &ids::to_one(&message, &bot), &text).await
            }
            Body::Answer {
                channel,
                request,
                answer,
            } => {
                let at = self.at(&bot, &channel)?;
                self.answer(&at, request, answer).await
            }
            Body::Left { channel } => self.left(&bot, &channel).await,
            Body::Resumed => self.resumed(&bot, id).await,
            Body::Moved(moved) => self.moved(&bot, &moved).await,
        }
    }

    async fn send(&self, at: &At, message: &MessageId, text: &str) -> Result<(), EngineError> {
        self.is_free(at).await?;
        let sent = self.link.send(&at.place, message, text).await;
        self.after(&at.place, sent).await
    }

    async fn answer(&self, at: &At, request: Key, answer: Answer) -> Result<(), EngineError> {
        // The answer to a question that no turn waits for begins one.
        self.is_free(at).await?;
        at.place.stir();
        let words = answer::in_words(&answer);
        // Again for the same request, it is the same message.
        let message = MessageId(format!("answer {}", request.as_str()));
        let (done, came) = oneshot::channel();
        let order = Order {
            request,
            answer,
            done,
        };
        at.orders.send(order).map_err(|_| EngineError)?;
        match (came.await.map_err(|_| EngineError)?, words) {
            (Came::TooLate, Some(words)) => self.send(at, &message, &words).await,
            _ => Ok(()),
        }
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
        for seat in &moved.channels {
            let was = self.behind(bot, &seat.channel, moved)?;
            self.over_from(bot, &was, Some((seat, moved.since))).await?;
        }
        for channel in &moved.left {
            let was = self.behind(bot, channel, moved)?;
            self.over_from(bot, &was, None).await?;
        }
        if let Some(runs) = self.all().get_mut(bot).and_then(|bot| bot.runs.as_mut()) {
            runs.behind.retain(|(of, _), _| *of != moved.generation);
        }
        Ok(())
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
        match self.link.is_there(was).await {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(trouble) => return self.after(was, Err(trouble)).await,
        }
        let halted = self.link.halt(was).await;
        self.after(was, halted).await?;
        if let Some((seat, since)) = goes_on {
            let unanswered = match self.link.unanswered(was, since).await {
                Ok(unanswered) => unanswered,
                Err(trouble) => return self.after(was, Err(trouble)).await,
            };
            for message in unanswered {
                let at = self.at(bot, &seat.channel)?;
                let text = match &seat.name {
                    Some(name) => {
                        at.place.is_among(name);
                        hear::alone(name, &message.text)
                    }
                    None => message.text,
                };
                self.is_free(&at).await?;
                let id = ids::moved(&message.id, at.place.generation - was.generation);
                let sent = self.link.send_moved(&at.place, id, &text).await;
                self.after(&at.place, sent).await?;
            }
        }
        let left = self.link.leave(was).await;
        self.after(was, left).await?;
        let done = self.link.archive(was).await;
        self.after(was, done).await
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
