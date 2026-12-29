//! Tasks: a message that becomes one, its states, its tries, how it ends, and its pages. The engine is the test,
//! which says of each turn what an engine would.

use crate::support;

use crate::changing::use_folder;
use central::Step;
use central::engine::{
    Answer as Said, Body, GivenStep, GoOn, RawText, Refused, Report, Turn, TurnEnd,
};
use central::{Limits, Timing};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Question, Tower};
use support::*;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn turn(message: &MessageId, attempt: u32) -> Turn {
    Turn {
        message: message.clone(),
        attempt,
    }
}

fn began(turn: &Turn) -> Report {
    Report::Began {
        turn: turn.clone(),
        at: None,
    }
}

fn ended(turn: &Turn, how: TurnEnd) -> Report {
    Report::Ended {
        turn: turn.clone(),
        at: None,
        how,
    }
}

const STEPS: [&str; 4] = ["Read", "Try", "Mend", "Look"];

/// Four steps, the first `done` of them done.
fn steps(turn: &Turn, done: usize) -> Report {
    let each = STEPS.iter().enumerate();
    let each = each.map(|(at, text)| (RawText::from(*text), at < done));
    given(turn, "Mend the links", each.collect())
}

fn given(turn: &Turn, title: impl Into<RawText>, steps: Vec<(RawText, bool)>) -> Report {
    let steps = steps.into_iter();
    Report::Steps {
        turn: turn.clone(),
        at: None,
        title: title.into(),
        steps: steps.map(|(text, done)| GivenStep { text, done }).collect(),
    }
}

/// This, of the work that the bot came to then by the engine's clock.
fn at(then: i64, mut report: Report) -> Report {
    if let Report::Began { at, .. } | Report::Steps { at, .. } | Report::Ended { at, .. } =
        &mut report
    {
        *at = Some(then);
    }
    report
}

fn suspended(reason: SuspendReason) -> TaskState {
    TaskState::Suspended(Suspension { reason })
}

fn failed(why: TaskFailure, said_why: Option<bool>) -> Option<TaskOutcome> {
    Some(TaskOutcome::Failed(FailedTask { why, said_why }))
}

fn done(task: &Task) -> usize {
    task.steps.iter().filter(|s| s.done_at.is_some()).count()
}

/// Bento is to stop this turn.
fn stop(turn: &Turn) -> Body {
    Body::Stop {
        channel: ch("ch_bento"),
        turn: turn.clone(),
    }
}

fn read(bot: Option<BotId>, ended: bool, before: Option<&TaskId>) -> Command {
    Command::ReadTasks(ReadTasks {
        bot_id: bot,
        ended,
        before: before.cloned(),
    })
}

fn cancel(task: &TaskId) -> Command {
    Command::CancelTask(CancelTask {
        task_id: task.clone(),
    })
}

fn an_edit(bot: &BotId) -> EditBot {
    EditBot {
        bot_id: bot.clone(),
        name: None,
        job: None,
        look: None,
        acts: None,
        publishes: None,
        strength: None,
        folder: None,
    }
}

fn pause(bot: BotId) -> Command {
    Command::PauseBot(PauseBot { bot_id: bot })
}

fn resume(bot: BotId) -> Command {
    Command::ResumeBot(ResumeBot { bot_id: bot })
}

/// A service that keeps tasks, one client, and what the engine was handed so far.
struct Lab {
    world: World,
    client: Client,
}

impl Lab {
    async fn new() -> Self {
        Self::over(World::with_tasks(None).await).await
    }

    /// With a computer in reach.
    async fn with(tower: &Tower) -> Self {
        Self::over(World::with_tasks(Some(tower)).await).await
    }

    async fn over(world: World) -> Self {
        let client = world.client("web").await;
        Self { world, client }
    }

    /// Stops the service and starts it again, over the same store.
    async fn again(&mut self) {
        self.world.stop().await;
        self.world.start().await;
        self.client = self.world.client("web").await;
    }

    /// The owner writes this to a bot in its own channel. Gives the message, once the engine has it.
    async fn writes(&mut self, channel: &str, words: &str) -> MessageId {
        let before = self.world.hand.taken().len();
        assert_eq!(self.client.ask(post(channel, words)).await, ACCEPTED);
        let taken = self.world.hand.wait(before + 1).await;
        match &taken.last().expect("one").body {
            Body::Message { message, .. } => message.clone(),
            other => panic!("not the message: {other:?}"),
        }
    }

    async fn says(&self, report: Report) {
        let shown = format!("{report:?}");
        assert_eq!(self.world.report(report).await, Ok(()), "{shown}");
    }

    /// Of a bot the owner made.
    async fn says_of(&self, bot: &BotMade, report: Report) {
        let shown = format!("{report:?}");
        let said = self.world.reports().report(&bot.bot_id, report).await;
        assert_eq!(said, Ok(()), "{shown}");
    }

    async fn refuses(&self, report: Report) {
        let shown = format!("{report:?}");
        let refused = self.world.report(report).await;
        assert_eq!(refused, Err(Refused::Unknown), "{shown}");
    }

    /// A task of Bento's at its third step of four.
    async fn task(&mut self) -> (Turn, Task) {
        let message = self.writes("ch_bento", "mend the links").await;
        let turn = turn(&message, 1);
        self.says(began(&turn)).await;
        self.says(steps(&turn, 2)).await;
        (turn, self.one_open().await)
    }

    /// Bento at the second one of two answers to the step that it left.
    async fn second_answer(&mut self) -> (Task, Turn, Turn) {
        let (first, task) = self.task().await;
        self.says(ended(&first, TurnEnd::Completed)).await;
        let three = turn(&self.writes("ch_bento", "all of them").await, 1);
        let four = turn(&self.writes("ch_bento", "is it warm out?").await, 1);
        self.says(began(&four)).await;
        assert_eq!(self.one_open().await.state, TaskState::Running);
        (task, three, four)
    }

    async fn page(&mut self, read: Command) -> (Vec<Task>, bool) {
        match self.client.ask(read).await {
            Reply::TasksRead(page) => (page.tasks.to_vec(), page.has_older),
            other => panic!("not a page: {other:?}"),
        }
    }

    async fn open(&mut self) -> Vec<Task> {
        self.page(read(None, false, None)).await.0
    }

    async fn over_and_done(&mut self) -> Vec<Task> {
        self.page(read(None, true, None)).await.0
    }

    async fn one_open(&mut self) -> Task {
        let open = self.open().await;
        let [task] = &open[..] else {
            panic!("not one open task: {open:?}")
        };
        task.clone()
    }

    async fn read(&mut self, task: &TaskId) -> TaskRead {
        let read = ReadTask {
            task_id: task.clone(),
        };
        match self.client.ask(Command::ReadTask(read)).await {
            Reply::TaskRead(read) => read,
            other => panic!("not a task: {other:?}"),
        }
    }

    async fn pipa(&mut self) -> BotMade {
        self.makes("Pipa", "convites").await
    }

    /// A bot that the owner makes from the app.
    async fn makes(&mut self, name: &str, folder: &str) -> BotMade {
        let spaces = self.client.state().await.spaces.expect("spaces");
        let make = Command::MakeBot(MakeBot {
            space_id: spaces[0].space_id.clone(),
            name: text(name),
            job: text("Convites"),
            look: a_bot("b", "b", BotActivity::Idle).look,
            folder: FolderChoice::Fresh(FreshFolder {
                name: NewFolderName(folder.into()),
            }),
            acts: Acts::Directly,
            publishes: Publishes::AsksToSend,
            strength: Strength::Fastest,
            role: None,
        });
        match self.client.ask(make).await {
            Reply::BotMade(made) => made,
            other => panic!("no bot: {other:?}"),
        }
    }

    /// The owner removes a bot, once the computer is done with what it was asked of it before.
    async fn removes(&mut self, bot: &BotId) {
        let remove = Command::RemoveBot(RemoveBot {
            bot_id: bot.clone(),
        });
        let reply = loop {
            let reply = self.client.ask(remove.clone()).await;
            if reply != rejected(Why::Busy) {
                break reply;
            }
        };
        assert_eq!(reply, ACCEPTED);
    }

    /// What the engine was handed after the first `before`, once there is one more.
    async fn next(&self, before: usize) -> Body {
        self.world.hand.wait(before + 1).await[before].body.clone()
    }

    fn handed(&self) -> usize {
        self.world.hand.taken().len()
    }

    /// The next new try the engine is handed.
    async fn tried(&self, before: usize) -> GoOn {
        match self.next(before).await {
            Body::GoOn(go_on) => go_on,
            other => panic!("not a new try: {other:?}"),
        }
    }

    /// A few ticks go by, and the engine is handed nothing.
    async fn quiet(&self, before: usize) {
        tokio::time::sleep(Duration::from_millis(80)).await;
        let taken = self.world.hand.taken();
        assert!(taken.len() == before, "{:?}", &taken[before..]);
    }

    /// Bento's one turn whose end the service did not hear.
    async fn only_turn(&self) -> Turn {
        let mut turns = self.turns(bento(), "ch_bento").await;
        assert_eq!(turns.len(), 1, "{turns:?}");
        turns.remove(0)
    }

    async fn turns(&self, bot: BotId, channel: &str) -> Vec<Turn> {
        let turns = self.world.reports().open_turns(&bot, &ch(channel)).await;
        turns.expect("asked")
    }
}

// ---------- the switch ----------

#[tokio::test]
async fn without_an_engine_that_tells_of_turns_there_are_no_tasks() {
    let mut world = World::new().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "hi")).await, ACCEPTED);
    let taken = world.hand.wait(1).await;
    let Body::Message { message, .. } = &taken[0].body else {
        panic!("not a message")
    };
    let turn = turn(message, 1);
    for report in [
        began(&turn),
        steps(&turn, 0),
        ended(&turn, TurnEnd::Completed),
    ] {
        assert_eq!(world.report(report).await, Err(Refused::Unknown));
    }
    let open = world.reports().open_turns(&bento(), &ch("ch_bento")).await;
    assert_eq!(open, Ok(vec![]));
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM turns"), 0);
    assert_eq!(world.count("SELECT count(*) FROM tasks"), 0);
}

#[tokio::test]
async fn a_service_that_keeps_tasks_speaks_version_seven() {
    let world = World::with_tasks(None).await;
    let mut client = world.stranger("web").await;
    let hello = Command::Hello(Hello {
        contract_version: 7,
    });
    let Reply::Welcome(welcome) = client.ask(hello).await else {
        panic!("not welcomed")
    };
    assert_eq!(welcome.contract_version, 7);
    let state = client.state().await;
    let abilities = state.abilities.expect("abilities");
    assert_eq!(abilities[..], [Ability::Tasks, Ability::Attachments]);
    // It has no computer to ask, and says nothing of one.
    assert_eq!(state.computer, None);
    // What version 6 added is known, and there is no updater.
    assert_eq!(
        client.ask(Command::LookForUpdate).await,
        rejected(Why::NotOffered)
    );
    let seen = Command::DismissUpdateNotice(DismissUpdateNotice {
        notice_id: UpdateNoticeId("none".into()),
    });
    assert_eq!(client.ask(seen).await, ALREADY);
}

// ---------- a message that becomes a task ----------

#[tokio::test]
async fn a_message_becomes_a_task_when_the_bot_gives_its_steps() {
    let mut lab = Lab::new().await;
    let mut phone = lab.world.client("phone").await;
    let message = lab.writes("ch_bento", "mend the links").await;
    let turn = turn(&message, 1);
    lab.says(began(&turn)).await;
    assert_eq!(lab.open().await, [], "a message alone is no task");

    let sent = timestamp(&lab.world);
    lab.world.pass(MINUTE);
    let now = timestamp(&lab.world);
    lab.says(steps(&turn, 1)).await;
    let task = phone
        .event(|event| match event {
            Event::TaskChanged(changed) => Some((*changed.task).clone()),
            _ => None,
        })
        .await;
    let step = |text: &str, done_at: Option<&Timestamp>| TaskStep {
        text: support::text(text),
        done_at: done_at.cloned(),
    };
    let expected = Task {
        task_id: task.task_id.clone(),
        bot_id: bento(),
        channel_id: ch("ch_bento"),
        message_id: message.clone(),
        origin: TaskOrigin::Message,
        title: text("Mend the links"),
        state: TaskState::Running,
        steps: list(vec![
            step("Read", Some(&now)),
            step("Try", None),
            step("Mend", None),
            step("Look", None),
        ]),
        attempt: 1,
        created_at: sent,
        since: now.clone(),
        resumed_at: None,
        outcome: None,
    };
    assert_eq!(task, expected);
    assert_eq!(lab.one_open().await, expected);
    let read = lab.read(&task.task_id).await;
    assert_eq!(read.task, expected);
    assert_eq!(read.request.as_str(), "mend the links");

    // A step keeps the time it was done at, and the same word twice says nothing new.
    lab.world.pass(MINUTE);
    let later = timestamp(&lab.world);
    lab.says(steps(&turn, 2)).await;
    let position = lab.read(&task.task_id).await.position;
    lab.says(steps(&turn, 2)).await;
    lab.says(began(&turn)).await;
    let read = lab.read(&task.task_id).await;
    assert_eq!(read.position, position);
    let times: Vec<_> = read.task.steps.iter().map(|s| s.done_at.clone()).collect();
    assert_eq!(times, [Some(now.clone()), Some(later), None, None]);
    assert_eq!(read.task.since, now);

    lab.says(steps(&turn, 4)).await;
    lab.world.pass(MINUTE);
    lab.says(ended(&turn, TurnEnd::Completed)).await;
    assert_eq!(lab.open().await, []);
    let over = lab.over_and_done().await;
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].state, TaskState::Finished);
    assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
    assert_eq!(over[0].since, timestamp(&lab.world));
    // It never changes again, and an engine that says the end again hears that nobody waits for it.
    lab.refuses(ended(&turn, TurnEnd::Failed)).await;
    lab.refuses(steps(&turn, 1)).await;
    assert_eq!(lab.over_and_done().await, over);
}

#[tokio::test]
async fn a_message_without_steps_is_never_a_task() {
    let mut lab = Lab::new().await;
    for how in [
        TurnEnd::Completed,
        TurnEnd::Failed,
        TurnEnd::Cut,
        TurnEnd::Stopped,
        TurnEnd::Limit,
    ] {
        let message = lab.writes("ch_bento", "hello").await;
        let turn = turn(&message, 1);
        lab.says(began(&turn)).await;
        let handed = lab.handed();
        lab.says(ended(&turn, how)).await;
        lab.world.pass(HOUR * 2);
        lab.quiet(handed).await;
        assert_eq!(lab.turns(bento(), "ch_bento").await, []);
    }
    // One that is held waits for the owner, as before.
    let message = lab.writes("ch_bento", "hello").await;
    let handed = lab.handed();
    lab.says(ended(&turn(&message, 1), TurnEnd::Held)).await;
    lab.quiet(handed).await;
    assert_eq!(lab.turns(bento(), "ch_bento").await, [turn(&message, 1)]);
    assert_eq!(
        (lab.open().await, lab.over_and_done().await),
        (vec![], vec![])
    );
}

#[tokio::test]
async fn the_engine_can_ask_which_turns_have_no_end() {
    let mut lab = Lab::new().await;
    lab.world.hand.down(true);
    for words in ["one", "two"] {
        assert_eq!(lab.client.ask(post("ch_bento", words)).await, ACCEPTED);
    }
    // From when the owner wrote it, before the engine has it.
    let open = lab.turns(bento(), "ch_bento").await;
    assert_eq!(open.len(), 2);
    lab.world.hand.down(false);
    lab.again().await;
    assert_eq!(lab.turns(bento(), "ch_bento").await, open);
    lab.says(began(&open[0])).await;
    lab.says(ended(&open[0], TurnEnd::Completed)).await;
    assert_eq!(lab.turns(bento(), "ch_bento").await, open[1..]);
    assert_eq!(lab.turns(lola(), "ch_lola").await, []);
    // Another bot's word on it is nobody's.
    let other = lab.world.reports().report(&lola(), began(&open[1])).await;
    assert_eq!(other, Err(Refused::Unknown));
}

#[tokio::test]
async fn steps_that_cannot_be_shown_are_refused_and_change_nothing() {
    let mut lab = Lab::new().await;
    let (turn, task) = lab.task().await;
    let one = |text: RawText| vec![(text, false)];
    let long = "x".repeat(121);
    for bad in [
        given(&turn, " \n", one("a".into())),
        given(&turn, "two\nlines", one("a".into())),
        given(&turn, long.as_str(), one("a".into())),
        given(&turn, vec![0xff], one("a".into())),
        given(&turn, "t", one("\u{feff} ".into())),
        given(&turn, "t", one("two\u{2028}lines".into())),
        given(&turn, "t", one("two\u{2029}lines".into())),
        given(&turn, "t", one(long.as_str().into())),
        given(&turn, "t", one(vec![0xff].into())),
        given(&turn, "t", vec![("a".into(), true); 13]),
        given(&turn, "x".repeat(1 << 20), one("a".into())),
    ] {
        assert_eq!(lab.world.report(bad).await, Err(Refused::Invalid));
    }
    assert_eq!(lab.one_open().await, task);
    assert_eq!(lab.only_turn().await, turn);
    // At the bounds, and with none.
    let most = "é".repeat(120);
    let full = vec![(most.as_str().into(), true); 12];
    lab.says(given(&turn, most.as_str(), full)).await;
    assert_eq!(done(&lab.one_open().await), 12);
    lab.says(given(&turn, "t", vec![])).await;
    lab.says(ended(&turn, TurnEnd::Completed)).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Done)
    );
}

/// A turn goes on, and ends, whatever became of the steps in it.
#[tokio::test]
async fn a_turn_whose_steps_are_refused_still_ends() {
    let mut lab = Lab::new().await;
    let refused = |turn: &Turn| given(turn, "t", vec![("two\u{2028}lines".into(), true)]);
    // Its first steps: there is no task.
    let plain = turn(&lab.writes("ch_bento", "hello").await, 1);
    lab.says(began(&plain)).await;
    let answer = lab.world.report(refused(&plain)).await;
    assert_eq!(answer, Err(Refused::Invalid));
    assert_eq!(lab.only_turn().await, plain);
    lab.says(ended(&plain, TurnEnd::Completed)).await;
    assert_eq!(lab.turns(bento(), "ch_bento").await, []);
    // Later ones: the task ends by those it has.
    let (first, _) = lab.task().await;
    let answer = lab.world.report(refused(&first)).await;
    assert_eq!(answer, Err(Refused::Invalid));
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let waits = lab.one_open().await;
    assert_eq!(waits.state, suspended(SuspendReason::StepsLeft));
    assert_eq!(lab.turns(bento(), "ch_bento").await, []);
}

// ---------- steps left, and later messages ----------

#[tokio::test]
async fn a_task_with_steps_left_goes_on_with_the_owners_next_message() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let waits = lab.one_open().await;
    assert_eq!(waits.state, suspended(SuspendReason::StepsLeft));
    let handed = lab.handed();
    lab.world.pass(HOUR * 24);
    lab.quiet(handed).await;

    // The answer goes on with it, also when the bot gives no steps there.
    let second = turn(&lab.writes("ch_bento", "yes, those two").await, 1);
    assert_eq!(lab.one_open().await.state, waits.state);
    lab.says(began(&second)).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);
    lab.says(ended(&second, TurnEnd::Completed)).await;
    assert_eq!(lab.one_open().await.state, waits.state);

    let third = turn(&lab.writes("ch_bento", "all of them").await, 1);
    lab.says(began(&third)).await;
    lab.says(steps(&third, 4)).await;
    lab.says(ended(&third, TurnEnd::Completed)).await;
    assert_eq!(lab.open().await, []);
    let over = lab.over_and_done().await;
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].task_id, task.task_id);
    assert_eq!(over[0].message_id, first.message);
    assert_eq!((over[0].attempt, over[0].resumed_at.clone()), (1, None));
}

/// What the owner asked first is not done by that, and is not to end as done.
#[tokio::test]
async fn a_later_message_that_gives_steps_leaves_the_try_that_waits() {
    for (how, wait) in [(TurnEnd::Cut, MINUTE), (TurnEnd::Limit, HOUR)] {
        for handed_over in [false, true] {
            let mut lab = Lab::new().await;
            let (first, task) = lab.task().await;
            let second = turn(&lab.writes("ch_bento", "and the pictures").await, 1);
            let handed = lab.handed();
            lab.says(ended(&first, how)).await;
            if handed_over {
                lab.world.pass(wait);
            }
            // Before the try comes the word to stop.
            let at = handed + 1;
            if handed_over {
                lab.tried(at).await;
            }
            let waits = lab.one_open().await;
            for report in [
                began(&second),
                steps(&second, 3),
                steps(&second, 4),
                ended(&second, TurnEnd::Completed),
            ] {
                lab.says(report).await;
                assert_eq!(lab.one_open().await, waits);
            }
            assert_eq!(lab.over_and_done().await, []);
            if !handed_over {
                lab.world.pass(wait);
            }
            let tried = lab.tried(at).await;
            assert_eq!(tried.turn, turn(&first.message, 2));
            assert_eq!(tried.steps.iter().filter(|step| step.done).count(), 2);
            lab.says(began(&tried.turn)).await;
            lab.says(steps(&tried.turn, 4)).await;
            lab.says(ended(&tried.turn, TurnEnd::Completed)).await;
            let over = lab.over_and_done().await;
            assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
            assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
        }
    }
}

/// The engine holds the owner's answer until it is told that the bot may work, and nobody else would tell it.
#[tokio::test]
async fn an_answer_to_the_steps_left_that_the_engine_holds_is_let_go() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let answer = turn(&lab.writes("ch_bento", "all of them").await, 1);
    let handed = lab.handed();
    // Not while the owner has the bot paused.
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    lab.says(ended(&answer, TurnEnd::Held)).await;
    lab.quiet(handed).await;
    assert_eq!(lab.client.ask(resume(bento())).await, ACCEPTED);
    assert_eq!(lab.next(handed).await, Body::Resumed);

    lab.says(ended(&answer, TurnEnd::Held)).await;
    assert_eq!(lab.next(handed + 1).await, Body::Resumed);
    assert_eq!(lab.only_turn().await, answer);
    lab.says(steps(&answer, 4)).await;
    lab.says(ended(&answer, TurnEnd::Completed)).await;
    assert_eq!(lab.over_and_done().await.len(), 1);
}

/// What the owner wrote before the bot left steps is no word on those.
#[tokio::test]
async fn a_message_that_waited_already_is_no_answer_to_the_steps_left() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let second = turn(&lab.writes("ch_bento", "and the pictures").await, 1);
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let waits = lab.one_open().await;
    assert_eq!(waits.state, suspended(SuspendReason::StepsLeft));
    for report in [
        began(&second),
        steps(&second, 4),
        ended(&second, TurnEnd::Completed),
    ] {
        lab.says(report).await;
        assert_eq!(lab.one_open().await, waits);
    }
    let third = turn(&lab.writes("ch_bento", "all of them").await, 1);
    // Its steps say that the bot is at it, as its beginning does.
    lab.says(steps(&third, 4)).await;
    lab.says(ended(&third, TurnEnd::Completed)).await;
    let over = lab.over_and_done().await;
    assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
}

/// Two answers to the steps left, which the engine takes in either order, each over before the other begins. The second
/// is still the owner's word on them, also after a start of the service at any point.
#[tokio::test]
async fn an_answer_to_the_steps_left_stays_one_whatever_is_answered_before_it() {
    for (in_order, starts) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut lab = Lab::new().await;
        let (first, task) = lab.task().await;
        lab.says(ended(&first, TurnEnd::Completed)).await;
        let one = turn(&lab.writes("ch_bento", "all of them").await, 1);
        let other = turn(&lab.writes("ch_bento", "is it warm out?").await, 1);
        let (before, after) = if in_order { (one, other) } else { (other, one) };
        for report in [began(&before), ended(&before, TurnEnd::Completed)] {
            lab.says(report).await;
            if starts {
                lab.again().await;
            }
        }
        let waits = lab.one_open().await;
        assert_eq!(waits.state, suspended(SuspendReason::StepsLeft));
        lab.says(began(&after)).await;
        assert_eq!(lab.one_open().await.state, TaskState::Running);
        lab.says(steps(&after, 4)).await;
        lab.says(ended(&after, TurnEnd::Completed)).await;
        let over = lab.over_and_done().await;
        assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
        assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
        assert_eq!(lab.open().await, []);
    }
}

/// A task with a step left, two answers of the owner's to it, and the bot at the second one they wrote.
async fn at_the_second_answer() -> (Lab, Task, Turn, Turn) {
    let mut lab = Lab::new().await;
    let (task, three, four) = lab.second_answer().await;
    (lab, task, three, four)
}

/// An engine can hear late that an answer is over, and tell all of the next one before it. That one did the steps, and
/// they stay done, also when the engine or the service starts in between and all is told again.
#[tokio::test]
async fn an_answer_is_not_lost_when_the_end_of_the_one_before_is_told_after_it() {
    for starts in [false, true] {
        let (mut lab, task, three, four) = at_the_second_answer().await;
        let done = TurnEnd::Completed;
        for report in [began(&three), steps(&three, 4), ended(&three, done)] {
            lab.says(report).await;
            if starts {
                lab.again().await;
            }
        }
        let over = lab.over_and_done().await;
        assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
        assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
        for report in [began(&four), steps(&four, 2), ended(&four, done)] {
            lab.says(report).await;
        }
        assert_eq!(
            (lab.open().await, lab.over_and_done().await),
            (vec![], over)
        );
    }
}

/// The same when the next answer leaves a step as well. What the bot gave in the one before is older than that.
#[tokio::test]
async fn steps_of_an_earlier_answer_never_take_the_place_of_later_ones() {
    for starts in [false, true] {
        let (mut lab, _, three, four) = at_the_second_answer().await;
        for report in [steps(&four, 2), began(&four)] {
            lab.says(at(1, report)).await;
        }
        for report in [
            began(&three),
            steps(&three, 3),
            ended(&three, TurnEnd::Completed),
        ] {
            lab.says(at(2, report)).await;
        }
        if starts {
            lab.again().await;
        }
        let waits = lab.one_open().await;
        assert_eq!(
            (waits.state.clone(), done(&waits)),
            (suspended(SuspendReason::StepsLeft), 3)
        );
        for report in [
            began(&four),
            steps(&four, 2),
            ended(&four, TurnEnd::Completed),
        ] {
            lab.says(at(1, report)).await;
            assert_eq!(lab.one_open().await, waits);
        }
    }
}

/// The first answer was cut with a question open. The bot is at the next one, which leaves a step, and the owner's reply
/// has the first go on, which does all. It is the later one from then on, also when all is told again.
#[tokio::test]
async fn an_answer_that_goes_on_after_a_later_one_is_the_later_one() {
    for (starts, says_it_goes_on) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut lab = Lab::new().await;
        let (first, task) = lab.task().await;
        lab.says(ended(&first, TurnEnd::Completed)).await;
        let one = turn(&lab.writes("ch_bento", "do the rest").await, 1);
        let other = turn(&lab.writes("ch_bento", "how far is it?").await, 1);
        let told = [
            at(1, began(&one)),
            at(1, steps(&one, 2)),
            at(2, began(&other)),
            at(2, steps(&other, 3)),
            // Once more, and still of before the other.
            at(1, steps(&one, 2)),
            at(2, ended(&other, TurnEnd::Completed)),
        ];
        for report in told {
            lab.says(report).await;
            if starts {
                lab.again().await;
            }
        }
        let waits = lab.one_open().await;
        let left = suspended(SuspendReason::StepsLeft);
        assert_eq!((waits.state.clone(), done(&waits)), (left, 3));
        if says_it_goes_on {
            lab.says(at(3, began(&one))).await;
            assert_eq!(lab.one_open().await.state, TaskState::Running);
            lab.says(at(1, steps(&one, 2))).await;
            assert_eq!(done(&lab.one_open().await), 3);
        }
        lab.says(at(3, steps(&one, 4))).await;
        lab.says(at(3, ended(&one, TurnEnd::Completed))).await;
        let over = lab.over_and_done().await;
        assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
        assert_eq!(lab.open().await, []);
    }
}

/// The first answer met the limit, or was cut, before the engine told of either. So it does not say that this one began,
/// and the service hears of it after the next one, which did all.
#[tokio::test]
async fn an_earlier_answer_first_heard_of_late_does_not_take_the_task() {
    for (how, gives) in [TurnEnd::Limit, TurnEnd::Cut, TurnEnd::Failed]
        .into_iter()
        .flat_map(|how| [(how, true), (how, false)])
    {
        for told_late in [false, true] {
            let mut lab = Lab::new().await;
            let (first, task) = lab.task().await;
            lab.says(ended(&first, TurnEnd::Completed)).await;
            let one = turn(&lab.writes("ch_bento", "do the rest").await, 1);
            let other = turn(&lab.writes("ch_bento", "all of it, please").await, 1);
            let handed = lab.handed();
            lab.says(at(2, began(&other))).await;
            if gives {
                lab.says(at(1, steps(&one, 3))).await;
            }
            let mut rest = [
                at(1, ended(&one, how)),
                at(2, steps(&other, 4)),
                at(2, ended(&other, TurnEnd::Completed)),
            ];
            if told_late {
                rest.rotate_left(1);
            }
            for report in rest {
                lab.says(report).await;
            }
            assert_eq!(lab.open().await, [], "{how:?} {gives} {told_late}");
            let over = lab.over_and_done().await;
            assert_eq!((over.len(), &over[0].task_id), (1, &task.task_id));
            // The engine is not to go on with that one after all is done.
            let stops = usize::from(!told_late && how != TurnEnd::Failed);
            let taken = lab.world.hand.wait(handed + stops).await;
            let taken: Vec<_> = taken[handed..].iter().map(|it| it.body.clone()).collect();
            assert_eq!(taken, vec![stop(&one); stops], "{how:?} {gives}");
            lab.world.pass(HOUR);
            lab.quiet(handed + stops).await;
        }
    }
}

/// The engine goes on with the first answer after it was told as over, while the task is at the next one. It is heard all
/// the same: the task ends by it, and has no new try while the bot is there.
#[tokio::test]
async fn an_answer_that_goes_on_after_its_end_was_told_is_still_one() {
    for how in [TurnEnd::Cut, TurnEnd::Limit] {
        for next in [TurnEnd::Completed, TurnEnd::Failed] {
            let (mut lab, task, three, four) = at_the_second_answer().await;
            lab.says(at(2, began(&three))).await;
            lab.says(at(2, steps(&three, 3))).await;
            // The first one is `four`, which the bot came to before.
            lab.says(at(1, ended(&four, how))).await;
            lab.says(at(2, ended(&three, next))).await;
            let handed = lab.handed();
            lab.says(at(3, began(&four))).await;
            let shown = format!("{how:?} {next:?}");
            assert_eq!(lab.one_open().await.state, TaskState::Running, "{shown}");
            lab.world.pass(HOUR);
            lab.quiet(handed).await;
            lab.says(at(3, steps(&four, 4))).await;
            lab.says(at(3, ended(&four, TurnEnd::Completed))).await;
            let over = lab.over_and_done().await;
            assert_eq!(
                (over.len(), &over[0].task_id),
                (1, &task.task_id),
                "{shown}"
            );
        }
    }
}

/// The engine goes on with a cut answer after the next one, and both are heard at once. The bot is not stopped at it.
#[tokio::test]
async fn an_answer_that_goes_on_again_is_not_stopped_for_the_one_in_between() {
    let (lab, _, three, four) = at_the_second_answer().await;
    lab.says(at(1, began(&four))).await;
    lab.says(at(1, ended(&four, TurnEnd::Cut))).await;
    let handed = lab.handed();
    lab.says(at(2, began(&three))).await;
    lab.says(at(3, began(&four))).await;
    lab.says(at(2, ended(&three, TurnEnd::Failed))).await;
    lab.quiet(handed).await;
}

/// The bot goes on with a cut answer, and the owner stops the one that has the task. What the first gives then is a task
/// of its own, and has all its tries.
#[tokio::test]
async fn an_answer_that_outlives_its_task_begins_one_with_all_its_tries() {
    let (mut lab, _, three, four) = at_the_second_answer().await;
    lab.says(at(1, began(&four))).await;
    lab.says(at(1, ended(&four, TurnEnd::Cut))).await;
    lab.says(at(2, began(&three))).await;
    lab.says(at(2, steps(&three, 3))).await;
    lab.says(at(3, began(&four))).await;
    lab.says(at(2, ended(&three, TurnEnd::Stopped))).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Cancelled)
    );
    lab.says(at(3, steps(&four, 3))).await;
    lab.says(at(3, ended(&four, TurnEnd::Failed))).await;
    let task = lab.one_open().await;
    assert_eq!((task.state, task.attempt), (TaskState::Waiting, 2));
}

/// When the task has a new try instead, the engine is to go on with no other turn of it.
#[tokio::test]
async fn a_new_try_stops_each_turn_that_the_engine_may_go_on_with() {
    let (lab, _, three, four) = at_the_second_answer().await;
    lab.says(at(2, began(&three))).await;
    lab.says(at(2, steps(&three, 3))).await;
    lab.says(at(1, ended(&four, TurnEnd::Cut))).await;
    lab.says(at(2, ended(&three, TurnEnd::Failed))).await;
    let handed = lab.handed();
    lab.world.pass(MINUTE);
    assert_eq!(lab.next(handed).await, stop(&four));
    lab.tried(handed + 1).await;
    lab.refuses(began(&four)).await;
}

/// The conversation is deleted where the engine keeps it, so every message that waited there is said to be cut. The bot
/// was at one of them alone, and that is the only try it costs.
#[tokio::test]
async fn answers_that_the_bot_never_came_to_cost_no_try() {
    for first in [true, false] {
        let mut lab = Lab::new().await;
        let (turn_of_task, _) = lab.task().await;
        lab.says(ended(&turn_of_task, TurnEnd::Completed)).await;
        let mut answers = vec![];
        for words in ["all of them", "please", "is it warm out?"] {
            answers.push(turn(&lab.writes("ch_bento", words).await, 1));
        }
        lab.says(at(1, began(&answers[0]))).await;
        let cut = |of: &Turn| ended(of, TurnEnd::Cut);
        let mut cuts = vec![cut(&answers[0]), cut(&answers[1]), cut(&answers[2])];
        if !first {
            cuts.reverse();
        }
        let handed = lab.handed();
        for cut in cuts {
            lab.says(cut).await;
        }
        let waits = lab.one_open().await;
        assert_eq!((&waits.state, waits.attempt), (&TaskState::Waiting, 2));
        lab.world.pass(MINUTE);
        let steps_left = lab.next(handed + 3).await;
        assert!(matches!(steps_left, Body::GoOn(_)), "{steps_left:?}");
    }
}

/// The owner's only answer is lost before the bot comes to it, or all that are left once another one is over. The task goes
/// on at once, and their words are with the new try. They are with the next one as well, when that is lost too.
#[tokio::test]
async fn an_answer_that_the_bot_never_came_to_goes_with_a_new_try() {
    for (first, twice) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut lab = Lab::new().await;
        let (turn_of_task, task) = lab.task().await;
        lab.says(ended(&turn_of_task, TurnEnd::Completed)).await;
        let one = turn(&lab.writes("ch_bento", "do the rest").await, 1);
        let other = turn(&lab.writes("ch_bento", "and tell me how").await, 1);
        let handed = lab.handed();
        if first {
            lab.says(at(1, began(&one))).await;
        }
        lab.says(ended(&other, TurnEnd::Cut)).await;
        if twice {
            // As an engine says it that starts again.
            lab.says(ended(&other, TurnEnd::Cut)).await;
        }
        lab.quiet(handed).await;
        let (stops, words) = if first {
            lab.says(at(1, ended(&one, TurnEnd::Completed))).await;
            (vec![&other], "mend the links\n\nand tell me how")
        } else {
            lab.says(ended(&one, TurnEnd::Cut)).await;
            let words = "mend the links\n\ndo the rest\n\nand tell me how";
            (vec![&one, &other], words)
        };
        for (n, of) in stops.iter().enumerate() {
            assert_eq!(lab.next(handed + n).await, stop(of), "{first} {twice}");
        }
        let new = lab.tried(handed + stops.len()).await;
        assert_eq!((new.request.as_str(), new.turn.attempt), (words, 2));
        let waits = lab.one_open().await;
        assert_eq!((&waits.task_id, waits.attempt), (&task.task_id, 1));
        assert_eq!(waits.state, TaskState::Waiting);
        let handed = lab.handed();
        lab.says(ended(&new.turn, TurnEnd::Cut)).await;
        assert_eq!(lab.next(handed).await, stop(&new.turn));
        assert_eq!(lab.tried(handed + 1).await.request, words);
        assert_eq!(
            lab.read(&task.task_id).await.request.as_str(),
            "mend the links"
        );
    }
}

/// It is lost while the bot is paused. The new try waits until the owner has it go on.
#[tokio::test]
async fn an_answer_lost_during_a_pause_goes_with_a_new_try_after_it() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let answer = turn(&lab.writes("ch_bento", "do the rest").await, 1);
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    let handed = lab.handed();
    lab.says(ended(&answer, TurnEnd::Cut)).await;
    lab.quiet(handed).await;
    assert_eq!(lab.client.ask(resume(bento())).await, ACCEPTED);
    let is_there =
        |body: &Body| matches!(body, Body::GoOn(new) if new.request.ends_with("do the rest"));
    let taken = lab.world.hand.wait(handed + 2).await;
    let mut all: Vec<_> = taken[handed..].iter().map(|it| it.body.clone()).collect();
    if !all.iter().any(is_there) {
        all.push(lab.next(handed + 2).await);
    }
    assert!(all.iter().any(is_there), "{all:?}");
}

/// The same of a new try that waited there: the next one comes at once, and has the number of that one. An engine whose
/// provider never comes up would do that for ever. So from the fourth in a row on they count, and the task ends.
#[tokio::test]
async fn a_new_try_that_the_bot_never_came_to_is_made_again() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Failed)).await;
    let mut handed = lab.handed();
    lab.world.pass(MINUTE);
    let mut lost = lab.tried(handed).await.turn;
    for _ in 0..3 {
        handed = lab.handed();
        lab.says(ended(&lost, TurnEnd::Cut)).await;
        assert_eq!(lab.next(handed).await, stop(&lost));
        lost = lab.tried(handed + 1).await.turn;
        assert_eq!(lab.one_open().await.attempt, 2);
    }
    // The bot comes to one, which is cut, and the next are the first in a row again.
    lab.says(at(1, began(&lost))).await;
    lab.says(at(1, ended(&lost, TurnEnd::Cut))).await;
    for (attempt, wait) in [(3, Some(MINUTE * 5)), (3, None), (3, None), (3, None)] {
        handed = lab.handed();
        if let Some(wait) = wait {
            lab.world.pass(wait);
        } else {
            lab.says(ended(&lost, TurnEnd::Cut)).await;
        }
        assert_eq!(lab.next(handed).await, stop(&lost));
        lost = lab.tried(handed + 1).await.turn;
        assert_eq!(lab.one_open().await.attempt, attempt);
    }
    lab.says(ended(&lost, TurnEnd::Cut)).await;
    let over = lab.over_and_done().await;
    assert!(matches!(over[0].outcome, Some(TaskOutcome::Failed(_))));
}

/// The wait of such a one is that of any other that counts, over a start of the service too.
#[tokio::test]
async fn the_fourth_try_in_a_row_that_the_bot_never_came_to_counts() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let mut lost = turn(&lab.writes("ch_bento", "do the rest").await, 1);
    for _ in 0..4 {
        let handed = lab.handed();
        lab.says(ended(&lost, TurnEnd::Cut)).await;
        assert_eq!(lab.next(handed).await, stop(&lost));
        lost = lab.tried(handed + 1).await.turn;
        assert_eq!(lab.one_open().await.attempt, 1);
        lab.again().await;
    }
    let handed = lab.handed();
    lab.says(ended(&lost, TurnEnd::Cut)).await;
    lab.quiet(handed).await;
    let waits = lab.one_open().await;
    assert_eq!((waits.state, waits.attempt), (TaskState::Waiting, 2));
    lab.world.pass(MINUTE);
    assert_eq!(lab.next(handed).await, stop(&lost));
    assert!(lab.tried(handed + 1).await.request.ends_with("do the rest"));
}

/// The bot asks something in one answer and is at the next one as the owner pauses it. Once it is resumed, their reply has
/// the first go on. The bot is at that, so the task has no new try.
#[tokio::test]
async fn an_answer_that_goes_on_after_a_pause_has_the_task() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (_, three, four) = lab.second_answer().await;
    lab.says(at(1, began(&four))).await;
    lab.says(at(2, began(&three))).await;
    lab.says(at(2, steps(&three, 3))).await;
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    assert_eq!(lab.client.ask(resume(bento())).await, ACCEPTED);
    lab.says(at(3, began(&four))).await;
    let handed = lab.handed();
    lab.says(at(2, ended(&three, TurnEnd::Stopped))).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);
    lab.quiet(handed).await;
    lab.says(at(3, steps(&four, 4))).await;
    lab.says(at(3, ended(&four, TurnEnd::Completed))).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Done)
    );
}

/// The clock of the engine was set back between two tries. The service made the second one after the first, so it is the
/// later one all the same.
#[tokio::test]
async fn a_new_try_is_later_than_all_before_it_by_any_clock() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    lab.says(at(1000, began(&first))).await;
    lab.says(at(1000, steps(&first, 2))).await;
    lab.says(at(1000, ended(&first, TurnEnd::Failed))).await;
    let handed = lab.handed();
    lab.world.pass(MINUTE);
    let new = lab.tried(handed).await.turn;
    lab.says(at(500, began(&new))).await;
    lab.says(at(500, steps(&new, 3))).await;
    assert_eq!(done(&lab.one_open().await), 3);
    lab.says(at(500, steps(&new, 4))).await;
    lab.says(at(500, ended(&new, TurnEnd::Completed))).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Done)
    );
}

/// An engine that says when, and once does not: nothing tells that this one is later, so it takes neither the task nor
/// the place of the steps.
#[tokio::test]
async fn an_answer_with_no_time_takes_nothing_from_one_that_has_it() {
    let (mut lab, _, three, four) = at_the_second_answer().await;
    lab.says(at(5, began(&three))).await;
    lab.says(at(5, steps(&three, 3))).await;
    lab.says(steps(&four, 2)).await;
    assert_eq!(done(&lab.one_open().await), 3);
    lab.says(ended(&four, TurnEnd::Failed)).await;
    let task = lab.one_open().await;
    assert_eq!((task.state.clone(), done(&task)), (TaskState::Running, 3));
}

/// The engine holds the next answer at the usage limit as the end of the one before is told. The task goes over to it,
/// and has no new try beside it.
#[tokio::test]
async fn a_task_that_goes_over_to_an_answer_at_the_limit_waits_for_that() {
    for how in [TurnEnd::Completed, TurnEnd::Failed, TurnEnd::Cut] {
        let (mut lab, _, three, four) = at_the_second_answer().await;
        lab.says(began(&three)).await;
        lab.says(ended(&three, TurnEnd::LimitHeld)).await;
        lab.says(ended(&four, how)).await;
        let waits = suspended(SuspendReason::RateLimited);
        assert_eq!(lab.one_open().await.state, waits, "{how:?}");
        let handed = lab.handed();
        lab.world.pass(HOUR * 5);
        lab.quiet(handed).await;
        lab.says(began(&three)).await;
        assert_eq!(lab.one_open().await.state, TaskState::Running, "{how:?}");
        lab.says(steps(&three, 4)).await;
        lab.says(ended(&three, TurnEnd::Completed)).await;
        assert_eq!(lab.over_and_done().await.len(), 1, "{how:?}");
    }
}

/// The next answer has begun as the one before is told to be over. The task goes on with it at once, steps or not.
#[tokio::test]
async fn a_task_goes_over_to_an_answer_that_began_before_the_end_of_the_other() {
    for gives in [true, false] {
        let (mut lab, _, three, four) = at_the_second_answer().await;
        lab.says(began(&three)).await;
        lab.again().await;
        lab.says(ended(&four, TurnEnd::Completed)).await;
        assert_eq!(lab.one_open().await.state, TaskState::Running);
        if gives {
            lab.says(steps(&three, 4)).await;
        }
        lab.says(ended(&three, TurnEnd::Completed)).await;
        let left = lab.open().await;
        assert_eq!(left.len(), usize::from(!gives));
        assert!(
            left.iter()
                .all(|task| task.state == suspended(SuspendReason::StepsLeft))
        );
        assert_eq!(lab.over_and_done().await.len(), usize::from(gives));
    }
}

/// It goes over to no turn that is no answer to it, here or in another channel of the bot.
#[tokio::test]
async fn a_task_goes_over_to_nothing_but_an_answer_to_it() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (_, three, four) = lab.second_answer().await;
    let during = turn(&lab.writes("ch_bento", "and the pictures").await, 1);
    let spaces = lab.client.state().await.spaces.expect("spaces");
    let make = Command::MakeChannel(MakeChannel {
        space_id: spaces[0].space_id.clone(),
        name: text("Casa"),
        bot_ids: list(vec![bento(), lola()]),
    });
    let Reply::ChannelMade(made) = lab.client.ask(make).await else {
        panic!("no channel")
    };
    let before = lab.handed();
    let words = post(&made.channel_id.0, "hello");
    assert_eq!(lab.client.ask(words).await, ACCEPTED);
    let taken = lab.world.hand.wait(before + 2).await;
    let Body::Message { message, .. } = &taken[before].body else {
        panic!("not a message")
    };
    let elsewhere = turn(message, 1);
    for report in [
        began(&during),
        began(&elsewhere),
        ended(&four, TurnEnd::Completed),
    ] {
        lab.says(report).await;
    }
    let waits = lab.one_open().await;
    assert_eq!(waits.state, suspended(SuspendReason::StepsLeft));
    for report in [steps(&during, 4), steps(&elsewhere, 4)] {
        lab.says(report).await;
        let same = |task: &Task| task.task_id == waits.task_id;
        assert_eq!(lab.open().await.into_iter().find(same), Some(waits.clone()));
    }
    lab.says(ended(&during, TurnEnd::Completed)).await;
    lab.says(began(&three)).await;
    let is_at_it = |task: &Task| task.task_id == waits.task_id && task.state == TaskState::Running;
    assert!(lab.open().await.iter().any(is_at_it));
}

/// The owner paused the bot at the next answer. That was stopped, and the task does not go over to it.
#[tokio::test]
async fn a_task_does_not_go_over_to_an_answer_that_was_stopped_with_its_bot() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (_, three, four) = lab.second_answer().await;
    lab.says(began(&three)).await;
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    lab.says(ended(&four, TurnEnd::Completed)).await;
    lab.says(ended(&three, TurnEnd::Stopped)).await;
    let _ = lab.client.ask(resume(bento())).await;
    let waits = lab.one_open().await;
    assert_ne!(waits.outcome, Some(TaskOutcome::Cancelled));
    assert_ne!(waits.state, TaskState::Running);
}

/// The first answer ended badly, and the task is to have a new try. The bot comes to the next answer before that, or
/// before the bad end is told. The task goes on with that one, and the new try is called off, or all would be done twice.
#[tokio::test]
async fn the_next_answer_takes_the_place_of_the_new_try() {
    for how in [
        TurnEnd::Failed,
        TurnEnd::Cut,
        TurnEnd::Limit,
        TurnEnd::LimitHeld,
    ] {
        for (told_late, gives) in [(false, true), (true, true), (false, false)] {
            let shown = format!("{how:?} {told_late} {gives}");
            let (mut lab, task, three, four) = at_the_second_answer().await;
            let handed = lab.handed();
            let mut told = [ended(&four, how), began(&three)];
            if told_late {
                told.reverse();
            }
            for report in told {
                lab.says(report).await;
                lab.again().await;
            }
            assert_eq!(lab.one_open().await.state, TaskState::Running, "{shown}");
            if gives {
                lab.says(steps(&three, 4)).await;
            }
            lab.says(ended(&three, TurnEnd::Completed)).await;
            // Once all is done, what may still go on by itself is stopped.
            let stops = usize::from(gives && how != TurnEnd::Failed);
            let taken = lab.world.hand.wait(handed + stops).await;
            let taken: Vec<_> = taken[handed..].iter().map(|it| it.body.clone()).collect();
            assert_eq!(taken, vec![stop(&four); stops], "{shown}");
            let handed = lab.handed();
            lab.world.pass(HOUR);
            lab.quiet(handed).await;
            if gives {
                let over = lab.over_and_done().await;
                assert_eq!(
                    (over.len(), &over[0].task_id),
                    (1, &task.task_id),
                    "{shown}"
                );
                assert_eq!(over[0].outcome, Some(TaskOutcome::Done), "{shown}");
            } else {
                let left = lab.one_open().await.state;
                assert_eq!(left, suspended(SuspendReason::StepsLeft), "{shown}");
            }
        }
    }
}

/// The new try was handed over already, and waits behind the next answer.
#[tokio::test]
async fn a_new_try_that_did_not_begin_is_stopped_for_the_next_answer() {
    let (mut lab, _, three, four) = at_the_second_answer().await;
    lab.says(ended(&four, TurnEnd::Failed)).await;
    let handed = lab.handed();
    lab.world.pass(MINUTE);
    let new = lab.tried(handed).await.turn;
    lab.says(began(&three)).await;
    assert_eq!(lab.next(handed + 1).await, stop(&new));
    lab.again().await;
    lab.refuses(began(&new)).await;
    lab.refuses(steps(&new, 4)).await;
    lab.says(steps(&three, 4)).await;
    lab.says(ended(&three, TurnEnd::Completed)).await;
    assert_eq!(lab.over_and_done().await.len(), 1);
}

/// The bot is at the new try. It comes to the next answer after it, and the steps of each count.
#[tokio::test]
async fn an_answer_after_the_new_try_goes_on_with_the_task() {
    for told_late in [false, true] {
        let (mut lab, _, three, four) = at_the_second_answer().await;
        lab.says(ended(&four, TurnEnd::Failed)).await;
        let handed = lab.handed();
        lab.world.pass(MINUTE);
        let new = lab.tried(handed).await.turn;
        lab.says(began(&new)).await;
        lab.says(steps(&new, 3)).await;
        let over = ended(&new, TurnEnd::Completed);
        if !told_late {
            lab.says(over.clone()).await;
        }
        lab.says(began(&three)).await;
        lab.says(steps(&three, 4)).await;
        if told_late {
            lab.says(over).await;
        }
        lab.says(ended(&three, TurnEnd::Completed)).await;
        assert_eq!(lab.over_and_done().await.len(), 1);
        assert_eq!(lab.open().await, []);
    }
}

/// The owner cancels the task while an answer to it still waits. The bot gets the answer all the same, and what it then
/// does is not hidden: it is a task of its own.
#[tokio::test]
async fn an_answer_to_a_task_that_was_cancelled_makes_one_of_its_own() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let answer = turn(&lab.writes("ch_bento", "do the rest").await, 1);
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    lab.says(began(&answer)).await;
    lab.says(steps(&answer, 3)).await;
    let own = lab.one_open().await;
    assert_ne!(own.task_id, task.task_id);
    assert_eq!(
        (own.message_id, own.state),
        (answer.message, TaskState::Running)
    );
}

/// What the owner writes while the bot is at their answer is about something else.
#[tokio::test]
async fn a_message_written_during_an_answer_to_the_steps_left_is_none() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let answer = turn(&lab.writes("ch_bento", "the third one").await, 1);
    lab.says(began(&answer)).await;
    let later = turn(&lab.writes("ch_bento", "and the pictures").await, 1);
    lab.says(ended(&answer, TurnEnd::Completed)).await;
    let waits = lab.one_open().await;
    for report in [began(&later), steps(&later, 4)] {
        lab.says(report).await;
        assert_eq!(lab.one_open().await, waits);
    }
}

/// The other answer did all of it, so what the bot says of its steps once more is of a task that is over.
#[tokio::test]
async fn an_answer_to_steps_that_another_one_did_makes_no_task() {
    for in_order in [true, false] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        lab.says(ended(&first, TurnEnd::Completed)).await;
        let one = turn(&lab.writes("ch_bento", "all of them").await, 1);
        let other = turn(&lab.writes("ch_bento", "please").await, 1);
        let (before, after) = if in_order { (one, other) } else { (other, one) };
        lab.says(began(&before)).await;
        lab.says(steps(&before, 4)).await;
        lab.says(ended(&before, TurnEnd::Completed)).await;
        let over = lab.over_and_done().await;
        assert_eq!(over.len(), 1);
        for report in [
            began(&after),
            steps(&after, 3),
            steps(&after, 4),
            ended(&after, TurnEnd::Completed),
        ] {
            lab.says(report).await;
            assert_eq!(
                (lab.open().await, lab.over_and_done().await),
                (vec![], over.clone())
            );
        }
        // What they write from now on can be one.
        lab.task().await;
        assert_eq!(lab.open().await.len(), 1);
    }
}

/// The engine holds an answer while the bot is at another one, and nobody else would let it go on.
#[tokio::test]
async fn an_answer_that_the_engine_holds_behind_another_one_is_let_go() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, _) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let held = turn(&lab.writes("ch_bento", "all of them").await, 1);
    let other = turn(&lab.writes("ch_bento", "is it warm out?").await, 1);
    lab.says(began(&other)).await;
    let handed = lab.handed();
    lab.says(ended(&held, TurnEnd::Held)).await;
    assert_eq!(lab.next(handed).await, Body::Resumed);
}

#[tokio::test]
async fn a_later_message_that_gives_none_leaves_the_try_that_waits() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let second = turn(&lab.writes("ch_bento", "what time is it?").await, 1);
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    lab.says(began(&second)).await;
    lab.says(ended(&second, TurnEnd::Completed)).await;
    assert_eq!(lab.one_open().await.state, TaskState::Waiting);
    lab.world.pass(MINUTE);
    assert_eq!(lab.tried(handed + 1).await.turn, turn(&first.message, 2));
}

#[tokio::test]
async fn the_next_message_after_a_task_begins_another() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    lab.says(steps(&first, 4)).await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let (_, other) = lab.task().await;
    assert_ne!(other.task_id, task.task_id);
    assert_eq!(lab.open().await.len(), 1);
}

// ---------- the tries ----------

#[tokio::test]
async fn a_task_that_fails_is_tried_three_times_in_all() {
    for (how, why) in [
        (TurnEnd::Failed, TaskFailure::BotFailed),
        (TurnEnd::Cut, TaskFailure::Interrupted),
    ] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let mut handed = lab.handed();
        let mut last = first.clone();
        for (attempt, wait) in [(2, MINUTE), (3, MINUTE * 5)] {
            lab.says(ended(&last, how)).await;
            let waits = lab.one_open().await;
            assert_eq!(
                (&waits.state, waits.attempt),
                (&TaskState::Waiting, attempt)
            );
            lab.world.pass(wait - Duration::from_secs(1));
            lab.quiet(handed).await;
            // The wait is on the disk.
            lab.again().await;
            if how == TurnEnd::Cut {
                // An engine that starts has the time to say what became of the turn.
                lab.world.pass(MINUTE - Duration::from_secs(1));
                lab.quiet(handed).await;
            }
            lab.world.pass(Duration::from_secs(1));
            if how == TurnEnd::Cut {
                // An engine that went on with it after all is to stop.
                assert_eq!(lab.next(handed).await, stop(&last));
                handed += 1;
            }
            let tried = lab.tried(handed).await;
            handed += 1;
            let done = attempt as usize;
            let step = |(at, text): (usize, &&str)| (text.to_string(), at < done);
            let expected: Vec<_> = STEPS.iter().enumerate().map(step).collect();
            let got: Vec<_> = tried
                .steps
                .iter()
                .map(|s| (s.text.clone(), s.done))
                .collect();
            assert_eq!(got, expected);
            assert_eq!(tried.request, "mend the links");
            assert_eq!(tried.channel, ch("ch_bento"));
            assert_eq!(tried.turn, turn(&first.message, attempt));
            // The word of an old try changes nothing.
            for old in [
                began(&last),
                steps(&last, 4),
                ended(&last, TurnEnd::Completed),
            ] {
                lab.refuses(old).await;
            }
            assert_eq!(lab.only_turn().await, tried.turn);
            assert_eq!(lab.one_open().await.state, TaskState::Waiting);
            lab.says(began(&tried.turn)).await;
            let runs = lab.one_open().await;
            assert_eq!((&runs.state, runs.attempt), (&TaskState::Running, attempt));
            assert_eq!(runs.resumed_at, Some(timestamp(&lab.world)));
            lab.says(steps(&tried.turn, done + 1)).await;
            last = tried.turn;
        }
        lab.says(ended(&last, how)).await;
        assert_eq!(lab.open().await, []);
        let over = lab.over_and_done().await;
        assert_eq!((over.len(), over[0].attempt), (1, 3));
        assert_eq!(over[0].outcome, failed(why, Some(false)));
        if how == TurnEnd::Cut {
            assert_eq!(lab.next(handed).await, stop(&last));
            handed += 1;
        }
        lab.refuses(began(&last)).await;
        lab.world.pass(HOUR);
        lab.quiet(handed).await;
    }
}

/// An engine can go on by itself with a turn that it gave up as cut. Until there is a new try, that is the one.
#[tokio::test]
async fn a_cut_turn_that_the_engine_goes_on_with_gets_no_second_try() {
    for late in [
        began as fn(&Turn) -> Report,
        |turn| steps(turn, 3),
        |turn| ended(turn, TurnEnd::Completed),
    ] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let handed = lab.handed();
        lab.says(ended(&first, TurnEnd::Cut)).await;
        let waits = lab.one_open().await;
        assert_eq!(waits.state, TaskState::Waiting);
        lab.world.pass(MINUTE / 2);
        // The engine is told of the turn as it starts, and says all it knows once more. That is nothing new.
        lab.again().await;
        assert_eq!(lab.only_turn().await, first);
        lab.says(steps(&first, 2)).await;
        lab.says(ended(&first, TurnEnd::Cut)).await;
        assert_eq!(lab.one_open().await, waits);

        let word = late(&first);
        let is_over = matches!(word, Report::Ended { .. });
        lab.says(word).await;
        let one = lab.one_open().await;
        if is_over {
            assert_eq!(one.state, suspended(SuspendReason::StepsLeft));
        } else {
            // The owner saw the second try announced, and this is it.
            assert_eq!((&one.state, one.attempt), (&TaskState::Running, 2));
            assert_eq!(one.resumed_at, Some(timestamp(&lab.world)));
            lab.world.pass(HOUR);
            lab.quiet(handed).await;
            lab.says(steps(&first, 4)).await;
            lab.says(ended(&first, TurnEnd::Completed)).await;
            assert_eq!(lab.over_and_done().await.len(), 1);
        }
        lab.world.pass(HOUR);
        lab.quiet(handed).await;
        assert_eq!(lab.turns(bento(), "ch_bento").await, []);
    }
}

/// The engine went on with it and ended it where the service could not hear, which is not to be done once more.
#[tokio::test]
async fn what_became_of_a_cut_turn_is_heard_before_its_new_try() {
    let ends = |turn: &Turn| [steps(turn, 4), ended(turn, TurnEnd::Completed)];
    // The service was down.
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let mut handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    lab.world.stop().await;
    lab.world.pass(HOUR);
    lab.world.start().await;
    lab.client = lab.world.client("web").await;
    lab.world.pass(MINUTE - Duration::from_secs(1));
    lab.quiet(handed).await;
    for report in ends(&first) {
        lab.says(report).await;
    }
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
    assert_eq!(lab.over_and_done().await.len(), 1);

    // The computer was out of reach.
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    for is_heard in [true, false] {
        let (first, _) = lab.task().await;
        handed = lab.handed();
        out_of_reach(&tower, &mut lab, false).await;
        lab.says(ended(&first, TurnEnd::Cut)).await;
        lab.world.pass(HOUR);
        out_of_reach(&tower, &mut lab, true).await;
        lab.world.pass(MINUTE - Duration::from_secs(1));
        lab.quiet(handed).await;
        if is_heard {
            for report in ends(&first) {
                lab.says(report).await;
            }
            assert_eq!(lab.over_and_done().await.len(), 1);
            continue;
        }
        lab.world.pass(Duration::from_secs(1));
        assert_eq!(lab.next(handed).await, stop(&first));
        let tried = lab.tried(handed + 1).await.turn;
        assert_eq!(tried, turn(&first.message, 2));
        assert_eq!(lab.one_open().await.attempt, 1);
    }
}

/// The hour at the limit is over while the computer is away, and the engine went on with the turn there.
#[tokio::test]
async fn what_became_of_a_turn_at_the_limit_is_heard_once_the_computer_is_back() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    for is_heard in [true, false] {
        let (first, _) = lab.task().await;
        let handed = lab.handed();
        lab.says(ended(&first, TurnEnd::Limit)).await;
        out_of_reach(&tower, &mut lab, false).await;
        lab.world.pass(HOUR);
        let away = suspended(SuspendReason::ServerOffline);
        while lab.one_open().await.state != away {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        lab.quiet(handed).await;
        out_of_reach(&tower, &mut lab, true).await;
        lab.world.pass(MINUTE - Duration::from_secs(1));
        lab.quiet(handed).await;
        if is_heard {
            lab.says(steps(&first, 4)).await;
            lab.says(ended(&first, TurnEnd::Completed)).await;
            assert_eq!(lab.over_and_done().await.len(), 1);
            continue;
        }
        lab.world.pass(Duration::from_secs(1));
        assert_eq!(lab.next(handed).await, stop(&first));
        let tried = lab.tried(handed + 1).await.turn;
        assert_eq!(tried, turn(&first.message, 2));
        assert_eq!(lab.one_open().await.attempt, 1);
    }
}

/// The computer stops a bot for what it changes, and the engine can say so once the change is over.
#[tokio::test]
async fn an_edit_of_the_bot_is_no_fault_of_its_task() {
    for how in [TurnEnd::Stopped, TurnEnd::Cut, TurnEnd::Failed] {
        let tower = Tower::whole();
        let mut lab = Lab::with(&tower).await;
        let pipa = lab.pipa().await;
        let message = lab.writes(&pipa.channel_id.0, "do it").await;
        let first = turn(&message, 1);
        let reports = lab.world.reports();
        for report in [began(&first), steps(&first, 1)] {
            assert_eq!(reports.report(&pipa.bot_id, report).await, Ok(()));
        }
        let mut handed = lab.handed();
        let edit = Command::EditBot(EditBot {
            publishes: Some(Publishes::AsksAlways),
            ..an_edit(&pipa.bot_id)
        });
        assert_eq!(lab.client.ask(edit).await, ACCEPTED);
        let end = ended(&first, how);
        assert_eq!(reports.report(&pipa.bot_id, end).await, Ok(()));
        handed += usize::from(how == TurnEnd::Cut);
        assert_eq!(lab.tried(handed).await.turn, turn(&message, 2));
        assert_eq!(lab.one_open().await.attempt, 1);
    }
}

/// A task of Pipa's at its second step of four, and the edit that has the bot go to another folder.
async fn about_to_move(lab: &mut Lab) -> (BotMade, Turn, CommandEnvelope) {
    let pipa = lab.pipa().await;
    let message = lab.writes(&pipa.channel_id.0, "mend the links").await;
    let first = turn(&message, 1);
    let reports = lab.world.reports();
    for report in [began(&first), steps(&first, 2)] {
        assert_eq!(reports.report(&pipa.bot_id, report).await, Ok(()));
    }
    let edit = envelope(Command::EditBot(EditBot {
        folder: Some(use_folder("Projetos/notas")),
        ..an_edit(&pipa.bot_id)
    }));
    (pipa, first, edit)
}

fn is_moved(body: &Body) -> bool {
    matches!(body, Body::Moved(_))
}

/// A task that waits moves with its bot. Its new try goes to the new folder, once, and is its one end.
#[tokio::test]
async fn a_task_that_waits_goes_on_in_the_other_folder() {
    #[derive(Debug, PartialEq)]
    enum Waits {
        ForItsTry,
        AtTheLimit,
        /// The engine did not take the new try yet.
        HandedOver,
    }
    for waits in [Waits::ForItsTry, Waits::AtTheLimit, Waits::HandedOver] {
        let tower = Tower::whole();
        let mut lab = Lab::with(&tower).await;
        let (pipa, first, edit) = about_to_move(&mut lab).await;
        let handed = lab.handed();
        let at_the_limit = waits == Waits::AtTheLimit;
        let how = if at_the_limit {
            TurnEnd::Limit
        } else {
            TurnEnd::Failed
        };
        lab.says_of(&pipa, ended(&first, how)).await;
        if waits == Waits::HandedOver {
            lab.world.hand.down(true);
            // The message was one already.
            let before = lab.world.hand.tries().len();
            lab.world.pass(MINUTE);
            lab.world.hand.wait_tries(before + 1).await;
        }
        assert_eq!(lab.client.ask_with(&edit).await, ACCEPTED, "{waits:?}");
        lab.world.hand.down(false);
        assert!(is_moved(&lab.next(handed).await), "{waits:?}");
        let mut at = handed + 1;
        let open = lab.turns(pipa.bot_id.clone(), &pipa.channel_id.0).await;
        let expected = match waits {
            Waits::ForItsTry => vec![],
            Waits::AtTheLimit => vec![first.clone()],
            Waits::HandedOver => vec![turn(&first.message, 2)],
        };
        assert_eq!(open, expected, "{waits:?}");
        if waits != Waits::HandedOver {
            lab.quiet(at).await;
            lab.world.pass(HOUR);
        }
        if at_the_limit {
            let stops = Body::Stop {
                channel: pipa.channel_id.clone(),
                turn: first.clone(),
            };
            assert_eq!(lab.next(at).await, stops);
            at += 1;
        }
        let second = lab.tried(at).await.turn;
        assert_eq!(second, turn(&first.message, 2), "{waits:?}");
        for report in [
            began(&second),
            steps(&second, 4),
            ended(&second, TurnEnd::Completed),
        ] {
            lab.says_of(&pipa, report).await;
        }
        lab.world.pass(HOUR);
        lab.quiet(at + 1).await;
        let over = lab.over_and_done().await;
        assert_eq!(over.len(), 1, "{waits:?}");
        assert_eq!(over[0].outcome, Some(TaskOutcome::Done), "{waits:?}");
    }
}

/// The turn is stopped for the move, and the engine says so before it hears that the bot went. The message then goes
/// along with the bot, and begins the same turn there: so the turn is still open, and there is no try beside it. When
/// it does not begin there, it is stopped before the new try.
#[tokio::test]
async fn a_turn_that_a_move_stops_is_never_done_beside_its_new_try() {
    for how in [TurnEnd::Cut, TurnEnd::Stopped, TurnEnd::Failed] {
        for heard_late in [false, true] {
            for goes_along in [true, false] {
                let at = format!("{how:?}, late: {heard_late}, goes along: {goes_along}");
                let tower = Tower::whole();
                let mut lab = Lab::with(&tower).await;
                let (pipa, first, edit) = about_to_move(&mut lab).await;
                let handed = lab.handed();
                tower.late(true);
                lab.client.send(&edit).await;
                let asked = Question::GoTo(pipa.bot_id.clone());
                tower.until_asked(&asked, 1).await;
                let channel = &pipa.channel_id;
                let open = lab.turns(pipa.bot_id.clone(), &channel.0).await;
                assert_eq!(open, std::slice::from_ref(&first), "{at}");
                if heard_late {
                    // The engine did not take the word of the move yet.
                    lab.world.hand.down(true);
                } else {
                    lab.says_of(&pipa, ended(&first, how)).await;
                }
                tower.late(false);
                assert_eq!(
                    lab.client.reply_to(&edit.command_id).await,
                    ACCEPTED,
                    "{at}"
                );
                if heard_late {
                    lab.says_of(&pipa, ended(&first, how)).await;
                }
                let open = lab.turns(pipa.bot_id.clone(), &channel.0).await;
                assert!(
                    heard_late || open == std::slice::from_ref(&first),
                    "{at}: {open:?}"
                );
                lab.world.hand.down(false);
                if goes_along && !heard_late {
                    assert!(is_moved(&lab.next(handed).await), "{at}");
                    lab.world.pass(MINUTE - Duration::from_secs(1));
                    lab.quiet(handed + 1).await;
                    for report in [
                        began(&first),
                        steps(&first, 4),
                        ended(&first, TurnEnd::Completed),
                    ] {
                        lab.says_of(&pipa, report).await;
                    }
                    lab.world.pass(HOUR);
                    lab.quiet(handed + 1).await;
                    let over = lab.over_and_done().await;
                    assert_eq!(over.len(), 1, "{at}");
                    assert_eq!((over[0].attempt, done(&over[0])), (1, 4), "{at}");
                    continue;
                }
                lab.world.pass(MINUTE);
                let taken = lab.world.hand.wait(handed + 3).await;
                let bodies: Vec<_> = taken[handed..].iter().map(|d| d.body.clone()).collect();
                let stops = Body::Stop {
                    channel: channel.clone(),
                    turn: first.clone(),
                };
                // Before the word of the move, a stop has the engine leave the message where it was.
                let stop = bodies.iter().position(|body| *body == stops);
                let tried = bodies.iter().position(
                    |body| matches!(body, Body::GoOn(on) if on.turn == turn(&first.message, 2)),
                );
                assert!(stop.is_some() && stop < tried, "{at}: {bodies:?}");
                assert_eq!(tried, Some(2), "{at}: {bodies:?}");
                assert_eq!(lab.one_open().await.attempt, 1, "{at}");
            }
        }
    }
}

/// The owner cancels the task while the bot is on its way, before or after the engine says that its turn was stopped. It
/// does not come back as one that was cut.
#[tokio::test]
async fn a_task_cancelled_during_a_move_gets_no_try() {
    for heard_first in [true, false] {
        let tower = Tower::whole();
        let mut lab = Lab::with(&tower).await;
        let (pipa, first, edit) = about_to_move(&mut lab).await;
        let handed = lab.handed();
        tower.late(true);
        lab.client.send(&edit).await;
        let asked = Question::GoTo(pipa.bot_id.clone());
        tower.until_asked(&asked, 1).await;
        let end = ended(&first, TurnEnd::Stopped);
        if heard_first {
            lab.says_of(&pipa, end.clone()).await;
        }
        let task = lab.one_open().await;
        assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
        let reports = lab.world.reports();
        let late = reports.report(&pipa.bot_id, end).await;
        assert_eq!(late, Err(Refused::Unknown), "{heard_first}");
        tower.late(false);
        assert_eq!(lab.client.reply_to(&edit.command_id).await, ACCEPTED);
        assert!(is_moved(&lab.next(handed).await), "{heard_first}");
        // Its message may have gone along.
        let stops = Body::Stop {
            channel: pipa.channel_id.clone(),
            turn: first,
        };
        assert_eq!(lab.next(handed + 1).await, stops, "{heard_first}");
        lab.world.pass(HOUR);
        lab.quiet(handed + 2).await;
        let over = lab.over_and_done().await;
        assert_eq!(over.len(), 1, "{heard_first}");
        assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    }
}

/// Where the service is killed, in the units of work in which a move and a task meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Meets {
    /// The computer is to be asked for the move.
    Asked,
    /// The engine says that the turn is over.
    Ended,
    /// The bot is in its new folder.
    Gone,
    /// The new try is made.
    Tried,
}

/// The next process does the task once more at most, after a stop when the turn before may have gone along, and it has
/// one end. The owner and the engine say again what they got no answer to.
async fn killed_as_they_meet(at: Meets, step: Step, how: TurnEnd) {
    let shown = format!("{at:?}, {step:?}, {how:?}");
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (pipa, first, edit) = about_to_move(&mut lab).await;
    let handed = lab.handed();
    let end = ended(&first, how);
    tower.late(true);
    let mut left = None;
    for now in [Meets::Asked, Meets::Ended, Meets::Gone, Meets::Tried] {
        let dies = now == at;
        if dies {
            lab.world.gate.walk();
        }
        let wrote = match now {
            Meets::Asked => {
                lab.client.send(&edit).await;
                "SELECT count(*) FROM changes"
            }
            Meets::Ended => {
                let (reports, bot, end) = (lab.world.reports(), pipa.bot_id.clone(), end.clone());
                let said = tokio::spawn(async move { reports.report(&bot, end).await });
                if !dies {
                    assert_eq!(said.await.expect("said"), Ok(()), "{shown}");
                }
                "SELECT count(*) FROM tasks WHERE wait = 'try'"
            }
            Meets::Gone => {
                tower.late(false);
                "SELECT count(*) FROM app_bots WHERE generation = 2"
            }
            Meets::Tried => {
                lab.world.pass(MINUTE);
                "SELECT count(*) FROM turns WHERE attempt = 2"
            }
        };
        if dies {
            left = Some(lab.world.killed_at(step, wrote).await);
            break;
        }
        match now {
            Meets::Asked => {
                let asked = Question::GoTo(pipa.bot_id.clone());
                tower.until_asked(&asked, 1).await;
            }
            Meets::Gone => {
                assert!(is_moved(&lab.next(handed).await), "{shown}");
            }
            _ => {}
        }
    }
    let mut next = left.expect("it was killed");
    // What the dead one was still to do is never done.
    lab.world.gate.freeze();
    let before = lab.world.hand.taken().split_off(handed);
    tower.late(false);
    next.start().await;
    let mut lab_after = Lab::over(next).await;
    let again = lab_after.client.ask_with(&edit).await;
    assert!(again == ACCEPTED || again == ALREADY, "{shown}: {again:?}");
    let was_heard =
        at > Meets::Ended || at == Meets::Ended && matches!(step, Step::Committed | Step::Told);
    if !was_heard {
        // Whoever followed the bot in its old folder is gone: this is said by the move, of a turn that stays there.
        lab_after.says_of(&pipa, end).await;
    }
    let second = turn(&first.message, 2);
    let is_try = |body: &Body| matches!(body, Body::GoOn(on) if on.turn == second);
    let stops = Body::Stop {
        channel: pipa.channel_id.clone(),
        turn: first.clone(),
    };
    let bodies = soon(async {
        loop {
            let taken = before.iter().cloned().chain(lab_after.world.hand.taken());
            let bodies: Vec<_> = taken.map(|delivery| delivery.body).collect();
            if bodies.iter().any(is_try) {
                break bodies;
            }
            lab_after.world.pass(MINUTE);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    let tried = bodies.iter().position(is_try);
    if was_heard {
        let stop = bodies.iter().position(|body| *body == stops);
        assert!(stop.is_some() && stop < tried, "{shown}: {bodies:?}");
    }
    let moved = bodies.iter().position(is_moved);
    assert!(moved.is_some() && moved < tried, "{shown}: {bodies:?}");
    for report in [
        began(&second),
        steps(&second, 4),
        ended(&second, TurnEnd::Completed),
    ] {
        lab_after.says_of(&pipa, report).await;
    }
    lab_after.world.pass(HOUR);
    let count = lab_after.handed();
    lab_after.quiet(count).await;
    let over = lab_after.over_and_done().await;
    assert_eq!(over.len(), 1, "{shown}");
    assert_eq!(over[0].outcome, Some(TaskOutcome::Done), "{shown}");
    lab_after.world.stop().await;
    for (sql, expected) in [
        ("SELECT count(*) FROM turns", 0),
        ("SELECT count(*) FROM changes", 0),
        ("SELECT sum(turns) FROM tasks", 2),
        (
            "SELECT count(*) FROM events WHERE event ->> '$.task.state.state' = 'finished'",
            1,
        ),
    ] {
        assert_eq!(lab_after.world.count(sql), expected, "{shown}: {sql}");
    }
    lab.world.gate.thaw();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kill_at_any_step_of_a_move_leaves_its_task_done_once() {
    use Step::{Applied, Begun, Committed, Told};
    let mut running = tokio::task::JoinSet::new();
    for at in [Meets::Asked, Meets::Ended, Meets::Gone, Meets::Tried] {
        for step in [Begun, Applied, Committed, Told] {
            for how in [TurnEnd::Cut, TurnEnd::Stopped] {
                if running.len() == 8 {
                    running.join_next().await.expect("one").expect("a run");
                }
                running.spawn(killed_as_they_meet(at, step, how));
            }
        }
    }
    while let Some(ran) = running.join_next().await {
        ran.expect("a run");
    }
}

/// The try that was announced is counted once, however often the engine goes on with the turn before it.
#[tokio::test]
async fn a_turn_that_is_cut_twice_counts_once() {
    for how in [TurnEnd::Cut, TurnEnd::Failed] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let handed = lab.handed();
        for again in [TurnEnd::Cut, how] {
            lab.says(began(&first)).await;
            lab.says(ended(&first, again)).await;
            let waits = lab.one_open().await;
            assert_eq!((&waits.state, waits.attempt), (&TaskState::Waiting, 2));
        }
        lab.world.pass(MINUTE - Duration::from_secs(1));
        lab.quiet(handed).await;
        lab.world.pass(Duration::from_secs(1));
        // One that is closed has nothing to stop.
        let at = handed + usize::from(how == TurnEnd::Cut);
        let tried = lab.tried(at).await.turn;
        assert_eq!(tried, turn(&first.message, 2));
        lab.says(began(&tried)).await;
        lab.says(ended(&tried, TurnEnd::Failed)).await;
        assert_eq!(lab.one_open().await.attempt, 3);
    }
}

/// A turn that began and was cut while the engine's side was off is said to be cut, and when it began.
#[tokio::test]
async fn a_turn_that_is_cut_with_no_word_of_its_beginning_had_begun() {
    // A new try: it counts, and what it wrote is not known.
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let mut handed = lab.handed();
    let mut last = first.clone();
    for (attempt, wait) in [(2, MINUTE), (3, MINUTE * 5)] {
        lab.says(at(1, ended(&last, TurnEnd::Cut))).await;
        let waits = lab.one_open().await;
        assert_eq!(
            (&waits.state, waits.attempt),
            (&TaskState::Waiting, attempt)
        );
        lab.world.pass(wait);
        assert_eq!(lab.next(handed).await, stop(&last));
        last = lab.tried(handed + 1).await.turn;
        handed += 2;
    }
    lab.world.wrote("why", 0, "The disk is full").await;
    lab.says(at(1, ended(&last, TurnEnd::Cut))).await;
    let over = lab.over_and_done().await;
    assert_eq!(over[0].outcome, failed(TaskFailure::Interrupted, None));

    // The owner's answer to the steps left: the task is tried again, and does not wait for them once more.
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let answer = turn(&lab.writes("ch_bento", "all of them").await, 1);
    let handed = lab.handed();
    lab.says(at(1, ended(&answer, TurnEnd::Cut))).await;
    let waits = lab.one_open().await;
    assert_eq!(
        (&waits.task_id, waits.state),
        (&task.task_id, TaskState::Waiting)
    );
    lab.world.pass(MINUTE);
    assert_eq!(lab.next(handed).await, stop(&answer));
    assert_eq!(lab.tried(handed + 1).await.turn, turn(&first.message, 2));

    // A first turn with no steps is no task, and is over.
    let mut lab = Lab::new().await;
    let plain = turn(&lab.writes("ch_bento", "hello").await, 1);
    let handed = lab.handed();
    lab.says(ended(&plain, TurnEnd::Cut)).await;
    assert_eq!(lab.turns(bento(), "ch_bento").await, []);
    lab.refuses(began(&plain)).await;
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
    assert_eq!(lab.open().await, []);
}

/// It ended otherwise after all, while its new try waits.
#[tokio::test]
async fn a_cut_turn_can_still_end_before_its_new_try() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    let waits = lab.one_open().await;
    lab.world.pass(MINUTE / 2);
    // The try is on its way: this is no second failure, and leaves nothing to stop.
    lab.says(ended(&first, TurnEnd::Failed)).await;
    assert_eq!(lab.one_open().await, waits);
    lab.world.pass(MINUTE / 2);
    let tried = lab.tried(handed).await.turn;
    assert_eq!(tried, turn(&first.message, 2));

    // Somebody stopped it.
    lab.says(began(&tried)).await;
    lab.says(ended(&tried, TurnEnd::Cut)).await;
    lab.says(ended(&tried, TurnEnd::Stopped)).await;
    let over = lab.over_and_done().await;
    assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    lab.world.pass(HOUR);
    lab.quiet(handed + 1).await;
}

#[tokio::test]
async fn a_task_cancelled_after_a_cut_stops_the_turn() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    assert_eq!(lab.next(handed).await, stop(&first));
    lab.refuses(began(&first)).await;
    lab.world.pass(HOUR);
    lab.quiet(handed + 1).await;
}

#[tokio::test]
async fn a_second_try_that_goes_well_ends_the_task_once() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    lab.world.pass(MINUTE);
    let tried = lab.tried(handed + 1).await.turn;
    lab.says(steps(&tried, 4)).await;
    lab.says(ended(&tried, TurnEnd::Completed)).await;
    let over = lab.over_and_done().await;
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].task_id, task.task_id);
    assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
}

/// What was held is the owner's too, and goes on with it.
#[tokio::test]
async fn a_try_that_the_engine_holds_is_let_go() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Cut)).await;
    lab.world.pass(MINUTE);
    let tried = lab.tried(handed + 1).await.turn;
    lab.says(ended(&tried, TurnEnd::Held)).await;
    assert_eq!(lab.next(handed + 2).await, Body::Resumed);
    lab.quiet(handed + 3).await;
    assert_eq!(lab.only_turn().await, tried);
    // One word is enough for as long as it was not taken.
    lab.world.hand.down(true);
    for _ in 0..3 {
        lab.says(ended(&tried, TurnEnd::Held)).await;
    }
    lab.world.hand.down(false);
    assert_eq!(lab.next(handed + 3).await, Body::Resumed);
    lab.quiet(handed + 4).await;
    lab.says(began(&tried)).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);
}

/// Whether the bot wrote in the try that failed, and not in one before it.
#[tokio::test]
async fn a_failed_task_says_whether_its_last_try_wrote_a_message() {
    // The try the bot writes in, whether the last one was heard to begin, and what is said.
    for (writes, begins, said) in [
        (3, true, Some(true)),
        (2, true, Some(false)),
        (3, false, None),
    ] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let mut last = first.clone();
        for number in 1..=3 {
            if number > 1 {
                let handed = lab.handed();
                lab.says(ended(&last, TurnEnd::Failed)).await;
                lab.world.pass(MINUTE * 5);
                last = lab.tried(handed).await.turn;
                if number < 3 || begins {
                    lab.says(began(&last)).await;
                }
            }
            if number == writes && begins {
                // One that is cut with the try is one too.
                lab.world.wrote("why", 0, "The disk is full").await;
            }
        }
        lab.says(ended(&last, TurnEnd::Failed)).await;
        let over = lab.over_and_done().await;
        assert_eq!(over[0].outcome, failed(TaskFailure::BotFailed, said));
    }
}

// ---------- the usage limit ----------

#[tokio::test]
async fn at_the_usage_limit_a_task_waits_an_hour_over_a_restart_and_it_is_no_try() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let mut handed = lab.handed();
    let mut last = first.clone();
    // More often than there are tries.
    for number in 2..6 {
        lab.says(ended(&last, TurnEnd::Limit)).await;
        let waits = lab.one_open().await;
        assert_eq!(waits.state, suspended(SuspendReason::RateLimited));
        assert_eq!(waits.attempt, 1);
        lab.world.pass(HOUR / 2);
        lab.again().await;
        // An engine that starts says it once more, and the hour does not begin again.
        assert_eq!(lab.turns(bento(), "ch_bento").await, [last.clone()]);
        lab.says(ended(&last, TurnEnd::Limit)).await;
        lab.world.pass(HOUR / 2 - Duration::from_secs(1));
        lab.quiet(handed).await;
        lab.world.pass(Duration::from_secs(1));
        // An engine that would go on with it later by itself is told not to.
        let stop = Body::Stop {
            channel: ch("ch_bento"),
            turn: last.clone(),
        };
        assert_eq!(lab.next(handed).await, stop);
        let tried = lab.tried(handed + 1).await;
        handed += 2;
        assert_eq!(tried.turn, turn(&first.message, number));
        lab.refuses(began(&last)).await;
        lab.says(began(&tried.turn)).await;
        last = tried.turn;
    }
    lab.says(steps(&last, 4)).await;
    lab.says(ended(&last, TurnEnd::Completed)).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Done)
    );
}

/// Some engines can do that by themselves, and some owner has it on.
#[tokio::test]
async fn a_turn_the_engine_goes_on_with_after_the_limit_gets_no_second_try() {
    for has_ended in [false, true] {
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let handed = lab.handed();
        lab.says(ended(&first, TurnEnd::Limit)).await;
        lab.world.pass(HOUR / 2);
        lab.says(began(&first)).await;
        assert_eq!(lab.one_open().await.state, TaskState::Running);
        lab.says(steps(&first, 4)).await;
        if has_ended {
            lab.says(ended(&first, TurnEnd::Completed)).await;
        }
        lab.world.pass(HOUR * 2);
        lab.quiet(handed).await;
        lab.again().await;
        lab.world.pass(HOUR * 2);
        lab.quiet(handed).await;
        if !has_ended {
            lab.says(ended(&first, TurnEnd::Completed)).await;
        }
        let over = lab.over_and_done().await;
        assert_eq!((over.len(), over[0].attempt), (1, 1));
        assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
    }
}

/// The engine waits for the limit with the turn, and goes on with it: no hour of the service's runs beside it.
#[tokio::test]
async fn a_turn_the_engine_holds_at_the_limit_gets_no_try() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::LimitHeld)).await;
    let waits = lab.one_open().await;
    assert_eq!(waits.state, suspended(SuspendReason::RateLimited));
    for _ in 0..2 {
        lab.world.pass(HOUR * 3);
        lab.quiet(handed).await;
        lab.again().await;
        // An engine that starts says it all once more, and that is nothing new.
        lab.says(steps(&first, 2)).await;
        lab.says(ended(&first, TurnEnd::LimitHeld)).await;
        assert_eq!(lab.only_turn().await, first);
        assert_eq!(lab.one_open().await, waits);
    }
    // Steps the service did not have are kept, and the task waits on.
    lab.says(steps(&first, 3)).await;
    let more = lab.one_open().await;
    assert_eq!((done(&more), &more.state), (3, &waits.state));
    assert_eq!((&more.since, &more.resumed_at), (&waits.since, &None));

    lab.says(began(&first)).await;
    let runs = lab.one_open().await;
    assert_eq!((&runs.state, runs.attempt), (&TaskState::Running, 1));
    assert_eq!(runs.resumed_at, Some(timestamp(&lab.world)));
    lab.says(steps(&first, 4)).await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    let over = lab.over_and_done().await;
    assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
    lab.quiet(handed).await;
}

/// The engine gives up its wait, as when its setting is turned off. The hour begins then, and once.
#[tokio::test]
async fn once_the_engine_no_longer_holds_the_turn_the_hour_begins() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::LimitHeld)).await;
    lab.world.pass(HOUR * 3);
    lab.says(ended(&first, TurnEnd::Limit)).await;
    lab.world.pass(HOUR / 2);
    lab.says(ended(&first, TurnEnd::Limit)).await;
    lab.world.pass(HOUR / 2 - Duration::from_secs(1));
    lab.quiet(handed).await;
    lab.world.pass(Duration::from_secs(1));
    let stop = Body::Stop {
        channel: ch("ch_bento"),
        turn: first.clone(),
    };
    assert_eq!(lab.next(handed).await, stop);
    let tried = lab.tried(handed + 1).await.turn;
    assert_eq!(tried, turn(&first.message, 2));
    assert_eq!(lab.one_open().await.attempt, 1);
}

/// An engine that says at each start that the turn began, and that it is at the limit, does not put the try off.
#[tokio::test]
async fn the_hour_at_the_limit_begins_once_for_a_turn() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Limit)).await;
    for _ in 0..3 {
        lab.world.pass(MINUTE * 20 - Duration::from_secs(1));
        lab.quiet(handed).await;
        lab.again().await;
        lab.says(began(&first)).await;
        lab.says(ended(&first, TurnEnd::Limit)).await;
    }
    lab.world.pass(Duration::from_secs(3));
    assert_eq!(lab.next(handed).await, stop(&first));
    let tried = lab.tried(handed + 1).await.turn;
    // The hour of another turn is its own.
    lab.says(ended(&tried, TurnEnd::Limit)).await;
    lab.world.pass(HOUR - Duration::from_secs(1));
    lab.quiet(handed + 2).await;
}

#[tokio::test]
async fn once_the_engine_holds_the_turn_the_hour_is_off() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Limit)).await;
    let waits = lab.one_open().await;
    lab.world.pass(HOUR / 2);
    // As an engine says it that starts: the steps first.
    lab.says(steps(&first, 2)).await;
    lab.says(ended(&first, TurnEnd::LimitHeld)).await;
    lab.world.pass(HOUR * 3);
    lab.quiet(handed).await;
    assert_eq!(lab.one_open().await, waits);
}

/// That a turn waits for the limit in the engine says that it began.
#[tokio::test]
async fn a_turn_held_at_the_limit_had_begun() {
    let limited = suspended(SuspendReason::RateLimited);
    for how in [TurnEnd::LimitHeld, TurnEnd::Limit] {
        // A new try.
        let mut lab = Lab::new().await;
        let (first, _) = lab.task().await;
        let handed = lab.handed();
        lab.says(ended(&first, TurnEnd::Cut)).await;
        lab.world.pass(MINUTE);
        let tried = lab.tried(handed + 1).await.turn;
        lab.says(ended(&tried, how)).await;
        assert_eq!(lab.one_open().await.state, limited);
        lab.world.pass(HOUR - Duration::from_secs(1));
        lab.quiet(handed + 2).await;

        // What the owner wrote after the bot left steps.
        let mut lab = Lab::new().await;
        let (first, task) = lab.task().await;
        lab.says(ended(&first, TurnEnd::Completed)).await;
        let next = turn(&lab.writes("ch_bento", "go on").await, 1);
        lab.says(ended(&next, how)).await;
        let waits = lab.one_open().await;
        assert_eq!((&waits.task_id, &waits.state), (&task.task_id, &limited));
    }

    // One that is no task yet: it is open still, and can become one.
    let mut lab = Lab::new().await;
    let plain = turn(&lab.writes("ch_bento", "hello").await, 1);
    lab.says(ended(&plain, TurnEnd::LimitHeld)).await;
    assert_eq!(lab.only_turn().await, plain);
    lab.says(began(&plain)).await;
    lab.says(steps(&plain, 1)).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);
}

/// The hour can be over as the service starts, and the engine has yet to say what it did meanwhile.
#[tokio::test]
async fn after_a_start_the_engine_is_heard_before_the_try() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Limit)).await;
    lab.world.pass(HOUR - Duration::from_secs(1));
    lab.again().await;
    lab.world.pass(MINUTE - Duration::from_secs(1));
    lab.quiet(handed).await;
    lab.says(steps(&first, 4)).await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
    assert_eq!(lab.over_and_done().await.len(), 1);
}

#[tokio::test]
async fn a_task_cancelled_at_the_limit_gets_no_try() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Limit)).await;
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    let stop = Body::Stop {
        channel: ch("ch_bento"),
        turn: first.clone(),
    };
    assert_eq!(lab.next(handed).await, stop);
    lab.world.pass(HOUR * 2);
    lab.quiet(handed + 1).await;
    lab.again().await;
    lab.world.pass(HOUR * 2);
    lab.quiet(handed + 1).await;
    lab.refuses(began(&first)).await;
    assert_eq!(
        lab.over_and_done().await[0].outcome,
        Some(TaskOutcome::Cancelled)
    );
}

// ---------- the computer, a pause, and what the bot asks ----------

#[tokio::test]
async fn a_task_waits_for_a_computer_out_of_reach_and_that_is_no_try() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, _) = lab.task().await;
    let mut handed = lab.handed();
    // It fails while the computer is away.
    out_of_reach(&tower, &mut lab, false).await;
    lab.says(ended(&first, TurnEnd::Failed)).await;
    let away = suspended(SuspendReason::ServerOffline);
    assert_eq!(lab.one_open().await.state, away);
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
    out_of_reach(&tower, &mut lab, true).await;
    let tried = lab.tried(handed).await.turn;
    handed += 1;
    assert_eq!(tried, turn(&first.message, 2));
    assert_eq!(lab.one_open().await.attempt, 1);
    lab.says(began(&tried)).await;

    // A turn that was cut, and goes on by itself while the computer is away for the service.
    out_of_reach(&tower, &mut lab, false).await;
    lab.says(ended(&tried, TurnEnd::Cut)).await;
    assert_eq!(lab.one_open().await.state, away);
    lab.says(began(&tried)).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);
    out_of_reach(&tower, &mut lab, true).await;
    lab.world.pass(HOUR);
    lab.quiet(handed).await;

    // It failed before, and the computer is away when its time comes.
    lab.says(ended(&tried, TurnEnd::Failed)).await;
    out_of_reach(&tower, &mut lab, false).await;
    assert_eq!(lab.one_open().await.state, TaskState::Waiting);
    lab.world.pass(MINUTE);
    while lab.one_open().await.state != away {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    lab.quiet(handed).await;
    out_of_reach(&tower, &mut lab, true).await;
    assert_eq!(lab.tried(handed).await.turn, turn(&first.message, 3));
    assert_eq!(lab.one_open().await.attempt, 2);
}

#[tokio::test]
async fn a_task_of_a_paused_bot_goes_on_once_it_is_resumed() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, task) = lab.task().await;
    let mut handed = lab.handed();
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    let paused = suspended(SuspendReason::BotPaused);
    assert_eq!(lab.one_open().await.state, paused);
    lab.says(ended(&first, TurnEnd::Stopped)).await;
    assert_eq!(lab.one_open().await.state, paused);
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
    lab.again().await;
    lab.quiet(handed).await;
    assert_eq!(lab.client.ask(resume(bento())).await, ACCEPTED);
    assert_eq!(lab.next(handed).await, Body::Resumed);
    let tried = lab.tried(handed + 1).await.turn;
    handed += 2;
    let waits = lab.one_open().await;
    assert_eq!((waits.state, waits.attempt), (TaskState::Waiting, 1));
    lab.says(began(&tried)).await;

    // The engine says how the turn ended only after the bot was resumed. Nothing is tried before that.
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    assert_eq!(lab.client.ask(resume(bento())).await, ACCEPTED);
    assert_eq!(lab.next(handed).await, Body::Resumed);
    lab.quiet(handed + 1).await;
    lab.says(ended(&tried, TurnEnd::Stopped)).await;
    let third = lab.tried(handed + 1).await.turn;
    assert_eq!(third, turn(&first.message, 3));
    lab.says(steps(&third, 4)).await;

    // It ended as the owner paused the bot: that is its end.
    assert_eq!(lab.client.ask(pause(bento())).await, ACCEPTED);
    lab.says(ended(&third, TurnEnd::Completed)).await;
    let over = lab.over_and_done().await;
    assert_eq!(over[0].task_id, task.task_id);
    assert_eq!(over[0].outcome, Some(TaskOutcome::Done));
}

/// In the engine's own app, say.
#[tokio::test]
async fn a_turn_that_somebody_stopped_ends_its_task_as_cancelled() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Stopped)).await;
    let over = lab.over_and_done().await;
    assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    lab.world.pass(HOUR);
    lab.quiet(handed).await;
}

/// The computer goes, or comes back, and the client knows.
async fn out_of_reach(tower: &Tower, lab: &mut Lab, near: bool) {
    let state = if near {
        tower.come();
        ComputerState::Reachable
    } else {
        tower.go();
        ComputerState::Unreachable
    };
    while lab.client.state().await.computer != Some(state.clone()) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

async fn asks(lab: &mut Lab, name: &str) -> BotRequestId {
    let mut asked = push_request(name);
    asked.refusals = vec![Refusal::Deny, Refusal::DenyWithNote, Refusal::CancelTask];
    lab.world.asks(asked).await;
    let requests = lab.client.state().await.requests;
    requests.last().expect("a request").request_id.clone()
}

#[tokio::test]
async fn a_task_says_that_it_waits_for_the_owners_answer() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let request = asks(&mut lab, "k1").await;
    let waits = suspended(SuspendReason::AwaitingAuthorization);
    assert_eq!(lab.one_open().await.state, waits);
    assert_eq!(
        lab.client.ask(answer(&request, RequestReply::Deny)).await,
        ACCEPTED
    );
    assert_eq!(lab.one_open().await.state, TaskState::Running);
    asks(&mut lab, "k2").await;
    assert_eq!(lab.one_open().await.state, waits);
    let gone = Report::RequestEnded {
        request: key("k2"),
        how: central::engine::Ended::Withdrawn,
    };
    lab.says(gone).await;
    assert_eq!(lab.one_open().await.state, TaskState::Running);

    // The answer that stops the work ends the task, and a pause right after it does not bring it back.
    let request = asks(&mut lab, "k3").await;
    lab.world.hand.down(true);
    let stops = answer(&request, RequestReply::CancelTask);
    assert_eq!(lab.client.ask(stops).await, ACCEPTED);
    let over = lab.over_and_done().await;
    assert_eq!(over[0].task_id, task.task_id);
    assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    lab.world.hand.down(false);
    lab.refuses(ended(&first, TurnEnd::Stopped)).await;
    lab.world.pass(HOUR);
    let taken = lab.world.hand.wait(3).await;
    assert_eq!(answer_in(&taken[2]).1, Said::CancelTask);
    lab.quiet(3).await;
}

/// For a removal that comes to nothing the computer stops the bot, and that is no fault of the task.
#[tokio::test]
async fn a_task_goes_on_after_a_removal_that_came_to_nothing() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let pipa = lab.pipa().await;
    lab.world.timing.computer = Duration::from_millis(400);
    lab.again().await;
    let message = lab.writes(&pipa.channel_id.0, "do it").await;
    let first = turn(&message, 1);
    let reports = lab.world.reports();
    for report in [began(&first), steps(&first, 1)] {
        assert_eq!(reports.report(&pipa.bot_id, report).await, Ok(()));
    }
    let handed = lab.handed();
    // It stops the bot, and says nothing of that, nor of having it back.
    tower.mute(true);
    let remove = envelope(Command::RemoveBot(RemoveBot {
        bot_id: pipa.bot_id.clone(),
    }));
    lab.client.send(&remove).await;
    let stop = Question::Stop(pipa.bot_id.clone());
    tower.until_asked(&stop, 1).await;
    let cut = ended(&first, TurnEnd::Cut);
    assert_eq!(reports.report(&pipa.bot_id, cut).await, Ok(()));
    lab.quiet(handed).await;
    let refused = lab.client.reply_to(&remove.command_id).await;
    assert_eq!(refused, rejected(Why::ComputerUnreachable));
    lab.quiet(handed).await;
    tower.mute(false);
    tower.come();
    // The word to stop is handed over before all others.
    let stop = Body::Stop {
        channel: pipa.channel_id.clone(),
        turn: first,
    };
    assert_eq!(lab.next(handed).await, stop);
    assert_eq!(lab.next(handed + 1).await, Body::Resumed);
    assert_eq!(lab.tried(handed + 2).await.turn, turn(&message, 2));
    assert_eq!(lab.one_open().await.attempt, 1);
}

// ---------- cancelling ----------

#[tokio::test]
async fn the_owner_cancels_a_task_at_work() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let later = lab.writes("ch_bento", "and then this").await;
    let handed = lab.handed();
    asks(&mut lab, "k").await;
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    assert_eq!(lab.open().await, []);
    let over = lab.over_and_done().await;
    assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    assert_eq!(done(&over[0]), 2, "what was done stays");
    assert!(lab.client.state().await.requests.is_empty());
    let ended_requests = lab.client.ended("ch_bento", None).await.requests;
    assert_eq!(ended_requests[0].resolution, Resolution::TaskCancelled);
    let stop = Body::Stop {
        channel: ch("ch_bento"),
        turn: first.clone(),
    };
    assert_eq!(lab.next(handed).await, stop);
    // What the bot still says of it changes nothing, and the owner's next message is the bot's still.
    for old in [steps(&first, 4), ended(&first, TurnEnd::Completed)] {
        lab.refuses(old).await;
    }
    assert_eq!(lab.over_and_done().await, over);
    assert_eq!(lab.turns(bento(), "ch_bento").await, [turn(&later, 1)]);

    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ALREADY);
    lab.quiet(handed + 1).await;
    let none = TaskId("none".into());
    assert_eq!(
        lab.client.ask(cancel(&none)).await,
        rejected(Why::TaskNotFound)
    );
    let read = Command::ReadTask(ReadTask { task_id: none });
    assert_eq!(lab.client.ask(read).await, rejected(Why::TaskNotFound));

    let second = turn(&later, 1);
    lab.says(steps(&second, 4)).await;
    let other = lab.one_open().await.task_id;
    lab.says(ended(&second, TurnEnd::Completed)).await;
    assert_eq!(
        lab.client.ask(cancel(&other)).await,
        rejected(Why::TaskEnded)
    );
}

#[tokio::test]
async fn a_try_that_was_not_handed_over_never_is_once_the_task_is_cancelled() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let handed = lab.handed();
    lab.says(ended(&first, TurnEnd::Failed)).await;
    lab.world.hand.down(true);
    lab.world.pass(MINUTE);
    while lab.turns(bento(), "ch_bento").await.is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    lab.world.hand.down(false);
    // An engine that got it, and whose answer was lost, takes it back.
    let stop = Body::Stop {
        channel: ch("ch_bento"),
        turn: turn(&first.message, 2),
    };
    assert_eq!(lab.next(handed).await, stop);
    lab.world.pass(HOUR);
    lab.quiet(handed + 1).await;
}

/// What the owner allowed is not done after they cancelled, and no word of theirs is dropped.
#[tokio::test]
async fn cancelling_takes_back_an_approval_on_its_way_and_keeps_the_owners_words() {
    let mut lab = Lab::new().await;
    let (_, task) = lab.task().await;
    let allowed = asks(&mut lab, "allowed").await;
    let noted = asks(&mut lab, "noted").await;
    let token = lab.client.read_request(&allowed).await.approval_token;
    let handed = lab.handed();
    lab.world.hand.down(true);
    let note = RequestReply::DenyWithNote(DenialNote {
        note: text("use the other branch"),
    });
    for (request, reply) in [(&allowed, approve(&token)), (&noted, note)] {
        assert_eq!(lab.client.ask(answer(request, reply)).await, ACCEPTED);
    }
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    lab.world.hand.down(false);
    assert!(matches!(lab.next(handed).await, Body::Stop { .. }));
    lab.world.hand.wait(handed + 2).await;
    let (request, said) = answer_in(&lab.world.hand.taken()[handed + 1]);
    assert_eq!(request, "noted");
    assert_eq!(said, Said::DenyWithNote("use the other branch".into()));
    lab.quiet(handed + 2).await;
}

/// Another message is at work, and what it asks is not the task's.
#[tokio::test]
async fn cancelling_a_task_that_waits_leaves_what_another_message_asks() {
    let mut lab = Lab::new().await;
    let (first, task) = lab.task().await;
    let second = turn(&lab.writes("ch_bento", "push it").await, 1);
    lab.says(ended(&first, TurnEnd::Failed)).await;
    lab.says(began(&second)).await;
    let request = asks(&mut lab, "k").await;
    assert_eq!(lab.one_open().await.state, TaskState::Waiting);
    assert_eq!(lab.client.ask(cancel(&task.task_id)).await, ACCEPTED);
    let requests = lab.client.state().await.requests;
    assert_eq!(requests[0].request_id, request);
}

/// The answer stops the message that asked, and the task has its next try all the same.
#[tokio::test]
async fn stopping_what_another_message_asked_leaves_a_task_that_waits() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let second = turn(&lab.writes("ch_bento", "push it").await, 1);
    lab.says(ended(&first, TurnEnd::Failed)).await;
    lab.world.pass(MINUTE);
    let handed = lab.handed();
    assert_eq!(lab.tried(handed).await.turn, turn(&first.message, 2));
    lab.says(began(&second)).await;
    let request = asks(&mut lab, "k").await;
    let stops = answer(&request, RequestReply::CancelTask);
    assert_eq!(lab.client.ask(stops).await, ACCEPTED);
    assert_eq!(lab.one_open().await.state, TaskState::Waiting);
    assert_eq!(lab.turns(bento(), "ch_bento").await.len(), 2);
}

// ---------- a bot that leaves, and a channel that goes ----------

#[tokio::test]
async fn the_tasks_of_a_bot_that_leaves_end_before_it_is_said() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let (first, task) = lab.task().await;
    // The bots of the seed are of the file, and nobody removes those: a channel of two is where one leaves.
    let space = lab.client.state().await.spaces.expect("spaces")[0]
        .space_id
        .clone();
    let make = Command::MakeChannel(MakeChannel {
        space_id: space.clone(),
        name: text("Release"),
        bot_ids: list(vec![bento(), lola()]),
    });
    let Reply::ChannelMade(made) = lab.client.ask(make).await else {
        panic!("no channel")
    };
    let channel = made.channel_id;
    let before = lab.handed();
    assert_eq!(lab.client.ask(post(&channel.0, "ship it")).await, ACCEPTED);
    let taken = lab.world.hand.wait(before + 2).await;
    let Body::Message { message, .. } = &taken[before].body else {
        panic!("not a message")
    };
    let there = turn(message, 1);
    // The same message begins a task of each.
    for bot in [bento(), lola()] {
        for report in [began(&there), steps(&there, 1)] {
            let said = lab.world.reports().report(&bot, report).await;
            assert_eq!(said, Ok(()));
        }
    }
    assert_eq!(lab.open().await.len(), 3);

    let mut phone = lab.world.client("phone").await;
    let remove = Command::RemoveChannel(RemoveChannel {
        channel_id: channel.clone(),
    });
    assert_eq!(lab.client.ask(remove).await, ACCEPTED);
    phone
        .event(|e| matches!(e, Event::ChannelRemoved(_)).then_some(()))
        .await;
    let ends = phone.frames.iter().filter(|frame| {
        matches!(frame, ServiceFrame::Event(EventEnvelope { event: Event::TaskChanged(c), .. })
            if c.task.channel_id == channel && c.task.outcome == Some(TaskOutcome::Cancelled))
    });
    assert_eq!(ends.count(), 2);
    // They go with their channel, at once, and their rows after it.
    assert_eq!(lab.one_open().await.task_id, task.task_id);
    assert_eq!(lab.over_and_done().await, []);
    for bot in [bento(), lola()] {
        let old = lab.world.reports().report(&bot, steps(&there, 4)).await;
        assert_eq!(old, Err(Refused::Unknown));
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    lab.world.stop().await;
    assert_eq!(lab.world.count("SELECT count(*) FROM tasks"), 1);
    assert_eq!(lab.world.count("SELECT count(*) FROM turns"), 1);
    let gone = "SELECT count(*) FROM channels WHERE gone";
    assert_eq!(lab.world.count(gone), 0);
    lab.world.start().await;
    lab.client = lab.world.client("web").await;
    lab.says(steps(&first, 4)).await;
}

#[tokio::test]
async fn a_removed_bot_keeps_its_tasks_and_the_open_one_is_cancelled() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let pipa = lab.pipa().await;
    let message = lab.writes(&pipa.channel_id.0, "do it").await;
    let first = turn(&message, 1);
    let reports = lab.world.reports();
    for report in [began(&first), steps(&first, 1)] {
        assert_eq!(reports.report(&pipa.bot_id, report).await, Ok(()));
    }
    let there = lab.one_open().await.task_id;
    assert_eq!(lab.read(&there).await.removed_bots, None);
    lab.removes(&pipa.bot_id).await;
    assert_eq!(lab.open().await, []);
    let of_it = read(Some(pipa.bot_id.clone()), true, None);
    let (over, _) = lab.page(of_it).await;
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].outcome, Some(TaskOutcome::Cancelled));
    let one = lab.read(&over[0].task_id).await;
    assert_eq!(one.request.as_str(), "do it");
    let faces = one.removed_bots.expect("its face");
    assert_eq!((faces.len(), &faces[0].bot_id), (1, &pipa.bot_id));
}

/// A page names four removed bots at most, and ends before the task of a fifth.
#[tokio::test]
async fn a_page_of_tasks_names_its_removed_bots() {
    let tower = Tower::whole();
    let mut lab = Lab::with(&tower).await;
    let mut bots = vec![];
    let mut ids = vec![];
    for (name, folder) in [
        ("Ana", "um"),
        ("Bia", "dois"),
        ("Caio", "tres"),
        ("Davi", "quatro"),
        ("Eva", "cinco"),
    ] {
        let made = lab.makes(name, folder).await;
        // Two of each, one after the other: a bot is named once.
        for _ in 0..2 {
            let message = lab.writes(&made.channel_id.0, "do it").await;
            let there = turn(&message, 1);
            for report in [steps(&there, 4), ended(&there, TurnEnd::Completed)] {
                let reports = lab.world.reports();
                assert_eq!(reports.report(&made.bot_id, report).await, Ok(()));
            }
            let newest = lab.over_and_done().await;
            ids.push(newest.last().expect("one").task_id.clone());
        }
        bots.push(made.bot_id);
    }
    // One of a bot that stays, the newest.
    let (first, _) = lab.task().await;
    lab.says(steps(&first, 4)).await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    for bot in &bots {
        lab.removes(bot).await;
    }
    let mut pages =
        async |before: Option<&TaskId>| match lab.client.ask(read(None, true, before)).await {
            Reply::TasksRead(page) => page,
            other => panic!("not a page: {other:?}"),
        };
    let faces = |page: &TasksRead| -> std::collections::BTreeSet<BotId> {
        let faces = page.removed_bots.as_ref().expect("faces");
        let named: std::collections::BTreeSet<_> = faces.iter().map(|f| f.bot_id.clone()).collect();
        assert_eq!(named.len(), faces.len(), "one is named twice");
        named
    };
    let page = pages(None).await;
    let of: Vec<_> = page.tasks.iter().map(|t| t.task_id.clone()).collect();
    assert_eq!(of[..8], ids[2..]);
    assert_eq!((of.len(), page.has_older), (9, true));
    assert_eq!(faces(&page), bots[1..].iter().cloned().collect());
    let page = pages(Some(&of[0])).await;
    let of: Vec<_> = page.tasks.iter().map(|t| t.task_id.clone()).collect();
    assert_eq!((&of[..], page.has_older), (&ids[..2], false));
    assert_eq!(faces(&page), bots[..1].iter().cloned().collect());
}

// ---------- the pages ----------

#[tokio::test]
async fn tasks_are_read_a_page_at_a_time() {
    let mut lab = Lab::new().await;
    let mut ids = vec![];
    for n in 0..12 {
        let (first, task) = lab.task().await;
        if n < 11 {
            lab.says(steps(&first, 4)).await;
            lab.says(ended(&first, TurnEnd::Completed)).await;
        }
        ids.push(task.task_id);
    }
    let of = |page: &[Task]| -> Vec<TaskId> { page.iter().map(|t| t.task_id.clone()).collect() };
    let (page, older) = lab.page(read(None, true, None)).await;
    assert_eq!((of(&page), older), (ids[1..11].to_vec(), true));
    let first = &page[0].task_id;
    let (page, older) = lab.page(read(None, true, Some(first))).await;
    assert_eq!((of(&page), older), (ids[..1].to_vec(), false));

    // One of another bot, created before and after by the message that began it.
    let message = lab.writes("ch_lola", "look").await;
    let reports = lab.world.reports();
    let hers = turn(&message, 1);
    assert_eq!(reports.report(&lola(), steps(&hers, 0)).await, Ok(()));
    let open = lab.open().await;
    assert_eq!(open[0].task_id, ids[11]);
    let last = open[1].task_id.clone();
    let (page, _) = lab.page(read(None, false, Some(&last))).await;
    assert_eq!(of(&page), ids[11..]);
    let (page, _) = lab.page(read(Some(lola()), false, None)).await;
    assert_eq!(of(&page), std::slice::from_ref(&last));
    // The place of one that ended since is known still.
    assert_eq!(lab.client.ask(cancel(&last)).await, ACCEPTED);
    let (page, _) = lab.page(read(None, false, Some(&last))).await;
    assert_eq!(of(&page), ids[11..]);

    let none = TaskId("none".into());
    assert_eq!(
        lab.client.ask(read(None, false, Some(&none))).await,
        rejected(Why::TaskNotFound)
    );
    let nobody = BotId("nobody".into());
    assert_eq!(
        lab.client.ask(read(Some(nobody), false, None)).await,
        rejected(Why::NotFound)
    );
}

#[tokio::test]
async fn the_owner_hears_of_tasks_that_ended_while_they_were_away() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    drop(lab.client.drop_connection().await);
    lab.world.gone().await;
    for report in [steps(&first, 4), ended(&first, TurnEnd::Completed)] {
        lab.world.report(report).await.expect("taken");
    }
    lab.world.pass(HOUR);
    lab.client = lab.world.client("web").await;
    let away = lab.client.state().await.away.expect("a notice");
    let counts: Vec<_> = away
        .counts
        .iter()
        .map(|c| (c.kind.clone(), c.count))
        .collect();
    assert_eq!(counts, [(AwayKind::TasksFinished, 1)]);
}

/// A full space takes no new task, and goes on with the one it has.
#[tokio::test]
async fn a_full_space_takes_no_new_task() {
    let mut lab = Lab::new().await;
    let (first, _) = lab.task().await;
    let hers = turn(&lab.writes("ch_lola", "look").await, 1);
    lab.world.stop().await;
    lab.world.limits = Limits {
        stored_bytes: 1,
        ..lab.world.limits.clone()
    };
    lab.world.start().await;
    lab.client = lab.world.client("web").await;
    let refused = lab.world.reports().report(&lola(), steps(&hers, 1)).await;
    assert_eq!(refused, Err(Refused::Full));
    assert_eq!(
        lab.turns(lola(), "ch_lola").await,
        std::slice::from_ref(&hers)
    );
    let end = ended(&hers, TurnEnd::Completed);
    assert_eq!(lab.world.reports().report(&lola(), end).await, Ok(()));
    assert_eq!(lab.turns(lola(), "ch_lola").await, []);
    lab.says(steps(&first, 4)).await;
    lab.says(ended(&first, TurnEnd::Completed)).await;
    assert_eq!(lab.over_and_done().await.len(), 1);
}

#[test]
fn a_task_has_three_tries_and_an_hour_at_the_limit() {
    let timing = Timing::default();
    assert_eq!(timing.task_tries, [MINUTE, MINUTE * 5]);
    assert_eq!(timing.task_limit, HOUR);
}
