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
//! - **One thread for each bot**, made when the owner first writes to it, in the project of the
//!   bot's folder. Only the bot's confined instance answers there: see `link.rs`.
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
mod follow;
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

use central::engine::{AppBot, Body, Delivery, Engine, EngineError};
use central::node::NodeAt;
use central::{Prepared, Reports, Setup};
use client_contract::{Acts, BotActivity, BotId, ChannelId, MessageId, Strength};
use futures_util::FutureExt;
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
        }
    }
}

struct Planned {
    name: String,
    folder: PathBuf,
    selection: ModelSelection,
    program: PathBuf,
    mode: RuntimeMode,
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
                let place = planned.and_then(|planned| place(&bot, &channels, planned));
                connector.puts(bot, None, place);
            }
        }
        connector
    }
}

/// Where the bot goes on, or `None` for one with no channel of its own. The words of two channels
/// in one thread would tell the bot in each what was said in the other.
fn place(bot: &BotId, channels: &[ChannelId], planned: Planned) -> Option<Place> {
    let [channel] = channels else {
        say(&format!(
            "bot {}: it is in {} channels, and this program takes a bot with one alone. It gets \
             nothing, and what you write to it waits. No program takes a bot out of a channel yet: \
             declare another bot in the files of both services, and write to that one",
            bot.0,
            channels.len()
        ));
        return None;
    };
    Some(Place::new(
        bot.clone(),
        planned.name,
        channel.clone(),
        planned.folder,
        planned.selection,
        planned.program,
        planned.mode,
    ))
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

/// A bot of the space, and what goes on for it, which ends when this is dropped.
struct Bot {
    /// What the service said of it last, when it is of the app.
    told: Option<AppBot>,
    /// Where its deliveries go. One that is paused has none.
    at: Option<(Arc<Place>, mpsc::UnboundedSender<Order>)>,
    task: JoinHandle<()>,
}

impl Drop for Bot {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Engine for Connector {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        let at = self.all().get(&delivery.bot).and_then(|bot| bot.at.clone());
        let (place, orders) = at.ok_or(EngineError)?;
        let taken = AssertUnwindSafe(self.take(&place, &orders, delivery)).catch_unwind();
        taken.await.unwrap_or_else(|_| {
            place.say("this program made a mistake with what you wrote, which waits");
            Err(EngineError)
        })
    }

    fn runs(&self, app: AppBot) {
        if let Some(bot) = self.all().get_mut(&app.bot)
            && bot.told.as_ref().is_some_and(|told| goes_on(told, &app))
        {
            if let Some((place, _)) = &bot.at {
                place.rename(app.name.clone());
                place.pause(app.paused);
            }
            bot.told = Some(app);
            return;
        }
        let place = match &self.app {
            Some(home) => {
                let place = place(&app.bot, &app.channels, home.planned(&app));
                place.inspect(|place| place.pause(app.paused))
            }
            None => {
                say(&format!(
                    "bot {}: it was made from the app, and the node service's file has no `app` section \
                     any more. It gets nothing, and what you write to it waits",
                    app.bot.0
                ));
                None
            }
        };
        self.puts(app.bot.clone(), Some(app), place);
    }

    fn pauses(&self, bot: BotId, paused: bool) {
        if let Some((place, _)) = self.all().get(&bot).and_then(|bot| bot.at.as_ref()) {
            place.pause(paused);
        }
    }

    fn leaves(&self, app: AppBot) {
        let mut all = self.all();
        let before = all.remove(&app.bot);
        // From here on nothing goes to it, also what is on its way.
        let at = before.as_ref().and_then(|bot| bot.at.as_ref());
        if let Some((place, _)) = at {
            place.pause(true);
        }
        let home = self.app.as_ref();
        let place = home.and_then(|home| place(&app.bot, &app.channels, home.planned(&app)));
        let Some(place) = place else { return };
        let link = self.link.clone();
        let task = tokio::spawn(async move {
            if let Some(mut before) = before {
                before.task.abort();
                (&mut before.task).await.ok();
            }
            follow::leave(link, Arc::new(place)).await;
        });
        let (told, at) = (Some(app.clone()), None);
        all.insert(app.bot, Bot { told, at, task });
    }
}

/// Whether what the service says of a bot now leaves it where it goes on: its name and whether it is paused
/// change there.
fn goes_on(before: &AppBot, now: &AppBot) -> bool {
    let AppBot { name, paused, .. } = now.clone();
    let before = AppBot {
        name,
        paused,
        ..before.clone()
    };
    before == *now
}

impl Connector {
    fn all(&self) -> MutexGuard<'_, HashMap<BotId, Bot>> {
        self.bots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the bot go on at `place`, or be paused without one. What went on for it before ends first: two
    /// that follow one thread would each answer for it.
    fn puts(&self, bot: BotId, told: Option<AppBot>, place: Option<Place>) {
        let mut all = self.all();
        let before = all.remove(&bot).inspect(|before| {
            before.task.abort();
            // What is on its way to it as it was goes to it as it is.
            if let Some((place, _)) = &before.at {
                place.pause(true);
            }
        });
        let (link, reports, id) = (self.link.clone(), self.reports.clone(), bot.clone());
        let place = place.map(Arc::new);
        let (order, orders) = mpsc::unbounded_channel();
        let follows = place.clone();
        let task = tokio::spawn(async move {
            if let Some(mut before) = before {
                (&mut before.task).await.ok();
            }
            match follows {
                Some(place) => follow::follow(link, place, reports, orders).await,
                None => pause(id, reports).await,
            }
        });
        let at = place.map(|place| (place, order));
        all.insert(bot, Bot { told, at, task });
    }

    async fn take(
        &self,
        place: &Place,
        orders: &mpsc::UnboundedSender<Order>,
        Delivery { id, body, .. }: Delivery,
    ) -> Result<(), EngineError> {
        if place.is_paused() {
            return Err(EngineError);
        }
        let (message, text) = match body {
            Body::Message { message, text, .. } => (message, text),
            Body::Resumed => {
                let gone_on = self.link.go_on(place, id).await;
                return self.after(place, gone_on).await;
            }
            Body::Answer { request, answer } => {
                let words = answer::in_words(&answer);
                // Again for the same request, it is the same message.
                let message = MessageId(format!("answer {}", request.as_str()));
                let (done, came) = oneshot::channel();
                let order = Order {
                    request,
                    answer,
                    done,
                };
                orders.send(order).map_err(|_| EngineError)?;
                match (came.await.map_err(|_| EngineError)?, words) {
                    (Came::TooLate, Some(words)) => (message, words),
                    _ => return Ok(()),
                }
            }
        };
        let sent = self.link.send(place, &message, &text).await;
        self.after(place, sent).await
    }

    /// What became of something for the bot. One that is paused has nothing in its way.
    async fn after(&self, place: &Place, sent: Result<(), Trouble>) -> Result<(), EngineError> {
        match sent {
            Err(Trouble::Paused) => Err(EngineError),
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
