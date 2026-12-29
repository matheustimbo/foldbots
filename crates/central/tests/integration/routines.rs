//! Routines: when a run begins and what keeps it, by a clock that the test moves; what its task comes to; what the
//! owner does with one, and what is left of it all when the service is killed. The engine is the test.

use crate::changing::{fresh, nothing};
use crate::support;

use central::engine::{Body, GivenStep, Report, Turn, TurnEnd};
use central::{Limits, Seed, SeedChannel, Step};
use client_contract::CommandRejection as Why;
use client_contract::RunObstacle as Kept;
use client_contract::*;
use std::collections::BTreeMap;
use std::time::Duration;
use support::client::*;
use support::computer::{Question, Tower};
use support::*;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

const ALL: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

fn at(hour: u8, minute: u8, zone: &str) -> WeeklySchedule {
    WeeklySchedule {
        days: list(ALL.to_vec()),
        hour,
        minute,
        zone: ZoneName(zone.into()),
    }
}

/// Every day at this time in UTC, by this bot in its own conversation. The tests begin on Monday, 21 December
/// 2026, at 7:45.
fn plan(bot: &str, hour: u8, minute: u8) -> RoutinePlan {
    RoutinePlan {
        name: text("Bom dia"),
        text: text("Look at what came in the night"),
        bot_id: BotId(format!("bot_{bot}")),
        channel_id: ch(&format!("ch_{bot}")),
        schedule: RoutineSchedule::Weekly(at(hour, minute, "UTC")),
    }
}

fn create(plan: RoutinePlan) -> Command {
    Command::CreateRoutine(CreateRoutine { plan })
}

fn change(routine: &Routine, plan: RoutinePlan) -> Command {
    Command::ChangeRoutine(ChangeRoutine {
        routine_id: routine.routine_id.clone(),
        revision: routine.revision,
        plan,
    })
}

fn pause(id: &RoutineId) -> Command {
    Command::PauseRoutine(PauseRoutine {
        routine_id: id.clone(),
    })
}

fn resume(id: &RoutineId) -> Command {
    Command::ResumeRoutine(ResumeRoutine {
        routine_id: id.clone(),
    })
}

fn run_now(id: &RoutineId) -> Command {
    Command::RunRoutine(RunRoutine {
        routine_id: id.clone(),
    })
}

fn remove(id: &RoutineId) -> Command {
    Command::RemoveRoutine(RemoveRoutine {
        routine_id: id.clone(),
    })
}

fn dismiss(routine: &Routine, notice: usize) -> Command {
    Command::DismissRoutineNotice(DismissRoutineNotice {
        routine_id: routine.routine_id.clone(),
        notice_id: routine.notices[notice].notice_id.clone(),
    })
}

fn pause_bot(bot: &BotId) -> Command {
    let bot_id = bot.clone();
    Command::PauseBot(PauseBot { bot_id })
}

fn resume_bot(bot: &BotId) -> Command {
    let bot_id = bot.clone();
    Command::ResumeBot(ResumeBot { bot_id })
}

fn time(at: &str) -> Timestamp {
    Timestamp(at.into())
}

fn paused(why: PauseReason) -> RoutineState {
    RoutineState::Paused(RoutinePause { why })
}

/// The bots `bot_0` to `bot_9`, each with its own conversation.
fn ten() -> Seed {
    let names = || (0..10).map(|n| n.to_string());
    Seed {
        bots: names()
            .map(|n| a_bot(&format!("bot_{n}"), &format!("Bot {n}"), BotActivity::Idle))
            .collect(),
        channels: names()
            .map(|n| SeedChannel {
                channel_id: ch(&format!("ch_{n}")),
                name: None,
                bots: vec![BotId(format!("bot_{n}"))],
                history: vec![],
                read_up_to: None,
            })
            .collect(),
        ..seed()
    }
}

/// How a run stands, in a word a test can compare.
fn word(run: &RoutineRun) -> String {
    match &run.progress {
        RunProgress::Waiting => "waits".into(),
        RunProgress::DidNotRun(missed) => format!("not: {:?}", missed.why),
        RunProgress::Began(work) => {
            let late = work.late_why.as_ref();
            let late = late.map_or(String::new(), |why| format!(", late: {why:?}"));
            match &work.outcome {
                None => format!("at it{late}"),
                Some(TaskOutcome::Done) => format!("done{late}"),
                Some(TaskOutcome::Cancelled) => format!("cancelled{late}"),
                Some(_) => format!("failed{late}"),
            }
        }
        other => panic!("{other:?}"),
    }
}

fn is_open(run: &RoutineRun) -> bool {
    match &run.progress {
        RunProgress::Waiting => true,
        RunProgress::Began(work) => work.outcome.is_none(),
        _ => false,
    }
}

fn work(run: &RoutineRun) -> &RunWork {
    match &run.progress {
        RunProgress::Began(work) => work,
        other => panic!("it did not begin: {other:?}"),
    }
}

/// What a client holds of the routines by the events alone, as the contract tells it to.
fn held(frames: &[ServiceFrame]) -> BTreeMap<String, Routine> {
    let mut held = BTreeMap::new();
    for frame in frames {
        let ServiceFrame::Event(EventEnvelope { event, .. }) = frame else {
            continue;
        };
        match event {
            Event::RoutineChanged(changed) => {
                let routine = Routine::clone(&changed.routine);
                held.insert(routine.routine_id.0.clone(), routine);
            }
            Event::RoutineRemoved(removed) => drop(held.remove(&removed.routine_id.0)),
            Event::RoutineRunChanged(changed) => {
                let run = RoutineRun::clone(&changed.run);
                let Some(routine) = held.get_mut(&run.routine_id.0) else {
                    continue;
                };
                let is = |held: &Option<RoutineRun>| {
                    held.as_ref().is_some_and(|held| held.run_id == run.run_id)
                };
                let millis = |run: &RoutineRun| moment(&run.due_at);
                if is(&routine.last_run) {
                    routine.last_run = Some(run);
                } else if is(&routine.open_run) {
                    routine.open_run = is_open(&run).then_some(run);
                } else if routine
                    .last_run
                    .as_ref()
                    .is_none_or(|last| millis(last) < millis(&run))
                {
                    let before = routine.last_run.replace(run);
                    if let Some(before) = before.filter(is_open) {
                        routine.open_run = Some(before);
                    }
                }
            }
            _ => {}
        }
    }
    held
}

fn moment(at: &Timestamp) -> jiff::Timestamp {
    at.0.parse().expect("a time")
}

/// A service that keeps routines, one client, and the engine's side.
struct Lab {
    world: World,
    client: Client,
}

impl Lab {
    async fn new() -> Self {
        Self::over(World::with_routines(seed(), None).await).await
    }

    async fn over(world: World) -> Self {
        let client = world.client("web").await;
        Self { world, client }
    }

    /// The service is off for this long.
    async fn off(&mut self, time: Duration) {
        self.world.stop().await;
        self.world.pass(time);
        self.world.start().await;
        self.client = self.world.client("web").await;
    }

    async fn does(&mut self, command: Command) {
        let shown = format!("{command:?}");
        assert_eq!(self.client.ask(command).await, ACCEPTED, "{shown}");
    }

    async fn refuses(&mut self, command: Command, why: Why) {
        let shown = format!("{command:?}");
        assert_eq!(self.client.ask(command).await, rejected(why), "{shown}");
    }

    async fn creates(&mut self, plan: RoutinePlan) -> RoutineId {
        match self.client.ask(create(plan)).await {
            Reply::RoutineCreated(created) => created.routine_id,
            other => panic!("not created: {other:?}"),
        }
    }

    async fn page(&mut self, bot: Option<BotId>, before: Option<RoutineId>) -> RoutinesRead {
        let read = ReadRoutines {
            bot_id: bot,
            before,
        };
        match self.client.ask(Command::ReadRoutines(read)).await {
            Reply::RoutinesRead(page) => page,
            other => panic!("not a page: {other:?}"),
        }
    }

    /// All there are, which are what the events said.
    async fn all(&mut self) -> Vec<Routine> {
        let mut all: Vec<Routine> = vec![];
        loop {
            let before = all.first().map(|first| first.routine_id.clone());
            let page = self.page(None, before).await;
            all.splice(0..0, page.routines.iter().cloned());
            if !page.has_older {
                break;
            }
        }
        // Only of those it heard of: a client that came later holds the others from its pages.
        for (id, held) in held(&self.client.frames) {
            let read = all.iter().find(|read| read.routine_id.0 == id);
            assert_eq!(read, Some(&held), "by the events, and as it is read");
        }
        all
    }

    async fn routine(&mut self, id: &RoutineId) -> Routine {
        let all = self.all().await;
        let one = all.into_iter().find(|routine| routine.routine_id == *id);
        one.expect("the routine")
    }

    async fn runs(&mut self, id: &RoutineId) -> Vec<RoutineRun> {
        let mut all: Vec<RoutineRun> = vec![];
        loop {
            let read = ReadRoutineRuns {
                routine_id: id.clone(),
                before: all.first().map(|first| first.run_id.clone()),
            };
            match self.client.ask(Command::ReadRoutineRuns(read)).await {
                Reply::RoutineRunsRead(page) => {
                    all.splice(0..0, page.runs.iter().cloned());
                    if !page.has_older {
                        return all;
                    }
                }
                other => panic!("not a page: {other:?}"),
            }
        }
    }

    /// The history: when each was due, and how it stands.
    async fn story(&mut self, id: &RoutineId) -> Vec<String> {
        let runs = self.runs(id).await;
        let day = |run: &RoutineRun| run.due_at.0[8..16].replace('T', " ");
        runs.iter()
            .map(|run| format!("{} {}", day(run), word(run)))
            .collect()
    }

    /// Waits until the history is so.
    async fn until(&mut self, id: &RoutineId, story: &[&str]) {
        let ends = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let now = self.story(id).await;
            if now == story {
                self.all().await;
                return;
            }
            assert!(
                std::time::Instant::now() < ends,
                "{now:#?}\n is not \n{story:#?}"
            );
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    /// A few ticks go by, and the history stays so.
    async fn stays(&mut self, id: &RoutineId, story: &[&str]) {
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(self.story(id).await, story);
        self.all().await;
    }

    /// Waits until its next time is this one.
    async fn until_next(&mut self, id: &RoutineId, next: Option<Timestamp>) {
        let ends = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let now = self.routine(id).await.next_at;
            if now == next {
                return;
            }
            assert!(std::time::Instant::now() < ends, "{now:?} is not {next:?}");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn handed(&self) -> usize {
        self.world.hand.taken().len()
    }

    async fn says(&self, bot: &BotId, report: Report) {
        let shown = format!("{report:?}");
        let said = self.world.reports().report(bot, report).await;
        assert_eq!(said, Ok(()), "{shown}");
    }

    /// The first try of the run that is open.
    async fn turn(&mut self, id: &RoutineId) -> (BotId, Turn) {
        let runs = self.runs(id).await;
        let open = runs.iter().find(|run| is_open(run)).expect("an open run");
        let first = Turn {
            message: work(open).message_id.clone(),
            attempt: 1,
        };
        (open.bot_id.clone(), first)
    }

    /// The bot begins the open run and ends it so. A failure is of each of its three tries.
    async fn ends(&mut self, id: &RoutineId, how: TurnEnd) {
        let (bot, mut turn) = self.turn(id).await;
        let tries = if how == TurnEnd::Failed { 3 } else { 1 };
        for attempt in 1..=tries {
            turn.attempt = attempt;
            let turn = turn.clone();
            if attempt > 1 {
                let before = self.handed();
                self.world.pass(MINUTE * 5);
                self.world.hand.wait(before + 1).await;
            }
            self.says(
                &bot,
                Report::Began {
                    turn: turn.clone(),
                    at: None,
                },
            )
            .await;
            self.says(
                &bot,
                Report::Ended {
                    turn,
                    at: None,
                    how,
                },
            )
            .await;
        }
    }

    /// The owner writes to the bot, which is at that from now on.
    async fn writes(&mut self, bot: &str) -> (BotId, Turn) {
        let before = self.handed();
        self.does(post(&format!("ch_{bot}"), "and this")).await;
        let taken = self.world.hand.wait(before + 1).await;
        let Body::Message { message, .. } = &taken[before].body else {
            panic!("not the message")
        };
        let turn = Turn {
            message: message.clone(),
            attempt: 1,
        };
        let bot = BotId(format!("bot_{bot}"));
        self.says(
            &bot,
            Report::Began {
                turn: turn.clone(),
                at: None,
            },
        )
        .await;
        (bot, turn)
    }

    async fn completes(&self, (bot, turn): (BotId, Turn)) {
        let how = TurnEnd::Completed;
        self.says(
            &bot,
            Report::Ended {
                turn,
                at: None,
                how,
            },
        )
        .await;
    }
}

fn steps(turn: &Turn, done: usize) -> Report {
    let each = ["Read", "Sort", "Tell"].into_iter().enumerate();
    Report::Steps {
        turn: turn.clone(),
        at: None,
        title: "Look at the night".into(),
        steps: each
            .map(|(at, text)| GivenStep {
                text: text.into(),
                done: at < done,
            })
            .collect(),
    }
}

// ---------- the switch ----------

#[tokio::test]
async fn a_service_that_keeps_routines_speaks_version_ten() {
    let mut lab = Lab::new().await;
    let hello = Command::Hello(Hello {
        contract_version: 10,
    });
    let mut client = lab.world.stranger("new").await;
    let Reply::Welcome(welcome) = client.ask(hello).await else {
        panic!("not welcomed")
    };
    assert_eq!(welcome.contract_version, 10);
    let abilities = client.state().await.abilities.expect("abilities");
    assert_eq!(
        abilities[..],
        [Ability::Tasks, Ability::Routines, Ability::Attachments]
    );
    let page = lab.page(None, None).await;
    assert!(page.routines.is_empty() && !page.has_older);
    assert!(!page.zone.0.is_empty());
}

/// Each run is a task, so without tasks there are no routines, and without the switch nothing of one that is in
/// the store begins.
#[tokio::test]
async fn without_the_switch_or_without_tasks_no_routine_runs() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    for (tasks, routines) in [(true, false), (false, true)] {
        (lab.world.tasks, lab.world.routines) = (tasks, routines);
        lab.off(DAY).await;
        let abilities = lab.client.state().await.abilities.expect("abilities");
        assert!(!abilities.contains(&Ability::Routines));
        let read = ReadRoutines {
            bot_id: None,
            before: None,
        };
        lab.refuses(Command::ReadRoutines(read), Why::NotOffered)
            .await;
        lab.refuses(run_now(&id), Why::NotOffered).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(lab.handed(), 0);
    }
    (lab.world.tasks, lab.world.routines) = (true, true);
    lab.off(SECOND).await;
    lab.until(
        &id,
        &[
            "21 08:00 not: ComputerOff",
            "22 08:00 at it, late: ComputerOff",
        ],
    )
    .await;
}

// ---------- a run ----------

#[tokio::test]
async fn a_run_is_a_message_of_the_routine_and_a_task_from_its_start() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let routine = lab.routine(&id).await;
    assert_eq!(routine.revision, 1);
    assert_eq!(routine.plan, plan("bento", 8, 0));
    assert_eq!(routine.state, RoutineState::Active);
    assert_eq!(routine.next_at, Some(time("2026-12-21T08:00:00Z")));
    assert_eq!((&routine.last_run, &routine.open_run), (&None, &None));

    lab.world.pass(MINUTE * 14 + SECOND * 59);
    lab.stays(&id, &[]).await;
    lab.world.pass(SECOND * 6);
    lab.until(&id, &["21 08:00 at it"]).await;
    let taken = lab.world.hand.wait(1).await;
    let Body::Message {
        channel,
        message,
        text: words,
        shared,
    } = &taken[0].body
    else {
        panic!("not a message")
    };
    assert_eq!((&taken[0].bot, channel), (&bento(), &ch("ch_bento")));
    assert_eq!(
        (&words[..], shared),
        ("Look at what came in the night", &None)
    );

    let said = lab.client.page("ch_bento", None).await.messages;
    let said = said.last().expect("the message");
    assert_eq!(said.message_id, *message);
    let author = RoutineAuthor {
        routine_id: id.clone(),
    };
    assert_eq!(said.author, Author::Routine(author));
    let mark = RoutineMark {
        name: text("Bom dia"),
        due_at: time("2026-12-21T08:00:00Z"),
        late_why: None,
    };
    assert_eq!(said.routine, Some(mark));
    let state = lab.client.state().await;
    let last = state.channels[0].last_message.clone().expect("a preview");
    assert_eq!(
        (last.message_id, last.author),
        (message.clone(), said.author.clone())
    );
    // It is no word of a bot's, so nothing is unread by it.
    assert_eq!(state.channels[0].unread, 0);

    let run = lab.runs(&id).await.remove(0);
    let begun = work(&run).clone();
    assert_eq!(
        (&begun.message_id, &begun.started_at),
        (message, &said.sent_at)
    );
    assert_eq!((begun.state, begun.steps), (TaskState::Waiting, None));
    let read = ReadTask {
        task_id: begun.task_id.clone(),
    };
    let Reply::TaskRead(task) = lab.client.ask(Command::ReadTask(read)).await else {
        panic!("not a task")
    };
    assert_eq!(task.task.title.as_str(), "Bom dia");
    let origin = RoutineOrigin {
        routine_id: id.clone(),
        run_id: run.run_id.clone(),
    };
    assert_eq!(task.task.origin, TaskOrigin::Routine(origin));
    // Its next time is of the next day, and the last run is the one that is open.
    let routine = lab.routine(&id).await;
    assert_eq!(routine.next_at, Some(time("2026-12-22T08:00:00Z")));
    assert_eq!((routine.last_run, routine.open_run), (Some(run), None));
}

/// A run ends as done with the steps it left, because nobody may be there to answer for them.
#[tokio::test]
async fn a_run_says_how_far_it_came_how_long_it_worked_and_what_the_bot_said() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 at it"]).await;
    let (bot, turn) = lab.turn(&id).await;
    lab.world.pass(MINUTE);
    lab.says(
        &bot,
        Report::Began {
            turn: turn.clone(),
            at: None,
        },
    )
    .await;
    lab.world.pass(MINUTE * 2);
    lab.says(&bot, steps(&turn, 1)).await;
    // What it waits for the owner is no work.
    lab.world.asks(push_request("k1")).await;
    lab.world.pass(HOUR);
    let gone = Report::RequestEnded {
        request: key("k1"),
        how: central::engine::Ended::Withdrawn,
    };
    lab.says(&bot, gone).await;
    lab.world.pass(SECOND * 30);
    lab.says(&bot, steps(&turn, 2)).await;
    let long = format!("\n  \n Three came. {}\nAnd more", "a".repeat(200));
    lab.world.wrote("w1", 0, &long).await;
    lab.world.finished("w1").await;
    let how = TurnEnd::Completed;
    lab.says(
        &bot,
        Report::Ended {
            turn,
            at: None,
            how,
        },
    )
    .await;
    lab.until(&id, &["21 08:00 done"]).await;
    let run = lab.runs(&id).await.remove(0);
    let ended = work(&run);
    assert_eq!(ended.state, TaskState::Finished);
    assert_eq!(ended.worked_seconds, Some(150));
    assert_eq!(ended.steps, Some(RunSteps { done: 2, total: 3 }));
    assert_eq!(ended.ended_at, Some(timestamp(&lab.world)));
    let result = ended.result.as_ref().expect("words");
    assert!(result.starts_with("Three came. aaa") && result.ends_with("a…"));
    assert_eq!(result.chars().count(), 120);
}

#[tokio::test]
async fn a_routine_runs_once_a_day_by_the_wall_of_its_zone_through_both_changes_of_the_clock() {
    let mut lab = Lab::new().await;
    // 13 March 2027, 12:00 in New York. It has no 2:30 on the 14th.
    let ahead = |to: &str, now: &Timestamp| {
        let millis = moment(&time(to)).as_millisecond() - moment(now).as_millisecond();
        Duration::from_millis(millis.unsigned_abs())
    };
    let now = timestamp(&lab.world);
    lab.world.pass(ahead("2027-03-13T17:00:00Z", &now));
    let night = RoutinePlan {
        schedule: RoutineSchedule::Weekly(at(2, 30, "America/New_York")),
        ..plan("bento", 0, 0)
    };
    let id = lab.creates(night).await;
    let mut story: Vec<String> = vec![];
    for due in ["14 07:00", "15 06:30", "16 06:30"] {
        lab.world.pass(DAY - HOUR);
        story.push(format!("{due} at it"));
        // Late or on time is not what this looks at.
        for _ in 0..500 {
            if lab.story(&id).await.len() == story.len() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let told = lab.story(&id).await;
        assert!(told[told.len() - 1].starts_with(due), "{told:?}");
        assert_eq!(told.len(), story.len(), "{told:?}");
        lab.ends(&id, TurnEnd::Completed).await;
    }
    // 1:30 comes twice on 7 November.
    lab.does(pause(&id)).await;
    let now = timestamp(&lab.world);
    lab.world.pass(ahead("2027-11-06T12:00:00Z", &now));
    let routine = lab.routine(&id).await;
    let twice = RoutinePlan {
        schedule: RoutineSchedule::Weekly(at(1, 30, "America/New_York")),
        ..routine.plan.clone()
    };
    lab.does(change(&routine, twice)).await;
    lab.does(resume(&id)).await;
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2027-11-07T05:30:00Z")));
    let now = timestamp(&lab.world);
    lab.world.pass(ahead("2027-11-07T05:30:01Z", &now));
    let ends = |id: &RoutineId| id.clone();
    while lab.story(&ends(&id)).await.len() < 4 {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.pass(HOUR);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(lab.story(&id).await.len(), 4);
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2027-11-08T06:30:00Z")));
}

// ---------- the clock of the computer ----------

#[tokio::test]
async fn after_a_day_off_the_time_that_passed_runs_once_and_says_why_it_is_late() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    // Off over 8:00, until 7:45 of the next day.
    lab.off(DAY).await;
    lab.until(&id, &["21 08:00 at it, late: ComputerOff"]).await;
    let said = lab.client.page("ch_bento", None).await.messages;
    let mark = said.last().and_then(|m| m.routine.clone()).expect("a mark");
    assert_eq!(mark.late_why, Some(Kept::ComputerOff));
    // That uses up the day it began on, though it was due on another.
    lab.ends(&id, TurnEnd::Completed).await;
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2026-12-23T08:00:00Z")));
    lab.world.pass(HOUR);
    lab.stays(&id, &["21 08:00 done, late: ComputerOff"]).await;
}

/// The same when the service was off and when the computer slept with the service on it.
#[tokio::test]
async fn after_three_days_only_the_last_time_runs_and_the_others_are_in_the_history() {
    for asleep in [true, false] {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        match asleep {
            true => lab.world.pass(DAY * 3 + HOUR),
            false => lab.off(DAY * 3 + HOUR).await,
        }
        let story = [
            "21 08:00 not: ComputerOff",
            "22 08:00 not: ComputerOff",
            "23 08:00 not: ComputerOff",
            "24 08:00 at it, late: ComputerOff",
        ];
        lab.until(&id, &story).await;
        lab.stays(&id, &story).await;
        assert_eq!(lab.world.hand.wait(1).await.len(), 1);
        let next = lab.routine(&id).await.next_at;
        assert_eq!(next, Some(time("2026-12-25T08:00:00Z")));
    }
}

#[tokio::test]
async fn a_clock_that_is_set_back_begins_nothing_twice() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 15 + SECOND * 5);
    lab.until(&id, &["21 08:00 at it"]).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_back(HOUR);
    lab.world.pass(HOUR * 2);
    lab.stays(&id, &["21 08:00 done"]).await;
    // Two days ahead, where it runs, and back again. What it said of a day that did not come is no history.
    lab.world.set_ahead(DAY * 2);
    let ahead = [
        "21 08:00 done",
        "22 08:00 not: ComputerOff",
        "23 08:00 at it, late: ComputerOff",
    ];
    lab.until(&id, &ahead).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_back(DAY * 2);
    let story = ["21 08:00 done", "23 08:00 done, late: ComputerOff"];
    lab.until(&id, &story).await;
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2026-12-22T08:00:00Z")));
}

/// A computer whose clock starts days back, and is put right a moment later.
#[tokio::test]
async fn a_clock_that_starts_back_and_is_put_right_begins_nothing_again() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let off = lab.creates(plan("lola", 7, 0)).await;
    lab.does(pause(&off)).await;
    lab.world.pass(DAY + MINUTE * 16);
    let whole = ["21 08:00 not: ComputerOff", "22 08:00 done"];
    lab.until_len(&id, 2).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.does(resume(&off)).await;
    lab.until(&id, &whole).await;
    for _ in 0..3 {
        lab.world.set_back(DAY * 4);
        lab.until(&id, &whole[1..]).await;
        lab.world.set_ahead(DAY * 4);
        // Neither what was before it was made, nor what was within a pause.
        lab.stays(&off, &[]).await;
        lab.until(&id, &whole).await;
        lab.stays(&id, &whole).await;
    }
    lab.world.pass(DAY);
    lab.until(&id, &[whole[0], whole[1], "23 08:00 at it"])
        .await;
    lab.until_len(&off, 1).await;
}

#[tokio::test]
async fn a_time_that_did_not_run_is_still_said_after_the_clock_was_back_for_a_moment() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.does(pause_bot(&bento())).await;
    lab.world.pass(MINUTE * 16);
    lab.until(&id, &["21 08:00 not: BotPaused"]).await;
    lab.does(resume_bot(&bento())).await;
    lab.world.set_back(DAY * 2);
    lab.until(&id, &[]).await;
    lab.world.set_ahead(DAY * 2);
    lab.until(&id, &["21 08:00 not: BotPaused"]).await;
    lab.stays(&id, &["21 08:00 not: BotPaused"]).await;
}

/// Thirty days ahead for a moment: the days that come are its own, and so is one made meanwhile.
#[tokio::test]
async fn a_clock_that_was_ahead_for_a_moment_leaves_every_real_day_to_run() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 16);
    lab.until(&id, &["21 08:00 at it"]).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_ahead(DAY * 30);
    lab.until_len(&id, 31).await;
    lab.ends(&id, TurnEnd::Completed).await;
    let made = lab.creates(plan("lola", 7, 30)).await;
    lab.world.set_back(DAY * 30);
    lab.until(&id, &["21 08:00 done", "20 08:00 done"]).await;
    let mut story = vec!["21 08:00 done".to_owned()];
    for day in 22..=26 {
        lab.world.pass(DAY);
        story.push(format!("{day} 08:00 at it"));
        story.push("20 08:00 done".into());
        let now: Vec<_> = story.iter().map(String::as_str).collect();
        lab.until(&id, &now).await;
        lab.ends(&id, TurnEnd::Completed).await;
        story.pop();
        story.pop();
        story.push(format!("{day} 08:00 done"));
        lab.until_len(&made, day - 21).await;
        lab.ends(&made, TurnEnd::Completed).await;
    }
    // The real day comes that it ran on already, and the one after it is as any other.
    lab.off(DAY * 25).await;
    lab.until_len(&id, 31).await;
    assert!(!lab.story(&id).await[30].contains("at it"));
    lab.world.pass(DAY);
    lab.until_len(&id, 32).await;
    assert_eq!(lab.story(&id).await[31], "21 08:00 at it");
}

/// The run that waits is of a day the clock only showed, and today's is over.
#[tokio::test]
async fn a_run_that_waits_begins_on_no_day_that_is_used_up() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 16);
    lab.until(&id, &["21 08:00 at it"]).await;
    lab.ends(&id, TurnEnd::Completed).await;
    let owners = lab.writes("bento").await;
    lab.world.set_ahead(DAY);
    lab.until(&id, &["21 08:00 done", "22 08:00 waits"]).await;
    lab.world.set_back(DAY);
    lab.until(&id, &["21 08:00 done"]).await;
    lab.completes(owners).await;
    lab.stays(&id, &["21 08:00 done"]).await;
    // A little before the clock is where it was when it was ahead.
    lab.world.pass(DAY - SECOND * 30);
    lab.until(&id, &["21 08:00 done", "22 08:00 at it"]).await;
}

/// Who only hears the events has the open run, also when one of a day that did not come is later.
#[tokio::test]
async fn a_run_of_the_owner_is_told_beside_one_the_clock_was_ahead_for() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.set_ahead(DAY * 3);
    lab.until_len(&id, 3).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_back(DAY * 3);
    lab.until(&id, &["23 08:00 done, late: ComputerOff"]).await;
    lab.does(run_now(&id)).await;
    let routine = lab.routine(&id).await;
    assert!(routine.open_run.is_some(), "{routine:?}");
    lab.all().await;
    lab.ends(&id, TurnEnd::Completed).await;
    assert_eq!(lab.routine(&id).await.open_run, None);
}

/// A clock that stood years ahead for a moment does not keep the routine from its next real day.
#[tokio::test]
async fn a_clock_that_was_far_ahead_leaves_the_next_real_day_to_run() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.set_ahead(DAY * 3650);
    while lab.story(&id).await.len() < 100 {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_back(DAY * 3650);
    tokio::time::sleep(Duration::from_millis(60)).await;
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2026-12-21T08:00:00Z")));
    let before = lab.handed();
    lab.world.pass(MINUTE * 16);
    lab.world.hand.wait(before + 1).await;
    let runs = lab.runs(&id).await;
    // Its day, and the one it ran on then. What it said of those between is no history.
    assert_eq!((runs.len(), word(&runs[0])), (2, "at it".into()));
}

/// More days that did not run than the history keeps, and the day it did run on is still used up.
#[tokio::test]
async fn a_clock_that_was_far_ahead_repeats_no_day_that_had_its_run() {
    for short in [Duration::ZERO, MINUTE * 30] {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        lab.world.pass(MINUTE * 16);
        lab.until(&id, &["21 08:00 at it"]).await;
        lab.ends(&id, TurnEnd::Completed).await;
        lab.world.set_ahead(DAY * 400);
        lab.until_len(&id, 100).await;
        lab.ends(&id, TurnEnd::Completed).await;
        let before = lab.handed();
        // Right again at 8:01, or half an hour short of it.
        lab.world.set_back(DAY * 400 + short);
        let tomorrow = Some(time("2026-12-22T08:00:00Z"));
        lab.until_next(&id, tomorrow).await;
        if short.is_zero() {
            let routine = lab.routine(&id).await;
            lab.does(change(&routine, plan("bento", 9, 0))).await;
        }
        lab.world.pass(HOUR + MINUTE * 15);
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(lab.handed(), before, "a second run on the 21st, {short:?}");
        lab.world.pass(DAY);
        lab.world.hand.wait(before + 1).await;
    }
}

/// Far ahead for a moment, and later back for a moment: each has its own time until which nothing is to come.
#[tokio::test]
async fn a_clock_that_moves_twice_brings_back_no_time_from_within_a_pause() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.set_ahead(DAY * 60);
    lab.until_len(&id, 60).await;
    lab.ends(&id, TurnEnd::Completed).await;
    lab.world.set_back(DAY * 60);
    lab.until_next(&id, Some(time("2026-12-21T08:00:00Z")))
        .await;
    lab.does(pause(&id)).await;
    lab.world.pass(DAY * 4);
    lab.does(resume(&id)).await;
    let story = lab.story(&id).await;
    let story: Vec<_> = story.iter().map(String::as_str).collect();
    let before = lab.handed();
    for _ in 0..2 {
        lab.world.set_back(DAY * 3);
        lab.until_next(&id, Some(time("2026-12-22T08:00:00Z")))
            .await;
        lab.world.set_ahead(DAY * 3);
        lab.until_next(&id, Some(time("2026-12-25T08:00:00Z")))
            .await;
        lab.stays(&id, &story).await;
    }
    assert_eq!(lab.handed(), before);
    lab.world.pass(MINUTE * 16);
    lab.world.hand.wait(before + 1).await;
}

// ---------- what keeps a run ----------

#[tokio::test]
async fn of_ten_that_are_due_at_once_two_run_and_the_others_follow_one_by_one() {
    let mut lab = Lab::over(World::with_routines(ten(), None).await).await;
    let mut ids = vec![];
    for n in 0..10 {
        ids.push(lab.creates(plan(&n.to_string(), 8, 0)).await);
    }
    lab.world.pass(MINUTE * 15);
    lab.world.hand.wait(2).await;
    for done in 0..10 {
        let mut stand = vec![];
        for id in &ids {
            lab.until_has(id).await;
            stand.push(lab.story(id).await.remove(0)[9..].to_owned());
        }
        // Those that ended, two at work, and the rest in the order they came.
        let count = |word: &str| stand.iter().filter(|s| s.starts_with(word)).count();
        assert_eq!(count("done"), done, "{stand:?}");
        assert_eq!(count("at it"), 2.min(10 - done), "{stand:?}");
        assert!(stand.is_sorted_by_key(|s| match &s[..2] {
            "do" => 0,
            "at" => 1,
            _ => 2,
        }));
        lab.world.pass(MINUTE * 2);
        let before = lab.handed();
        lab.ends(&ids[done], TurnEnd::Completed).await;
        if done < 8 {
            lab.world.hand.wait(before + 1).await;
        }
    }
    assert_eq!(lab.handed(), 10, "none twice");
    lab.until(&ids[1], &["21 08:00 done"]).await;
    lab.until(&ids[9], &["21 08:00 done, late: OthersRunning"])
        .await;
}

impl Lab {
    async fn until_has(&mut self, id: &RoutineId) {
        soon(async {
            while self.runs(id).await.is_empty() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }
}

#[tokio::test]
async fn a_run_waits_for_a_bot_at_work_until_its_day_is_over() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let owners = lab.writes("bento").await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 waits"]).await;
    let run = lab.runs(&id).await.remove(0);
    lab.refuses(run_now(&id), Why::RoutineRunOpen).await;
    // On time still, for a short wait.
    lab.world.pass(SECOND * 40);
    lab.completes(owners).await;
    lab.until(&id, &["21 08:00 at it"]).await;
    assert_eq!(lab.runs(&id).await[0].run_id, run.run_id);
    lab.ends(&id, TurnEnd::Completed).await;

    let owners = lab.writes("bento").await;
    lab.world.pass(DAY);
    lab.until(&id, &["21 08:00 done", "22 08:00 waits"]).await;
    lab.world.pass(HOUR);
    lab.completes(owners).await;
    lab.until(&id, &["21 08:00 done", "22 08:00 at it, late: BotBusy"])
        .await;
    lab.ends(&id, TurnEnd::Completed).await;

    let owners = lab.writes("bento").await;
    lab.world.pass(DAY - HOUR);
    lab.until(
        &id,
        &[
            "21 08:00 done",
            "22 08:00 done, late: BotBusy",
            "23 08:00 waits",
        ],
    )
    .await;
    lab.world.pass(HOUR * 16);
    let story = [
        "21 08:00 done",
        "22 08:00 done, late: BotBusy",
        "23 08:00 not: BotBusy",
    ];
    lab.until(&id, &story).await;
    lab.completes(owners).await;
    lab.stays(&id, &story).await;
}

#[tokio::test]
async fn a_routine_never_runs_beside_itself() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 at it"]).await;
    let (bot, turn) = lab.turn(&id).await;
    lab.says(
        &bot,
        Report::Began {
            turn: turn.clone(),
            at: None,
        },
    )
    .await;
    lab.world.pass(DAY);
    lab.until(&id, &["21 08:00 at it", "22 08:00 not: LastRunOpen"])
        .await;
    // The run that is open is not the last one now, and the client still has it.
    let routine = lab.routine(&id).await;
    let open = routine.open_run.expect("the open run");
    assert_eq!(open.due_at, time("2026-12-21T08:00:00Z"));
    lab.world.asks(push_request("k1")).await;
    lab.world.pass(DAY);
    let story = [
        "21 08:00 at it",
        "22 08:00 not: LastRunOpen",
        "23 08:00 not: LastRunAwaitsOwner",
    ];
    lab.until(&id, &story).await;
    let how = TurnEnd::Completed;
    lab.says(
        &bot,
        Report::Ended {
            turn,
            at: None,
            how,
        },
    )
    .await;
    assert_eq!(lab.routine(&id).await.open_run, None);
    lab.world.pass(DAY);
    lab.until(
        &id,
        &["21 08:00 done", story[1], story[2], "24 08:00 at it"],
    )
    .await;
}

/// What ended while the service was off is heard before the next time counts as one that found the run open.
#[tokio::test]
async fn after_a_start_the_engine_is_heard_on_the_run_before() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 at it"]).await;
    let (bot, turn) = lab.turn(&id).await;
    lab.says(
        &bot,
        Report::Began {
            turn: turn.clone(),
            at: None,
        },
    )
    .await;
    lab.off(DAY).await;
    lab.stays(&id, &["21 08:00 at it"]).await;
    let how = TurnEnd::Completed;
    lab.says(
        &bot,
        Report::Ended {
            turn,
            at: None,
            how,
        },
    )
    .await;
    let runs = lab.runs(&id);
    runs.await;
    lab.until(&id, &["21 08:00 done", "22 08:00 at it"]).await;
    // And one that says nothing is open.
    lab.off(DAY).await;
    lab.world.pass(MINUTE);
    lab.until(
        &id,
        &[
            "21 08:00 done",
            "22 08:00 at it",
            "23 08:00 not: LastRunOpen",
        ],
    )
    .await;
}

#[tokio::test]
async fn at_the_usage_limit_of_the_bots_other_work_a_run_waits() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let (bot, turn) = lab.writes("bento").await;
    lab.says(&bot, steps(&turn, 1)).await;
    let how = TurnEnd::Limit;
    lab.says(
        &bot,
        Report::Ended {
            turn,
            at: None,
            how,
        },
    )
    .await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 waits"]).await;
    lab.does(pause(&id)).await;
    lab.does(resume(&id)).await;
    lab.stays(&id, &["21 08:00 not: RoutinePaused"]).await;
    lab.does(run_now(&id)).await;
    lab.world.pass(HOUR * 16);
    // The hour at the limit is over by then, and the bot is at the task again.
    lab.world.hand.wait(3).await;
    let story = lab.story(&id).await;
    assert!(story[1].ends_with("not: UsageLimit") || story[1].ends_with("not: BotBusy"));
}

#[tokio::test]
async fn a_paused_bot_does_not_run_its_routine_and_says_so() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let pauses = Command::PauseBot(PauseBot { bot_id: bento() });
    lab.does(pauses.clone()).await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 not: BotPaused"]).await;
    lab.does(run_now(&id)).await;
    let story = lab.story(&id).await;
    assert_eq!(story.len(), 2);
    assert!(story[1].ends_with("not: BotPaused"), "{story:?}");
    lab.does(Command::ResumeBot(ResumeBot { bot_id: bento() }))
        .await;
    lab.world.pass(DAY);
    lab.until_len(&id, 3).await;
    assert_eq!(lab.story(&id).await[2], "22 08:00 at it");
}

impl Lab {
    async fn until_len(&mut self, id: &RoutineId, len: usize) {
        soon(async {
            while self.runs(id).await.len() < len {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }
}

/// While the computer of the bots is out of reach no run begins, and its time is found once it is back.
#[tokio::test]
async fn a_computer_out_of_reach_begins_no_run() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let reach = async |lab: &mut Lab, state: ComputerState| {
        while lab.client.state().await.computer.as_ref() != Some(&state) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tower.go();
    reach(&mut lab, ComputerState::Unreachable).await;
    lab.world.pass(DAY + HOUR);
    lab.stays(&id, &[]).await;
    tower.come();
    reach(&mut lab, ComputerState::Reachable).await;
    let story = [
        "21 08:00 not: ComputerOff",
        "22 08:00 at it, late: ComputerOff",
    ];
    lab.until(&id, &story).await;
}

#[tokio::test]
async fn an_update_under_way_begins_no_run() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.stop().await;
    let desk = updater::Desk::new(&lab.world.now);
    lab.world.desk = Some(desk.clone());
    lab.world.timing.updater_heard = updater::HEARD;
    lab.world.start().await;
    lab.client = lab.world.client("web").await;
    desk.goes(UpdatePhase::Changing);
    lab.client
        .until(|update| update.phase == UpdatePhase::Changing)
        .await;
    lab.world.pass(MINUTE * 17);
    lab.stays(&id, &[]).await;
    lab.refuses(run_now(&id), Why::Busy).await;
    assert_eq!(lab.handed(), 0);
    // The new version finds it.
    desk.idles();
    lab.off(SECOND).await;
    lab.until(&id, &["21 08:00 at it, late: ComputerOff"]).await;
}

#[tokio::test]
async fn a_full_space_begins_no_run_and_the_history_says_so() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let whole = lab.world.limits.clone();
    lab.world.limits = Limits {
        stored_bytes: 1,
        ..whole.clone()
    };
    lab.off(MINUTE * 15).await;
    lab.until(&id, &["21 08:00 not: SpaceFull"]).await;
    lab.refuses(run_now(&id), Why::SpaceFull).await;
    lab.refuses(create(plan("lola", 8, 0)), Why::SpaceFull)
        .await;
    lab.does(pause(&id)).await;
    lab.does(resume(&id)).await;
    assert_eq!(lab.handed(), 0);
    lab.world.limits = whole;
    lab.off(DAY).await;
    lab.until(&id, &["21 08:00 not: SpaceFull", "22 08:00 at it"])
        .await;
}

// ---------- failures ----------

#[tokio::test]
async fn three_failures_in_a_row_pause_a_routine() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    // A run that goes well begins the count anew, and what the owner started or cancelled is not in it.
    let ends = [
        (TurnEnd::Failed, RoutineState::Active),
        (TurnEnd::Failed, RoutineState::Active),
        (TurnEnd::Completed, RoutineState::Active),
        (TurnEnd::Failed, RoutineState::Active),
        (TurnEnd::Stopped, RoutineState::Active),
        (TurnEnd::Failed, RoutineState::Active),
        (TurnEnd::Failed, paused(PauseReason::Failures)),
    ];
    lab.world.pass(MINUTE * 15);
    for (day, (how, state)) in (1..).zip(ends) {
        lab.until_len(&id, day).await;
        lab.ends(&id, how).await;
        let routine = lab.routine(&id).await;
        assert_eq!(routine.state, state, "day {day}");
        assert_eq!(routine.next_at.is_some(), state == RoutineState::Active);
        // Back to 8:00: a failure took ten minutes.
        lab.world.pass(
            DAY - if how == TurnEnd::Failed {
                MINUTE * 10
            } else {
                Duration::ZERO
            },
        );
    }
    lab.world.pass(DAY);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(lab.runs(&id).await.len(), 7);
    // It runs again once the owner says so, with its failures at zero.
    lab.does(resume(&id)).await;
    lab.world.pass(DAY);
    lab.until_len(&id, 8).await;
    lab.ends(&id, TurnEnd::Failed).await;
    let routine = lab.routine(&id).await;
    assert_eq!(routine.state, RoutineState::Active);
}

#[tokio::test]
async fn what_the_owner_starts_pauses_nothing_when_it_fails() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 23, 0)).await;
    for n in 1..=4 {
        lab.does(run_now(&id)).await;
        lab.until_len(&id, n).await;
        lab.ends(&id, TurnEnd::Failed).await;
    }
    assert_eq!(lab.routine(&id).await.state, RoutineState::Active);
}

// ---------- what the owner does ----------

#[tokio::test]
async fn a_routine_that_cannot_be_is_refused() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let whole = || plan("bento", 8, 0);
    let on = |schedule: WeeklySchedule| RoutinePlan {
        schedule: RoutineSchedule::Weekly(schedule),
        ..whole()
    };
    let days = |days: Vec<Weekday>| WeeklySchedule {
        days: list(days),
        ..at(8, 0, "UTC")
    };
    let refused = [
        (on(days(vec![])), Why::NoDays),
        (
            on(days(vec![Weekday::Monday, Weekday::Monday])),
            Why::Invalid,
        ),
        (on(at(24, 0, "UTC")), Why::Invalid),
        (on(at(8, 60, "UTC")), Why::Invalid),
        (on(at(8, 0, "America/Lume")), Why::UnknownZone),
        (
            on(days(vec![Weekday::Unknown(text("someday"))])),
            Why::UnknownCommand,
        ),
        (
            RoutinePlan {
                name: text(" "),
                ..whole()
            },
            Why::Invalid,
        ),
        (
            RoutinePlan {
                text: text("\n"),
                ..whole()
            },
            Why::Invalid,
        ),
        (
            RoutinePlan {
                bot_id: BotId("nobody".into()),
                ..whole()
            },
            Why::NotFound,
        ),
        (
            RoutinePlan {
                channel_id: ch("nowhere"),
                ..whole()
            },
            Why::NotFound,
        ),
        (
            RoutinePlan {
                channel_id: ch("ch_lola"),
                ..whole()
            },
            Why::BotNotInChannel,
        ),
    ];
    let id = lab.creates(whole()).await;
    let there = lab.routine(&id).await;
    for (plan, why) in refused {
        lab.refuses(create(plan.clone()), why.clone()).await;
        lab.refuses(change(&there, plan), why).await;
    }
    assert_eq!(lab.all().await, [there]);
    for n in 1..bounds::ROUTINES_MAX {
        let minute = u8::try_from(n).expect("small");
        lab.creates(plan("lola", 9, minute)).await;
    }
    lab.refuses(create(whole()), Why::TooManyRoutines).await;
    assert_eq!(lab.all().await.len(), 50);
    let bentos = lab.page(Some(bento()), None).await;
    assert_eq!((bentos.routines.len(), bentos.has_older), (1, false));
}

#[tokio::test]
async fn a_routine_that_is_created_again_with_the_same_id_is_one() {
    let mut lab = Lab::new().await;
    let sent = envelope(create(plan("bento", 8, 0)));
    let first = lab.client.ask_with(&sent).await;
    assert!(matches!(first, Reply::RoutineCreated(_)));
    assert_eq!(lab.client.ask_with(&sent).await, first);
    lab.off(SECOND).await;
    assert_eq!(lab.client.ask_with(&sent).await, first);
    assert_eq!(lab.all().await.len(), 1);
}

#[tokio::test]
async fn a_paused_routine_does_not_run_by_itself_and_its_times_are_no_history() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.does(pause(&id)).await;
    let routine = lab.routine(&id).await;
    assert_eq!(routine.state, paused(PauseReason::Owner));
    assert_eq!(routine.next_at, None);
    assert_eq!(lab.client.ask(pause(&id)).await, ALREADY);
    lab.world.pass(DAY * 2);
    lab.stays(&id, &[]).await;
    lab.does(resume(&id)).await;
    assert_eq!(lab.client.ask(resume(&id)).await, ALREADY);
    let next = lab.routine(&id).await.next_at;
    assert_eq!(next, Some(time("2026-12-23T08:00:00Z")));
    // One that waits does not run, the owner's own neither. One that began goes on.
    let owners = lab.writes("bento").await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["23 08:00 waits"]).await;
    lab.does(pause(&id)).await;
    lab.stays(&id, &["23 08:00 not: RoutinePaused"]).await;
    lab.completes(owners).await;
    lab.does(resume(&id)).await;
    lab.does(run_now(&id)).await;
    lab.does(pause(&id)).await;
    let story = lab.story(&id).await;
    assert!(story[1].ends_with("at it"), "{story:?}");
    lab.ends(&id, TurnEnd::Completed).await;
}

#[tokio::test]
async fn the_owner_runs_a_routine_now_and_its_day_is_still_its_own() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let next = lab.routine(&id).await.next_at;
    lab.does(run_now(&id)).await;
    let run = lab.runs(&id).await.remove(0);
    assert_eq!(
        (run.cause.clone(), word(&run)),
        (RunCause::Owner, "at it".into())
    );
    lab.refuses(run_now(&id), Why::RoutineRunOpen).await;
    assert_eq!(lab.routine(&id).await.next_at, next);
    lab.ends(&id, TurnEnd::Completed).await;
    // Twice in the same millisecond, by a clock that stands.
    lab.does(run_now(&id)).await;
    lab.ends(&id, TurnEnd::Completed).await;
    let runs = lab.runs(&id).await;
    assert_ne!(runs[0].due_at, runs[1].due_at);
    lab.world.pass(MINUTE * 15);
    lab.until_len(&id, 3).await;
    assert_eq!(lab.story(&id).await[2], "21 08:00 at it");
    lab.ends(&id, TurnEnd::Completed).await;
    // Also while it is paused, which it stays.
    lab.does(pause(&id)).await;
    lab.does(run_now(&id)).await;
    lab.ends(&id, TurnEnd::Completed).await;
    let routine = lab.routine(&id).await;
    assert_eq!(routine.state, paused(PauseReason::Owner));
    assert_eq!(word(&routine.last_run.expect("a run")), "done");
}

#[tokio::test]
async fn a_routine_whose_time_is_moved_runs_once_that_day() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let other = lab.creates(plan("lola", 8, 30)).await;
    lab.world.pass(MINUTE * 25);
    lab.until_len(&id, 1).await;
    lab.ends(&id, TurnEnd::Completed).await;
    // It is 8:10. This one began today, and the other did not.
    let began = lab.routine(&id).await;
    lab.does(change(&began, plan("bento", 9, 0))).await;
    let began = lab.routine(&id).await;
    assert_eq!(began.revision, 2);
    assert_eq!(began.next_at, Some(time("2026-12-22T09:00:00Z")));
    let not = lab.routine(&other).await;
    lab.does(change(&not, plan("lola", 9, 0))).await;
    let moved = lab.routine(&other).await;
    assert_eq!(moved.next_at, Some(time("2026-12-21T09:00:00Z")));
    // The day is that of the zone it has now: it is the 22nd already in Auckland, where it began on the 21st.
    let there = RoutinePlan {
        schedule: RoutineSchedule::Weekly(at(23, 0, "Pacific/Auckland")),
        ..plan("bento", 0, 0)
    };
    lab.does(change(&began, there)).await;
    let began = lab.routine(&id).await;
    assert_eq!(began.next_at, Some(time("2026-12-22T10:00:00Z")));
    // A change of what is not there any more is refused, and changes nothing.
    lab.refuses(
        change(&not, plan("lola", 7, 0)),
        Why::RoutineChangedMeanwhile,
    )
    .await;
    assert_eq!(lab.routine(&other).await, moved);
}

#[tokio::test]
async fn a_run_that_waits_ends_when_its_place_or_its_times_are_others() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let owners = lab.writes("bento").await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 waits"]).await;
    // Other words change nothing of it, and it begins with those.
    let there = lab.routine(&id).await;
    let words = RoutinePlan {
        name: text("Noite"),
        text: text("Look again"),
        ..plan("bento", 8, 0)
    };
    lab.does(change(&there, words.clone())).await;
    lab.stays(&id, &["21 08:00 waits"]).await;
    lab.completes(owners).await;
    lab.until(&id, &["21 08:00 at it"]).await;
    let said = lab.client.page("ch_bento", None).await.messages;
    let said = said.last().expect("the message");
    assert_eq!(said.text.as_str(), "Look again");
    assert_eq!(
        said.routine.as_ref().expect("a mark").name.as_str(),
        "Noite"
    );
    lab.ends(&id, TurnEnd::Completed).await;

    let owners = lab.writes("bento").await;
    lab.world.pass(DAY);
    lab.until(&id, &["21 08:00 done", "22 08:00 waits"]).await;
    let there = lab.routine(&id).await;
    lab.does(change(&there, plan("bento", 9, 0))).await;
    lab.stays(&id, &["21 08:00 done", "22 08:00 not: PlanChanged"])
        .await;
    // The owner's own is of no time, so it waits on. In another place it does not.
    lab.does(run_now(&id)).await;
    let there = lab.routine(&id).await;
    lab.does(change(&there, plan("bento", 10, 0))).await;
    assert!(lab.story(&id).await[2].ends_with("waits"));
    let there = lab.routine(&id).await;
    lab.does(change(&there, plan("lola", 10, 0))).await;
    assert!(lab.story(&id).await[2].ends_with("not: PlanChanged"));
    lab.completes(owners).await;
    lab.stays_len(&id, 3).await;
}

impl Lab {
    async fn stays_len(&mut self, id: &RoutineId, len: usize) {
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(self.runs(id).await.len(), len);
        self.all().await;
    }

    /// A channel of these bots.
    async fn channel(&mut self, name: &str, bots: Vec<BotId>) -> ChannelId {
        let spaces = self.client.state().await.spaces.expect("spaces");
        let make = Command::MakeChannel(MakeChannel {
            space_id: spaces[0].space_id.clone(),
            name: text(name),
            bot_ids: list(bots),
        });
        match self.client.ask(make).await {
            Reply::ChannelMade(made) => made.channel_id,
            other => panic!("no channel: {other:?}"),
        }
    }

    /// A bot that the owner makes from the app.
    async fn pipa(&mut self) -> BotMade {
        let spaces = self.client.state().await.spaces.expect("spaces");
        let make = Command::MakeBot(MakeBot {
            space_id: spaces[0].space_id.clone(),
            name: text("Pipa"),
            job: text("Convites"),
            look: a_bot("b", "b", BotActivity::Idle).look,
            folder: FolderChoice::Fresh(FreshFolder {
                name: NewFolderName("convites".into()),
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

    /// The events since the frame at `from`, by what they are of routines, bots and channels.
    fn told(&self, from: usize) -> Vec<&'static str> {
        let kinds = self.client.frames[from..].iter().filter_map(|frame| {
            let ServiceFrame::Event(EventEnvelope { event, .. }) = frame else {
                return None;
            };
            Some(match event {
                Event::RoutineRunChanged(_) => "run",
                Event::RoutineChanged(_) => "routine",
                Event::RoutineRemoved(_) => "routine gone",
                Event::ChannelChanged(_) => "channel",
                Event::ChannelRemoved(_) => "channel gone",
                Event::BotRemoved(_) => "bot gone",
                _ => return None,
            })
        });
        kinds.collect()
    }
}

#[tokio::test]
async fn a_routine_that_loses_its_place_is_paused_until_it_has_another() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let pipa = lab.pipa().await;
    let all = vec![bento(), lola(), pipa.bot_id.clone()];
    let channel = lab.channel("Release", all).await;
    let of = |bot: BotId| RoutinePlan {
        bot_id: bot,
        channel_id: channel.clone(),
        ..plan("bento", 8, 0)
    };
    let id = lab.creates(of(bento())).await;
    let hers = lab.creates(of(lola())).await;
    let owners = lab.writes("bento").await;
    lab.world.pass(MINUTE * 15);
    lab.until(&id, &["21 08:00 waits"]).await;
    lab.until(&hers, &["21 08:00 at it"]).await;

    let from = lab.client.frames.len();
    let edit = |bots: Vec<BotId>| {
        Command::EditChannel(EditChannel {
            channel_id: channel.clone(),
            name: None,
            bot_ids: Some(list(bots)),
        })
    };
    lab.does(edit(vec![lola(), pipa.bot_id.clone()])).await;
    assert_eq!(lab.told(from), ["run", "routine", "channel"]);
    lab.stays(&id, &["21 08:00 not: BotLeftChannel"]).await;
    let lost = lab.routine(&id).await;
    assert_eq!(lost.state, paused(PauseReason::BotLeftChannel));
    assert_eq!(lost.next_at, None);
    lab.refuses(run_now(&id), Why::BotNotInChannel).await;
    lab.refuses(resume(&id), Why::BotNotInChannel).await;
    assert_eq!(lab.client.ask(pause(&id)).await, ALREADY);
    lab.does(change(&lost, plan("bento", 8, 0))).await;
    let found = lab.routine(&id).await;
    assert_eq!(found.state, RoutineState::Active);
    lab.completes(owners).await;

    // One that the owner paused stays so once it has a place again.
    lab.does(pause(&hers)).await;
    let from = lab.client.frames.len();
    let gone = Command::RemoveChannel(RemoveChannel {
        channel_id: channel.clone(),
    });
    lab.does(gone).await;
    assert_eq!(lab.told(from), ["run", "routine", "channel gone"]);
    lab.stays(&hers, &["21 08:00 cancelled"]).await;
    let lost = lab.routine(&hers).await;
    assert_eq!(lost.state, paused(PauseReason::ChannelRemoved));
    lab.refuses(change(&lost, of(lola())), Why::NotFound).await;
    lab.does(change(&lost, plan("lola", 8, 0))).await;
    let found = lab.routine(&hers).await;
    assert_eq!(found.state, paused(PauseReason::Owner));
}

#[tokio::test]
async fn the_routines_of_a_removed_bot_go_before_it_and_its_old_runs_name_it() {
    let tower = Tower::whole();
    let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
    let pipa = lab.pipa().await;
    let own = |hour| RoutinePlan {
        bot_id: pipa.bot_id.clone(),
        channel_id: pipa.channel_id.clone(),
        ..plan("bento", hour, 0)
    };
    let (gone, stays) = (lab.creates(own(8)).await, lab.creates(own(9)).await);
    // One ran with that bot, and is of another one now.
    lab.does(run_now(&stays)).await;
    let there = lab.routine(&stays).await;
    lab.does(change(&there, plan("bento", 9, 0))).await;
    lab.world.pass(MINUTE * 15);
    lab.until(&gone, &["21 08:00 waits"]).await;
    let from = lab.client.frames.len();
    let remove_bot = Command::RemoveBot(RemoveBot {
        bot_id: pipa.bot_id.clone(),
    });
    while lab.client.ask(remove_bot.clone()).await != ACCEPTED {}
    let told = lab.told(from);
    assert_eq!(told, ["routine gone", "run", "bot gone"]);
    let page = lab.page(None, None).await;
    let faces = page.removed_bots.expect("its face");
    assert_eq!((faces.len(), &faces[0].bot_id), (1, &pipa.bot_id));
    assert_eq!(page.routines.len(), 1);
    let last = page.routines[0].last_run.as_ref().expect("a run");
    assert_eq!(word(last), "cancelled");
    let read = ReadRoutineRuns {
        routine_id: stays.clone(),
        before: None,
    };
    let Reply::RoutineRunsRead(runs) = lab.client.ask(Command::ReadRoutineRuns(read)).await else {
        panic!("no runs")
    };
    assert_eq!(runs.removed_bots.expect("its face").len(), 1);
    assert_eq!(lab.client.ask(remove(&gone)).await, ALREADY);
    lab.refuses(pause(&gone), Why::RoutineNotFound).await;
}

/// What it left goes on as a task, and counts as one of the two that run.
#[tokio::test]
async fn a_removed_routine_goes_with_its_history_and_its_task_goes_on() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.does(run_now(&id)).await;
    let (bot, turn) = lab.turn(&id).await;
    lab.says(
        &bot,
        Report::Began {
            turn: turn.clone(),
            at: None,
        },
    )
    .await;
    let task = work(&lab.runs(&id).await[0]).task_id.clone();
    lab.does(remove(&id)).await;
    assert_eq!(lab.all().await, []);
    assert_eq!(lab.client.ask(remove(&id)).await, ALREADY);
    let runs = ReadRoutineRuns {
        routine_id: id.clone(),
        before: None,
    };
    lab.refuses(Command::ReadRoutineRuns(runs), Why::RoutineNotFound)
        .await;
    let never = RoutineId("never".into());
    lab.refuses(remove(&never), Why::RoutineNotFound).await;
    let how = TurnEnd::Completed;
    lab.says(
        &bot,
        Report::Ended {
            turn,
            at: None,
            how,
        },
    )
    .await;
    let read = Command::ReadTask(ReadTask { task_id: task });
    let Reply::TaskRead(read) = lab.client.ask(read).await else {
        panic!("not a task")
    };
    assert_eq!(read.task.outcome, Some(TaskOutcome::Done));
    // The message still says who wrote it.
    let said = lab.client.page("ch_bento", None).await.messages;
    assert!(said.last().expect("the message").routine.is_some());
}

#[tokio::test]
async fn every_other_device_is_told_which_one_wrote_a_routine() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    let mut phone = lab.world.client("phone").await;
    let created = lab.routine(&id).await;
    let [notice] = &created.notices[..] else {
        panic!("{:?}", created.notices)
    };
    assert_eq!(notice.device_name.as_str(), "web");
    assert_eq!(notice.what, RoutineWriting::Created);
    lab.refuses(dismiss(&created, 0), Why::Invalid).await;
    // It writes once more: the same notice, under another name, so the phone does not dismiss what it did not see.
    lab.world.pass(SECOND);
    lab.does(change(&created, plan("bento", 9, 0))).await;
    let changed = lab.routine(&id).await;
    assert_eq!(changed.notices.len(), 1);
    assert_ne!(changed.notices[0].notice_id, notice.notice_id);
    assert_eq!(changed.notices[0].what, RoutineWriting::Created);
    assert_eq!(changed.notices[0].at, notice.at);
    assert_eq!(phone.ask(dismiss(&created, 0)).await, ALREADY);
    assert_eq!(phone.ask(dismiss(&changed, 0)).await, ACCEPTED);
    assert!(lab.routine(&id).await.notices.is_empty());
    assert_eq!(phone.ask(dismiss(&changed, 0)).await, ALREADY);

    // Four devices, and no room for a fifth until one is dismissed.
    for (n, name) in (10..).zip(["phone", "third", "a", "b"]) {
        let there = lab.routine(&id).await;
        let mut device = lab.world.client(name).await;
        let writes = change(&there, plan("bento", n, 0));
        assert_eq!(device.ask(writes).await, ACCEPTED);
    }
    let there = lab.routine(&id).await;
    let names: Vec<_> = there
        .notices
        .iter()
        .map(|n| n.device_name.as_str())
        .collect();
    assert_eq!(names, ["phone", "third", "a", "b"]);
    assert_eq!(there.notices[0].what, RoutineWriting::Changed);
    lab.refuses(change(&there, plan("bento", 7, 0)), Why::NoticesFull)
        .await;
    assert_eq!(lab.routine(&id).await, there);
    lab.does(dismiss(&there, 0)).await;
    let there = lab.routine(&id).await;
    lab.does(change(&there, plan("bento", 7, 0))).await;
    // One of a routine that is not there any more has nothing left to dismiss.
    let there = lab.routine(&id).await;
    lab.does(remove(&id)).await;
    assert_eq!(phone.ask(dismiss(&there, 0)).await, ALREADY);
}

#[tokio::test]
async fn a_routine_keeps_its_last_hundred_runs_and_reads_them_by_pages() {
    let mut lab = Lab::new().await;
    let id = lab.creates(plan("bento", 8, 0)).await;
    lab.world.pass(DAY * 130);
    lab.until_len(&id, 100).await;
    let runs = lab.runs(&id).await;
    assert_eq!(runs.len(), 100);
    assert!(runs.is_sorted_by_key(|run| moment(&run.due_at)));
    let last = runs.last().expect("one");
    assert_eq!(last.due_at, time("2027-04-29T08:00:00Z"));
    assert_eq!(word(last), "at it, late: ComputerOff");
    let missed = |run: &RoutineRun| word(run) == "not: ComputerOff";
    assert!(runs[..99].iter().all(missed));
    lab.ends(&id, TurnEnd::Completed).await;
    lab.does(run_now(&id)).await;
    let now = lab.runs(&id).await;
    assert_eq!((now.len(), &now[0]), (100, &runs[1]));
    // One that is not kept any more has nothing before it.
    let read = ReadRoutineRuns {
        routine_id: id.clone(),
        before: Some(runs[0].run_id.clone()),
    };
    let Reply::RoutineRunsRead(page) = lab.client.ask(Command::ReadRoutineRuns(read)).await else {
        panic!("not a page")
    };
    assert!(page.runs.is_empty() && !page.has_older);
}

// ---------- killed at each step ----------

const STEPS: [Step; 4] = [Step::Begun, Step::Applied, Step::Committed, Step::Told];

/// A service that was killed at this step of the unit that wrote what `wrote` counts, started again. And how many
/// messages it still has to hand over: none when the engine took the one of the run before the kill, as it does by
/// the step after the commit, which the clock's own work tells no one of.
async fn killed(
    lab: &mut Lab,
    step: Step,
    wrote: &str,
    does: impl AsyncFnOnce(&mut Lab),
) -> (Lab, usize) {
    lab.world.gate.walk();
    does(lab).await;
    let mut next = lab.world.killed_at(step, wrote).await;
    lab.world.gate.thaw();
    let taken = next.count(wrote) > 0 && next.count("SELECT count(*) FROM deliveries") == 0;
    next.start().await;
    (Lab::over(next).await, usize::from(!taken))
}

const RUNS: &str = "SELECT count(*) FROM routine_runs";

#[tokio::test]
async fn a_kill_at_any_step_of_a_time_leaves_one_run_with_its_message_and_its_task() {
    for step in STEPS {
        // Three days: the runs that did not happen are of the same unit of work.
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        let (mut next, hands) = killed(&mut lab, step, RUNS, async |lab| {
            lab.world.pass(DAY * 2 + HOUR);
        })
        .await;
        let story = [
            "21 08:00 not: ComputerOff",
            "22 08:00 not: ComputerOff",
            "23 08:00 at it, late: ComputerOff",
        ];
        next.until(&id, &story).await;
        next.world.hand.wait(hands).await;
        next.stays(&id, &story).await;
        assert_eq!(next.handed(), hands, "{step:?}");
        let said = next.client.page("ch_bento", None).await.messages;
        let of_it = said.iter().filter(|m| m.routine.is_some()).count();
        assert_eq!(of_it, 1, "{step:?}");
        next.ends(&id, TurnEnd::Completed).await;
        next.world.stop().await;
        for (what, count) in [("tasks", 1), ("turns", 0), ("routine_runs", 3)] {
            let sql = format!("SELECT count(*) FROM {what}");
            assert_eq!(next.world.count(&sql), count, "{what} at {step:?}");
        }
    }
}

#[tokio::test]
async fn a_kill_at_any_step_of_the_wait_of_a_run_begins_it_once() {
    for step in STEPS {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        let owners = lab.writes("bento").await;
        lab.world.pass(MINUTE * 15);
        lab.until(&id, &["21 08:00 waits"]).await;
        let began = "SELECT count(*) FROM routine_runs WHERE state = 'began'";
        // The end of the other turn is a unit of work before that one, and the walk goes over it.
        let reports = lab.world.reports();
        let (mut next, hands) = killed(&mut lab, step, began, async |_| {
            let (bot, turn) = owners;
            let how = TurnEnd::Completed;
            tokio::spawn(async move {
                reports
                    .report(
                        &bot,
                        Report::Ended {
                            turn,
                            at: None,
                            how,
                        },
                    )
                    .await
            });
        })
        .await;
        next.until(&id, &["21 08:00 at it"]).await;
        next.world.hand.wait(hands).await;
        next.stays(&id, &["21 08:00 at it"]).await;
        assert_eq!(next.handed(), hands, "{step:?}");
        let of_routine = "SELECT count(*) FROM messages WHERE routine IS NOT NULL";
        next.world.stop().await;
        assert_eq!(next.world.count(of_routine), 1, "{step:?}");
    }
}

#[tokio::test]
async fn a_kill_at_any_step_of_the_third_failure_pauses_the_routine_once() {
    for step in STEPS {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        lab.world.pass(MINUTE * 15);
        for day in 1..=2 {
            lab.until_len(&id, day).await;
            lab.ends(&id, TurnEnd::Failed).await;
            lab.world.pass(DAY - MINUTE * 10);
        }
        lab.until_len(&id, 3).await;
        let (bot, mut turn) = lab.turn(&id).await;
        for attempt in 1..=3 {
            turn.attempt = attempt;
            let turn = turn.clone();
            if attempt > 1 {
                let before = lab.handed();
                lab.world.pass(MINUTE * 5);
                lab.world.hand.wait(before + 1).await;
            }
            lab.says(
                &bot,
                Report::Began {
                    turn: turn.clone(),
                    at: None,
                },
            )
            .await;
            if attempt < 3 {
                let how = TurnEnd::Failed;
                lab.says(
                    &bot,
                    Report::Ended {
                        turn,
                        at: None,
                        how,
                    },
                )
                .await;
            }
        }
        let reports = lab.world.reports();
        let paused_now = "SELECT count(*) FROM routines WHERE paused = 'failures'";
        let last = Report::Ended {
            turn,
            at: None,
            how: TurnEnd::Failed,
        };
        let (to, says) = (bot.clone(), last.clone());
        let (mut next, _) = killed(&mut lab, step, paused_now, async |_| {
            tokio::spawn(async move { reports.report(&to, says).await });
        })
        .await;
        // The engine says it again of a turn whose end it did not see taken.
        let applied = matches!(step, Step::Committed | Step::Told);
        let said = next.world.reports().report(&bot, last).await;
        assert_eq!(said.is_ok(), !applied, "{step:?}");
        let routine = next.routine(&id).await;
        assert_eq!(routine.state, paused(PauseReason::Failures), "{step:?}");
        assert_eq!(next.runs(&id).await.len(), 3);
    }
}

#[tokio::test]
async fn a_kill_at_any_step_of_a_command_applies_it_once() {
    for step in STEPS {
        let applied = matches!(step, Step::Committed | Step::Told);
        let mut lab = Lab::new().await;
        let creates = envelope(create(plan("bento", 8, 0)));
        let sent = creates.clone();
        let (mut next, _) = killed(&mut lab, step, &answered(&creates), async |lab| {
            lab.client.send(&sent).await;
        })
        .await;
        assert_eq!(next.all().await.len(), usize::from(applied), "{step:?}");
        let Reply::RoutineCreated(created) = next.client.ask_with(&creates).await else {
            panic!("not created at {step:?}")
        };
        assert_eq!(next.all().await.len(), 1, "{step:?}");

        let id = created.routine_id;
        let runs = envelope(run_now(&id));
        let sent = runs.clone();
        let (mut last, _) = killed(&mut next, step, &answered(&runs), async |lab| {
            lab.client.send(&sent).await;
        })
        .await;
        let reply = last.client.ask_with(&runs).await;
        assert_eq!(reply, if applied { ALREADY } else { ACCEPTED }, "{step:?}");
        last.world.hand.wait(1).await;
        assert_eq!(last.runs(&id).await.len(), 1, "{step:?}");
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(last.handed(), 1, "{step:?}");
    }
}

/// The clock goes back, and is put right: each is one unit of work, and none of it is lost or done twice.
#[tokio::test]
async fn a_kill_at_any_step_of_a_clock_that_moves_leaves_the_day_as_it_was() {
    let behind = "SELECT count(*) FROM routines WHERE ahead <> '[]'";
    let right = "SELECT count(*) = 0 FROM routines WHERE ahead <> '[]'";
    // The clock's own work tells no one of the step after the commit.
    for step in [Step::Begun, Step::Applied, Step::Committed] {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        lab.world.pass(DAY * 2 + MINUTE * 16);
        let missed = ["21 08:00 not: ComputerOff", "22 08:00 not: ComputerOff"];
        lab.until_len(&id, 3).await;
        lab.ends(&id, TurnEnd::Completed).await;
        let ran = "23 08:00 done";
        let whole = [missed[0], missed[1], ran];
        let story = lab.story(&id).await;
        assert_eq!(story, whole);
        let (mut back, _) = killed(&mut lab, step, behind, async |lab| {
            lab.world.set_back(DAY * 2);
        })
        .await;
        back.until(&id, &[missed[0], ran]).await;
        let (mut put, _) = killed(&mut back, step, right, async |lab| {
            lab.world.set_ahead(DAY * 2);
        })
        .await;
        put.until(&id, &whole).await;
        put.stays(&id, &whole).await;
        assert_eq!(put.handed(), 0, "{step:?}");
        put.world.pass(DAY);
        put.until_len(&id, 4).await;
        assert_eq!(put.story(&id).await[3], "24 08:00 at it");
    }
}

// ---------- what a run is taken for ----------

/// Two that wait for the owner, or whose bot the owner paused, are not at work.
#[tokio::test]
async fn a_run_that_stands_still_keeps_no_other_from_running() {
    for by_pause in [false, true] {
        let tower = Tower::whole();
        let world = World::with_routines(ten(), by_pause.then_some(&tower)).await;
        let mut lab = Lab::over(world).await;
        let mut ids = vec![];
        for n in 0..4 {
            ids.push(lab.creates(plan(&n.to_string(), 8, 0)).await);
        }
        lab.world.pass(MINUTE * 15);
        for (still, goes) in [(0, 2), (1, 3)] {
            lab.until(&ids[still], &["21 08:00 at it"]).await;
            lab.until(&ids[goes], &["21 08:00 waits"]).await;
            let (bot, turn) = lab.turn(&ids[still]).await;
            lab.says(&bot, Report::Began { turn, at: None }).await;
            if by_pause {
                lab.does(pause_bot(&bot)).await;
            } else {
                let mut asked = push_request("k1");
                asked.channel = ChannelId(bot.0.replace("bot_", "ch_"));
                lab.says(&bot, Report::Asked(Box::new(asked))).await;
            }
            lab.until(&ids[goes], &["21 08:00 at it"]).await;
        }
    }
}

/// The bot answers the owner between two tries of a run, and that is not how the run went.
#[tokio::test]
async fn the_words_of_a_run_are_of_its_own_turns() {
    for own in [None, Some("I could not get in")] {
        let mut lab = Lab::new().await;
        let id = lab.creates(plan("bento", 8, 0)).await;
        lab.world.pass(MINUTE * 15);
        lab.until(&id, &["21 08:00 at it"]).await;
        let (bot, mut turn) = lab.turn(&id).await;
        for attempt in 1..=3 {
            turn.attempt = attempt;
            if attempt > 1 {
                let before = lab.handed();
                lab.world.pass(MINUTE * 5);
                lab.world.hand.wait(before + 1).await;
            }
            lab.says(
                &bot,
                Report::Began {
                    turn: turn.clone(),
                    at: None,
                },
            )
            .await;
            if let Some(own) = own.filter(|_| attempt == 1) {
                lab.world.wrote("own", 0, own).await;
                lab.world.finished("own").await;
            }
            // Cut: this turn may go on after what the owner asks meanwhile.
            let how = TurnEnd::Cut;
            lab.says(
                &bot,
                Report::Ended {
                    turn: turn.clone(),
                    at: None,
                    how,
                },
            )
            .await;
            if attempt < 3 {
                let owners = lab.writes("bento").await;
                let key = format!("other{attempt}");
                lab.world.wrote(&key, 0, "It is four").await;
                lab.world.finished(&key).await;
                lab.completes(owners).await;
            }
        }
        lab.until_len(&id, 1).await;
        let runs = lab.runs(&id).await;
        let ended = work(&runs[0]);
        assert_eq!(ended.state, TaskState::Finished);
        assert_eq!(ended.result.as_ref().map(|r| r.as_str()), own);
    }
}

// ---------- a bot that goes to another folder ----------

/// Pipa, who the owner can have work in another folder, and her routine of 8:00.
struct Moving {
    lab: Lab,
    tower: Tower,
    pipa: BotMade,
    id: RoutineId,
}

impl Moving {
    async fn new() -> Self {
        let tower = Tower::whole();
        let mut lab = Lab::over(World::with_routines(seed(), Some(&tower)).await).await;
        let pipa = crate::changing::pipa(&mut lab.client, &tower).await;
        let id = lab
            .creates(RoutinePlan {
                bot_id: pipa.bot_id.clone(),
                channel_id: pipa.channel_id.clone(),
                ..plan("pipa", 8, 0)
            })
            .await;
        Self {
            lab,
            tower,
            pipa,
            id,
        }
    }

    fn edit(&self, folder: &str) -> CommandEnvelope {
        envelope(Command::EditBot(EditBot {
            folder: Some(fresh(folder)),
            ..nothing(&self.pipa.bot_id)
        }))
    }

    /// The computer was asked for the move, and says nothing yet.
    async fn leaves(&mut self, folder: &str) -> CommandEnvelope {
        let edit = self.edit(folder);
        let asked = Question::GoTo(self.pipa.bot_id.clone());
        let before = self.tower.asked().iter().filter(|q| **q == asked).count();
        self.tower.late(true);
        self.lab.client.send(&edit).await;
        self.tower.until_asked(&asked, before + 1).await;
        edit
    }

    async fn arrives(&mut self, edit: &CommandEnvelope) {
        self.tower.late(false);
        let reply = self.lab.client.reply_to(&edit.command_id).await;
        assert_eq!(reply, ACCEPTED);
    }

    async fn says(&self, report: Report) {
        self.lab.says(&self.pipa.bot_id, report).await;
    }

    async fn began(&self, turn: &Turn) {
        self.says(Report::Began {
            turn: turn.clone(),
            at: None,
        })
        .await;
    }

    async fn ended(&self, turn: &Turn, how: TurnEnd) {
        let turn = turn.clone();
        self.says(Report::Ended {
            turn,
            at: None,
            how,
        })
        .await;
    }

    /// The bot asks the owner something in the run, and its engine says that it waits for the answer.
    async fn asks(&mut self) -> BotRequestId {
        let mut asked = push_request(&format!("k{}", self.tower.asked().len()));
        asked.channel = self.pipa.channel_id.clone();
        asked.refusals = vec![Refusal::Deny, Refusal::DenyWithNote, Refusal::CancelTask];
        self.says(Report::Asked(Box::new(asked))).await;
        self.says(Report::Activity(BotActivity::AwaitingApproval))
            .await;
        let requests = self.lab.client.state().await.requests;
        requests.last().expect("a request").request_id.clone()
    }

    /// What the engine was handed from the delivery `from` on.
    fn bodies(&self, from: usize) -> Vec<&'static str> {
        let taken = self.lab.world.hand.taken();
        let word = |body: &Body| match body {
            Body::Message { .. } => "message",
            Body::GoOn(_) => "go on",
            Body::Moved(_) => "moved",
            Body::Stop { .. } => "stop",
            Body::Resumed => "resumed",
            Body::Answer { .. } => "answer",
            Body::Left { .. } => "left",
        };
        taken[from..].iter().map(|d| word(&d.body)).collect()
    }

    /// The new try, which the engine gets once the bot is where it went.
    async fn tried(&mut self, from: usize, attempt: u32) -> Turn {
        let on = soon(async {
            loop {
                let taken = self.lab.world.hand.taken();
                let on = taken[from..].iter().find_map(|d| match &d.body {
                    Body::GoOn(on) if on.turn.attempt == attempt => Some(on.turn.clone()),
                    _ => None,
                });
                match on {
                    Some(on) => return on,
                    None => tokio::time::sleep(Duration::from_millis(1)).await,
                }
            }
        });
        on.await
    }
}

/// A time that comes while the bot is on its way waits for it, and the run is in the new folder. When the day is over
/// before the bot is there, it did not run.
#[tokio::test]
async fn a_time_that_comes_as_the_bot_moves_waits_for_it_until_the_day_is_over() {
    let mut moving = Moving::new().await;
    let id = moving.id.clone();
    let edit = moving.leaves("b").await;
    moving.lab.world.pass(MINUTE * 15);
    moving.lab.until(&id, &["21 08:00 waits"]).await;
    moving.lab.world.pass(MINUTE * 5);
    assert_eq!(moving.lab.handed(), 0);
    moving.arrives(&edit).await;
    let late = "21 08:00 at it, late: BotBusy";
    moving.lab.until(&id, &[late]).await;
    moving.lab.world.hand.wait(2).await;
    assert_eq!(moving.bodies(0), ["moved", "message"]);
    moving.lab.ends(&id, TurnEnd::Completed).await;

    let edit = moving.leaves("c").await;
    moving.lab.world.pass(DAY);
    let done = "21 08:00 done, late: BotBusy";
    moving.lab.until(&id, &[done, "22 08:00 waits"]).await;
    moving.lab.world.pass(HOUR * 16);
    let story = [done, "22 08:00 not: BotBusy"];
    moving.lab.until(&id, &story).await;
    moving.arrives(&edit).await;
    moving.lab.stays(&id, &story).await;
    assert_eq!(moving.bodies(2), ["moved"]);
    let routine = moving.lab.routine(&id).await;
    assert_eq!(routine.next_at, Some(time("2026-12-23T08:00:00Z")));
    moving.lab.world.pass(HOUR * 8 - MINUTE * 5);
    moving
        .lab
        .until(&id, &[done, story[1], "23 08:00 at it"])
        .await;
}

/// Why a run does not go on when its bot moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rests {
    ForItsTry,
    AtTheLimit,
    Paused,
    /// The move itself cut its turn, and the engine said so before the bot was there.
    Cut,
    /// So too, while it waited for the owner's answer.
    CutAsItAsks,
}

const RESTS: [Rests; 5] = [
    Rests::ForItsTry,
    Rests::AtTheLimit,
    Rests::Paused,
    Rests::Cut,
    Rests::CutAsItAsks,
];

impl Moving {
    /// The run that is open rests so, the bot goes to this folder, and the run is tried there. Gives its turn.
    async fn moves_at_rest(&mut self, rests: Rests, folder: &str) -> Turn {
        let id = self.id.clone();
        let (bot, first) = self.lab.turn(&id).await;
        self.began(&first).await;
        let from = self.lab.handed();
        match rests {
            Rests::ForItsTry => self.ended(&first, TurnEnd::Failed).await,
            Rests::AtTheLimit => self.ended(&first, TurnEnd::Limit).await,
            Rests::Paused => {
                self.lab.does(pause_bot(&bot)).await;
                self.ended(&first, TurnEnd::Stopped).await;
            }
            Rests::Cut | Rests::CutAsItAsks => {}
        }
        let edit = self.leaves(folder).await;
        if rests == Rests::CutAsItAsks {
            self.asks().await;
        }
        if matches!(rests, Rests::Cut | Rests::CutAsItAsks) {
            self.ended(&first, TurnEnd::Stopped).await;
        }
        self.arrives(&edit).await;
        assert_eq!(self.lab.client.state().await.requests.len(), 0);
        if rests == Rests::Paused {
            self.lab.does(resume_bot(&bot)).await;
        }
        self.lab.world.pass(HOUR);
        let second = self.tried(from, 2).await;
        let bodies = self.bodies(from);
        assert_eq!(bodies.first(), Some(&"moved"), "{rests:?}: {bodies:?}");
        let tries = bodies.iter().filter(|body| **body == "go on").count();
        assert_eq!(tries, 1, "{rests:?}: {bodies:?}");
        second
    }
}

/// It goes on in the new folder, and has one end there.
#[tokio::test]
async fn a_run_at_rest_goes_on_where_its_bot_went() {
    for rests in RESTS {
        let mut moving = Moving::new().await;
        let id = moving.id.clone();
        moving.lab.world.pass(MINUTE * 15);
        moving.lab.until(&id, &["21 08:00 at it"]).await;
        let second = moving.moves_at_rest(rests, "b").await;
        moving.lab.stays(&id, &["21 08:00 at it"]).await;
        moving.began(&second).await;
        moving.ended(&second, TurnEnd::Completed).await;
        moving.lab.until(&id, &["21 08:00 done"]).await;
        let handed = moving.lab.handed();
        moving.lab.world.pass(HOUR * 5);
        moving.lab.stays(&id, &["21 08:00 done"]).await;
        assert_eq!(moving.lab.handed(), handed, "{rests:?}");
        moving.lab.world.pass(HOUR * 18);
        moving
            .lab
            .until(&id, &["21 08:00 done", "22 08:00 at it"])
            .await;
    }
}

/// A run that fails after its bot moved is one failure, and the move is none.
#[tokio::test]
async fn a_run_that_moved_counts_once_for_the_three_failures() {
    for rests in RESTS {
        let mut moving = Moving::new().await;
        let id = moving.id.clone();
        moving.lab.world.pass(MINUTE * 15);
        for (day, folder) in (1..).zip(["b", "c", "d"]) {
            moving.lab.until_len(&id, day).await;
            let mut turn = moving.moves_at_rest(rests, folder).await;
            // Only a try that failed by itself counts as one of the three.
            let left = if rests == Rests::ForItsTry { 2 } else { 3 };
            for n in 1..=left {
                let story = moving.lab.story(&id).await;
                assert!(story[day - 1].contains("at it"), "{rests:?}: {story:?}");
                let from = moving.lab.handed();
                moving.began(&turn).await;
                moving.ended(&turn, TurnEnd::Failed).await;
                if n < left {
                    moving.lab.world.pass(MINUTE * 5);
                    turn = moving.tried(from, turn.attempt + 1).await;
                }
            }
            let story = moving.lab.story(&id).await;
            assert!(story[day - 1].contains("failed"), "{rests:?}: {story:?}");
            let expected = match day {
                3 => paused(PauseReason::Failures),
                _ => RoutineState::Active,
            };
            let state = moving.lab.routine(&id).await.state;
            assert_eq!(state, expected, "{rests:?}, day {day}");
            // To a little after the next time.
            moving.lab.world.pass(HOUR * 23);
        }
    }
}

/// The turn that the move stopped begins again in the new folder by itself, and ends there. What the bot says there is
/// what the run came to.
#[tokio::test]
async fn a_run_whose_turn_goes_along_has_one_end() {
    let mut moving = Moving::new().await;
    let id = moving.id.clone();
    moving.lab.world.pass(MINUTE * 15);
    moving.lab.until(&id, &["21 08:00 at it"]).await;
    let (_, first) = moving.lab.turn(&id).await;
    moving.began(&first).await;
    let from = moving.lab.handed();
    let edit = moving.leaves("b").await;
    moving.ended(&first, TurnEnd::Stopped).await;
    moving.arrives(&edit).await;
    moving.lab.world.hand.wait(from + 1).await;
    moving.began(&first).await;
    moving.ended(&first, TurnEnd::Completed).await;
    moving.lab.until(&id, &["21 08:00 done"]).await;
    moving.lab.world.pass(HOUR);
    moving.lab.stays(&id, &["21 08:00 done"]).await;
    assert_eq!(moving.bodies(from), ["moved"]);
}

/// How the owner gets out of a question that keeps the bot in its folder.
#[derive(Clone, Copy, Debug)]
enum Out {
    Answers,
    StopsByTheAnswer,
    CancelsTheTask,
    PausesTheBot,
}

/// A bot whose run waits for the owner is at work, so it does not move, and each way out of the question is open.
#[tokio::test]
async fn a_bot_whose_run_asks_the_owner_moves_once_that_is_over() {
    for out in [
        Out::Answers,
        Out::StopsByTheAnswer,
        Out::CancelsTheTask,
        Out::PausesTheBot,
    ] {
        let mut moving = Moving::new().await;
        let id = moving.id.clone();
        moving.lab.world.pass(MINUTE * 15);
        moving.lab.until(&id, &["21 08:00 at it"]).await;
        let (bot, first) = moving.lab.turn(&id).await;
        moving.began(&first).await;
        let request = moving.asks().await;
        let refused = moving.lab.client.ask_with(&moving.edit("b")).await;
        assert_eq!(refused, rejected(Why::BotWorking), "{out:?}");
        // Also days later, with the times of the routine that found it so.
        moving.lab.world.pass(DAY);
        let asks = "22 08:00 not: LastRunAwaitsOwner";
        moving.lab.until(&id, &["21 08:00 at it", asks]).await;
        let refused = moving.lab.client.ask_with(&moving.edit("b")).await;
        assert_eq!(refused, rejected(Why::BotWorking), "{out:?}");

        let task = {
            let runs = moving.lab.runs(&id).await;
            work(&runs[0]).task_id.clone()
        };
        let ends = match out {
            Out::Answers => {
                moving.lab.does(answer(&request, RequestReply::Deny)).await;
                moving.ended(&first, TurnEnd::Completed).await;
                "21 08:00 done"
            }
            Out::StopsByTheAnswer => {
                let stops = answer(&request, RequestReply::CancelTask);
                moving.lab.does(stops).await;
                "21 08:00 cancelled"
            }
            Out::CancelsTheTask => {
                let cancel = Command::CancelTask(CancelTask { task_id: task });
                moving.lab.does(cancel).await;
                "21 08:00 cancelled"
            }
            Out::PausesTheBot => {
                moving.lab.does(pause_bot(&bot)).await;
                "21 08:00 at it"
            }
        };
        if !matches!(out, Out::PausesTheBot) {
            // The engine says so once the turn is over.
            moving.says(Report::Activity(BotActivity::Idle)).await;
        }
        let from = moving.lab.handed();
        let moved = moving.lab.client.ask_with(&moving.edit("b")).await;
        assert_eq!(moved, ACCEPTED, "{out:?}");
        assert_eq!(moving.lab.client.state().await.requests.len(), 0);
        moving.lab.until(&id, &[ends, asks]).await;
        if matches!(out, Out::PausesTheBot) {
            moving.ended(&first, TurnEnd::Stopped).await;
            moving.lab.does(resume_bot(&bot)).await;
            moving.lab.world.pass(MINUTE * 2);
            let second = moving.tried(from, 2).await;
            moving.began(&second).await;
            moving.ended(&second, TurnEnd::Completed).await;
            moving.lab.until(&id, &["21 08:00 done", asks]).await;
        }
        let waited = match out {
            Out::PausesTheBot => MINUTE * 2,
            _ => Duration::ZERO,
        };
        moving.lab.world.pass(DAY - waited);
        moving.lab.until_len(&id, 3).await;
        let story = moving.lab.story(&id).await;
        assert_eq!(story[2], "23 08:00 at it", "{out:?}");
    }
}
