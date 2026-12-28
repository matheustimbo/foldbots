//! The turns of a task on the real T3 Code, with the bot confined. The central service runs in this process,
//! and the test hears of the turns in its place and does what it does with a task: it has the bot go on, or lets
//! go on what was held.

use std::sync::{Arc, Mutex};

use central::engine::{
    AppBot, Body, Delivery, Engine, EngineError, GivenStep, GoOn, Refused, Report, Step, Turn,
    TurnEnd,
};
use central::{Bots, Clock, EngineSection, Options, Seed, Setup, Store, serve};
use client_contract::{BotId as Id, ChannelId, MessageId as Message};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use t3_adapter::central::{Connector, Hears, engine_heard_by};

use super::requests::asks_then_says;
use super::*;

/// Longer than T3 Code and the connector take together to say how a turn ended.
const LONG: Duration = Duration::from_secs(150);

#[derive(Debug, Default)]
struct Ear(Mutex<Vec<Report>>);

impl Hears for Ear {
    fn report<'a>(&'a self, _: &'a Id, report: Report) -> BoxFuture<'a, Result<(), Refused>> {
        self.0.lock().expect("a lock").push(timeless(report));
        std::future::ready(Ok(())).boxed()
    }

    fn open_turns<'a>(
        &'a self,
        _: &'a Id,
        _: &'a ChannelId,
    ) -> BoxFuture<'a, Result<Vec<Turn>, Refused>> {
        std::future::ready(Ok(Vec::new())).boxed()
    }
}

/// The connector, for the service and for the test.
#[derive(Clone)]
struct Both(Arc<Connector>);

impl Engine for Both {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        self.0.deliver(delivery).await
    }

    fn runs(&self, bot: AppBot) {
        self.0.runs(bot);
    }
}

impl Talk {
    /// What a central service in this process is made of, by the owner's file.
    pub fn in_process(&self) -> (Setup, Store, Options) {
        let at = |path: &str| self.lab.dir().join(path);
        let file = fs::read_to_string(at("central/central.json")).expect("the file");
        let file: Value = serde_json::from_str(&file).expect("json");
        let bots = || serde_json::from_value::<Bots>(file["bots"].clone()).expect("bots");
        let section = serde_json::from_value::<EngineSection>(file["engine"].clone());
        let setup = Setup {
            section: section.expect("a section"),
            bots: bots(),
        };
        let mut store =
            Store::open(&at("central/store/central.db"), Clock::system()).expect("a store");
        store
            .seed(&Seed::empty(owner::text("Casa"), owner::text("torre")))
            .expect("seeded");
        let mut options = Options::new(([127, 0, 0, 1], 0).into());
        options.bots = Some(bots());
        (setup, store, options)
    }
}

/// The same without when the bot came to it, which is T3 Code's to say.
fn timeless(mut report: Report) -> Report {
    if let Report::Began { at, .. } | Report::Steps { at, .. } | Report::Ended { at, .. } =
        &mut report
    {
        *at = None;
    }
    report
}

struct Tasks {
    talk: Talk,
    central: central::Central,
    connector: Both,
    owner: Owner,
    ear: Arc<Ear>,
}

impl Tasks {
    /// The bot asks its owner first.
    async fn start(bin: &Binary) -> Self {
        let mut talk = Talk::new(bin).await;
        talk.asks_first();
        talk.start_node().await;
        let (setup, store, options) = talk.in_process();
        let ear = Arc::new(Ear::default());
        let made = engine_heard_by(setup, ear.clone()).await;
        let make = made.expect("good files").engine;
        let mut connector = None;
        let central = serve(store, options, |reports| {
            connector.insert(Both(Arc::new(make(reports)))).clone()
        });
        let central = central.await.expect("it serves");
        let mut owner = Owner::open(central.addr()).await;
        owner.until_it(BOT, BotActivity::Idle).await;
        Self {
            talk,
            central,
            connector: connector.expect("made"),
            owner,
            ear,
        }
    }

    async fn play(&mut self, name: &str, steps: &[String]) -> Turn {
        self.talk.play(&mut self.owner, name, steps).await;
        let words = format!("lab-play:{name}");
        Turn::first(Message(self.owner.wrote(BOT, &words).await))
    }

    async fn deliver(&self, body: Body) {
        let bot = Id(BOT.into());
        let delivery = Delivery { id: 1, bot, body };
        let taken = tokio::time::timeout(LONG, async {
            while self.connector.deliver(delivery.clone()).await.is_err() {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
        taken.await.expect("the connector takes it");
    }

    async fn killed_and_back(&mut self) {
        let endpoint = self.talk.lab.endpoint();
        self.talk.lab.kill();
        self.owner.until_it(BOT, BotActivity::Paused).await;
        self.talk.lab.serve_again(&endpoint).await;
    }

    /// What is told, and nothing else. The order is pinned over the stand-in T3 Code.
    async fn hears(&self, what: &str, told: &[Report]) {
        let began = tokio::time::Instant::now();
        let heard = || self.ear.0.lock().expect("a lock").clone();
        while heard().len() < told.len() && began.elapsed() < LONG {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        println!("{what}: heard after {:?}", began.elapsed());
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut heard = heard();
        heard.sort_by_key(|one| told.iter().position(|told| told == one));
        assert_eq!(heard, told, "{what}");
        self.ear.0.lock().expect("a lock").clear();
    }

    async fn finish(self) {
        self.central.stop().await;
        drop(self.connector);
        self.talk.ends().await;
    }
}

fn began(turn: &Turn) -> Report {
    Report::Began {
        turn: turn.clone(),
        at: None,
    }
}

fn ended(turn: &Turn, how: TurnEnd) -> Report {
    let turn = turn.clone();
    Report::Ended {
        turn,
        at: None,
        how,
    }
}

/// T3 Code is killed in a turn that gave its steps, with another message behind it. The first goes on by itself,
/// the second once the queue goes on. Each is one task that is done once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_crash_of_t3_code_in_a_turn_leaves_each_task_one_end() {
    each_binary(|bin| async move {
        let mut tasks = Tasks::start(&bin).await;
        let input = json!({ "title": "Links", "steps": [{ "text": "Read", "done": true }] });
        let mut steps = vec![uses("s", "mcp__foldbots__task_steps", &input), gave("s")];
        steps.extend([says("m", "Working."), on_cue("never"), ends(None)]);
        let first = tasks.play("long", &steps).await;
        let given = Report::Steps {
            turn: first.clone(),
            at: None,
            title: "Links".into(),
            steps: vec![GivenStep {
                text: "Read".into(),
                done: true,
            }],
        };
        tasks.hears("the steps", &[began(&first), given]).await;
        let waits = [says("w", "The one held."), ends(None)];
        let second = tasks.play("waits", &waits).await;
        soon(async {
            while tasks.talk.stored("lab-play:waits").await < 1 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        tasks.killed_and_back().await;
        // Which of the two comes first is the pace of T3 Code. That the first goes on is told too.
        let both = [
            ended(&second, TurnEnd::Held),
            began(&first),
            ended(&first, TurnEnd::Completed),
        ];
        tasks.hears("a crash in a turn", &both).await;
        tasks.deliver(Body::Resumed).await;
        let done = [began(&second), ended(&second, TurnEnd::Completed)];
        tasks.hears("a crash before a turn", &done).await;
        tasks.finish().await;
    })
    .await;
}

/// T3 Code is killed while the bot waits for a permission. It does not go on by itself, and a new try ends the
/// task, sent once however often it is handed over. Then a turn is stopped.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_crash_with_a_permission_open_takes_a_new_try() {
    each_binary(|bin| async move {
        let mut tasks = Tasks::start(&bin).await;
        let asks = asks_then_says("t", "printf lab", "Done it.");
        let third = tasks.play("asks", &asks).await;
        tasks.owner.asked(BOT).await;
        tasks.hears("a permission", &[began(&third)]).await;
        tasks.killed_and_back().await;
        let cut = [ended(&third, TurnEnd::Cut)];
        tasks.hears("a crash with a permission open", &cut).await;
        let turn = Turn {
            attempt: 2,
            ..third.clone()
        };
        let task = GoOn {
            channel: owner::ch(&tasks.owner.channel(BOT).await),
            turn: turn.clone(),
            request: "tidy the notes".into(),
            steps: vec![Step {
                text: "Read".into(),
                done: true,
            }],
        };
        for _ in 0..2 {
            tasks.deliver(Body::GoOn(task.clone())).await;
        }
        let done = [began(&turn), ended(&turn, TurnEnd::Completed)];
        tasks.hears("a new try", &done).await;
        let thread = tasks.talk.thread(&mut tasks.owner).await;
        let client = tasks.talk.lab.operator().await;
        let stored = projection(&client, &thread).await;
        let of_the_owner = stored.messages.iter().filter(|m| m.role == Role::User);
        let tries = of_the_owner.filter(|m| m.text.contains("> done: Read"));
        assert_eq!(tries.count(), 1, "one new try");

        let fourth = tasks
            .play("stopped", &[says("x", "Working."), on_cue("never")])
            .await;
        tasks.hears("a turn to stop", &[began(&fourth)]).await;
        let channel = owner::ch(&tasks.owner.channel(BOT).await);
        let turn = fourth.clone();
        tasks.deliver(Body::Stop { channel, turn }).await;
        let stopped = [ended(&fourth, TurnEnd::Stopped)];
        tasks.hears("a stop", &stopped).await;
        tasks.finish().await;
    })
    .await;
}

/// The owner has T3 Code go on by itself after a usage limit. The service hears that the turn waits, that the same
/// one went on, and its end: it sends no try of its own beside it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_that_t3_code_takes_up_after_the_limit_is_one_turn() {
    each_binary(|bin| async move {
        let mut tasks = Tasks::start(&bin).await;
        let admin = [Scope::OrchestrationRead, Scope::SettingsWrite];
        let admin = tasks.talk.lab.client(&admin).await;
        let patch = json!({ "patch": { "autoResumeLimitedThreads": true } });
        admin.call(RawSettings(patch)).await.expect("the setting");
        let steps = [
            says("m", "Working."),
            on_cue("meets"),
            super::super::turn::steps::limit_for(25),
            ends(Some("limit")),
        ];
        let turn = tasks.play("limit", &steps).await;
        tasks.hears("a turn", &[began(&turn)]).await;
        tasks.talk.cue("meets");
        let waits = [ended(&turn, TurnEnd::LimitHeld)];
        tasks.hears("at the limit", &waits).await;
        tasks.owner.until_it(BOT, BotActivity::RateLimited).await;
        let done = [began(&turn), ended(&turn, TurnEnd::Completed)];
        tasks.hears("after the limit", &done).await;
        let thread = tasks.talk.thread(&mut tasks.owner).await;
        let stand = tasks.talk.stand(&thread).await;
        assert_eq!(stand, ["failed", "completed"]);
        tasks.finish().await;
    })
    .await;
}

/// With T3 Code set to go on by itself after a usage limit: the owner stops a turn that waits for it in one
/// channel, and the bot leaves another channel where one waits. Neither goes on when the limit is over.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_was_stopped_or_left_at_the_limit_does_not_go_on() {
    each_binary(|bin| async move {
        let stopped = stays_failed(&bin, |channel, turn| Body::Stop { channel, turn });
        let left = stays_failed(&bin, |channel, _| Body::Left { channel });
        let (stopped, left) = tokio::join!(stopped, left);
        let stands = [("after a stop", stopped), ("after the bot left", left)];
        assert_eq!(
            stands.map(|(what, stand)| (what, stand.join(" "))),
            [
                ("after a stop", "failed".to_owned()),
                ("after the bot left", "failed".to_owned()),
            ]
        );
    })
    .await;
}

/// How the turns stand once the limit is long over, when this is handed over during it.
async fn stays_failed(bin: &Binary, body: impl Fn(ChannelId, Turn) -> Body) -> Vec<String> {
    let mut tasks = Tasks::start(bin).await;
    let admin = [Scope::OrchestrationRead, Scope::SettingsWrite];
    let admin = tasks.talk.lab.client(&admin).await;
    let patch = json!({ "patch": { "autoResumeLimitedThreads": true } });
    admin.call(RawSettings(patch)).await.expect("the setting");
    let steps = [
        says("m", "Working."),
        on_cue("meets"),
        super::super::turn::steps::limit_for(25),
        ends(Some("limit")),
    ];
    let turn = tasks.play("limit", &steps).await;
    tasks.hears("a turn", &[began(&turn)]).await;
    tasks.talk.cue("meets");
    let waits = [ended(&turn, TurnEnd::LimitHeld)];
    tasks.hears("at the limit", &waits).await;
    let thread = tasks.talk.thread(&mut tasks.owner).await;
    let channel = owner::ch(&tasks.owner.channel(BOT).await);
    let body = body(channel, turn.clone());
    let stops = matches!(body, Body::Stop { .. });
    tasks.deliver(body).await;
    if stops {
        let end = [ended(&turn, TurnEnd::Stopped)];
        tasks.hears("the stop", &end).await;
    }
    // T3 Code goes on in the first seconds after the limit, as
    // `a_turn_that_t3_code_takes_up_after_the_limit_is_one_turn` shows.
    tokio::time::sleep(Duration::from_secs(45)).await;
    let stand = tasks.talk.stand(&thread).await;
    tasks.finish().await;
    stand
}
