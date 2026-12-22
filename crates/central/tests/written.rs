//! What `Reports::message` answers, in a run and after a kill at every step, and that an engine that
//! goes by it leaves every text whole in the conversation, once.

mod support;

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

fn failed(reason: FailureReason) -> Result<Written, Refused> {
    Ok(Written::Failed {
        reason: Some(reason),
    })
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
    assert_eq!(asked(&world, "b").await, failed(FailureReason::TooLong));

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
    let reports = world.reports();
    world.stop().await;
    let late = soon(reports.message(&bento(), &key("a"))).await;
    assert_eq!(late, Err(Refused::Unavailable));
    world.start().await;
    assert_eq!(
        asked(&world, "e").await,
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
        Ok(Written::Failed { reason: None })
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

/// What an engine does that starts again and finds the turn in its own history: it asks where each
/// message stands, and sends what the owner does not have.
async fn send_what_is_missing(reports: &Reports) -> Vec<Written> {
    let mut found = vec![];
    for (name, pieces, whole) in turn() {
        let stands = reports.message(&bento(), &key(name)).await;
        let stands = stands.expect("an answer");
        found.push(stands.clone());
        let under = match stands {
            Written::NotHeld => key(name),
            Written::Failed {
                reason: Some(FailureReason::ServiceRestarted),
            } => key(&format!("{name}.2")),
            Written::Finished | Written::Failed { .. } => continue,
            Written::Writing { .. } => panic!("{name}: no one is writing it"),
        };
        send(reports, under, &pieces.concat(), whole).await;
    }
    found
}

async fn send(reports: &Reports, under: Key, text: &str, whole: bool) {
    let wrote = piece_of(under.as_str(), 0, text);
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

/// Kills a run at `step`, and judges the next one. False when the run ended before that step.
async fn killed_at(step: usize) -> bool {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let folder = folder.path();
    let mut held = Store::open(&store(folder), Clock::system()).expect("a new store");
    held.seed(&seed()).expect("seeded");
    drop(held);
    let own = std::env::current_exe().expect("this test");
    let run = tokio::process::Command::new(own)
        .args(["--exact", "after_a_kill_at_any_step_the_answer_is_true"])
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
    let found = send_what_is_missing(&reports).await;
    for ((name, _, _), stands) in turn().iter().zip(&found) {
        let of_it: Vec<_> = told
            .lines()
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
            .collect();
        let cut = Written::Failed {
            reason: Some(FailureReason::ServiceRestarted),
        };
        let stopped = Written::Failed {
            reason: Some(FailureReason::Stopped),
        };
        // A kill between a commit and its answer leaves one step more than the engine heard of.
        let may_be = match of_it.last() {
            None => vec![Written::NotHeld, cut],
            Some(&"finished") => vec![Written::Finished],
            Some(&"failed") => vec![stopped],
            Some(_) => vec![cut, Written::Finished, stopped],
        };
        assert!(
            may_be.contains(stands),
            "step {step}, {name}: {stands:?} after {of_it:?}"
        );
    }
    // Asked again, nothing is missing.
    for (name, _, whole) in turn() {
        let mut stands = reports.message(&bento(), &key(name)).await;
        if stands == failed(FailureReason::ServiceRestarted) {
            stands = reports.message(&bento(), &key(&format!("{name}.2"))).await;
        }
        let expected = if whole {
            Ok(Written::Finished)
        } else {
            failed(FailureReason::Stopped)
        };
        assert_eq!(stands, expected, "step {step}, {name}");
    }
    central.stop().await;

    // The conversation, as the store holds it: each text whole once, and what was cut is the start
    // of one, marked as cut.
    let sql = rusqlite::Connection::open(store(folder)).expect("the store");
    let mut rows = sql
        .prepare("SELECT text, coalesce(failure, state) FROM messages WHERE bot_id IS NOT NULL ORDER BY ord")
        .expect("a query");
    let rows: Vec<(String, String)> = rows
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .and_then(Iterator::collect)
        .expect("rows");
    let texts = turn().map(|(_, pieces, _)| pieces.concat());
    let whole = |text: &str, how: &str| rows.iter().filter(|r| r.0 == text && r.1 == how).count();
    assert_eq!(whole(&texts[0], "complete"), 1, "step {step}");
    assert_eq!(whole(&texts[1], "stopped"), 1, "step {step}");
    // The third fills two messages and ends in one more.
    assert_eq!(whole("end", "complete"), 1, "step {step}");
    let cut: Vec<_> = rows.iter().filter(|r| r.1 == "serviceRestarted").collect();
    assert!(cut.len() <= 1, "step {step}: {} were cut", cut.len());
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
