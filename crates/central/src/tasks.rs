//! The tasks: what each word of an engine on a [`Turn`] does to one, when there is a new try, and what the owner
//! reads and cancels. The crate's docs say the rules.
//!
//! A turn is in the store from when the owner wrote its message, or the service made the try, until its end. So
//! the word of an old try finds no turn, and changes nothing. All of it happens only when
//! [`Facts::tasks`](crate::space::Facts) says that the engine tells of turns.

use crate::changing::{IS_ON_ITS_WAY, end_requests, is_paused};
use crate::clock::millis;
use crate::commands::{accepted, rejected};
use crate::engine::{BeganAt, Body, GivenStep, GoOn, RawText, Refused, Step, Turn, TurnEnd};
use crate::limits::Timing;
use crate::removed::Faces;
use crate::routines;
use crate::space::{OF_CHANNEL, Tx, fits, json, named, new_id, parse, signed};
use client_contract::bounds::{MESSAGE_TEXT_MAX, TASK_STEPS_MAX, TASK_TITLE_MAX, TASKS_PAGE_MAX};
use client_contract::*;
use rusqlite::{Connection, OptionalExtension, Row, params};

type Sql<T> = rusqlite::Result<T>;
type Taken = Sql<Result<(), Refused>>;

/// What a task waits for that has no turn at work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Wait {
    Try,
    Limit,
    Away,
    Steps,
}

/// A task that did not end, as the store has it.
struct Held {
    ord: i64,
    task: Task,
    /// As the clients know it. `None` for one they do not.
    was: Option<Task>,
    turns: u32,
    turn: Option<i64>,
    wait: Option<Wait>,
    due: Option<i64>,
    /// The latest place of the turns that had it.
    place: BeganAt,
    /// The place of the work in which the bot gave its steps.
    steps_place: BeganAt,
    /// How many new tries in a row the bot never came to.
    lost: u32,
}

/// So many of those count no try. An engine whose bots never come up would go on for ever.
const LOST_FOR_NOTHING: u32 = 3;

/// A turn whose end the service did not hear.
struct Open {
    ord: i64,
    channel: ChannelId,
    turn: Turn,
    began: bool,
    paused: bool,
    counted: bool,
    hour: Option<i64>,
    /// The task it is for: the one whose left steps waited for the owner as they wrote this, or whose new try it is.
    for_task: Option<i64>,
    /// When the bot last came to it. One that is not known is before any that is, so it takes nothing from that.
    place: BeganAt,
    /// Of a new try: the latest place of its task as the service made it.
    later_than: BeganAt,
}

impl Open {
    /// The place of work in this turn that began then. The service knows of a new try that it is later than all before it,
    /// also when the engine's clock was set back in between.
    fn place_of(&self, at: BeganAt) -> BeganAt {
        at.max(self.later_than.map(|before| before + 1))
    }
}

// ---------- the turns ----------

/// Waits for the turn that a message is for this bot. While a task waits there for the owner's word on the steps left,
/// it is that. No new try is made then, and no routine runs there.
pub(crate) fn expect(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId, turn: &Turn) -> Sql<()> {
    if !tx.facts.tasks {
        return Ok(());
    }
    tx.sql
        .execute(
            "INSERT INTO turns (bot_id, channel_id, message_id, attempt, for_task) VALUES (?1, ?2, ?3, ?4,
               (SELECT ord FROM tasks
                WHERE bot_id = ?1 AND channel_id = ?2 AND ended_seq IS NULL AND wait = 'steps'))",
            params![bot.0, channel.0, turn.message.0, turn.attempt],
        )
        .map(drop)
}

/// The turns of the bot in this channel whose end was not heard, the oldest first.
pub(crate) fn open_turns(sql: &Connection, bot: &BotId, channel: &ChannelId) -> Sql<Vec<Turn>> {
    sql.prepare(
        "SELECT message_id, attempt FROM turns WHERE bot_id = ?1 AND channel_id = ?2 ORDER BY ord",
    )?
    .query_map([&bot.0, &channel.0], |r| {
        Ok(Turn {
            message: MessageId(r.get(0)?),
            attempt: r.get(1)?,
        })
    })?
    .collect()
}

fn open(tx: &Tx<'_>, bot: &BotId, turn: &Turn) -> Sql<Option<Open>> {
    tx.sql
        .query_row(
            "SELECT ord, channel_id, began, paused, counted, hour, for_task, place, later_than
             FROM turns
             WHERE bot_id = ?1 AND message_id = ?2 AND attempt = ?3",
            params![bot.0, turn.message.0, turn.attempt],
            |r| {
                Ok(Open {
                    ord: r.get(0)?,
                    channel: ChannelId(r.get(1)?),
                    turn: turn.clone(),
                    began: r.get(2)?,
                    paused: r.get(3)?,
                    counted: r.get(4)?,
                    hour: r.get(5)?,
                    for_task: r.get(6)?,
                    place: r.get(7)?,
                    later_than: r.get(8)?,
                })
            },
        )
        .optional()
}

/// The turn is over for the service: what is still said of it changes nothing.
fn close(tx: &Tx<'_>, turn: i64) -> Sql<()> {
    tx.sql
        .execute("DELETE FROM turns WHERE ord = ?1", [turn])
        .map(drop)
}

/// Ends the turn of a task from this side: the engine is not to begin it, or is to stop it.
fn call_off(tx: &mut Tx<'_>, held: &mut Held) -> Sql<()> {
    match held.turn.take() {
        Some(ord) => stop(tx, held, ord),
        None => Ok(()),
    }
}

/// Stops the turns of the task that are over, but for an engine that goes on with them late.
fn stop_over(tx: &mut Tx<'_>, held: &Held) -> Sql<()> {
    let over = "SELECT ord FROM turns WHERE for_task = ?1 AND over ORDER BY ord";
    let over = tx
        .sql
        .prepare(over)?
        .query_map([held.ord], |r| r.get(0))?
        .collect::<Sql<Vec<_>>>()?;
    over.into_iter().try_for_each(|turn| stop(tx, held, turn))
}

/// Stops this turn of the task, and hears no more of it.
fn stop(tx: &mut Tx<'_>, held: &Held, ord: i64) -> Sql<()> {
    let turn = tx.sql.query_row(
        "SELECT message_id, attempt FROM turns WHERE ord = ?1",
        [ord],
        |r| {
            Ok(Turn {
                message: MessageId(r.get(0)?),
                attempt: r.get(1)?,
            })
        },
    )?;
    let bot = held.task.bot_id.clone();
    tx.sql.execute(
        "DELETE FROM deliveries WHERE bot_id = ?1
           AND json_extract(body, '$.GoOn.turn.message') = ?2
           AND json_extract(body, '$.GoOn.turn.attempt') = ?3",
        params![bot.0, turn.message.0, turn.attempt],
    )?;
    let channel = held.task.channel_id.clone();
    // Also when it was not handed over: an engine may have it, and its answer was lost.
    tx.deliver(&bot, &Body::Stop { channel, turn })?;
    close(tx, ord)
}

// ---------- a task in the store ----------

const TASK: &str =
    "SELECT tasks.*, message_id, sent_at FROM tasks JOIN messages ON messages.ord = message_ord";

fn read_task(r: &Row<'_>) -> Sql<Task> {
    let outcome: Option<String> = r.get("outcome")?;
    let origin: Option<String> = r.get("origin")?;
    Ok(Task {
        task_id: TaskId(r.get("task_id")?),
        bot_id: BotId(r.get("bot_id")?),
        channel_id: ChannelId(r.get("channel_id")?),
        message_id: MessageId(r.get("message_id")?),
        origin: origin.map_or(Ok(TaskOrigin::Message), |origin| parse(&origin))?,
        title: fits(Text::new(r.get::<_, String>("title")?))?,
        state: parse(&r.get::<_, String>("state")?)?,
        steps: parse(&r.get::<_, String>("steps")?)?,
        attempt: r.get("attempt")?,
        created_at: Timestamp(r.get("sent_at")?),
        since: Timestamp(r.get("since")?),
        resumed_at: r.get::<_, Option<String>>("resumed_at")?.map(Timestamp),
        outcome: outcome.map(|outcome| parse(&outcome)).transpose()?,
    })
}

fn read_held(r: &Row<'_>) -> Sql<Held> {
    let task = read_task(r)?;
    let wait: Option<String> = r.get("wait")?;
    Ok(Held {
        ord: r.get("ord")?,
        was: Some(task.clone()),
        task,
        turns: r.get("turns")?,
        turn: r.get("turn")?,
        wait: wait.map(|wait| named(&wait)).transpose()?,
        due: r.get("due")?,
        place: r.get("place")?,
        steps_place: r.get("steps_place")?,
        lost: r.get("lost")?,
    })
}

// `ended_seq`, and not `outcome`, is what the index of those that did not end asks.
fn of_one() -> String {
    format!("{TASK} WHERE tasks.bot_id = ?1 AND tasks.channel_id = ?2 AND tasks.ended_seq IS NULL")
}

fn of_all() -> String {
    format!(
        "{TASK} WHERE tasks.bot_id = ?1 AND (?2 IS NULL OR tasks.channel_id = ?2) AND tasks.ended_seq IS NULL
         ORDER BY tasks.ord"
    )
}

/// The task of a bot in a channel that did not end: there is one at most.
fn held(tx: &Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<Option<Held>> {
    tx.sql
        .query_row(&of_one(), [&bot.0, &channel.0], read_held)
        .optional()
}

/// Those of the bot that did not end, in one channel or in all.
fn all_held(tx: &Tx<'_>, bot: &BotId, only: Option<&ChannelId>) -> Sql<Vec<Held>> {
    tx.sql
        .prepare(&of_all())?
        .query_map(params![bot.0, only.map(|only| &only.0)], read_held)?
        .collect()
}

/// Where the task is, by what is known of its bot, its turn and what it waits for.
fn state(tx: &Tx<'_>, held: &Held) -> Sql<TaskState> {
    let Task {
        bot_id: bot,
        channel_id: channel,
        outcome,
        ..
    } = &held.task;
    let suspended = |reason| Ok(TaskState::Suspended(Suspension { reason }));
    if outcome.is_some() {
        return Ok(TaskState::Finished);
    }
    if is_paused(tx, bot)? {
        return suspended(SuspendReason::BotPaused);
    }
    let rests = match (held.wait, held.turn) {
        (Some(Wait::Limit), _) => return suspended(SuspendReason::RateLimited),
        (Some(Wait::Away), _) => return suspended(SuspendReason::ServerOffline),
        (Some(Wait::Try), _) => return Ok(TaskState::Waiting),
        (Some(Wait::Steps), _) => suspended(SuspendReason::StepsLeft)?,
        (None, turn) => {
            let began = "SELECT EXISTS (SELECT 1 FROM turns WHERE ord = ?1 AND began)";
            if !tx.sql.query_row(began, [turn], |r| r.get::<_, bool>(0))? {
                return Ok(TaskState::Waiting);
            }
            TaskState::Running
        }
    };
    let asks: bool = tx.sql.query_row(
        "SELECT EXISTS (SELECT 1 FROM requests
         WHERE bot_id = ?1 AND channel_id = ?2 AND resolution IS NULL)",
        [&bot.0, &channel.0],
        |r| r.get(0),
    )?;
    if asks {
        return suspended(SuspendReason::AwaitingAuthorization);
    }
    Ok(rests)
}

/// Writes the task, and tells every client when it is not as they know it.
fn save(tx: &mut Tx<'_>, mut held: Held) -> Sql<()> {
    let now = tx.now.timestamp();
    let state = state(tx, &held)?;
    if held.was.is_none() || state != held.task.state {
        held.task.state = state;
        held.task.since = now;
    }
    let mut ended = None;
    if held.was.as_ref() != Some(&held.task) {
        let task = Box::new(held.task.clone());
        let seq = tx.emit(Event::TaskChanged(TaskChanged { task }))?;
        ended = held.task.outcome.is_some().then(|| signed(seq));
    }
    let Task {
        title,
        state,
        steps,
        attempt,
        since,
        resumed_at,
        outcome,
        ..
    } = &held.task;
    let wait = held
        .wait
        .map(|wait| crate::space::word(&wait))
        .transpose()?;
    tx.sql.execute(
        "UPDATE tasks SET title = ?2, steps = ?3, state = ?4, since = ?5, resumed_at = ?6, outcome = ?7,
           attempt = ?8, turns = ?9, turn = ?10, wait = ?11, due = ?12, ended_seq = ?13, place = ?14,
           steps_place = ?15, lost = ?16
         WHERE ord = ?1",
        params![
            held.ord,
            title.as_str(),
            json(steps)?,
            json(state)?,
            since.0,
            resumed_at.as_ref().map(|at| &at.0),
            outcome.as_ref().map(json).transpose()?,
            attempt,
            held.turns,
            held.turn,
            wait,
            held.due,
            ended,
            held.place,
            held.steps_place,
            held.lost
        ],
    )?;
    match &held.task.origin {
        TaskOrigin::Routine(of) => routines::follow(tx, &held.task, of),
        _ => Ok(()),
    }
}

/// The end of a task, for good. The engine is to go on with no turn of it.
fn finish(tx: &mut Tx<'_>, mut held: Held, outcome: TaskOutcome) -> Sql<()> {
    stop_over(tx, &held)?;
    held.task.outcome = Some(outcome);
    (held.turn, held.wait, held.due) = (None, None, None);
    save(tx, held)
}

/// Brings the tasks of a bot to what became of its requests, or of the bot.
pub(crate) fn settle(tx: &mut Tx<'_>, bot: &BotId, only: Option<&ChannelId>) -> Sql<()> {
    for held in all_held(tx, bot, only)? {
        save(tx, held)?;
    }
    Ok(())
}

// ---------- what an engine says ----------

/// How the service knows that a turn began.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Known {
    /// As it did.
    Said,
    /// By what was said of it later. The bot may have written in it before.
    Later,
}

/// The bot is at this turn, or was, and came to it at `place`. That only grows: what is told of earlier work in it once
/// more leaves it.
fn begin(tx: &Tx<'_>, bot: &BotId, open: &mut Open, place: BeganAt, known: Known) -> Sql<()> {
    let said = known == Known::Said;
    if !open.began {
        let paused = is_paused(tx, bot)?;
        let began = "UPDATE turns SET began = TRUE, paused = ?2,
                       since_ord = iif(?3, (SELECT coalesce(max(ord), 0) FROM messages), NULL)
                     WHERE ord = ?1";
        tx.sql.execute(began, params![open.ord, paused, said])?;
    }
    if said {
        stands(tx, open, false, false)?;
    }
    moves_up(tx, open, place)
}

fn moves_up(tx: &Tx<'_>, open: &mut Open, place: BeganAt) -> Sql<()> {
    open.place = open.place.max(place);
    let place = "UPDATE turns SET place = ?2 WHERE ord = ?1";
    tx.sql
        .execute(place, params![open.ord, open.place])
        .map(drop)
}

/// Whether the engine holds the turn at the usage limit, to go on with it by itself, and whether it is over, but for an
/// engine that goes on with it later than it should.
fn stands(tx: &Tx<'_>, open: &Open, rests: bool, over: bool) -> Sql<()> {
    let sql = "UPDATE turns SET rests = ?2, over = ?3 WHERE ord = ?1";
    tx.sql
        .execute(sql, params![open.ord, rests, over])
        .map(drop)
}

impl Held {
    /// The bot is at the turn of this task. When that waited for the usage limit, or was cut, the engine went on with it
    /// by itself, and there is no new try.
    fn goes_on(&mut self, tx: &Tx<'_>, open: &Open) {
        if self.wait.is_some() || (!open.began && open.turn.attempt > 1) {
            self.task.resumed_at = Some(tx.now.timestamp());
        }
        (self.wait, self.due, self.lost) = (None, None, 0);
    }

    /// Whether the task goes on with this turn from now on: one of what the owner wrote while the steps left waited for
    /// them, which is their word on those, or a try before. No other turn is ever, or the task would end as done by a
    /// message about something else. Neither is one that the bot came to before the last that had the task.
    ///
    /// The bot is at one turn at a time in a channel. So when it comes to their word, a new try of the task would do
    /// the same once more, and is called off. And when it gives steps in it (`gives`), the turn that had the task and
    /// began before is over, though its end is still to be told. Of two with one place, the one at work keeps it.
    fn takes(&mut self, tx: &mut Tx<'_>, open: &Open, gives: bool) -> Sql<bool> {
        if !self.is_for(open) || open.place < self.place {
            return Ok(false);
        }
        if self.wait.is_none() {
            let at = "SELECT began, place, attempt FROM turns WHERE ord = ?1";
            let at = tx.sql.query_row(at, [self.turn], |r| {
                Ok((r.get(0)?, r.get::<_, BeganAt>(1)?, r.get::<_, u32>(2)?))
            });
            match at.optional()? {
                Some((true, place, _)) if gives && (place.is_none() || open.place != place) => {
                    self.turn = None;
                }
                Some((false, _, 2..)) => {}
                _ => return Ok(false),
            }
        }
        self.goes_over(tx, open.ord)?;
        Ok(true)
    }

    /// The turn that has the task is over for it, or rests. The task goes on with the next one of the owner's word that
    /// the bot came to already and that is not told as over, if there is one. One that the engine holds at the usage limit
    /// is still to go on, whatever its place, but one that rests itself does not give way to it.
    fn hands_on(&mut self, tx: &mut Tx<'_>, rests: bool) -> Sql<bool> {
        let next = "SELECT ord FROM turns
                    WHERE for_task = ?1 AND ord IS NOT ?2 AND began AND NOT over
                      AND iif(rests, NOT ?4, ?3 IS NULL OR place >= ?3)
                    ORDER BY rests, place IS NULL, place, ord LIMIT 1";
        let of = params![self.ord, self.turn, self.place, rests];
        let next = tx.sql.query_row(next, of, |r| r.get(0)).optional()?;
        if let Some(next) = next {
            self.goes_over(tx, next)?;
        }
        Ok(next.is_some())
    }

    fn goes_over(&mut self, tx: &mut Tx<'_>, turn: i64) -> Sql<()> {
        if let Some(before) = self.turn.take() {
            // What the bot did there may still be told, and the engine may be on with it again already. One that did not
            // begin is not to.
            let began = "UPDATE turns SET over = TRUE WHERE ord = ?1 AND began";
            if tx.sql.execute(began, [before])? == 0 {
                stop(tx, self, before)?;
            }
        }
        let of = "SELECT place, rests FROM turns WHERE ord = ?1";
        let of = tx.sql.query_row(of, [turn], |r| Ok((r.get(0)?, r.get(1)?)));
        let (place, rests): (BeganAt, bool) = of?;
        if !rests && !matches!(self.wait, None | Some(Wait::Steps)) {
            self.task.resumed_at = Some(tx.now.timestamp());
        }
        self.place = self.place.max(place);
        (self.turn, self.lost) = (Some(turn), 0);
        (self.wait, self.due) = (rests.then_some(Wait::Limit), None);
        Ok(())
    }

    /// Whether this is the owner's word on the steps that were left, or a new try. It stays that while the bot is at
    /// another one.
    fn is_for(&self, open: &Open) -> bool {
        open.for_task == Some(self.ord)
    }

    fn all_done(&self) -> bool {
        self.task.steps.iter().all(|step| step.done_at.is_some())
    }
}

/// Whether this is for a task that another turn brought to its end.
fn is_of_one_done(tx: &Tx<'_>, open: &Open) -> Sql<bool> {
    let done = "SELECT EXISTS (SELECT 1 FROM tasks WHERE ord = ?1 AND outcome = ?2)";
    let of = params![open.for_task, json(&TaskOutcome::Done)?];
    tx.sql.query_row(done, of, |r| r.get(0))
}

pub(crate) fn began(tx: &mut Tx<'_>, bot: &BotId, turn: &Turn, at: BeganAt) -> Taken {
    has_begun(tx, bot, turn, at, Known::Said)
}

fn has_begun(tx: &mut Tx<'_>, bot: &BotId, turn: &Turn, at: BeganAt, known: Known) -> Taken {
    let Some(mut open) = open(tx, bot, turn)? else {
        return Ok(Err(Refused::Unknown));
    };
    let place = open.place_of(at);
    begin(tx, bot, &mut open, place, known)?;
    if let Some(mut held) = held(tx, bot, &open.channel)? {
        if held.turn == Some(open.ord) {
            held.place = held.place.max(open.place);
            held.goes_on(tx, &open);
        } else if !held.takes(tx, &open, false)? {
            return Ok(Ok(()));
        }
        save(tx, held)?;
    }
    Ok(Ok(()))
}

/// One line of the bot's that a client can show.
fn line<const MOST: usize>(raw: &RawText) -> Option<Text<MOST>> {
    let line = raw.text().filter(|text| is_label(text))?;
    Text::new(line).ok()
}

/// Whether steps are small enough to be looked at.
pub(crate) fn within_size(title: &RawText, steps: &[GivenStep]) -> bool {
    let fits = |raw: &RawText| raw.bytes().len() <= 4 * TASK_TITLE_MAX;
    steps.len() <= TASK_STEPS_MAX && fits(title) && steps.iter().all(|step| fits(&step.text))
}

/// The steps the bot gave now, in place of those it gave before. One that stays done keeps its time.
fn listed(
    now: &Timestamp,
    before: &[TaskStep],
    given: &[GivenStep],
) -> Option<List<TaskStep, TASK_STEPS_MAX>> {
    let steps = given.iter().map(|step| {
        let text = line(&step.text)?;
        let same = before
            .iter()
            .find(|b| b.text == text && b.done_at.is_some());
        let done_at = same.and_then(|same| same.done_at.clone());
        let done_at = step.done.then(|| done_at.unwrap_or_else(|| now.clone()));
        Some(TaskStep { text, done_at })
    });
    List::new(steps.collect::<Option<Vec<_>>>()?).ok()
}

pub(crate) fn gave_steps(
    tx: &mut Tx<'_>,
    bot: &BotId,
    turn: &Turn,
    at: BeganAt,
    title: &RawText,
    given: &[GivenStep],
) -> Taken {
    let Some(mut open) = open(tx, bot, turn)? else {
        return Ok(Err(Refused::Unknown));
    };
    let place = open.place_of(at);
    let found = held(tx, bot, &open.channel)?;
    let before = found.as_ref().map_or(&[][..], |held| &held.task.steps);
    let now = tx.now.timestamp();
    let (Some(title), Some(steps)) = (line(title), listed(&now, before, given)) else {
        return Ok(Err(Refused::Invalid));
    };
    if found.is_none() && is_of_one_done(tx, &open)? {
        // The steps are of that one, which is over. They make no second one of it.
        begin(tx, bot, &mut open, place, Known::Later)?;
        return Ok(Ok(()));
    }
    if found.is_none() && tx.full {
        return Ok(Err(Refused::Full));
    }
    begin(tx, bot, &mut open, place, Known::Later)?;
    let mut held = match found {
        None => make(tx, bot, &open, title.clone(), TaskOrigin::Message)?,
        // Those of later work are there already.
        Some(held) if place < held.steps_place => {
            if place.is_none() {
                eprintln!(
                    "foldbots-central: steps of {} are not taken: the engine does not say when the bot came to them",
                    bot.0
                );
            }
            return Ok(Ok(()));
        }
        Some(mut held) if held.turn == Some(open.ord) => {
            held.place = held.place.max(open.place);
            // An engine that starts gives the steps of its turns once more. New ones say that a turn that was cut goes on.
            let is_new = held.task.title != title || held.task.steps != steps;
            if held.wait.is_none() || (held.wait != Some(Wait::Limit) && is_new) {
                held.goes_on(tx, &open);
            }
            held
        }
        Some(mut held) => {
            // An earlier answer does not take the task from a later one, and what it did is done all the same.
            if !held.takes(tx, &open, true)? && !held.is_for(&open) {
                return Ok(Ok(()));
            }
            held
        }
    };
    (held.task.title, held.task.steps) = (title, steps);
    held.steps_place = held.steps_place.max(place);
    if held.wait == Some(Wait::Steps) && held.all_done() {
        // The answer after this one is over, and left what this one had done.
        finish(tx, held, TaskOutcome::Done)?;
    } else {
        save(tx, held)?;
    }
    Ok(Ok(()))
}

/// A task that begins with this turn. The clients hear of it once it is [saved](save).
fn make(
    tx: &Tx<'_>,
    bot: &BotId,
    open: &Open,
    title: Text<TASK_TITLE_MAX>,
    origin: TaskOrigin,
) -> Sql<Held> {
    // What it did in a task before this one, which ended, is not of this.
    let fresh = "UPDATE turns SET counted = FALSE, hour = NULL WHERE ord = ?1";
    tx.sql.execute(fresh, [open.ord])?;
    let message = &open.turn.message;
    let sent = "SELECT ord, sent_at FROM messages WHERE message_id = ?1";
    let (message_ord, sent_at): (i64, String) = tx
        .sql
        .query_row(sent, [&message.0], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let task = Task {
        task_id: TaskId(new_id("task")),
        bot_id: bot.clone(),
        channel_id: open.channel.clone(),
        message_id: message.clone(),
        origin,
        title,
        state: TaskState::Running,
        steps: List::default(),
        attempt: 1,
        created_at: Timestamp(sent_at),
        since: tx.now.timestamp(),
        resumed_at: None,
        outcome: None,
    };
    tx.sql.execute(
        "INSERT INTO tasks
           (task_id, bot_id, channel_id, message_ord, title, steps, state, since, attempt, turns, turn, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, ?7, 1, ?8, ?9, ?10)",
        params![
            task.task_id.0,
            bot.0,
            open.channel.0,
            message_ord,
            task.title.as_str(),
            json(&task.state)?,
            task.since.0,
            open.turn.attempt,
            open.ord,
            match &task.origin {
                TaskOrigin::Message => None,
                origin => Some(json(origin)?),
            }
        ],
    )?;
    Ok(Held {
        ord: tx.sql.last_insert_rowid(),
        task,
        was: None,
        turns: open.turn.attempt,
        turn: Some(open.ord),
        wait: None,
        due: None,
        place: open.place,
        steps_place: None,
        lost: 0,
    })
}

/// The task that a run of a routine is from its start, with the turn of its message. The clients hear of it.
pub(crate) fn make_of_routine(
    tx: &mut Tx<'_>,
    bot: &BotId,
    turn: &Turn,
    title: Text<TASK_TITLE_MAX>,
    origin: TaskOrigin,
) -> Sql<Task> {
    let open = open(tx, bot, turn)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    let mut held = make(tx, bot, &open, title, origin)?;
    held.task.state = state(tx, &held)?;
    let task = held.task.clone();
    save(tx, held)?;
    Ok(task)
}

pub(crate) fn ended(
    tx: &mut Tx<'_>,
    timing: &Timing,
    bot: &BotId,
    turn: &Turn,
    at: BeganAt,
    how: TurnEnd,
) -> Taken {
    let Some(open) = open(tx, bot, turn)? else {
        return Ok(Err(Refused::Unknown));
    };
    let channel = open.channel.clone();
    let taken = has_ended(tx, timing, bot, open, at, how)?;
    if taken.is_ok() {
        takes_up_the_unheard(tx, timing, bot, &channel)?;
    }
    Ok(taken)
}

/// The task waits for the owner, who wrote to it already. The bot never came to that, and has nothing else of theirs to
/// come to. So it gets their words with a new try, which counts none.
fn takes_up_the_unheard(
    tx: &mut Tx<'_>,
    timing: &Timing,
    bot: &BotId,
    channel: &ChannelId,
) -> Sql<()> {
    let Some(mut held) = held(tx, bot, channel)? else {
        return Ok(());
    };
    let is_left =
        "SELECT coalesce(max(NOT began) AND min(over), FALSE) FROM turns WHERE for_task = ?1";
    let is_left: bool = tx.sql.query_row(is_left, [held.ord], |r| r.get(0))?;
    if held.wait != Some(Wait::Steps) || !is_left {
        return Ok(());
    }
    // It may have gone along with a bot that moves.
    let moves = is_moving(tx, bot)?;
    let heard = if moves { millis(timing.task_heard) } else { 0 };
    (held.wait, held.due) = (Some(Wait::Try), Some(tx.age.saturating_add(heard)));
    try_once_due(tx, held)
}

fn has_ended(
    tx: &mut Tx<'_>,
    timing: &Timing,
    bot: &BotId,
    mut open: Open,
    at: BeganAt,
    how: TurnEnd,
) -> Taken {
    let place = open.place_of(at);
    moves_up(tx, &mut open, place)?;
    // The conversation it waited in is gone, or the engine fell before the bot came to it.
    let never_came = how == TurnEnd::Cut && at.is_none() && !open.began;
    let was_at_it =
        matches!(how, TurnEnd::Limit | TurnEnd::LimitHeld | TurnEnd::Cut) && !never_came;
    if was_at_it && !open.began {
        // The bot was at it: an engine that finds it so as it starts says no more than this.
        if let Err(refused) = has_begun(tx, bot, &open.turn, at, Known::Later)? {
            return Ok(Err(refused));
        }
    }
    if how == TurnEnd::Held {
        // Of a task's turn, and of the owner's word on the steps that were left, also while the bot is at another one:
        // the engine says it once. Any other waits for the owner, as it does without tasks.
        let is_of_task = held(tx, bot, &open.channel)?
            .is_some_and(|held| held.turn == Some(open.ord) || held.is_for(&open));
        if !is_of_task {
            return Ok(Ok(()));
        }
        let waits = "SELECT EXISTS (SELECT 1 FROM deliveries WHERE bot_id = ?1 AND body = ?2)";
        let word = json(&Body::Resumed)?;
        let waits: bool = tx.sql.query_row(waits, [&bot.0, &word], |r| r.get(0))?;
        if !waits && !is_paused(tx, bot)? {
            tx.deliver(bot, &Body::Resumed)?;
        }
        return Ok(Ok(()));
    }
    stands(tx, &open, how == TurnEnd::LimitHeld, false)?;
    // The owner or the service stopped the bot, and not this work.
    let moves = is_moving(tx, bot)?;
    // What did not end well as the bot moves can go along, and begin again there as the same turn. So that is stopped
    // before the new try, as one that was cut.
    let may_go_on = how == TurnEnd::Cut || moves && how != TurnEnd::Completed;
    let found = held(tx, bot, &open.channel)?;
    let (of_task, other) = match found {
        Some(held) if held.turn == Some(open.ord) => (Some(held), None),
        other => (None, other),
    };
    let Some(mut held) = of_task else {
        if how == TurnEnd::LimitHeld {
            return Ok(Ok(()));
        }
        let may_go_on = may_go_on || how == TurnEnd::Limit;
        if may_go_on && other.as_ref().is_some_and(|held| held.is_for(&open)) {
            stands(tx, &open, false, true)?;
            return Ok(Ok(()));
        }
        close(tx, open.ord)?;
        // An earlier answer ended well, and that is told late. All is done, by it or by a later one, so nothing is left to
        // go on with, however the later one ends.
        let did_all = how == TurnEnd::Completed;
        let did_all = |held: &Held| did_all && held.is_for(&open) && held.all_done();
        if let Some(mut held) = other.filter(did_all) {
            if is_new_try(tx, &held)? {
                call_off(tx, &mut held)?;
            }
            finish(tx, held, TaskOutcome::Done)?;
        }
        return Ok(Ok(()));
    };
    held.place = held.place.max(open.place);
    let rests = how == TurnEnd::LimitHeld;
    if (rests || how == TurnEnd::Limit) && held.hands_on(tx, rests)? {
        save(tx, held)?;
        return Ok(Ok(()));
    }
    let stopped = open.paused || is_paused(tx, bot)? || is_changing(tx, bot)? || moves;
    match how {
        TurnEnd::LimitHeld => {
            // No hour of the service's runs beside the engine's own wait.
            let hour = "UPDATE turns SET hour = NULL WHERE ord = ?1";
            tx.sql.execute(hour, [open.ord])?;
            (held.wait, held.due) = (Some(Wait::Limit), None);
            save(tx, held)?;
            return Ok(Ok(()));
        }
        TurnEnd::Limit => {
            // Once more says nothing new, and the hour of a turn begins once, or an engine that says at each start that
            // it began would put the try off for ever. The turn stays: some engines go on with it by themselves.
            if held.wait != Some(Wait::Limit) || held.due.is_none() {
                let over = tx.age.saturating_add(millis(timing.task_limit));
                let over = open.hour.unwrap_or(over);
                let hour = "UPDATE turns SET hour = ?2 WHERE ord = ?1";
                tx.sql.execute(hour, params![open.ord, over])?;
                (held.wait, held.due) = (Some(Wait::Limit), Some(over));
                save(tx, held)?;
            }
            return Ok(Ok(()));
        }
        _ => {}
    }
    let said_why = wrote(tx, bot, &open)?;
    if !may_go_on {
        close(tx, open.ord)?;
        held.turn = None;
    }
    let why = match how {
        TurnEnd::Completed => {
            // Nobody may be there to answer for the steps that a run of a routine left.
            let of_routine = matches!(held.task.origin, TaskOrigin::Routine(_));
            if of_routine || held.all_done() {
                finish(tx, held, TaskOutcome::Done)?;
            } else {
                (held.wait, held.due) = (Some(Wait::Steps), None);
                held.hands_on(tx, false)?;
                save(tx, held)?;
            }
            return Ok(Ok(()));
        }
        TurnEnd::Stopped if !stopped => {
            finish(tx, held, TaskOutcome::Cancelled)?;
            return Ok(Ok(()));
        }
        TurnEnd::Failed => TaskFailure::BotFailed,
        _ => TaskFailure::Interrupted,
    };
    if held.hands_on(tx, false)? {
        save(tx, held)?;
        return Ok(Ok(()));
    }
    if matches!(held.wait, Some(Wait::Try | Wait::Away)) {
        // It was cut before this, and its new try is on its way.
        save(tx, held)?;
        return Ok(Ok(()));
    }
    held.lost += u32::from(never_came);
    let for_nothing = never_came && held.lost <= LOST_FOR_NOTHING;
    if stopped || for_nothing || is_away(tx) {
        // No try is counted, and the next one comes as soon as the bot can work.
        (held.wait, held.due) = (Some(Wait::Try), Some(tx.age));
    } else {
        // `attempt` counts from 1, and the first wait is the one after the first try.
        let tried = held.task.attempt - u32::from(open.counted);
        let wait = timing.task_tries.get(tried as usize - 1);
        let Some(wait) = wait else {
            call_off(tx, &mut held)?;
            finish(tx, held, TaskOutcome::Failed(FailedTask { why, said_why }))?;
            return Ok(Ok(()));
        };
        held.task.attempt = tried + 1;
        let counted = "UPDATE turns SET counted = TRUE WHERE ord = ?1";
        tx.sql.execute(counted, [open.ord])?;
        (held.wait, held.due) = (Some(Wait::Try), Some(tx.age.saturating_add(millis(*wait))));
    }
    try_once_due(tx, held)?;
    Ok(Ok(()))
}

/// Whether the turn that has the task is one the service made. Any other is of a message of the owner's.
fn is_new_try(tx: &Tx<'_>, held: &Held) -> Sql<bool> {
    let is_new = "SELECT EXISTS (SELECT 1 FROM turns WHERE ord = ?1 AND attempt > 1)";
    tx.sql.query_row(is_new, [held.turn], |r| r.get(0))
}

/// Whether the bot wrote a message in this turn. `None` when the service did not hear of its beginning as it began.
fn wrote(tx: &Tx<'_>, bot: &BotId, open: &Open) -> Sql<Option<bool>> {
    // It is at one turn at a time in a channel, so what it wrote there since is of this one.
    let wrote = "SELECT CASE WHEN since_ord IS NOT NULL THEN EXISTS (
                   SELECT 1 FROM messages WHERE channel_id = ?2 AND bot_id = ?3 AND ord > since_ord) END
                 FROM turns WHERE ord = ?1";
    let of = params![open.ord, open.channel.0, bot.0];
    tx.sql.query_row(wrote, of, |r| r.get(0))
}

/// The computer is asked for something of this bot, for which it may stop it.
fn is_changing(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    let changing = "SELECT EXISTS (SELECT 1 FROM changes WHERE bot_id = ?1)";
    tx.sql.query_row(changing, [&bot.0], |r| r.get(0))
}

/// The bot is on its way to another folder, or its engine did not take the word of that yet.
fn is_moving(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    let moving = format!(
        "SELECT {IS_ON_ITS_WAY} OR EXISTS (SELECT 1 FROM deliveries
           WHERE deliveries.bot_id = bots.bot_id AND json_type(body, '$.Moved') IS NOT NULL)
         FROM bots WHERE bot_id = ?1"
    );
    tx.sql.query_row(&moving, [&bot.0], |r| r.get(0))
}

/// The computer the bots work on is out of reach. A service with no computer to ask knows nothing of that.
pub(crate) fn is_away(tx: &Tx<'_>) -> bool {
    !tx.facts.abilities.is_empty() && !tx.facts.near
}

// ---------- a new try ----------

/// The tasks whose time has come and whose bot can work, by the space's age and by whether the computer is there.
const DUE: &str = "SELECT tasks.ord FROM tasks JOIN live_bots USING (bot_id)
  WHERE due <= ?1 AND (wait <> 'away' OR ?2) AND NOT paused
    AND bot_id NOT IN (SELECT bot_id FROM changes)
  ORDER BY tasks.ord";

pub(crate) fn is_due(sql: &Connection, age: i64, near: bool) -> Sql<bool> {
    let due = format!("SELECT EXISTS ({DUE})");
    sql.query_row(&due, params![age, near], |r| r.get(0))
}

/// Has the bots go on with every task whose time has come.
pub(crate) fn go_on(tx: &mut Tx<'_>) -> Sql<()> {
    let due = tx
        .sql
        .prepare(DUE)?
        .query_map(params![tx.age, !is_away(tx)], |r| r.get(0))?
        .collect::<Sql<Vec<i64>>>()?;
    for ord in due {
        let of = format!("{TASK} WHERE tasks.ord = ?1");
        let held = tx.sql.query_row(&of, [ord], read_held)?;
        try_again(tx, held)?;
    }
    Ok(())
}

/// Makes the try that the task waits for when it is time and the bot can work, or leaves it for then.
fn try_once_due(tx: &mut Tx<'_>, held: Held) -> Sql<()> {
    let bot = &held.task.bot_id;
    if held.due <= Some(tx.age) && !is_paused(tx, bot)? && !is_changing(tx, bot)? {
        try_again(tx, held)
    } else {
        save(tx, held)
    }
}

/// Hands the task to its bot once more, or has it wait for the computer. No turn of it is at work.
fn try_again(tx: &mut Tx<'_>, mut held: Held) -> Sql<()> {
    if is_away(tx) {
        // Its turn stays, if it was cut or ended at the usage limit: the engine may go on with it there.
        (held.wait, held.due) = (Some(Wait::Away), Some(tx.age));
        return save(tx, held);
    }
    // From here on there is a new one, and the engine is not to go on with the one before beside it.
    let unheard = "UPDATE tasks SET unheard = (
                     SELECT json_group_array(message) FROM (
                       SELECT value AS message FROM json_each(unheard)
                       UNION ALL
                       SELECT message_id FROM turns WHERE for_task = ?1 AND over AND NOT began AND attempt = 1))
                   WHERE ord = ?1";
    tx.sql.execute(unheard, [held.ord])?;
    call_off(tx, &mut held)?;
    stop_over(tx, &held)?;
    held.turns += 1;
    let Task {
        bot_id: bot,
        channel_id: channel,
        message_id: message,
        steps,
        ..
    } = &held.task;
    let turn = Turn {
        message: message.clone(),
        attempt: held.turns,
    };
    expect(tx, bot, channel, &turn)?;
    let ord = tx.sql.last_insert_rowid();
    let of = "UPDATE turns SET for_task = ?2, later_than = ?3 WHERE ord = ?1";
    let before = held.place.max(held.steps_place);
    tx.sql.execute(of, params![ord, held.ord, before])?;
    held.turn = Some(ord);
    (held.wait, held.due) = (None, None);
    let steps = steps.iter().map(|step| Step {
        text: step.text.as_str().to_owned(),
        done: step.done_at.is_some(),
    });
    let go_on = GoOn {
        channel: channel.clone(),
        request: asked(tx, held.ord, message)?,
        steps: steps.collect(),
        turn,
    };
    tx.deliver(&held.task.bot_id, &Body::GoOn(go_on))?;
    save(tx, held)
}

/// What the owner wrote that began the task, and after it what they wrote to it that the bot never came to. Of that the
/// latest, and together no more than one message can hold.
fn asked(tx: &Tx<'_>, task: i64, message: &MessageId) -> Sql<String> {
    let mut unheard = tx.sql.prepare(
        "SELECT text FROM messages WHERE message_id IN
           (SELECT value FROM tasks, json_each(unheard) WHERE tasks.ord = ?1)
         ORDER BY ord DESC",
    )?;
    let unheard = unheard
        .query_map([task], |r| r.get(0))?
        .collect::<Sql<Vec<String>>>()?;
    let mut room = MESSAGE_TEXT_MAX;
    let fits = |text: &String| {
        let left = room.checked_sub(text.chars().count());
        room = left.unwrap_or(0);
        left.is_some()
    };
    let mut asked: Vec<_> = unheard.into_iter().take_while(fits).collect();
    asked.push(request(tx, message)?);
    asked.reverse();
    Ok(asked.join("\n\n"))
}

/// What the owner wrote.
fn request(tx: &Tx<'_>, message: &MessageId) -> Sql<String> {
    let text = "SELECT text FROM messages WHERE message_id = ?1";
    tx.sql.query_row(text, [&message.0], |r| r.get(0))
}

/// The service starts, or the computer is back. An engine that went on by itself with a turn, or ended it, has the time
/// to say so before the new try.
pub(crate) fn listen(tx: &Tx<'_>, timing: &Timing) -> Sql<()> {
    listen_for(tx, timing, None)
}

fn listen_for(tx: &Tx<'_>, timing: &Timing, only: Option<&BotId>) -> Sql<()> {
    let heard = tx.age.saturating_add(millis(timing.task_heard));
    let wait = "UPDATE tasks SET due = max(due, ?1)
                WHERE due IS NOT NULL AND turn IS NOT NULL AND (?2 IS NULL OR bot_id = ?2)";
    let row = params![heard, only.map(|only| &only.0)];
    tx.sql.execute(wait, row).map(drop)
}

/// What the computer was asked for this bot is over. When the bot went to another folder, the engine has the time to say
/// that a turn went along and goes on there.
pub(crate) fn changed(tx: &Tx<'_>, timing: &Timing, bot: &BotId) -> Sql<()> {
    if is_moving(tx, bot)? {
        listen_for(tx, timing, Some(bot))?;
    }
    Ok(())
}

/// The bot may be stopped for something the owner wants of it. That the turns it is at end by that is no fault of theirs,
/// also when the engine says so later.
pub(crate) fn excuse(tx: &Tx<'_>, bot: &BotId) -> Sql<()> {
    let at_work = "UPDATE turns SET paused = TRUE WHERE bot_id = ?1 AND began";
    tx.sql.execute(at_work, [&bot.0]).map(drop)
}

/// The owner paused the bot, or resumed it.
pub(crate) fn paused(tx: &mut Tx<'_>, bot: &BotId, paused: bool) -> Sql<()> {
    if paused {
        excuse(tx, bot)?;
    }
    settle(tx, bot, None)?;
    if !paused && tx.facts.tasks {
        go_on(tx)?;
    }
    Ok(())
}

// ---------- the end from the owner's side ----------

/// The owner answered a request of the bot by stopping the work. The answer itself stops the turn.
pub(crate) fn stopped(tx: &mut Tx<'_>, bot: &BotId, channel: &ChannelId) -> Sql<()> {
    let began = "SELECT EXISTS (SELECT 1 FROM turns WHERE ord = ?1 AND began)";
    if let Some(held) = held(tx, bot, channel)?
        && let (Some(turn), None) = (held.turn, held.wait)
        // Until then another message is at work, and it is the one that asked.
        && tx.sql.query_row(began, [turn], |r| r.get(0))?
    {
        close(tx, turn)?;
        finish(tx, held, TaskOutcome::Cancelled)?;
    }
    Ok(())
}

/// Ends the tasks of a bot that leaves a channel, or the space, and waits for no turn of it there.
pub(crate) fn leave(tx: &mut Tx<'_>, bot: &BotId, only: Option<&ChannelId>) -> Sql<()> {
    let tasks = all_held(tx, bot, only)?;
    let turns = "DELETE FROM turns WHERE bot_id = ?1 AND (?2 IS NULL OR channel_id = ?2)";
    let row = params![bot.0, only.map(|only| &only.0)];
    tx.sql.execute(turns, row)?;
    for held in tasks {
        finish(tx, held, TaskOutcome::Cancelled)?;
    }
    Ok(())
}

pub(crate) fn cancel(tx: &mut Tx<'_>, cancel: &CancelTask) -> Sql<Reply> {
    let Some(mut held) = by_id(tx, &cancel.task_id, read_held)? else {
        return Ok(rejected(CommandRejection::TaskNotFound));
    };
    match held.task.outcome {
        None => {}
        Some(TaskOutcome::Cancelled) => return Ok(accepted(true)),
        Some(_) => return Ok(rejected(CommandRejection::TaskEnded)),
    }
    let (bot, channel) = (held.task.bot_id.clone(), held.task.channel_id.clone());
    let other: bool = tx.sql.query_row(
        "SELECT EXISTS (SELECT 1 FROM turns
         WHERE bot_id = ?1 AND channel_id = ?2 AND began AND ord IS NOT ?3)",
        params![bot.0, channel.0, held.turn],
        |r| r.get(0),
    )?;
    call_off(tx, &mut held)?;
    finish(tx, held, TaskOutcome::Cancelled)?;
    // What the bot asks in the channel is of the message it is at.
    if !other {
        // As with a pause: what the owner allowed is not done after, and their words are not dropped.
        let answers = format!(
            "DELETE FROM deliveries WHERE bot_id = ?1 AND {OF_CHANNEL} = ?2
               AND json_extract(body, '$.Answer.answer')
                 IN ('ApproveOnce', 'ApproveForSession', 'CancelTask')"
        );
        tx.sql.execute(&answers, [&bot.0, &channel.0])?;
        end_requests(tx, &bot, Some(&channel))?;
    }
    Ok(accepted(false))
}

// ---------- the reads ----------

/// A task of a channel that is there.
fn by_id<T>(tx: &Tx<'_>, task: &TaskId, read: fn(&Row<'_>) -> Sql<T>) -> Sql<Option<T>> {
    let of = format!(
        "{TASK} JOIN channels ON channels.channel_id = tasks.channel_id WHERE task_id = ?1 AND NOT gone"
    );
    tx.sql.query_row(&of, [&task.0], read).optional()
}

pub(crate) fn read_page(tx: &Tx<'_>, read: &ReadTasks) -> Sql<Reply> {
    if let Some(bot) = &read.bot_id {
        // One that was removed has its tasks still.
        let known = "SELECT EXISTS (SELECT 1 FROM bots WHERE bot_id = ?1)";
        if !tx.sql.query_row(known, [&bot.0], |r| r.get::<_, bool>(0))? {
            return Ok(rejected(CommandRejection::NotFound));
        }
    }
    // Where a task is among those that did not end stays known once it did.
    let place = |r: &Row<'_>| {
        let ended: Option<i64> = r.get("ended_seq")?;
        Ok((
            r.get("message_ord")?,
            r.get("ord")?,
            ended.unwrap_or(i64::MAX),
        ))
    };
    let (message, ord, ended): (i64, i64, i64) = match &read.before {
        None => (i64::MAX, i64::MAX, i64::MAX),
        Some(task) => match by_id(tx, task, place)? {
            None => return Ok(rejected(CommandRejection::TaskNotFound)),
            Some(place) => place,
        },
    };
    let (which, order) = if read.ended {
        (
            "tasks.ended_seq < ?4 AND ?2 = ?2 AND ?3 = ?3",
            "tasks.ended_seq DESC",
        )
    } else {
        (
            "tasks.ended_seq IS NULL AND (message_ord, tasks.ord) < (?2, ?3) AND ?4 = ?4",
            "message_ord DESC, tasks.ord DESC",
        )
    };
    let mut tasks = tx
        .sql
        .prepare(&format!(
            "{TASK} JOIN channels ON channels.channel_id = tasks.channel_id
             WHERE NOT gone AND (?1 IS NULL OR tasks.bot_id = ?1) AND {which}
             ORDER BY {order} LIMIT {}",
            TASKS_PAGE_MAX + 1
        ))?
        .query_map(
            params![read.bot_id.as_ref().map(|bot| &bot.0), message, ord, ended],
            read_task,
        )?
        .collect::<Sql<Vec<_>>>()?;
    let mut faces = Faces::default();
    let mut fit = 0;
    for task in tasks.iter().take(TASKS_PAGE_MAX) {
        if !faces.take(tx, Some(&task.bot_id))? {
            break;
        }
        fit += 1;
    }
    let has_older = tasks.len() > fit;
    tasks.truncate(fit);
    tasks.reverse();
    Ok(Reply::TasksRead(TasksRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        tasks: fits(List::new(tasks))?,
        has_older,
        removed_bots: faces.list()?,
    }))
}

pub(crate) fn read_one(tx: &Tx<'_>, read: &ReadTask) -> Sql<Reply> {
    let Some(task) = by_id(tx, &read.task_id, read_task)? else {
        return Ok(rejected(CommandRejection::TaskNotFound));
    };
    let mut faces = Faces::default();
    faces.take(tx, Some(&task.bot_id))?;
    Ok(Reply::TaskRead(TaskRead {
        position: Uint64(tx.position()?.unsigned_abs()),
        request: fits(Text::new(request(tx, &task.message_id)?))?,
        task,
        removed_bots: faces.list()?,
    }))
}

#[cfg(test)]
mod orders;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Clock;
    use crate::store::Store;

    /// It is asked with every word of an engine, so it is not to read the tasks that ended.
    #[test]
    fn the_task_that_did_not_end_is_found_by_its_index() {
        let lab = tempfile::tempdir().expect("a scratch folder");
        let path = lab.path().join("store/central.db");
        let store = Store::open(&path, Clock::system()).expect("a store");
        for (which, of) in [("one", of_one()), ("all", of_all())] {
            let plan: Vec<String> = store
                .sql
                .prepare(&format!("EXPLAIN QUERY PLAN {of}"))
                .expect("a plan")
                .query_map(["b", "c"], |r| r.get(3))
                .expect("asked")
                .collect::<Sql<_>>()
                .expect("read");
            let by_index = "SEARCH tasks USING INDEX tasks_open (bot_id=?";
            assert!(
                plan.iter().any(|line| line.starts_with(by_index)),
                "{which}: {plan:?}"
            );
        }
    }
}
