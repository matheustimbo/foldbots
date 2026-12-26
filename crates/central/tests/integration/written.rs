//! What `Reports::message` answers, in a run and after a kill at every step, and that an engine that
//! goes by it leaves every text whole in the conversation, once.

use crate::support;

use central::engine::{Key, Refused, Report, Written};
use central::{Clock, Limits, Options, Reports, Step, Store, Timing, serve};
use client_contract::bounds::MESSAGE_TEXT_MAX;
use client_contract::*;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use support::*;

async fn asked(world: &World, message: &str) -> Result<Written, Refused> {
    soon(world.reports().message(&bento(), &key(message))).await
}

/// A text that failed in its first message.
fn failed(reason: FailureReason) -> Result<Written, Refused> {
    let reason = Some(reason);
    Ok(Written::Failed { reason, whole: 0 })
}

#[tokio::test]
async fn the_answer_says_where_a_message_stands() {
    let limits = Limits {
        message_parts: 2,
        ..Limits::default()
    };
    let mut world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    assert_eq!(asked(&world, "a").await, Ok(Written::NotHeld));
    // A piece with nothing in it starts no message.
    world.wrote("a", 0, "").await;
    assert_eq!(asked(&world, "a").await, Ok(Written::NotHeld));

    // In code points, and the next piece goes on from there.
    world.wrote("a", 0, "Olá 🌍").await;
    assert_eq!(asked(&world, "a").await, Ok(Written::Writing { have: 5 }));
    world.wrote("a", 5, "!").await;
    assert_eq!(asked(&world, "a").await, Ok(Written::Writing { have: 6 }));
    let position = client.state().await.position;
    for _ in 0..3 {
        asked(&world, "a").await.expect("an answer");
    }
    assert_eq!(
        client.state().await.position,
        position,
        "asking changed something"
    );
    world.finished("a").await;
    assert_eq!(asked(&world, "a").await, Ok(Written::Finished));

    // A text of two messages counts as one, whole and cut.
    let long = "é".repeat(MESSAGE_TEXT_MAX + 7);
    world.wrote("b", 0, &long).await;
    let have = long.chars().count() as u64;
    assert_eq!(asked(&world, "b").await, Ok(Written::Writing { have }));
    let past = world.report(piece_of("b", have, long)).await;
    assert_eq!(past, Err(Refused::Unshowable));
    let too_long = Written::Failed {
        reason: Some(FailureReason::TooLong),
        whole: MESSAGE_TEXT_MAX as u64,
    };
    assert_eq!(asked(&world, "b").await, Ok(too_long));

    world.wrote("c", 0, "half").await;
    world
        .report(Report::Failed { message: key("c") })
        .await
        .expect("taken");
    assert_eq!(asked(&world, "c").await, failed(FailureReason::Stopped));
    world.wrote("d", 0, "half").await;
    let bytes = world.report(piece_of("d", 4, vec![0xff])).await;
    assert_eq!(bytes, Err(Refused::Unshowable));
    assert_eq!(asked(&world, "d").await, failed(FailureReason::Unreadable));

    // The key is one bot's own, and a bot the service does not have has none.
    let lolas = world.reports().message(&lola(), &key("a")).await;
    assert_eq!(lolas, Ok(Written::NotHeld));
    let nobody = BotId("nobody".into());
    let nobodys = world.reports().message(&nobody, &key("a")).await;
    assert_eq!(nobodys, Err(Refused::Unknown));

    world.wrote("e", 0, "cut").await;
    let full = "f".repeat(MESSAGE_TEXT_MAX);
    world.wrote("f", 0, &full).await;
    let reports = world.reports();
    world.stop().await;
    let late = soon(reports.message(&bento(), &key("a"))).await;
    assert_eq!(late, Err(Refused::Unavailable));
    world.start().await;
    assert_eq!(
        asked(&world, "e").await,
        failed(FailureReason::ServiceRestarted)
    );
    // A message that was full when it was cut is not among those that are whole.
    assert_eq!(
        asked(&world, "f").await,
        failed(FailureReason::ServiceRestarted)
    );
    assert_eq!(asked(&world, "a").await, Ok(Written::Finished));
    assert_eq!(asked(&world, "c").await, failed(FailureReason::Stopped));

    // One that failed under a version of the service that kept no reason.
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    sql.execute("UPDATE messages SET failure = NULL", [])
        .expect("forgotten");
    drop(sql);
    world.start().await;
    assert_eq!(
        asked(&world, "e").await,
        Ok(Written::Failed {
            reason: None,
            whole: 0
        })
    );
}

#[tokio::test]
async fn asking_does_not_count_in_the_bots_rate() {
    let limits = Limits {
        reports_per_second: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    world.wrote("a", 0, "x").await;
    let started = std::time::Instant::now();
    for _ in 0..200 {
        let have = asked(&world, "a").await;
        assert_eq!(have, Ok(Written::Writing { have: 1 }));
    }
    // At the bot's rate they take 99 seconds.
    assert!(started.elapsed().as_secs() < 50, "asking has a rate");
}

#[tokio::test]
async fn an_engine_that_gave_up_on_its_reports_hears_what_they_did() {
    let world = World::new().await;
    world.gate.freeze();
    for (at, piece) in (0..).zip(["x", "y", "z"]) {
        let gave_up = world.report(piece_of("a", at, piece));
        let gave_up = tokio::time::timeout(Duration::from_millis(20), gave_up).await;
        assert!(gave_up.is_err(), "it was answered: {gave_up:?}");
    }
    let reports = world.reports();
    let (bento, a) = (bento(), key("a"));
    let mut asks = std::pin::pin!(reports.message(&bento, &a));
    let early = tokio::time::timeout(Duration::from_millis(20), &mut asks).await;
    assert!(early.is_err(), "it did not wait: {early:?}");
    world.gate.thaw();
    assert_eq!(soon(asks).await, Ok(Written::Writing { have: 3 }));
}

/// Polls `call` once and leaves it as it is, as a `select!` does whose other arm is ready.
async fn set_aside<T>(call: &mut (impl Future<Output = T> + Unpin)) {
    tokio::select! {
        biased;
        _ = call => panic!("it ended at once"),
        () = std::future::ready(()) => {}
    }
}

#[tokio::test]
async fn a_report_set_aside_stops_no_other_call_of_its_bot() {
    let world = World::new().await;
    let reports = world.reports();
    let (bento, a) = (bento(), key("a"));
    let mut first = std::pin::pin!(reports.report(&bento, piece_of("a", 0, "x")));
    set_aside(&mut first).await;
    let within = Duration::from_secs(5);
    let asked = tokio::time::timeout(within, reports.message(&bento, &a)).await;
    assert_eq!(asked, Ok(Ok(Written::NotHeld)));
    let other = tokio::spawn({
        let (reports, bento) = (reports.clone(), bento.clone());
        async move { reports.report(&bento, piece_of("b", 0, "y")).await }
    });
    let taken = tokio::time::timeout(within, other).await;
    assert_eq!(taken.expect("it waits").expect("joined"), Ok(()));
    // Taken up again, it goes on.
    assert_eq!(soon(first).await, Ok(()));
    let held = soon(reports.message(&bento, &a)).await;
    assert_eq!(held, Ok(Written::Writing { have: 1 }));
}

#[tokio::test]
async fn a_report_set_aside_keeps_its_place_until_it_is_dropped() {
    let limits = Limits {
        reports_in_flight: 1,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let reports = world.reports();
    let (bento, a) = (bento(), key("a"));
    let mut first = Box::pin(reports.report(&bento, piece_of("a", 0, "x")));
    set_aside(&mut first).await;
    let mut asks = std::pin::pin!(reports.message(&bento, &a));
    let early = tokio::time::timeout(Duration::from_millis(50), &mut asks).await;
    assert!(early.is_err(), "two in flight: {early:?}");
    drop(first);
    // It was dropped before it was queued, so nothing of it was recorded.
    assert_eq!(soon(asks).await, Ok(Written::NotHeld));
}

#[tokio::test]
async fn a_question_may_come_before_a_report_that_the_rate_holds_back() {
    let limits = Limits {
        reports_per_second: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    world.wrote("a", 0, "x").await;
    world.wrote("a", 1, "y").await;
    let (bento, a) = (bento(), key("a"));
    let reports = world.reports();
    let (taken, held) = tokio::join!(
        biased;
        world.report(piece_of("a", 2, "z")),
        reports.message(&bento, &a),
    );
    assert_eq!(taken, Ok(()));
    assert_eq!(held, Ok(Written::Writing { have: 2 }));
    let held = soon(reports.message(&bento, &a)).await;
    assert_eq!(held, Ok(Written::Writing { have: 3 }));
}

#[tokio::test]
async fn reports_given_up_before_they_had_a_place_cost_the_bot_nothing_of_its_rate() {
    let limits = Limits {
        reports_in_flight: 1,
        reports_per_second: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut first = Box::pin(world.report(piece_of("a", 0, "x")));
    set_aside(&mut first).await;
    for _ in 0..200 {
        set_aside(&mut Box::pin(world.report(piece_of("a", 0, "x")))).await;
    }
    assert_eq!(soon(first).await, Ok(()));
    let started = std::time::Instant::now();
    world.wrote("a", 1, "y").await;
    // At the bot's rate the 200 would take 100 seconds.
    assert!(started.elapsed().as_secs() < 50, "they were counted");
}

#[tokio::test]
async fn asking_counts_among_the_reports_in_flight() {
    let limits = Limits {
        reports_in_flight: 3,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let reports = world.reports();
    let (bento, a) = (bento(), key("a"));
    let short = Duration::from_millis(20);
    world.gate.freeze();
    let write = world.report(piece_of("a", 0, "x"));
    assert!(tokio::time::timeout(short, write).await.is_err());
    soon(async {
        while !world.gate.holds() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    for _ in 0..5 {
        let ask = tokio::time::timeout(short, reports.message(&bento, &a));
        assert!(ask.await.is_err(), "the core is held");
    }
    // The core is at one of the three.
    assert_eq!(world.queued(), (1, 2));
    world.gate.thaw();
    assert_eq!(
        soon(reports.message(&bento, &a)).await,
        Ok(Written::Writing { have: 1 })
    );
}

// ---------- an engine that goes by the answer ----------

/// What the port asks of an engine that finds, after a break, a text it wrote under `name`: it asks
/// what the owner has, and sends the rest, until it is all there. Returns the first answer.
async fn catch_up(reports: &Reports, name: &str, text: &str, whole: bool) -> Written {
    let mut rest = text;
    let mut first = None;
    for (under, held) in ask_each(reports, name).await {
        first.get_or_insert(held.clone());
        match held {
            Written::NotHeld => send(reports, under, 0, rest, whole).await,
            Written::Failed {
                reason: Some(FailureReason::ServiceRestarted | FailureReason::Silent),
                whole: held,
            } => rest = from(rest, held),
            Written::Finished | Written::Failed { .. } => break,
            Written::Writing { have } => {
                send(reports, under, have, from(rest, have), whole).await;
                break;
            }
        }
    }
    first.expect("an answer")
}

/// The text without its first `count` code points.
fn from(text: &str, count: u64) -> &str {
    let mut left = text.chars();
    left.by_ref().take(count as usize).for_each(drop);
    left.as_str()
}

/// The answers under `name`, `name.2`, `name.3` and on, to the first key that is not held.
async fn ask_each(reports: &Reports, name: &str) -> Vec<(Key, Written)> {
    let mut answers = vec![];
    for n in 1.. {
        let under = match n {
            1 => key(name),
            n => key(&format!("{name}.{n}")),
        };
        let held = soon(reports.message(&bento(), &under)).await;
        let held = held.expect("an answer");
        let last = held == Written::NotHeld;
        answers.push((under, held));
        if last {
            break;
        }
    }
    answers
}

/// Sends `text`, which stands at `offset` under the key, and the end of the message.
async fn send(reports: &Reports, under: Key, offset: u64, text: &str, whole: bool) {
    let wrote = piece_of(under.as_str(), offset, text);
    let message = under;
    let end = if whole {
        Report::Finished { message }
    } else {
        Report::Failed { message }
    };
    for report in [wrote, end] {
        assert_eq!(reports.report(&bento(), report).await, Ok(()));
    }
}

/// What the owner reads of the bots, without the messages the service cut.
fn read(store: &Path) -> String {
    let sql = rusqlite::Connection::open(store).expect("the store");
    let mut rows = sql
        .prepare(
            "SELECT text FROM messages WHERE bot_id IS NOT NULL
             AND coalesce(failure, '') NOT IN ('serviceRestarted', 'silent') ORDER BY ord",
        )
        .expect("a query");
    let rows = rows.query_map([], |r| r.get::<_, String>(0));
    rows.and_then(Iterator::collect).expect("rows")
}

#[tokio::test]
async fn a_long_text_cut_twice_is_there_whole_and_once() {
    let timing = Timing {
        tick: Duration::from_millis(5),
        ..Timing::default()
    };
    let mut world = World::with(seed(), Limits::default(), timing).await;
    let part = |c: &str| c.repeat(MESSAGE_TEXT_MAX);
    let text = [part("a"), part("b"), "the end".to_owned()].concat();
    // The first message whole, and the service stops in the second.
    world.wrote("a", 0, &text[..MESSAGE_TEXT_MAX + 5]).await;
    world.stop().await;
    world.start().await;
    // What is left again, one message whole, and then nothing for ten minutes.
    let mut client = world.client("web").await;
    let left = &text[MESSAGE_TEXT_MAX..];
    world.wrote("a.2", 0, &left[..MESSAGE_TEXT_MAX + 5]).await;
    world.pass(Duration::from_secs(600));
    let cut = client.event(|e| matches!(e, Event::MessageFailed(_)).then_some(()));
    cut.await;
    catch_up(&world.reports(), "a", &text, true).await;
    world.stop().await;
    let held = read(&world.path());
    assert_eq!(held.len(), text.len());
    assert!(held == text, "another text is there");
}

/// The engine starts again and the service does not: the text goes on under the key it has, in the
/// first of its chain or in a later one.
#[tokio::test]
async fn a_text_goes_on_after_the_engine_alone_started_again() {
    let mut world = World::with(seed(), Limits::default(), Timing::default()).await;
    let part = "é".repeat(MESSAGE_TEXT_MAX);
    let text = format!("{part}and the end");
    // Its first message is whole, and the second is being written.
    let have = MESSAGE_TEXT_MAX as u64 + 3;
    let so_far: String = text.chars().take(have as usize).collect();
    world.wrote("a", 0, &so_far).await;
    world.wrote("b", 0, "one ").await;
    let first = catch_up(&world.reports(), "a", &text, true).await;
    assert_eq!(first, Written::Writing { have });

    // The service cut `b`, and then the engine alone starts again while it writes `b.2`.
    world.stop().await;
    world.start().await;
    world.wrote("b.2", 0, "one two").await;
    let first = catch_up(&world.reports(), "b", "one two three", true).await;
    assert_eq!(
        first,
        failed(FailureReason::ServiceRestarted).expect("an answer")
    );
    let chain = ask_each(&world.reports(), "b").await;
    let ends: Vec<_> = chain.into_iter().map(|(_, held)| held).collect();
    assert_eq!(ends[1..], [Written::Finished, Written::NotHeld]);
    world.stop().await;
    assert!(read(&world.path()) == format!("{text}one two three"));
}

// ---------- a kill at every step ----------

const KILL_AT: &str = "FOLDBOTS_TEST_KILL_AT";
const FOLDER: &str = "FOLDBOTS_TEST_FOLDER";

/// The texts a turn of the bot writes, each under its key, in pieces. The bot stops in the second.
fn turn() -> [(&'static str, Vec<String>, bool); 3] {
    let pieces = |texts: &[&str]| texts.iter().map(|t| (*t).to_owned()).collect();
    let long = "ab".repeat(MESSAGE_TEXT_MAX / 2);
    [
        ("a", pieces(&["Olá, ", "mundo"]), true),
        ("b", pieces(&["I started and"]), false),
        ("c", vec![long.clone(), format!("{long}end")], true),
    ]
}

fn store(folder: &Path) -> PathBuf {
    folder.join("store/central.db")
}

fn options() -> Options {
    Options::new(([127, 0, 0, 1], 0).into())
}

/// Writes the turn. After each report the service took it says so in the file `told`, which outlives
/// the process.
async fn write_the_turn(folder: &Path, kill_at: usize) {
    let mut options = options();
    let steps = AtomicUsize::new(0);
    options.on_step = Some(Box::new(move |_: Step| {
        if steps.fetch_add(1, Ordering::Relaxed) + 1 == kill_at {
            let own = rustix::process::getpid();
            rustix::process::kill_process(own, rustix::process::Signal::KILL).ok();
        }
    }));
    let store = Store::open(&store(folder), Clock::system()).expect("the store");
    let central = serve(store, options, |_| Hand::default()).await;
    let central = central.expect("it starts");
    let reports = central.reports();
    let mut told = std::fs::File::create(folder.join("told")).expect("a file");
    for (name, pieces, whole) in turn() {
        let mut have = 0;
        for piece in pieces {
            let count = piece.chars().count() as u64;
            let taken = reports.report(&bento(), piece_of(name, have, piece)).await;
            assert_eq!(taken, Ok(()));
            have += count;
            writeln!(told, "{name} {have}").expect("told");
        }
        let message = key(name);
        let (report, how) = if whole {
            (Report::Finished { message }, "finished")
        } else {
            (Report::Failed { message }, "failed")
        };
        assert_eq!(reports.report(&bento(), report).await, Ok(()));
        writeln!(told, "{name} {how}").expect("told");
    }
    central.stop().await;
}

/// Kills a run at `step`, and judges the next one. False when the run ended before that step.
async fn killed_at(step: usize) -> bool {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let folder = folder.path();
    let mut held = Store::open(&store(folder), Clock::system()).expect("a new store");
    held.seed(&seed()).expect("seeded");
    drop(held);
    let own = std::env::current_exe().expect("this test");
    let run = tokio::process::Command::new(own)
        .args([
            "--exact",
            "written::after_a_kill_at_any_step_the_answer_is_true",
        ])
        .env_clear()
        .env(KILL_AT, step.to_string())
        .env(FOLDER, folder)
        .kill_on_drop(true)
        .output();
    let run = soon(run).await.expect("it runs");
    if run.status.success() {
        return false;
    }
    let said = String::from_utf8_lossy(&run.stdout);
    assert_eq!(run.status.signal(), Some(9), "step {step}: {said}");

    let told = std::fs::read_to_string(folder.join("told")).unwrap_or_default();
    let held = Store::open(&store(folder), Clock::system()).expect("the store again");
    let central = serve(held, options(), |_| Hand::default()).await;
    let central = central.expect("it starts again");
    let reports = central.reports();
    for (name, pieces, whole) in turn() {
        let stands = catch_up(&reports, name, &pieces.concat(), whole).await;
        let stands = match stands {
            Written::NotHeld => "nothing",
            Written::Finished => "finished",
            Written::Failed {
                reason: Some(FailureReason::ServiceRestarted),
                ..
            } => "cut",
            Written::Failed {
                reason: Some(FailureReason::Stopped),
                ..
            } => "failed",
            other => panic!("step {step}, {name}: {other:?}"),
        };
        let of_it: Vec<_> = told
            .lines()
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
            .collect();
        // A kill between a commit and its answer leaves one step more than the engine heard of.
        let may_be = match of_it.last() {
            None => vec!["nothing", "cut"],
            Some(&"finished") => vec!["finished"],
            Some(&"failed") => vec!["failed"],
            Some(_) => vec!["cut", "finished", "failed"],
        };
        assert!(
            may_be.contains(&stands),
            "step {step}, {name}: {stands} after {of_it:?}"
        );
    }
    central.stop().await;

    let cut = count(
        &store(folder),
        "SELECT count(*) FROM messages WHERE failure = 'serviceRestarted'",
    );
    assert!(cut <= 1, "step {step}: {cut} were cut");
    let texts = turn().map(|(_, pieces, _)| pieces.concat()).concat();
    let held = read(&store(folder));
    let lengths = (held.len(), texts.len());
    assert!(held == texts, "step {step}: {lengths:?}, held and written");
    true
}

#[test]
fn after_a_kill_at_any_step_the_answer_is_true() {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    if let (Ok(at), Some(folder)) = (std::env::var(KILL_AT), std::env::var_os(FOLDER)) {
        let at = at.parse().expect("a number");
        return runtime.block_on(write_the_turn(Path::new(&folder), at));
    }
    let killed = runtime.block_on(async {
        let mut runs = tokio::task::JoinSet::new();
        let (mut next, mut killed, mut over) = (1, 0, false);
        while !over || !runs.is_empty() {
            while !over && runs.len() < 8 {
                runs.spawn(killed_at(next));
                next += 1;
            }
            let was_killed = runs.join_next().await.expect("a run").expect("it held");
            killed += usize::from(was_killed);
            over |= !was_killed;
        }
        killed
    });
    println!("{killed} kills in a turn");
    // Three steps of the start, four of each of eight reports, and the last job of the stop.
    assert!(killed >= 3 + 4 * 8, "only {killed} kills");
}
