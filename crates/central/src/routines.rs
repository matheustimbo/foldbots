//! The routines: what the owner does with one, when each run begins and what keeps it, and what its task comes to.
//! The crate's docs say the rules, and [`times`](crate::times) has those of the clock.
//!
//! What is planned goes by the wall clock, which can jump and be set back. Two things hold whatever it does: a
//! routine has one run at most for each moment, and one that began by its schedule uses up the day. All of a change
//! is one unit of work, so a kill leaves a time that did not come yet, or its run with the message and the task.

use crate::changing::is_paused;
use crate::commands::{accepted, put, rejected};
use crate::engine::Turn;
use crate::limits::Limits;
use crate::removed::Faces;
use crate::roll::Authorised;
use crate::space::{Tx, fits, json, named, new_id, parse, word};
use crate::tasks;
use crate::times::{self, Week};
use crate::updates;
use client_contract::bounds::{
    ROUTINE_NOTICES_MAX, ROUTINE_RUNS_MAX, ROUTINE_RUNS_PAGE_MAX, ROUTINES_MAX, ROUTINES_PAGE_MAX,
    RUN_RESULT_MAX,
};
use client_contract::*;
use rusqlite::{OptionalExtension, Row, params};
use std::collections::VecDeque;

type Sql<T> = rusqlite::Result<T>;

/// Runs at once, of all routines together.
const AT_ONCE: i64 = 2;
/// Runs of the schedule that fail one after the other, and pause the routine.
const FAILURES: u32 = 3;
/// A run that begins later than this after its time says why. The service looks every ten seconds, and what waits
/// for the bot to end a sentence is on time for the owner.
const LATE: i64 = 60_000;
/// How far back missed times are looked for. A routine of one day a week has more than the history keeps in it.
const BACK: i64 = 750 * 24 * 3_600_000;

/// A routine, as the store has it.
#[derive(Clone)]
struct Held {
    id: RoutineId,
    revision: u32,
    plan: RoutinePlan,
    /// By the owner, or its failures.
    paused: Option<PauseReason>,
    /// It has no place to run in.
    lost: Option<PauseReason>,
    failures: u32,
    next: Option<i64>,
    /// No time until then is still to come.
    looked: i64,
    /// The same, each once the clock is there again. The nearest one is the last.
    ahead: Vec<i64>,
}

/// A run, as the store has it.
struct Run {
    run: RoutineRun,
    due: i64,
    since: i64,
    kept_first: Option<RunObstacle>,
    /// `None` in one that waits is of a run that was made in this unit of work, and that no client heard of.
    kept_last: Option<RunObstacle>,
    started: Option<i64>,
    worked: i64,
    working: Option<i64>,
    said: Option<String>,
    said_from: Option<i64>,
}

// ---------- the store ----------

fn read_held(r: &Row<'_>) -> Sql<Held> {
    let reason = |column| -> Sql<Option<PauseReason>> {
        let reason: Option<String> = r.get(column)?;
        reason.map(|reason| named(&reason)).transpose()
    };
    Ok(Held {
        id: RoutineId(r.get("routine_id")?),
        revision: r.get("revision")?,
        plan: RoutinePlan {
            name: fits(Text::new(r.get::<_, String>("name")?))?,
            text: fits(Text::new(r.get::<_, String>("text")?))?,
            bot_id: BotId(r.get("bot_id")?),
            channel_id: ChannelId(r.get("channel_id")?),
            schedule: parse(&r.get::<_, String>("schedule")?)?,
        },
        paused: reason("paused")?,
        lost: reason("lost")?,
        failures: r.get("failures")?,
        next: r.get("next")?,
        looked: r.get("looked")?,
        ahead: parse(&r.get::<_, String>("ahead")?)?,
    })
}

fn read_run(r: &Row<'_>) -> Sql<Run> {
    let kept = |column| -> Sql<Option<RunObstacle>> {
        let kept: Option<String> = r.get(column)?;
        kept.map(|kept| named(&kept)).transpose()
    };
    let due = r.get("due")?;
    Ok(Run {
        run: RoutineRun {
            run_id: RoutineRunId(r.get("run_id")?),
            routine_id: RoutineId(r.get("routine_id")?),
            bot_id: BotId(r.get("bot_id")?),
            due_at: crate::clock::Now(due).timestamp(),
            cause: named(&r.get::<_, String>("cause")?)?,
            progress: parse(&r.get::<_, String>("progress")?)?,
        },
        due,
        since: r.get("since")?,
        kept_first: kept("kept_first")?,
        kept_last: kept("kept_last")?,
        started: r.get("started")?,
        worked: r.get("worked")?,
        working: r.get("working")?,
        said: r.get("said")?,
        said_from: r.get("said_from")?,
    })
}

fn by_id(tx: &Tx<'_>, routine: &RoutineId) -> Sql<Option<Held>> {
    let of = "SELECT * FROM routines WHERE routine_id = ?1";
    tx.sql.query_row(of, [&routine.0], read_held).optional()
}

/// The routines that `which` picks, in the order they were created.
fn some(tx: &Tx<'_>, which: &str, of: impl rusqlite::Params) -> Sql<Vec<Held>> {
    tx.sql
        .prepare(&format!(
            "SELECT * FROM routines WHERE {which} ORDER BY ord"
        ))?
        .query_map(of, read_held)?
        .collect()
}

/// The run that waits, or that began and did not end. There is one at most.
fn open_run(tx: &Tx<'_>, routine: &RoutineId) -> Sql<Option<Run>> {
    let open = "SELECT * FROM routine_runs WHERE routine_id = ?1 AND state IN ('waiting', 'began')";
    tx.sql.query_row(open, [&routine.0], read_run).optional()
}

/// The one due last.
fn last_run(tx: &Tx<'_>, routine: &RoutineId) -> Sql<Option<RoutineRun>> {
    let last = "SELECT * FROM routine_runs WHERE routine_id = ?1 AND state <> 'aside' ORDER BY due DESC LIMIT 1";
    let last = tx.sql.query_row(last, [&routine.0], read_run).optional()?;
    Ok(last.map(|last| last.run))
}

/// The runs that wait, the one due first before the others.
fn waiting(tx: &Tx<'_>) -> Sql<Vec<Run>> {
    tx.sql
        .prepare("SELECT * FROM routine_runs WHERE state = 'waiting' ORDER BY due, ord")?
        .query_map([], read_run)?
        .collect()
}

impl Held {
    fn state(&self) -> RoutineState {
        // Without a place it takes another plan, whoever paused it besides.
        match self.lost.as_ref().or(self.paused.as_ref()) {
            Some(why) => RoutineState::Paused(RoutinePause { why: why.clone() }),
            None => RoutineState::Active,
        }
    }

    fn is_active(&self) -> bool {
        self.lost.is_none() && self.paused.is_none()
    }

    fn week(&self) -> Option<Week> {
        Week::held(&self.plan.schedule)
    }
}

/// The routine as the clients read it.
fn shown(tx: &Tx<'_>, held: &Held) -> Sql<Routine> {
    let last_run = last_run(tx, &held.id)?;
    let open = open_run(tx, &held.id)?.map(|open| open.run);
    let is_last = |run: &RoutineRun| last_run.as_ref().is_some_and(|l| l.run_id == run.run_id);
    let notices = tx
        .sql
        .prepare("SELECT * FROM routine_notices WHERE routine_id = ?1 ORDER BY ord")?
        .query_map([&held.id.0], |r| {
            Ok(RoutineNotice {
                notice_id: RoutineNoticeId(r.get("notice_id")?),
                client_id: ClientId(r.get("client_id")?),
                device_name: fits(Text::new(r.get::<_, String>("device_name")?))?,
                what: named(&r.get::<_, String>("what")?)?,
                at: Timestamp(r.get("at")?),
            })
        })?
        .collect::<Sql<Vec<_>>>()?;
    Ok(Routine {
        routine_id: held.id.clone(),
        revision: held.revision,
        plan: held.plan.clone(),
        state: held.state(),
        next_at: held.next.map(|at| crate::clock::Now(at).timestamp()),
        open_run: open.filter(|run| !is_last(run)),
        last_run,
        notices: fits(List::new(notices))?,
    })
}

/// Tells every client how the routine is now.
fn changed(tx: &mut Tx<'_>, held: &Held) -> Sql<()> {
    let routine = Box::new(shown(tx, held)?);
    tx.emit(Event::RoutineChanged(RoutineChanged { routine }))
        .map(drop)
}

/// Writes the routine, and nobody hears of it by this.
fn write(tx: &Tx<'_>, held: &Held) -> Sql<()> {
    let RoutinePlan {
        name,
        text,
        bot_id,
        channel_id,
        schedule,
    } = &held.plan;
    let reason = |reason: &Option<PauseReason>| reason.as_ref().map(word).transpose();
    tx.sql
        .execute(
            "UPDATE routines SET revision = ?2, name = ?3, text = ?4, bot_id = ?5, channel_id = ?6, schedule = ?7,
               paused = ?8, lost = ?9, failures = ?10, next = ?11, looked = ?12, ahead = ?13
             WHERE routine_id = ?1",
            params![
                held.id.0,
                held.revision,
                name.as_str(),
                text.as_str(),
                bot_id.0,
                channel_id.0,
                json(schedule)?,
                reason(&held.paused)?,
                reason(&held.lost)?,
                held.failures,
                held.next,
                held.looked,
                json(&held.ahead)?
            ],
        )
        .map(drop)
}

/// Writes the routine, and tells every client when its state or its next time is another.
fn save(tx: &mut Tx<'_>, was: &Held, held: &Held) -> Sql<()> {
    write(tx, held)?;
    if (was.state(), was.next) != (held.state(), held.next) {
        changed(tx, held)?;
    }
    Ok(())
}

/// Writes how the run is now, and tells every client.
fn tell(tx: &mut Tx<'_>, held: &Run) -> Sql<()> {
    write_run(tx, held)?;
    let run = Box::new(held.run.clone());
    tx.emit(Event::RoutineRunChanged(RoutineRunChanged { run }))
        .map(drop)
}

fn write_run(tx: &Tx<'_>, run: &Run) -> Sql<()> {
    let state = match &run.run.progress {
        RunProgress::Waiting => "waiting",
        RunProgress::Began(work) if work.outcome.is_none() => "began",
        _ => "over",
    };
    let kept = |kept: &Option<RunObstacle>| kept.as_ref().map(word).transpose();
    tx.sql
        .execute(
            "UPDATE routine_runs SET state = ?2, progress = ?3, kept_first = ?4, kept_last = ?5, started = ?6,
               worked = ?7, working = ?8, said = ?9, said_from = ?10 WHERE run_id = ?1",
            params![
                run.run.run_id.0,
                state,
                json(&run.run.progress)?,
                kept(&run.kept_first)?,
                kept(&run.kept_last)?,
                run.started,
                run.worked,
                run.working,
                run.said,
                run.said_from
            ],
        )
        .map(drop)
}

/// Makes the run of this moment, which waits. The clients hear of it by what becomes of it next, in the same unit
/// of work.
fn make(tx: &Tx<'_>, held: &Held, due: i64, cause: RunCause) -> Sql<Run> {
    let late = tx.now.0.saturating_sub(due) > LATE;
    let run = Run {
        run: RoutineRun {
            run_id: RoutineRunId(new_id("run")),
            routine_id: held.id.clone(),
            bot_id: held.plan.bot_id.clone(),
            due_at: crate::clock::Now(due).timestamp(),
            cause,
            progress: RunProgress::Waiting,
        },
        due,
        since: tx.now.0,
        // It could not begin at its time, whatever keeps it now.
        kept_first: late.then_some(RunObstacle::ComputerOff),
        kept_last: None,
        started: None,
        worked: 0,
        working: None,
        said: None,
        said_from: None,
    };
    // What was said of this moment when the clock was ahead.
    let before = "DELETE FROM routine_runs WHERE routine_id = ?1 AND due = ?2 AND started IS NULL
                    AND state IN ('over', 'aside')";
    tx.sql.execute(before, params![held.id.0, due])?;
    // Over until it is written as it is: a routine can have another one open.
    tx.sql.execute(
        "INSERT INTO routine_runs (run_id, routine_id, bot_id, due, cause, state, progress, since)
         VALUES (?1, ?2, ?3, ?4, ?5, 'over', ?6, ?7)",
        params![
            run.run.run_id.0,
            held.id.0,
            held.plan.bot_id.0,
            due,
            word(&run.run.cause)?,
            json(&run.run.progress)?,
            run.since
        ],
    )?;
    prune(tx, &held.id)?;
    Ok(run)
}

/// Lets the oldest runs go, past what the history keeps. Those aside are counted by themselves.
fn prune(tx: &Tx<'_>, routine: &RoutineId) -> Sql<()> {
    for state in ["over", "aside"] {
        let old = "DELETE FROM routine_runs WHERE routine_id = ?1 AND state = ?3 AND ord <=
                     (SELECT ord FROM routine_runs WHERE routine_id = ?1 AND (state = 'aside') = (?3 = 'aside')
                      ORDER BY ord DESC LIMIT 1 OFFSET ?2)";
        let of = params![routine.0, ROUTINE_RUNS_MAX as i64, state];
        tx.sql.execute(old, of)?;
    }
    Ok(())
}

/// The run will not begin.
fn give_up(tx: &mut Tx<'_>, mut run: Run, why: RunObstacle) -> Sql<()> {
    run.run.progress = RunProgress::DidNotRun(MissedRun { why });
    tell(tx, &run)
}

// ---------- the clock ----------

/// The moments the routine has a run for that began or waits, each with when it began by the schedule, if it did.
/// Those by the schedule are known by themselves, whatever the history let go.
fn had(tx: &Tx<'_>, held: &Held) -> Sql<Vec<(i64, Option<i64>)>> {
    tx.sql
        .prepare(
            "SELECT due, NULL FROM routine_runs
             WHERE routine_id = ?1 AND (started IS NOT NULL OR state = 'waiting')
             UNION ALL SELECT due, started FROM routine_starts WHERE routine_id = ?1",
        )?
        .query_map([&held.id.0], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// Writes that a run of the schedule began, which uses up the day. As many are kept as runs in the history.
fn use_up(tx: &Tx<'_>, held: &Held, due: i64) -> Sql<()> {
    let began = "INSERT INTO routine_starts (routine_id, due, started) VALUES (?1, ?2, ?3)";
    tx.sql.execute(began, params![held.id.0, due, tx.now.0])?;
    let old = "DELETE FROM routine_starts WHERE routine_id = ?1 AND ord <=
                 (SELECT ord FROM routine_starts WHERE routine_id = ?1 ORDER BY ord DESC LIMIT 1 OFFSET ?2)";
    tx.sql
        .execute(old, params![held.id.0, ROUTINE_RUNS_MAX as i64])
        .map(drop)
}

/// The planned times after `after`, one after the other: none that has a run, and none on a day it began on.
fn planned(tx: &Tx<'_>, held: &Held, after: i64) -> Sql<impl Iterator<Item = i64> + use<>> {
    let (week, had) = (held.week(), had(tx, held)?);
    let began = had.iter().filter_map(|(_, began)| *began);
    let day = |at| week.as_ref().map(|week| week.day(at));
    let used: Vec<_> = began.filter_map(day).collect();
    let mut at = after;
    Ok(std::iter::from_fn(move || {
        let is_free = |day, at| !used.contains(&day) && !had.iter().any(|(due, _)| *due == at);
        at = week.as_ref()?.after(at, is_free)?;
        Some(at)
    }))
}

/// Whether a run of the schedule began today, by the zone it has now.
fn is_used_up(tx: &Tx<'_>, held: &Held) -> Sql<bool> {
    let Some(week) = held.week() else {
        return Ok(false);
    };
    let had = had(tx, held)?;
    let mut began = had.iter().filter_map(|(_, began)| *began);
    Ok(began.any(|began| week.day(began) == week.day(tx.now.0)))
}

/// Sees where the clock is. One that was set back was ahead before, or is behind now, and nothing says which. So the
/// days from here on are to come once more, and what did not run on them is aside. Once the clock is there again they
/// are over, and what was aside is said again of those that nothing came of meanwhile.
fn look(tx: &Tx<'_>, held: &mut Held) -> Sql<()> {
    let now = tx.now.0;
    if held.looked > now {
        let aside = "UPDATE routine_runs SET state = 'aside'
                     WHERE routine_id = ?1 AND state = 'over' AND started IS NULL AND cause = 'schedule' AND due > ?2";
        tx.sql.execute(aside, params![held.id.0, now])?;
        held.ahead.push(held.looked);
        held.looked = now;
    }
    let mut there = None;
    while let Some(ahead) = held.ahead.pop_if(|ahead| *ahead <= now) {
        there = Some(ahead);
    }
    if let Some(there) = there {
        let again = "UPDATE routine_runs SET state = 'over'
                     WHERE routine_id = ?1 AND state = 'aside' AND due > ?2 AND due <= ?3";
        tx.sql
            .execute(again, params![held.id.0, held.looked, there])?;
        held.looked = held.looked.max(there);
    }
    prune(tx, &held.id)
}

/// Finds its next time from now on.
fn plan(tx: &Tx<'_>, held: &mut Held) -> Sql<()> {
    look(tx, held)?;
    held.looked = tx.now.0;
    // Their time is over, and what came of it is written.
    let had = "DELETE FROM routine_runs WHERE routine_id = ?1 AND state = 'aside' AND due <= ?2";
    tx.sql.execute(had, params![held.id.0, held.looked])?;
    held.next = match held.is_active() {
        true => planned(tx, held, tx.now.0)?.next(),
        false => None,
    };
    Ok(())
}

/// Writes a run for each time that passed: the last one is to begin, and it is left to [`carry`] when it can. The
/// ones before it did not run. The caller writes the routine.
fn pass(tx: &mut Tx<'_>, held: &mut Held) -> Sql<()> {
    let now = tx.now.0;
    let is_due = held.next.is_some_and(|next| next <= now);
    if held.next.is_none() || (!is_due && held.looked <= now) {
        return Ok(());
    }
    look(tx, held)?;
    let mut passed = VecDeque::new();
    let from = held.looked.max(now.saturating_sub(BACK));
    for at in planned(tx, held, from)?.take_while(|at| *at <= now) {
        passed.push_back(at);
        if passed.len() > ROUTINE_RUNS_MAX {
            passed.pop_front();
        }
    }
    let last = passed.pop_back();
    for due in passed {
        let run = make(tx, held, due, RunCause::Schedule)?;
        give_up(tx, run, RunObstacle::ComputerOff)?;
    }
    if let Some(due) = last {
        let open = open_run(tx, &held.id)?;
        let run = make(tx, held, due, RunCause::Schedule)?;
        match open {
            None => write_run(tx, &run)?,
            Some(open) => {
                let asks = matches!(&open.run.progress, RunProgress::Began(work)
                if matches!(&work.state, TaskState::Suspended(Suspension {
                    reason: SuspendReason::AwaitingAuthorization,
                })));
                let why = match asks {
                    true => RunObstacle::LastRunAwaitsOwner,
                    false => RunObstacle::LastRunOpen,
                };
                give_up(tx, run, why)?;
            }
        }
    }
    plan(tx, held)
}

/// What keeps a run of this routine from beginning now.
fn obstacle(tx: &Tx<'_>, held: &Held) -> Sql<Option<RunObstacle>> {
    let RoutinePlan {
        bot_id: bot,
        channel_id: channel,
        ..
    } = &held.plan;
    if is_paused(tx, bot)? {
        return Ok(Some(RunObstacle::BotPaused));
    }
    if tx.full {
        return Ok(Some(RunObstacle::SpaceFull));
    }
    if tasks::is_away(tx) {
        return Ok(Some(RunObstacle::ComputerOff));
    }
    let is = |what: &str| -> Sql<bool> {
        let of = format!("SELECT EXISTS ({what})");
        tx.sql.query_row(&of, [&bot.0, &channel.0], |r| r.get(0))
    };
    if is(
        "SELECT 1 FROM tasks WHERE bot_id = ?1 AND ?2 = ?2 AND ended_seq IS NULL AND wait = 'limit'",
    )? {
        return Ok(Some(RunObstacle::UsageLimit));
    }
    // There is one open task at most of a bot in a channel, also one that waits for the owner's word on its steps.
    if is("SELECT 1 FROM turns WHERE bot_id = ?1 AND ?2 = ?2 AND NOT over")?
        || is("SELECT 1 FROM tasks WHERE bot_id = ?1 AND ended_seq IS NULL
                 AND (channel_id = ?2 OR wait IS NOT 'steps')")?
        || is("SELECT 1 FROM changes WHERE bot_id = ?1 AND ?2 = ?2")?
    {
        return Ok(Some(RunObstacle::BotBusy));
    }
    // Of a routine that was removed too: the bot is at work on it still. One that waits for a new try is about to be. One
    // that stands still, for the owner, the usage limit or the computer, may do so for days, and is not counted.
    let running = "SELECT count(*) FROM tasks WHERE ended_seq IS NULL AND origin IS NOT NULL
                     AND json_extract(state, '$.state') <> 'suspended'";
    let running: i64 = tx.sql.query_row(running, [], |r| r.get(0))?;
    Ok((running >= AT_ONCE).then_some(RunObstacle::OthersRunning))
}

/// What there is to do with a run that waits.
enum Goes {
    Begins,
    Waits(RunObstacle),
    Not(RunObstacle),
}

fn goes(tx: &Tx<'_>, held: &Held, run: &Run) -> Sql<Goes> {
    if let (Some(week), Some(kept)) = (held.week(), &run.kept_last)
        && week.day(tx.now.0) > week.day(run.since)
    {
        return Ok(Goes::Not(kept.clone()));
    }
    // One of a day that the clock was ahead for.
    if run.run.cause == RunCause::Schedule && is_used_up(tx, held)? {
        let kept = run.kept_last.clone();
        return Ok(Goes::Not(kept.unwrap_or(RunObstacle::ComputerOff)));
    }
    Ok(match obstacle(tx, held)? {
        None => Goes::Begins,
        // The owner alone ends these, so at its time it does not run. One that waits already waits on.
        Some(why @ (RunObstacle::BotPaused | RunObstacle::SpaceFull))
            if run.kept_last.is_none() =>
        {
            Goes::Not(why)
        }
        Some(why) => Goes::Waits(why),
    })
}

/// Begins a run that waits, or writes what keeps it.
fn carry(tx: &mut Tx<'_>, limits: &Limits, mut run: Run) -> Sql<()> {
    let Some(held) = by_id(tx, &run.run.routine_id)? else {
        return Ok(());
    };
    match goes(tx, &held, &run)? {
        Goes::Begins => begin(tx, limits, held, run),
        Goes::Not(why) => give_up(tx, run, why),
        Goes::Waits(why) => {
            let is_new = run.kept_last.is_none();
            if run.kept_last.as_ref() == Some(&why) {
                return Ok(());
            }
            run.kept_first.get_or_insert(why.clone());
            run.kept_last = Some(why);
            match is_new {
                true => tell(tx, &run),
                false => write_run(tx, &run),
            }
        }
    }
}

/// Writes the message of the run, its task and that it began, all at once.
fn begin(tx: &mut Tx<'_>, limits: &Limits, mut held: Held, mut run: Run) -> Sql<()> {
    let was = held.clone();
    let RoutinePlan {
        name,
        text,
        bot_id: bot,
        channel_id: channel,
        ..
    } = &held.plan;
    let now = tx.now;
    let is_late = now.0.saturating_sub(run.due) > LATE;
    let late_why = run.kept_first.clone().filter(|_| is_late);
    let message = Message {
        message_id: MessageId(new_id("msg")),
        channel_id: channel.clone(),
        author: Author::Routine(RoutineAuthor {
            routine_id: held.id.clone(),
        }),
        sent_at: now.timestamp(),
        text: fits(Text::new(text.as_str()))?,
        attachments: List::default(),
        reply_to: None,
        command_id: None,
        state: MessageState::Complete,
        failure: None,
        file_count: None,
        routine: Some(RoutineMark {
            name: name.clone(),
            due_at: run.run.due_at.clone(),
            late_why: late_why.clone(),
        }),
    };
    let turn = Turn::first(message.message_id.clone());
    put(tx, message, std::slice::from_ref(bot))?;
    let origin = TaskOrigin::Routine(RoutineOrigin {
        routine_id: held.id.clone(),
        run_id: run.run.run_id.clone(),
    });
    let title: String = name
        .as_str()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let task = tasks::make_of_routine(tx, bot, &turn, fits(Text::new(title))?, origin)?;
    run.run.progress = RunProgress::Began(Box::new(RunWork {
        task_id: task.task_id,
        channel_id: channel.clone(),
        message_id: turn.message,
        started_at: now.timestamp(),
        late_why,
        state: task.state,
        outcome: None,
        ended_at: None,
        worked_seconds: None,
        steps: None,
        result: None,
    }));
    run.started = Some(now.0);
    tell(tx, &run)?;
    if run.run.cause == RunCause::Schedule {
        use_up(tx, &held, run.due)?;
        plan(tx, &mut held)?;
        save(tx, &was, &held)?;
    }
    tx.tell_full(limits.stored_bytes)
}

/// Whether no run begins and no time is looked at. The times that pass meanwhile are found after it.
fn rests(tx: &Tx<'_>) -> bool {
    !tx.facts.routines || updates::is_changing(tx) || tasks::is_away(tx)
}

/// The routines with a time that passed, and those whose next time was found by a clock that was set back since.
fn due(tx: &Tx<'_>) -> Sql<Vec<Held>> {
    let mut due = some(
        tx,
        "next <= ?1 OR (looked > ?1 AND next IS NOT NULL)",
        [tx.now.0],
    )?;
    if tx.age < tx.facts.heard {
        // The engine may still say that the run before ended.
        let mut heard = Vec::new();
        for held in due {
            let open = open_run(tx, &held.id)?;
            if !open.is_some_and(|open| open.started.is_some()) {
                heard.push(held);
            }
        }
        due = heard;
    }
    due.sort_by_key(|held| held.next);
    Ok(due)
}

/// Whether [`tick`] has something to write.
pub(crate) fn is_due(tx: &Tx<'_>) -> Sql<bool> {
    if rests(tx) {
        return Ok(false);
    }
    if !due(tx)?.is_empty() {
        return Ok(true);
    }
    for run in waiting(tx)? {
        if let Some(held) = by_id(tx, &run.run.routine_id)?
            && !matches!(goes(tx, &held, &run)?, Goes::Waits(why) if Some(&why) == run.kept_last.as_ref())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Brings every routine to what the clock says now.
pub(crate) fn tick(tx: &mut Tx<'_>, limits: &Limits) -> Sql<()> {
    if rests(tx) {
        return Ok(());
    }
    // One whose day is over goes first, or the time of the new day would find it open.
    for run in waiting(tx)? {
        if let Some(held) = by_id(tx, &run.run.routine_id)?
            && let Goes::Not(why) = goes(tx, &held, &run)?
        {
            give_up(tx, run, why)?;
        }
    }
    for was in due(tx)? {
        let mut held = was.clone();
        pass(tx, &mut held)?;
        save(tx, &was, &held)?;
    }
    for run in waiting(tx)? {
        carry(tx, limits, run)?;
    }
    Ok(())
}

// ---------- what its task comes to ----------

/// Brings the run to where its task is. Not one of a routine that was removed.
pub(crate) fn follow(tx: &mut Tx<'_>, task: &Task, of: &RoutineOrigin) -> Sql<()> {
    let run = "SELECT * FROM routine_runs WHERE run_id = ?1";
    let run = tx.sql.query_row(run, [&of.run_id.0], read_run).optional()?;
    let Some(mut run) = run else { return Ok(()) };
    let RunProgress::Began(work) = &mut run.run.progress else {
        // Its task was made this moment.
        return Ok(());
    };
    let was = work.clone();
    let is_at_work = task.state == TaskState::Running;
    if let Some(since) = run.working.take() {
        run.worked += tx.age.saturating_sub(since).max(0);
    }
    run.working = is_at_work.then_some(tx.age);
    work.state = task.state.clone();
    // At one turn at a time in a channel, so what the bot ends there while it is at this one is of the run.
    let is_in_turn = match &task.state {
        TaskState::Running => Some(true),
        TaskState::Suspended(why) if why.reason == SuspendReason::AwaitingAuthorization => {
            Some(true)
        }
        // It may be in it still, and gets nothing else to do.
        TaskState::Suspended(why) if why.reason == SuspendReason::BotPaused => None,
        _ => Some(false),
    };
    match (run.said_from, is_in_turn) {
        (None, Some(true)) => {
            let newest = "SELECT coalesce(max(ord), 0) FROM messages";
            run.said_from = tx.sql.query_row(newest, [], |r| r.get(0))?;
        }
        (Some(from), Some(false)) => {
            run.said = words(tx, task, from)?.or(run.said);
            run.said_from = None;
        }
        _ => {}
    }
    let done = task.steps.iter().filter(|step| step.done_at.is_some());
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    work.steps = (!task.steps.is_empty()).then(|| RunSteps {
        done: count(done.count()),
        total: count(task.steps.len()),
    });
    if let Some(outcome) = &task.outcome {
        work.outcome = Some(outcome.clone());
        work.ended_at = Some(tx.now.timestamp());
        work.worked_seconds = Some(u32::try_from(run.worked / 1000).unwrap_or(u32::MAX));
        if *outcome != TaskOutcome::Cancelled {
            work.result = run
                .said
                .take()
                .map(|said| fits(Text::new(said)))
                .transpose()?;
        }
    }
    if *work == was {
        return write_run(tx, &run);
    }
    tell(tx, &run)?;
    match &task.outcome {
        Some(outcome) if run.run.cause == RunCause::Schedule => {
            count_end(tx, &of.routine_id, outcome)
        }
        _ => Ok(()),
    }
}

/// One line of the last that the bot wrote in the task's channel after this message.
fn words(tx: &Tx<'_>, task: &Task, from: i64) -> Sql<Option<String>> {
    let last =
        "SELECT text FROM messages WHERE channel_id = ?1 AND bot_id = ?2 AND state = 'complete'
                  AND ord > ?3 ORDER BY ord DESC LIMIT 1";
    let of = params![task.channel_id.0, task.bot_id.0, from];
    let last: Option<String> = tx.sql.query_row(last, of, |r| r.get(0)).optional()?;
    let last = last.unwrap_or_default();
    let breaks = |c| matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}');
    let Some(line) = last
        .split(breaks)
        .map(str::trim)
        .find(|line| !is_blank(line))
    else {
        return Ok(None);
    };
    Ok(Some(match line.chars().count() > RUN_RESULT_MAX {
        true => line.chars().take(RUN_RESULT_MAX - 1).chain(['…']).collect(),
        false => line.to_owned(),
    }))
}

/// A run of the schedule ended. The third that fails in a row pauses its routine.
fn count_end(tx: &mut Tx<'_>, routine: &RoutineId, outcome: &TaskOutcome) -> Sql<()> {
    let Some(was) = by_id(tx, routine)? else {
        return Ok(());
    };
    let mut held = was.clone();
    held.failures = match outcome {
        TaskOutcome::Done => 0,
        TaskOutcome::Failed(_) => held.failures.saturating_add(1),
        _ => return Ok(()),
    };
    if held.failures >= FAILURES && held.paused.is_none() {
        pass(tx, &mut held)?;
        if let Some(run) = open_run(tx, routine)? {
            give_up(tx, run, RunObstacle::RoutinePaused)?;
        }
        (held.paused, held.next) = (Some(PauseReason::Failures), None);
    }
    save(tx, &was, &held)
}

// ---------- what else happens to its place ----------

/// A place that routines ran in is there no more, or not for this bot. Their runs that wait do not begin.
pub(crate) fn lose(
    tx: &mut Tx<'_>,
    channel: &ChannelId,
    only: Option<&BotId>,
    why: &PauseReason,
) -> Sql<()> {
    let obstacle = match why {
        PauseReason::ChannelRemoved => RunObstacle::ChannelRemoved,
        _ => RunObstacle::BotLeftChannel,
    };
    let of = params![channel.0, only.map(|only| &only.0)];
    for was in some(tx, "channel_id = ?1 AND (?2 IS NULL OR bot_id = ?2)", of)? {
        let mut held = was.clone();
        end_waiting(tx, &mut held, obstacle.clone())?;
        (held.lost, held.next) = (Some(why.clone()), None);
        save(tx, &was, &held)?;
    }
    Ok(())
}

/// Ends the run that waits, also that of a time that passed and was not looked at yet.
fn end_waiting(tx: &mut Tx<'_>, held: &mut Held, why: RunObstacle) -> Sql<()> {
    pass(tx, held)?;
    match open_run(tx, &held.id)?.filter(|run| run.started.is_none()) {
        Some(run) => give_up(tx, run, why),
        None => Ok(()),
    }
}

/// The bot is about to leave the space, and its routines go before it.
pub(crate) fn leave(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    for held in some(tx, "bot_id = ?1", [&bot.0])? {
        take_out(tx, held.id)?;
    }
    Ok(())
}

/// Takes a routine out with its history. A run that began goes on, as a task of its own.
fn take_out(tx: &mut Tx<'_>, routine_id: RoutineId) -> Sql<()> {
    let gone = "DELETE FROM routines WHERE routine_id = ?1";
    tx.sql.execute(gone, [&routine_id.0])?;
    let was = "INSERT INTO removed_routines (routine_id) VALUES (?1)";
    tx.sql.execute(was, [&routine_id.0])?;
    tx.emit(Event::RoutineRemoved(RoutineRemoved { routine_id }))
        .map(drop)
}

// ---------- the commands ----------

/// Why there cannot be such a routine.
fn wrong_with(tx: &Tx<'_>, plan: &RoutinePlan) -> Sql<Option<CommandRejection>> {
    if let Err(why) = Week::read(&plan.schedule) {
        return Ok(Some(why));
    }
    if is_blank(&plan.name) || is_blank(&plan.text) {
        return Ok(Some(CommandRejection::Invalid));
    }
    if tx.bot(&plan.bot_id)?.is_none() || !tx.is_open(&plan.channel_id)? {
        return Ok(Some(CommandRejection::NotFound));
    }
    let is_there = tx.bots_of(&plan.channel_id)?.contains(&plan.bot_id);
    Ok((!is_there).then_some(CommandRejection::BotNotInChannel))
}

/// Leaves a notice of this device for the others. Says whether there was room for it.
fn notice(
    tx: &Tx<'_>,
    routine: &RoutineId,
    device: &Authorised,
    what: RoutineWriting,
) -> Sql<bool> {
    let id = new_id("notice");
    // What it did first stays, and who saw that did not see this.
    let again =
        "UPDATE routine_notices SET notice_id = ?3 WHERE routine_id = ?1 AND client_id = ?2";
    if tx.sql.execute(again, [&routine.0, &device.client.0, &id])? > 0 {
        return Ok(true);
    }
    let there = "SELECT count(*) FROM routine_notices WHERE routine_id = ?1";
    let there: i64 = tx.sql.query_row(there, [&routine.0], |r| r.get(0))?;
    if there >= ROUTINE_NOTICES_MAX as i64 {
        return Ok(false);
    }
    tx.sql.execute(
        "INSERT INTO routine_notices (notice_id, routine_id, client_id, device_name, what, at)
         VALUES (?1, ?2, ?3, (SELECT name FROM devices WHERE client_id = ?3), ?4, ?5)",
        params![
            id,
            routine.0,
            device.client.0,
            word(&what)?,
            tx.now.timestamp().0
        ],
    )?;
    Ok(true)
}

pub(crate) fn create(tx: &mut Tx<'_>, device: &Authorised, create: &CreateRoutine) -> Sql<Reply> {
    if let Some(why) = wrong_with(tx, &create.plan)? {
        return Ok(rejected(why));
    }
    if tx.full {
        return Ok(rejected(CommandRejection::SpaceFull));
    }
    let there = "SELECT count(*) FROM routines";
    let there: i64 = tx.sql.query_row(there, [], |r| r.get(0))?;
    if there >= ROUTINES_MAX as i64 {
        return Ok(rejected(CommandRejection::TooManyRoutines));
    }
    let mut held = Held {
        id: RoutineId(new_id("routine")),
        revision: 1,
        plan: create.plan.clone(),
        paused: None,
        lost: None,
        failures: 0,
        next: None,
        looked: tx.now.0,
        ahead: vec![],
    };
    tx.sql.execute(
        "INSERT INTO routines (routine_id, revision, name, text, bot_id, channel_id, schedule, looked)
         VALUES (?1, 0, '', '', ?2, '', '', 0)",
        [&held.id.0, &held.plan.bot_id.0],
    )?;
    plan(tx, &mut held)?;
    write(tx, &held)?;
    notice(tx, &held.id, device, RoutineWriting::Created)?;
    changed(tx, &held)?;
    Ok(Reply::RoutineCreated(RoutineCreated {
        routine_id: held.id,
    }))
}

pub(crate) fn change(
    tx: &mut Tx<'_>,
    limits: &Limits,
    device: &Authorised,
    change: &ChangeRoutine,
) -> Sql<Reply> {
    let Some(mut held) = by_id(tx, &change.routine_id)? else {
        return Ok(rejected(CommandRejection::RoutineNotFound));
    };
    if held.revision != change.revision {
        return Ok(rejected(CommandRejection::RoutineChangedMeanwhile));
    }
    if let Some(why) = wrong_with(tx, &change.plan)? {
        return Ok(rejected(why));
    }
    if !notice(tx, &held.id, device, RoutineWriting::Changed)? {
        return Ok(rejected(CommandRejection::NoticesFull));
    }
    pass(tx, &mut held)?;
    let place = |plan: &RoutinePlan| (plan.bot_id.clone(), plan.channel_id.clone());
    let same_place = place(&held.plan) == place(&change.plan);
    let before = held.week();
    held.plan = change.plan.clone();
    let same_times = before
        .zip(held.week())
        .is_some_and(|(before, now)| before.is_as(&now));
    held.revision = held.revision.saturating_add(1);
    held.lost = None;
    let waits = open_run(tx, &held.id)?.filter(|run| run.started.is_none());
    let mut goes_on = None;
    if let Some(run) = waits {
        if same_place && (same_times || run.run.cause != RunCause::Schedule) {
            goes_on = Some(run);
        } else {
            give_up(tx, run, RunObstacle::PlanChanged)?;
        }
    }
    plan(tx, &mut held)?;
    write(tx, &held)?;
    changed(tx, &held)?;
    if let Some(run) = goes_on {
        carry(tx, limits, run)?;
    }
    Ok(accepted(false))
}

pub(crate) fn pause(tx: &mut Tx<'_>, pause: &PauseRoutine) -> Sql<Reply> {
    let Some(was) = by_id(tx, &pause.routine_id)? else {
        return Ok(rejected(CommandRejection::RoutineNotFound));
    };
    if !was.is_active() {
        return Ok(accepted(true));
    }
    let mut held = was.clone();
    end_waiting(tx, &mut held, RunObstacle::RoutinePaused)?;
    (held.paused, held.next) = (Some(PauseReason::Owner), None);
    save(tx, &was, &held)?;
    Ok(accepted(false))
}

pub(crate) fn resume(tx: &mut Tx<'_>, resume: &ResumeRoutine) -> Sql<Reply> {
    let Some(was) = by_id(tx, &resume.routine_id)? else {
        return Ok(rejected(CommandRejection::RoutineNotFound));
    };
    if was.lost.is_some() {
        return Ok(rejected(CommandRejection::BotNotInChannel));
    }
    if was.is_active() {
        return Ok(accepted(true));
    }
    let mut held = was.clone();
    (held.paused, held.failures) = (None, 0);
    plan(tx, &mut held)?;
    save(tx, &was, &held)?;
    Ok(accepted(false))
}

pub(crate) fn run(tx: &mut Tx<'_>, limits: &Limits, asked: &RunRoutine) -> Sql<Reply> {
    let Some(was) = by_id(tx, &asked.routine_id)? else {
        return Ok(rejected(CommandRejection::RoutineNotFound));
    };
    if was.lost.is_some() {
        return Ok(rejected(CommandRejection::BotNotInChannel));
    }
    // A time that came just now is before what the owner asks.
    let mut held = was.clone();
    pass(tx, &mut held)?;
    save(tx, &was, &held)?;
    if let Some(open) = open_run(tx, &held.id)? {
        if open.started.is_none() {
            carry(tx, limits, open)?;
        }
        return Ok(rejected(CommandRejection::RoutineRunOpen));
    }
    if tx.full {
        return Ok(rejected(CommandRejection::SpaceFull));
    }
    let had = had(tx, &held)?;
    // A planned time is a whole second, so none is ever taken for this.
    let is_free = |at: &i64| at % 1000 != 0 && !had.iter().any(|(due, _)| due == at);
    let due = (tx.now.0..).find(is_free).unwrap_or(tx.now.0);
    let run = make(tx, &held, due, RunCause::Owner)?;
    write_run(tx, &run)?;
    let run_id = run.run.run_id.clone();
    carry(tx, limits, run)?;
    // One due later is there since the clock was set back, and a client takes no run before it from the run alone.
    if last_run(tx, &held.id)?.is_some_and(|last| last.run_id != run_id) {
        changed(tx, &held)?;
    }
    Ok(accepted(false))
}

fn was_removed(tx: &Tx<'_>, routine: &RoutineId) -> Sql<bool> {
    let was = "SELECT EXISTS (SELECT 1 FROM removed_routines WHERE routine_id = ?1)";
    tx.sql.query_row(was, [&routine.0], |r| r.get(0))
}

/// The answer for a routine that is not there, to what a removal does of itself.
fn gone(tx: &Tx<'_>, routine: &RoutineId) -> Sql<Reply> {
    Ok(match was_removed(tx, routine)? {
        true => accepted(true),
        false => rejected(CommandRejection::RoutineNotFound),
    })
}

pub(crate) fn remove(tx: &mut Tx<'_>, remove: &RemoveRoutine) -> Sql<Reply> {
    let Some(held) = by_id(tx, &remove.routine_id)? else {
        return gone(tx, &remove.routine_id);
    };
    take_out(tx, held.id)?;
    Ok(accepted(false))
}

pub(crate) fn dismiss(
    tx: &mut Tx<'_>,
    client: &ClientId,
    seen: &DismissRoutineNotice,
) -> Sql<Reply> {
    let Some(held) = by_id(tx, &seen.routine_id)? else {
        return gone(tx, &seen.routine_id);
    };
    let by = "SELECT client_id FROM routine_notices WHERE notice_id = ?1 AND routine_id = ?2";
    let of = [&seen.notice_id.0, &held.id.0];
    let by: Option<String> = tx.sql.query_row(by, of, |r| r.get(0)).optional()?;
    match by {
        None => return Ok(accepted(true)),
        Some(by) if by == client.0 => return Ok(rejected(CommandRejection::Invalid)),
        Some(_) => {}
    }
    let gone = "DELETE FROM routine_notices WHERE notice_id = ?1";
    tx.sql.execute(gone, [&seen.notice_id.0])?;
    changed(tx, &held)?;
    Ok(accepted(false))
}

// ---------- the reads ----------

pub(crate) fn read_page(tx: &Tx<'_>, read: &ReadRoutines) -> Sql<Reply> {
    if let Some(bot) = &read.bot_id {
        let known = "SELECT EXISTS (SELECT 1 FROM bots WHERE bot_id = ?1)";
        if !tx.sql.query_row(known, [&bot.0], |r| r.get::<_, bool>(0))? {
            return Ok(rejected(CommandRejection::NotFound));
        }
    }
    let place = |routine: &RoutineId| -> Sql<Option<i64>> {
        let ord = "SELECT ord FROM routines WHERE routine_id = ?1";
        tx.sql.query_row(ord, [&routine.0], |r| r.get(0)).optional()
    };
    let before = match &read.before {
        None => i64::MAX,
        Some(before) => match place(before)? {
            Some(ord) => ord,
            None => return Ok(rejected(CommandRejection::RoutineNotFound)),
        },
    };
    let of = params![before, read.bot_id.as_ref().map(|bot| &bot.0)];
    let mut held = some(tx, "ord < ?1 AND (?2 IS NULL OR bot_id = ?2)", of)?;
    let older = held.len().saturating_sub(ROUTINES_PAGE_MAX);
    let page = held.split_off(older);
    // Four routines have no more runs than a page can have removed bots.
    let mut faces = Faces::default();
    let mut routines = Vec::new();
    for held in &page {
        let routine = shown(tx, held)?;
        let ran = routine.last_run.iter().chain(&routine.open_run);
        for run in ran {
            faces.take(tx, Some(&run.bot_id))?;
        }
        routines.push(routine);
    }
    Ok(Reply::RoutinesRead(RoutinesRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        routines: fits(List::new(routines))?,
        has_older: older > 0,
        zone: times::here(),
        removed_bots: faces.list()?,
    }))
}

pub(crate) fn read_runs(tx: &Tx<'_>, read: &ReadRoutineRuns) -> Sql<Reply> {
    if by_id(tx, &read.routine_id)?.is_none() {
        return Ok(rejected(CommandRejection::RoutineNotFound));
    }
    let place = |run: &RoutineRunId| -> Sql<i64> {
        let due = "SELECT due FROM routine_runs WHERE run_id = ?1 AND routine_id = ?2";
        let of = [&run.0, &read.routine_id.0];
        let due = tx.sql.query_row(due, of, |r| r.get(0)).optional()?;
        // One that was dropped was before all there are.
        Ok(due.unwrap_or(i64::MIN))
    };
    let before = read.before.as_ref().map_or(Ok(i64::MAX), place)?;
    let mut runs: Vec<RoutineRun> = tx
        .sql
        .prepare(
            "SELECT * FROM routine_runs WHERE routine_id = ?1 AND due < ?2 AND state <> 'aside'
             ORDER BY due DESC LIMIT ?3",
        )?
        .query_map(
            params![read.routine_id.0, before, ROUTINE_RUNS_PAGE_MAX as i64 + 1],
            |r| Ok(read_run(r)?.run),
        )?
        .collect::<Sql<_>>()?;
    let mut faces = Faces::default();
    let mut fit = 0;
    for run in runs.iter().take(ROUTINE_RUNS_PAGE_MAX) {
        if !faces.take(tx, Some(&run.bot_id))? {
            break;
        }
        fit += 1;
    }
    let has_older = runs.len() > fit;
    runs.truncate(fit);
    runs.reverse();
    Ok(Reply::RoutineRunsRead(RoutineRunsRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        routine_id: read.routine_id.clone(),
        runs: fits(List::new(runs))?,
        has_older,
        removed_bots: faces.list()?,
    }))
}
