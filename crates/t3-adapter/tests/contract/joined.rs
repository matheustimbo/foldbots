//! Tasks with both real sides: the central service keeps them, and the connector follows the turns of a real T3
//! Code, with the bot confined. Whatever ends in the middle, each piece of work is done once and has one end.

use central::{Timing, serve};
use client_contract::{
    EditBot, FolderChoice, FolderPath, SuspendReason, Suspension, Task, TaskOutcome, TaskState,
    UseFolder,
};
use owner::tasks::done;

use super::super::super::turn::steps::limit_for;
use super::*;

/// The bot gives its two steps, the first `done` of them done. `id` is of one call alone.
fn gives(id: &str, done: usize) -> [String; 2] {
    let steps = ["Read", "Mend"].iter().enumerate();
    let steps: Vec<_> = steps
        .map(|(at, text)| json!({ "text": text, "done": at < done }))
        .collect();
    let input = json!({ "title": "Links", "steps": steps });
    [uses(id, "mcp__foldbots__task_steps", &input), gave(id)]
}

/// A turn that gives its steps and is at the second one until it is cut.
fn stays_at_work() -> Vec<String> {
    let mut steps = gives("one", 1).to_vec();
    steps.extend([says("w", "Working."), on_cue("never")]);
    steps
}

/// A turn that does all of it.
fn does_all() -> Vec<String> {
    let mut steps = gives("all", 2).to_vec();
    steps.extend([says("a", "All done."), ends(None)]);
    steps
}

fn suspended(reason: SuspendReason) -> TaskState {
    TaskState::Suspended(Suspension { reason })
}

/// How a task ended, the try the owner saw last, and how many of its steps are done.
fn end_of(task: &Task) -> (Option<TaskOutcome>, u32, usize) {
    (task.outcome.clone(), task.attempt, done(task))
}

/// How often the bot said that all was done.
fn times_done(read: &[Said]) -> usize {
    let done = |said: &&Said| **said == Said::whole("All done.");
    read.iter().filter(done).count()
}

impl Talk {
    /// Changes what the message `lab-play:<name>` plays from now on. A new try holds the owner's words at its end, so
    /// it plays the same name.
    fn replays(&self, name: &str, steps: &[String]) {
        write(
            &self.bot.state(&format!("{name}.play")),
            &(steps.join("\n") + "\n"),
            0o600,
        );
    }

    /// Nothing more begins in the thread for a while: these are all the turns it ever has.
    async fn stays(&self, thread: &ThreadId, stand: &[&str]) {
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(self.stand(thread).await, stand);
    }
}

/// The three programs are killed in one turn, one after the other. T3 Code goes on with it by itself, and the
/// service sends no try beside that. The steps that are left wait for the owner, whose next words end the task.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_task_outlives_a_kill_of_each_program() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        talk.play(&mut owner, "links", &stays_at_work()).await;
        let task = owner.until_stands(BOT, TaskState::Running).await;
        assert_eq!((task.title.as_str(), done(&task)), ("Links", 1));

        talk.kill_node().await;
        talk.start_node().await;
        talk.clean(server.kill().await);
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.until_it(BOT, BotActivity::Working).await;
        let same = owner.until_stands(BOT, TaskState::Running).await;
        assert_eq!((&same.task_id, done(&same)), (&task.task_id, 1));

        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        owner.until_it(BOT, BotActivity::Paused).await;
        talk.lab.serve_again(&endpoint).await;
        let left = suspended(SuspendReason::StepsLeft);
        let same = owner.until_stands(BOT, left).await;
        assert_eq!((&same.task_id, same.attempt), (&task.task_id, 1));

        talk.play(&mut owner, "rest", &does_all()).await;
        let over = owner.until_stands(BOT, TaskState::Finished).await;
        assert_eq!(over.task_id, task.task_id);
        assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 1, 2));
        let thread = talk.thread(&mut owner).await;
        talk.stays(&thread, &["cancelled", "completed", "completed"])
            .await;
        assert_eq!(times_done(&owner.reads(BOT).await), 1);
        talk.finish(server).await;
    })
    .await;
}

/// The bot's own process dies in a turn. A minute later the service has it go on, and says that it is the second try.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_task_whose_bot_crashed_is_done_in_its_second_try() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let mut steps = gives("one", 1).to_vec();
        steps.extend([says("w", "Working."), on_cue("dies"), "!".to_owned()]);
        talk.play(&mut owner, "links", &steps).await;
        owner.until_stands(BOT, TaskState::Running).await;
        talk.replays("links", &does_all());
        talk.cue("dies");
        let waits = owner.until_stands(BOT, TaskState::Waiting).await;
        assert_eq!(waits.attempt, 2);
        let over = owner.until_stands(BOT, TaskState::Finished).await;
        assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 2, 2));
        let thread = talk.thread(&mut owner).await;
        talk.stays(&thread, &["failed", "completed"]).await;
        assert_eq!(times_done(&owner.reads(BOT).await), 1);
        talk.finish(server).await;
    })
    .await;
}

/// The owner pauses the bot in a task and resumes it: it goes on, and that is no try. Then they cancel another, whose
/// turn is stopped, and the bot answers what they write next.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_task_goes_on_after_a_pause_and_another_ends_when_it_is_cancelled() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        talk.play(&mut owner, "links", &stays_at_work()).await;
        owner.until_stands(BOT, TaskState::Running).await;
        let thread = talk.thread(&mut owner).await;
        assert_eq!(owner.client.ask(pause(BOT)).await, ACCEPTED);
        let paused = suspended(SuspendReason::BotPaused);
        owner.until_stands(BOT, paused).await;
        talk.until_run(&thread, 0, "interrupted").await;
        talk.replays("links", &does_all());
        assert_eq!(owner.client.ask(resume(BOT)).await, ACCEPTED);
        let over = owner.until_stands(BOT, TaskState::Finished).await;
        assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 1, 2));

        talk.play(&mut owner, "other", &stays_at_work()).await;
        let open = soon(async {
            loop {
                if let [open] = &owner.all_tasks(BOT).await.0[..] {
                    return open.clone();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        owner.cancels(&open).await;
        talk.until_run(&thread, 2, "interrupted").await;
        let answer = [says("n", "Here."), ends(None)];
        talk.play(&mut owner, "next", &answer).await;
        let here = |read: &[Said]| read.last() == Some(&Said::whole("Here."));
        owner.until_reads(BOT, here).await;
        let (open, ended) = owner.all_tasks(BOT).await;
        assert_eq!(open, []);
        let ends: Vec<_> = ended.iter().map(end_of).collect();
        let cancelled = (Some(TaskOutcome::Cancelled), 1, 1);
        assert_eq!(ends, [(Some(TaskOutcome::Done), 1, 2), cancelled]);
        let all = ["interrupted", "completed", "interrupted", "completed"];
        talk.stays(&thread, &all).await;
        talk.finish(server).await;
    })
    .await;
}

/// The bot meets the usage limit in a task. T3 Code goes on after it by itself, or the service does, and never both.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_task_at_the_usage_limit_goes_on_once() {
    each_binary(|bin| async move {
        tokio::join!(at_the_limit(&bin, true), at_the_limit(&bin, false));
    })
    .await;
}

/// `by_itself`: with T3 Code's setting to go on after a limit, which is off at first.
async fn at_the_limit(bin: &Binary, by_itself: bool) {
    let mut talk = Talk::new(bin).await;
    talk.start_node().await;
    if by_itself {
        go_on_after_limits(&talk).await;
    }
    let (setup, store, mut options) = talk.in_process();
    // The service's hour is short, and shorter than T3 Code's own limit: it would come beside that.
    options.tasks = true;
    options.timing = Timing {
        tick: Duration::from_millis(200),
        task_limit: Duration::from_secs(if by_itself { 1 } else { 3 }),
        ..Timing::default()
    };
    let made = t3_adapter::central::engine(setup).await;
    let made = made.expect("good files");
    let central = serve(store, options, made.engine).await;
    let central = central.expect("it serves");
    let mut owner = Owner::open(central.addr()).await;
    owner.until_it(BOT, BotActivity::Idle).await;

    let mut steps = gives("one", if by_itself { 2 } else { 1 }).to_vec();
    steps.extend([says("w", "Working."), on_cue("meets")]);
    steps.extend([limit_for(25), ends(Some("limit"))]);
    talk.play(&mut owner, "links", &steps).await;
    owner.until_stands(BOT, TaskState::Running).await;
    talk.replays("links", &does_all());
    talk.cue("meets");
    let limited = suspended(SuspendReason::RateLimited);
    owner.until_stands(BOT, limited).await;
    let over = owner.until_stands(BOT, TaskState::Finished).await;
    assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 1, 2));
    let thread = talk.thread(&mut owner).await;
    talk.stays(&thread, &["failed", "completed"]).await;
    // T3 Code goes on with words of its own, and the service with the owner's, which play the rest.
    let by_the_service = times_done(&owner.reads(BOT).await);
    assert_eq!(by_the_service, usize::from(!by_itself));
    central.stop().await;
    talk.ends().await;
}

/// What waits behind the usage limit goes on with nothing but the owner's next message, which T3 Code answers first.
/// `queue.resume` is refused until then, so neither that nor a pause at the limit may keep the message back. What waits
/// is marked as held only from the pause on. The T3 Code of `tests/central` does all of it the same.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_waits_behind_the_usage_limit_is_answered_once() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        // A task ends with a step left, while another message waits.
        let mut steps = gives("one", 1).to_vec();
        steps.extend([says("w", "Working."), on_cue("leaves"), ends(None)]);
        talk.play(&mut owner, "links", &steps).await;
        owner.until_stands(BOT, TaskState::Running).await;
        let thread = talk.thread(&mut owner).await;
        let limited = [on_cue("meets"), limit_for(3600), ends(Some("limit"))];
        talk.play(&mut owner, "limited", &limited).await;
        talk.until_run(&thread, 1, "queued").await;
        talk.cue("leaves");
        let left = suspended(SuspendReason::StepsLeft);
        owner.until_stands(BOT, left).await;
        talk.until_run(&thread, 1, "running").await;
        // The owner's word on that step waits behind the turn that meets the limit.
        talk.play(&mut owner, "rest", &does_all()).await;
        talk.until_run(&thread, 2, "queued").await;
        talk.cue("meets");
        talk.until_run(&thread, 1, "failed").await;
        // T3 Code does not say that it holds it, and the bot is not shown as at work.
        owner.until_it(BOT, BotActivity::Error).await;
        let go_on = json!({ "type": "queue.resume", "threadId": thread });
        let refused = talk.other(go_on).await.map_err(why);
        let refused = refused.expect_err("it is behind the limit");
        let words = "Continue the limited thread before resuming its queue.";
        assert!(refused.contains(words), "{refused}");
        assert_ne!(talk.runs(&thread).await[2]["queueHeld"], true);

        // A stop marks it as held, and it is refused the same.
        assert_eq!(owner.client.ask(pause(BOT)).await, ACCEPTED);
        owner.until_it(BOT, BotActivity::Paused).await;
        soon(async {
            while talk.runs(&thread).await[2]["queueHeld"] != true {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        assert_eq!(owner.client.ask(resume(BOT)).await, ACCEPTED);
        let answer = [says("n", "Here."), ends(None)];
        talk.play(&mut owner, "next", &answer).await;
        let over = owner.until_stands(BOT, TaskState::Finished).await;
        assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 1, 2));
        let all = ["completed", "failed", "completed", "completed"];
        talk.stays(&thread, &all).await;
        let read = owner.reads(BOT).await;
        let ends = [Said::whole("Here."), Said::whole("All done.")];
        assert!(read.ends_with(&ends), "{read:?}");
        assert_eq!(times_done(&read), 1);
        talk.finish(server).await;
    })
    .await;
}

/// The owner has T3 Code go on by itself after a usage limit.
async fn go_on_after_limits(talk: &Talk) {
    let admin = [Scope::OrchestrationRead, Scope::SettingsWrite];
    let admin = talk.lab.client(&admin).await;
    let patch = json!({ "patch": { "autoResumeLimitedThreads": true } });
    admin.call(RawSettings(patch)).await.expect("the setting");
}

fn goes_to_site(bot: &str) -> Command {
    Command::EditBot(EditBot {
        bot_id: Id(bot.into()),
        name: None,
        job: None,
        look: None,
        folder: Some(FolderChoice::Use(UseFolder {
            path: FolderPath("Projetos/site".into()),
        })),
        acts: None,
        publishes: None,
        strength: None,
    })
}

/// The bot goes to another folder with a task and with a message that waits behind it. The message goes along as the
/// turn it was, and the task by a new try. Each is done there, once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_that_moves_takes_its_task_and_what_waits_along() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        let site = talk.lab.dir().join("home/Projetos/site");
        fs::create_dir_all(&site).expect("a folder");
        let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
        let pipa = talk.makes(&mut owner, make).await;
        let own = owner.channel(&pipa.id).await;
        let was = ThreadId::new(made_of(&["thread", &own, &pipa.id]));

        talk.plays(&mut owner, &pipa, &stays_at_work()).await;
        let task = owner.until_stands(&pipa.id, TaskState::Running).await;
        owner.write(&pipa.id, "lab-play:waits").await;
        talk.until_run(&was, 1, "queued").await;
        assert_eq!(owner.client.ask(pause(&pipa.id)).await, ACCEPTED);
        talk.until_held(&was, 0).await;
        assert_eq!(owner.client.ask(goes_to_site(&pipa.id)).await, ACCEPTED);
        let there = pipa.state.ancestors().nth(2).expect("its places");
        let there = there.join("g2/state");
        let says_only = [says("n", "It waited."), ends(None)];
        for (name, steps) in [("first", &does_all()[..]), ("waits", &says_only)] {
            let play = there.join(format!("{name}.play"));
            write(&play, &(steps.join("\n") + "\n"), 0o600);
        }
        assert_eq!(owner.client.ask(resume(&pipa.id)).await, ACCEPTED);

        let over = owner.until_stands(&pipa.id, TaskState::Finished).await;
        assert_eq!(over.task_id, task.task_id);
        assert_eq!(end_of(&over), (Some(TaskOutcome::Done), 1, 2));
        let waited = |read: &[Said]| read.contains(&Said::whole("It waited."));
        let read = owner.until_reads(&pipa.id, waited).await;
        assert_eq!(times_done(&read), 1);
        let is = ThreadId::new(made_of(&["elsewhere", &own, &pipa.id, "2", "1"]));
        talk.stays(&is, &["completed", "completed"]).await;
        let cwd = fs::read_to_string(there.join("cwd")).expect("it ran there");
        assert_eq!(cwd.trim_end(), site.to_str().expect("text"));
        // Both turns are over for the service too: it has nothing left to wait for.
        assert_eq!(owner.all_tasks(&pipa.id).await.0, []);
        talk.play(&mut owner, "talk", &[ends(None)]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        talk.finish(server).await;
    })
    .await;
}
