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
//! `asksFirst` may be left out. It names the bots, by the `id` of the file's `bots`, that ask their
//! owner before they act; every other one acts at once. A name that is no bot of the file refuses the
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
use std::sync::{Arc, Mutex};

use central::engine::{Body, Delivery, Engine, EngineError};
use central::{Prepared, Reports, Setup};
use client_contract::{BotActivity, BotId, ChannelId};
use futures_util::FutureExt;
use serde::Deserialize;
use service::config::{Config, OwnerKind};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use crate::Endpoint;
use crate::command::{ModelSelection, RuntimeMode};
use crate::engine::instance_for;
use crate::node;
use crate::secret::SessionToken;
use follow::Order;
use link::{Link, Place};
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

/// Reads the `engine` section and the node service's file, and gives back what makes the engine.
/// It connects to nothing, so T3 Code may start later.
pub async fn engine(setup: Setup) -> Result<Prepared<impl FnOnce(Reports) -> Connector>, String> {
    let plan = Plan::read(setup)?;
    Ok(Prepared::new(|reports| plan.connect(reports)))
}

/// What the files say, all of it checked.
struct Plan {
    endpoint: Endpoint,
    token: SessionToken,
    bots: HashMap<BotId, Planned>,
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
            bots.insert(bot.id.clone(), planned);
        }
        Ok(Self {
            endpoint: engine.endpoint,
            token: node::session(session.path())?,
            bots,
        })
    }

    fn connect(mut self, reports: Reports) -> Connector {
        let link = Arc::new(Link::new(self.endpoint, self.token));
        let mut places = HashMap::new();
        let mut tasks = JoinSet::new();
        for (bot, channels) in reports.bots() {
            let place = self
                .bots
                .remove(&bot)
                .and_then(|planned| place(&bot, &channels, planned));
            let Some(place) = place else {
                let reports = reports.clone();
                tasks.spawn(async move { pause(bot, reports).await });
                continue;
            };
            let place = Arc::new(place);
            let (order, orders) = mpsc::unbounded_channel();
            let following = follow::follow(link.clone(), place.clone(), reports.clone(), orders);
            tasks.spawn(following);
            places.insert(bot, (place, order));
        }
        Connector {
            link,
            places,
            _tasks: Mutex::new(tasks),
        }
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
    places: HashMap<BotId, (Arc<Place>, mpsc::UnboundedSender<Order>)>,
    /// One follows each bot, and all end with the connector.
    _tasks: Mutex<JoinSet<()>>,
}

impl Engine for Connector {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        let (place, orders) = self.places.get(&delivery.bot).ok_or(EngineError)?;
        let taken = AssertUnwindSafe(self.take(place, orders, delivery.body)).catch_unwind();
        taken.await.unwrap_or_else(|_| {
            place.say("this program made a mistake with what you wrote, which waits");
            Err(EngineError)
        })
    }
}

impl Connector {
    async fn take(
        &self,
        place: &Place,
        orders: &mpsc::UnboundedSender<Order>,
        body: Body,
    ) -> Result<(), EngineError> {
        let (message, text) = match body {
            Body::Message { message, text, .. } => (message, text),
            Body::Answer { request, answer } => {
                let (done, taken) = oneshot::channel();
                let order = Order {
                    request,
                    answer,
                    done,
                };
                orders.send(order).map_err(|_| EngineError)?;
                return taken.await.map_err(|_| EngineError);
            }
        };
        match self.link.send(place, &message, &text).await {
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
