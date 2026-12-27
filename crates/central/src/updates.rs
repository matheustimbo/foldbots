//! Bringing a newer version of FoldBots: what a device may ask, what the updater is told, and what the
//! clients hear of it.
//!
//! The updater ([`crate::updater`]) knows which version runs, which is newer and how far an update is. The
//! service knows which device asked and when, and that is in its store before the updater is asked: the
//! update stops the service in the middle. When it starts again, in the new version or in the one before,
//! [`settle`] reads the two against each other.

use crate::commands::{accepted, rejected};
use crate::limits::{Limits, Timing};
use crate::roll::Authorised;
use crate::space::{Tx, broken, fits, is_one_line, json, new_id, parse};
use crate::updater::{
    Began, Commit, Ended, Heard, Left, Mark, Order, OrderAnswer, Running, State, Word,
};
use client_contract::bounds::{UPDATE_CHANGE_MAX, UPDATE_CHANGES_MAX, UPDATE_NOTICES_MAX};
use client_contract::*;
use rusqlite::{OptionalExtension, Row, params};

type Sql<T> = rusqlite::Result<T>;

/// What the service holds in memory of its updater. A service that starts again hears it all anew.
#[derive(Clone, Debug, Default)]
pub(crate) struct Watch {
    /// What the updater last said that could be read, word for word, and with no time in it that was still to
    /// come when it was heard.
    said: Option<State>,
    state: Option<State>,
    /// The number of the order that stands at the updater.
    asked: Option<u64>,
    /// It is there.
    pub here: bool,
    /// It is there, and can be asked: there is a number for one more order.
    pub there: bool,
    /// The [`Updater::mark`](crate::updater::Updater::mark) that goes with `state`.
    pub mark: Option<Mark>,
    /// The space's age when what it says could first not be read.
    garbled: Option<i64>,
    look: Option<Look>,
    /// Since when the updater looks, by its own word and by the space's age, and whether it still has time to.
    looks: Option<(Timestamp, i64, bool)>,
    /// How the last look ended that a device asked for since the service started.
    looked: Option<UpdateLook>,
    /// No phase that has no update is told to begin before this.
    not_before: Option<Timestamp>,
    /// An order to begin waits for the updater to take it, or for the time it has to.
    unread: bool,
    /// The space's age when another order was first seen in the place of that one.
    replaced: Option<i64>,
    /// The space's age when an order that was refused for now is given again.
    again: Option<i64>,
    /// What the clients were last told.
    shown: Option<Update>,
}

/// A look that a device asked for and that has no answer yet.
#[derive(Clone, Debug)]
struct Look {
    /// Of the order that asked for it. 0 for one from the computer, which a device joined.
    number: u64,
    /// When it was asked for. The time that is told can be a little later.
    asked: Timestamp,
    since: Timestamp,
    /// The space's age then.
    age: i64,
}

impl Watch {
    /// Takes in what was heard, and the order that stands there. An updater whose words cannot be read for a
    /// while is taken to be gone. `given` is the number of the last order that the store knows.
    pub fn hear(
        &mut self,
        (heard, asked): (Heard, Option<u64>),
        mark: Option<Mark>,
        (now, age, given): (&Timestamp, i64, u64),
        timing: &Timing,
    ) {
        let before = self.said.clone();
        self.garbled = match heard {
            Heard::Garbled => self.garbled.or(Some(age)),
            _ => None,
        };
        match heard {
            Heard::Here(state) => (self.said, self.here) = (Some(*state), true),
            Heard::Gone(state) => (self.said, self.here) = (Some(*state), false),
            Heard::Garbled => {
                let since = self.garbled.unwrap_or(age);
                self.here &= age.saturating_sub(since) < millis(timing.updater_silent);
            }
            Heard::Nobody => self.here = false,
        }
        (self.mark, self.asked) = (mark, asked);
        if self.said != before {
            self.state = self.said.clone().map(|said| said.no_later_than(now));
        }
        let was_there = self.there;
        let next = self.state.as_ref().map(|s| s.next_order(given, asked));
        self.there = self.here && next.is_some_and(|next| next.is_some());
        if was_there && self.here && !self.there {
            eprintln!(
                "foldbots-central: the updater has no number left for an order. Type `scripts/first-bot.sh stop`, delete `asked` and `state` in its folder, and start again"
            );
        }
    }

    /// Whether the updater looks, and not for longer than it may.
    fn is_looking(&self) -> bool {
        self.there && self.looks.as_ref().is_some_and(|(.., in_time)| *in_time)
    }

    /// Whether this says anything that was not heard before, or something waits for its time.
    pub fn is_news(&self, heard: &Heard, asked: Option<u64>) -> bool {
        let same = match heard {
            Heard::Here(state) => self.here && self.said.as_ref() == Some(state),
            Heard::Gone(state) => !self.here && self.said.as_ref() == Some(state),
            Heard::Nobody => !self.here,
            Heard::Garbled => false,
        };
        !same
            || self.asked != asked
            || self.unread
            || self.is_looking()
            || self.garbled.is_some()
            || self.look.is_some()
            || self.again.is_some()
    }
}

fn millis(time: std::time::Duration) -> i64 {
    crate::clock::millis(time)
}

/// The update under way, as the store holds it.
struct Run {
    run: UpdateRun,
    commit: Commit,
    offer: UpdateOffer,
    /// How long ago it began, in milliseconds. A clock that was set back does not make it longer.
    waited: i64,
    phase: UpdatePhase,
    since: Timestamp,
    /// The number of the order that asked for it, and whether the updater took that.
    asked: Option<u64>,
    taken: bool,
    /// When it began, by the updater, once it said so.
    began: Option<Timestamp>,
    leave: Option<Leave>,
}

impl Run {
    /// Whether the updater speaks of this one: by the order that began it, which is never given twice, or, when
    /// it was typed at the computer, by the time.
    fn is(&self, began: &Began) -> bool {
        began.order == self.asked
            && (began.order.is_some() || self.began.as_ref() == Some(&began.at))
    }
}

/// An order to leave the update, with the device that asked for it. Without one the service gave the update up,
/// because the updater did not take the order to begin.
struct Leave {
    number: u64,
    by: Option<UpdateDevice>,
}

/// The rest of what the store holds.
struct Kept {
    running: Option<String>,
    taken_down: Option<String>,
    left_down: Option<String>,
    last: Option<EndedUpdate>,
    left: Option<LeftUpdate>,
}

// ---------- the store ----------

fn device(client: Option<String>, name: Option<String>) -> Sql<Option<UpdateDevice>> {
    let Some((client, name)) = client.zip(name) else {
        return Ok(None);
    };
    Ok(Some(UpdateDevice {
        client_id: ClientId(client),
        device_name: fits(Text::new(name))?,
    }))
}

fn open(tx: &Tx<'_>) -> Sql<Option<Run>> {
    let number = |r: &Row<'_>, name| r.get::<_, Option<i64>>(name);
    let (wall, age) = (tx.now.0, tx.age);
    tx.sql
        .query_row("SELECT * FROM update_run", [], |r| {
            let leave = number(r, "leave")?;
            let by = device(r.get("leave_client_id")?, r.get("leave_device_name")?)?;
            Ok(Run {
                run: UpdateRun {
                    run_id: UpdateRunId(r.get("run_id")?),
                    by: device(r.get("client_id")?, r.get("device_name")?)?,
                    at: Timestamp(r.get("at")?),
                },
                waited: wall
                    .saturating_sub(r.get("wall")?)
                    .max(age.saturating_sub(r.get("age")?)),
                commit: Commit(r.get("offer_commit")?),
                offer: parse(&r.get::<_, String>("offer")?)?,
                phase: parse(&r.get::<_, String>("phase")?)?,
                since: Timestamp(r.get("since")?),
                asked: number(r, "asked")?.map(i64::unsigned_abs),
                taken: r.get("taken")?,
                began: r.get::<_, Option<String>>("began")?.map(Timestamp),
                leave: leave.map(|number| Leave {
                    number: number.unsigned_abs(),
                    by,
                }),
            })
        })
        .optional()
}

fn begin(tx: &Tx<'_>, begun: &Run) -> Sql<()> {
    let by = begun.run.by.as_ref();
    tx.sql
        .execute(
            "INSERT INTO update_run
               (id, run_id, client_id, device_name, at, offer_commit, offer, phase, since, asked, taken, began, wall, age)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                begun.run.run_id.0,
                by.map(|by| &by.client_id.0),
                by.map(|by| by.device_name.as_str()),
                begun.run.at.0,
                begun.commit.0,
                json(&begun.offer)?,
                json(&begun.phase)?,
                begun.since.0,
                begun.asked.map(crate::space::signed),
                begun.taken,
                begun.began.as_ref().map(|began| &began.0),
                tx.now.0,
                tx.age,
            ],
        )
        .map(drop)
}

fn forget_run(tx: &Tx<'_>) -> Sql<()> {
    tx.sql.execute("DELETE FROM update_run", []).map(drop)
}

fn set_phase(tx: &Tx<'_>, phase: &UpdatePhase, since: &Timestamp) -> Sql<()> {
    tx.sql
        .execute(
            "UPDATE update_run SET phase = ?1, since = ?2",
            [&json(phase)?, &since.0],
        )
        .map(drop)
}

fn set_leave(tx: &Tx<'_>, number: u64, by: Option<&UpdateDevice>) -> Sql<()> {
    tx.sql
        .execute(
            "UPDATE update_run SET leave = ?1, leave_client_id = ?2, leave_device_name = ?3",
            params![
                crate::space::signed(number),
                by.map(|by| &by.client_id.0),
                by.map(|by| by.device_name.as_str()),
            ],
        )
        .map(drop)
}

fn forget_leave(tx: &Tx<'_>) -> Sql<()> {
    let none =
        "UPDATE update_run SET leave = NULL, leave_client_id = NULL, leave_device_name = NULL";
    tx.sql.execute(none, []).map(drop)
}

fn kept(tx: &Tx<'_>) -> Sql<Kept> {
    let whole = |text: Option<String>| text.map(|text| parse(&text)).transpose();
    tx.sql.query_row("SELECT * FROM updates", [], |r| {
        Ok(Kept {
            running: r.get("running")?,
            taken_down: r.get("taken_down")?,
            left_down: r.get("left_down")?,
            last: whole(r.get("last")?)?,
            left: r
                .get::<_, Option<String>>("gone")?
                .map(|text| parse(&text))
                .transpose()?,
        })
    })
}

/// The number of the last order that this store knows.
pub(crate) fn given(tx: &Tx<'_>) -> Sql<u64> {
    let number = "SELECT number FROM updates";
    let number: i64 = tx.sql.query_row(number, [], |r| r.get(0))?;
    Ok(number.unsigned_abs())
}

/// Takes the [number of the next order](State::next_order), if there is one.
fn next_number(tx: &Tx<'_>) -> Sql<Option<u64>> {
    let given = given(tx)?;
    let next = tx.watch().and_then(|watch| {
        let state = watch.state.as_ref()?;
        state.next_order(given, watch.asked)
    });
    if let Some(next) = next {
        let taken = "UPDATE updates SET number = ?1";
        tx.sql.execute(taken, [crate::space::signed(next)])?;
    }
    Ok(next)
}

// ---------- names and times ----------

/// What the clients call a version or an offer. It says nothing of the commit, and is the same in every copy
/// of the store.
fn told(tx: &Tx<'_>, kind: &str, what: &str) -> Sql<String> {
    let mac = tx.seal(&format!("{kind} {what}"))?;
    Ok(format!("{kind}_{}", crate::space::base64url(&mac[..18])))
}

fn offer_id(tx: &Tx<'_>, commit: &Commit) -> Sql<UpdateOfferId> {
    told(tx, "offer", &commit.0).map(UpdateOfferId)
}

fn name(running: &Running) -> String {
    let commit = running.commit.as_ref().map_or("", |commit| &commit.0);
    format!("{} {commit}", running.number)
}

/// Now, in whole seconds as the updater's times are, so that the two sort as text.
pub(crate) fn now(tx: &Tx<'_>) -> Timestamp {
    crate::clock::Now(tx.now.0 / 1000 * 1000).timestamp()
}

fn later<'a>(times: impl IntoIterator<Item = &'a Timestamp>, than: &Timestamp) -> Timestamp {
    times.into_iter().fold(than, |a, b| a.max(b)).clone()
}

/// `at`, or the second after `before` when that is not later. The updater's times are of whole seconds, and
/// what comes after something is told so by its time.
fn after(at: &Timestamp, before: &Timestamp) -> Sql<Timestamp> {
    if at.0 > before.0 {
        return Ok(at.clone());
    }
    let second = crate::clock::parse(before).ok_or_else(|| broken("a time"))?;
    Ok(crate::clock::Now(second.0 / 1000 * 1000 + 1000).timestamp())
}

/// When the phase began that the clients were last told of.
fn told_since(tx: &Tx<'_>) -> Sql<Timestamp> {
    Ok(match tx.watch().and_then(|w| w.shown.as_ref()) {
        Some(shown) => shown.since.clone(),
        None => update(tx)?.map_or_else(|| Timestamp(String::new()), |now| now.since),
    })
}

/// How far ahead of now a time may be that [`after`] made later.
const AHEAD: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether it was less than `within` ago. One of much later than now is of a clock that was set back.
fn is_recent(tx: &Tx<'_>, at: &Timestamp, within: std::time::Duration) -> bool {
    let from_now = |by: i64| crate::clock::Now(tx.now.0.saturating_add(by)).timestamp();
    at.0 > from_now(-millis(within)).0 && at.0 <= from_now(millis(AHEAD)).0
}

/// When the version was made, when the updater does not know. The contract needs a time here.
const NOBODY_KNOWS_WHEN: &str = "1970-01-01T00:00:00Z";

// ---------- what goes to a client ----------

/// A sentence that can be shown: one line that says something, of the contract's length, and with nothing
/// in it that looks like a path, an address, or a line of a log. The updater holds the first of these rules.
/// This is what stands between its file and every device.
fn is_showable(sentence: &str) -> bool {
    // As in `e/ou` and in `23/12/2026`.
    let is_path = |word: &str| {
        let parts: Vec<&str> = word.split('/').collect();
        let is_between = |pair: &[&str]| {
            pair[0].ends_with(char::is_alphanumeric) && pair[1].starts_with(char::is_alphanumeric)
        };
        let is_date = word.chars().all(|c| !c.is_alphabetic());
        !parts.windows(2).all(is_between) || (parts.len() > 2 && !is_date)
    };
    let is_address = |word: &str| {
        // A name with a dot in it, as `a.b` is, and a number of four parts.
        let parts: Vec<&str> = word.split(['.', ':', '@']).collect();
        let inner = parts.windows(2).any(|pair| {
            pair[0].ends_with(char::is_alphanumeric) && pair[1].starts_with(char::is_alphabetic)
        });
        let numbers = parts.iter().filter(|p| p.parse::<u16>().is_ok()).count();
        inner || numbers >= 4
    };
    let is_name_of_a_commit = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.len() >= 12
            && word.bytes().all(|b| b.is_ascii_hexdigit())
            && word.bytes().any(|b| b.is_ascii_digit())
    };
    let is_time_of_a_log = |word: &str| {
        let parts: Vec<&str> = word.split(':').collect();
        parts.len() >= 3 && parts[1].len() == 2 && parts[1].parse::<u8>().is_ok()
    };
    let small = sentence.to_lowercase();
    let of_a_log = [
        "error:",
        "error[",
        "warning:",
        "fatal:",
        "panicked at",
        "npm err",
        "exit code",
    ];
    sentence.trim() == sentence
        && is_one_line(sentence)
        && client_contract::is_plain(sentence)
        && sentence.chars().count() <= UPDATE_CHANGE_MAX
        && !small.contains("://")
        && !small.contains("www.")
        && !sentence.contains('\\')
        && !of_a_log.iter().any(|mark| small.contains(mark))
        && !sentence.split_whitespace().any(|word| {
            is_path(word) || is_address(word) || is_name_of_a_commit(word) || is_time_of_a_log(word)
        })
}

/// How many updates to one offer may end badly before it needs the computer.
const FAILURES_MAX: u32 = 3;

/// Why the offer of `state` needs the computer. Of two reasons, the one with a warning is told.
fn needs_computer(tx: &Tx<'_>, offer: &crate::updater::Offer) -> Sql<Option<NeedsComputer>> {
    let failed_so = |last: EndedUpdate| {
        let of_history = last.problem == Some(UpdateProblem::HistoryChanged);
        Ok::<_, rusqlite::Error>(of_history && last.offer_id == offer_id(tx, &offer.commit)?)
    };
    if offer.needs_computer == Some(NeedsComputer::HistoryChanged)
        || kept(tx)?.last.map_or(Ok(false), failed_so)?
    {
        return Ok(Some(NeedsComputer::HistoryChanged));
    }
    Ok(match &offer.needs_computer {
        Some(why) => Some(why.clone()),
        None => {
            let failures: Option<u32> = tx
                .sql
                .query_row(
                    "SELECT count FROM update_failures WHERE offer_commit = ?1",
                    [&offer.commit.0],
                    |r| r.get(0),
                )
                .optional()?;
            let failures = failures.unwrap_or(0).max(offer.failures);
            (failures >= FAILURES_MAX).then_some(NeedsComputer::FailedThreeTimes)
        }
    })
}

/// The offer there is, with the updater's name for it. The version that runs is none.
fn offer(tx: &Tx<'_>, state: &State) -> Sql<Option<(Commit, UpdateOffer)>> {
    let newer =
        |offer: &&crate::updater::Offer| state.running.commit.as_ref() != Some(&offer.commit);
    let Some(offer) = state.offer.as_ref().filter(newer) else {
        return Ok(None);
    };
    let changes: Vec<_> = offer
        .changes
        .iter()
        .filter(|sentence| is_showable(sentence))
        .take(UPDATE_CHANGES_MAX)
        .map(|sentence| fits(Text::new(sentence.clone())))
        .collect::<Sql<_>>()?;
    let hidden = offer.changes.len() - changes.len();
    let told = UpdateOffer {
        offer_id: offer_id(tx, &offer.commit)?,
        made_at: offer.made.clone(),
        changes: fits(List::new(changes))?,
        more_changes: offer.more.saturating_add(hidden as u32),
        needs_computer: needs_computer(tx, offer)?,
    };
    Ok(Some((offer.commit.clone(), told)))
}

fn notices(tx: &Tx<'_>) -> Sql<Vec<UpdateNotice>> {
    let mut all: Vec<UpdateNotice> = tx
        .sql
        .prepare("SELECT * FROM update_notices ORDER BY ord")?
        .query_map([], |r| {
            Ok(UpdateNotice {
                notice_id: UpdateNoticeId(r.get("notice_id")?),
                client_id: ClientId(r.get("client_id")?),
                device_name: fits(Text::new(r.get::<_, String>("device_name")?))?,
                at: Timestamp(r.get("at")?),
                waiting: 0,
            })
        })?
        .collect::<Sql<_>>()?;
    for (waiting, notice) in (0..).zip(all.iter_mut().rev()) {
        notice.waiting = waiting;
    }
    Ok(all)
}

/// The oldest notice, and behind it the oldest of another device than that one's: whoever reads, the first
/// of the two that they did not leave is the oldest that another device left.
fn shown(all: Vec<UpdateNotice>) -> Sql<List<UpdateNotice, UPDATE_NOTICES_MAX>> {
    let mut all = all.into_iter();
    let first = all.next();
    let second = first.as_ref().and_then(|first| {
        let first = &first.client_id;
        all.find(|notice| notice.client_id != *first)
    });
    fits(List::new(first.into_iter().chain(second).collect()))
}

/// What a client hears of the updates, or `None` while the service never heard its updater.
pub(crate) fn update(tx: &Tx<'_>) -> Sql<Option<Update>> {
    let Some(watch) = tx.watch() else {
        return Ok(None);
    };
    let Some(state) = &watch.state else {
        return Ok(None);
    };
    let kept = kept(tx)?;
    let open = open(tx)?;
    // Once a device asked, a later look from the computer is told too.
    let look = watch.looked.as_ref().map(|asked| match &state.looked {
        Some((at, failed)) if at.0 > asked.at.0 => UpdateLook {
            at: at.clone(),
            failed: *failed,
        },
        _ => asked.clone(),
    });
    let notices = notices(tx)?;
    let (phase, since, run, offer) = match (open, &watch.look) {
        (Some(open), _) => (open.phase, open.since, Some(open.run), Some(open.offer)),
        (None, Some(look)) => {
            let offer = offer(tx, state)?.map(|(_, offer)| offer);
            (UpdatePhase::Looking, look.since.clone(), None, offer)
        }
        (None, None) => {
            // Nothing began before the end it came after.
            let ends = [
                kept.last.as_ref().map(|last| &last.at),
                kept.left.as_ref().map(|left| &left.at),
                look.as_ref().map(|look| &look.at),
                notices.last().map(|notice| &notice.at),
                watch.not_before.as_ref(),
            ];
            let since = later(ends.into_iter().flatten(), &state.since);
            // One under way has its row, from the moment it is heard.
            let phase = if watch.is_looking() {
                UpdatePhase::Looking
            } else {
                UpdatePhase::Idle
            };
            let offer = offer(tx, state)?.map(|(_, offer)| offer);
            (phase, since, None, offer)
        }
    };
    Ok(Some(Update {
        running: RunningVersion {
            version_id: RunningVersionId(told(tx, "version", &name(&state.running))?),
            made_at: state
                .running
                .made
                .clone()
                .unwrap_or_else(|| Timestamp(NOBODY_KNOWS_WHEN.into())),
        },
        phase,
        since,
        run,
        look,
        offer,
        last: kept.last,
        left: kept.left,
        notices: shown(notices)?,
    }))
}

/// Tells every client, when what they hear is another than they were told. Before the first time nobody was
/// told anything, and a client reads it in its state.
pub(crate) fn tell(tx: &mut Tx<'_>) -> Sql<()> {
    let Some(mut now) = update(tx)? else {
        return Ok(());
    };
    let before = tx.watch().and_then(|w| w.shown.clone());
    if before.as_ref() == Some(&now) {
        return Ok(());
    }
    if let Some(before) = &before
        && before.phase != now.phase
        && now.since.0 <= before.since.0
    {
        // The phases of an update are after each other in the store. This is one of the others.
        now.since = after(&now.since, &before.since)?;
        if let Some(watch) = tx.watch_mut() {
            watch.not_before = Some(now.since.clone());
        }
    }
    if before.is_some() {
        tx.emit(Event::UpdateChanged(UpdateChanged {
            update: Box::new(now.clone()),
        }))?;
    }
    if let Some(watch) = tx.watch_mut() {
        watch.shown = Some(now);
    }
    Ok(())
}

// ---------- the updater and the store, read against each other ----------

/// Brings the store to what the updater says, one step at a time, and tells the clients of it. Says whether
/// there is another step to do, which is one more unit of work: every phase is told.
pub(crate) fn settle(tx: &mut Tx<'_>, timing: &Timing) -> Sql<bool> {
    let Some(state) = tx.watch().and_then(|w| w.state.clone()) else {
        return Ok(false);
    };
    end_look(tx, &state, timing)?;
    let ended = kept(tx)?.taken_down;
    let more = go_on(tx, &state, timing)?;
    // While one is under way, what is said of the version that runs can be of either.
    if open(tx)?.is_none() {
        let took_down = kept(tx)?.taken_down != ended;
        another_version(tx, &state, took_down)?;
    }
    tell(tx)?;
    Ok(more)
}

/// A look ends once the updater answered and looks no more, once it had its time to, or when it goes.
fn end_look(tx: &mut Tx<'_>, state: &State, timing: &Timing) -> Sql<()> {
    let (at, age) = (now(tx), tx.age);
    let Some(watch) = tx.watch_mut() else {
        return Ok(());
    };
    watch.looks = (state.phase == UpdatePhase::Looking).then(|| {
        let same = watch.looks.take().filter(|(at, ..)| *at == state.since);
        let since = same.map_or(age, |(_, since, _)| since);
        let in_time = age.saturating_sub(since) < millis(timing.look_ends_within);
        (state.since.clone(), since, in_time)
    });
    if watch.is_looking() {
        return Ok(());
    }
    let Some(look) = &watch.look else {
        return Ok(());
    };
    let is_over = !watch.there || age.saturating_sub(look.age) >= millis(timing.updater_silent);
    if state.order < look.number && !is_over {
        return Ok(());
    }
    let answer = state.answer.filter(|_| state.order == look.number);
    let is_done = match answer {
        // The one before serves.
        Some(OrderAnswer::TooSoon) => true,
        // One that was cut off changes nothing of what the updater says of the last.
        None | Some(OrderAnswer::Taken) => {
            let ended = state.looked.as_ref();
            ended.is_some_and(|(at, _)| at.0 >= look.asked.0)
        }
        Some(_) => false,
    };
    let (at, failed) = match &state.looked {
        Some(looked) if is_done && state.order >= look.number => looked.clone(),
        _ => (at, true),
    };
    watch.looked = Some(UpdateLook {
        at: after(&at, &look.since)?,
        failed,
    });
    watch.look = None;
    Ok(())
}

fn go_on(tx: &mut Tx<'_>, state: &State, timing: &Timing) -> Sql<bool> {
    if let Some(watch) = tx.watch_mut() {
        watch.unread = false;
    }
    let Some(mut open) = open(tx)? else {
        return match &state.run {
            Some(run) => begin_unasked(tx, state, run).map(|()| false),
            None => unseen(tx, state),
        };
    };
    // Without a run in the state none is under way, whatever its phase.
    let under_way = state.run.as_ref().is_some_and(|run| open.is(run));
    let ended = state.ended.as_ref().filter(|ended| open.is(&ended.run));
    let was_left = state.left.as_ref().is_some_and(|left| open.is(&left.run));
    let answer = |number| state.answer.filter(|_| state.order == number);
    if let Some(asked) = open.asked.filter(|_| !open.taken) {
        let is_told = under_way || ended.is_some() || was_left;
        if !is_told && state.order < asked {
            return unread(tx, open, timing);
        }
        match answer(asked).filter(|_| !is_told) {
            Some(why) if why != OrderAnswer::Taken => {
                // Whoever asked to leave it has what they asked for.
                if open.phase != UpdatePhase::Leaving {
                    return refused(tx, open, state, why, timing);
                }
            }
            // It was left before the updater was heard to begin it. Until that order is read too, it is still to
            // be given: nothing is given for one that is taken and being left.
            _ if under_way
                && open.phase == UpdatePhase::Leaving
                && open
                    .leave
                    .as_ref()
                    .is_some_and(|leave| state.order < leave.number) => {}
            _ => {
                tx.sql.execute("UPDATE update_run SET taken = 1", [])?;
                open.taken = true;
            }
        }
    }
    if let Some(leave) = open
        .leave
        .as_ref()
        .filter(|leave| state.order >= leave.number)
    {
        match answer(leave.number) {
            // It ended before the updater read this.
            _ if !under_way && ended.is_some() => {}
            // It was told as being left before the updater was asked, and that was too late all the same.
            Some(OrderAnswer::TooLate) if open.phase == UpdatePhase::Leaving => {
                set_phase(
                    tx,
                    &UpdatePhase::Changing,
                    &after(&state.since, &open.since)?,
                )?;
                forget_leave(tx)?;
                return Ok(true);
            }
            _ if open.phase == UpdatePhase::Leaving => {}
            // Nobody left it. It ends as one that never began.
            Some(OrderAnswer::Taken) if leave.by.is_none() => {}
            // Another order came after it, from a copy of the store that is newer than this one.
            None if !under_way => {}
            Some(OrderAnswer::Taken) => {
                let since = after(&now(tx), &open.since)?;
                set_phase(tx, &UpdatePhase::Leaving, &since)?;
                return Ok(true);
            }
            Some(OrderAnswer::TooLate) => {
                if open.phase != UpdatePhase::Changing {
                    let since = after(&state.since, &open.since)?;
                    set_phase(tx, &UpdatePhase::Changing, &since)?;
                }
                forget_leave(tx)?;
                return Ok(true);
            }
            _ => {
                forget_leave(tx)?;
                return Ok(true);
            }
        }
    }
    if under_way {
        // What was left never goes on, whatever comes in between.
        if open.phase != UpdatePhase::Leaving && state.phase != open.phase {
            set_phase(tx, &state.phase, &after(&state.since, &open.since)?)?;
        }
        return Ok(false);
    }
    // The updater still puts things right, and says how this one ended once it did.
    let at_rest = matches!(state.phase, UpdatePhase::Idle | UpdatePhase::Looking);
    if !at_rest && state.run.is_none() && ended.is_none() && !was_left {
        return Ok(false);
    }
    end_open(tx, open, state)?;
    // An end of another one may stand there still.
    Ok(true)
}

/// The updater did not take the order to begin yet. It may be at work with something else, or away. The update
/// is over once another order stands in the place of that one, so that the updater never takes it, and the
/// updater had the time to say so if it did just before.
fn unread(tx: &mut Tx<'_>, open: Run, timing: &Timing) -> Sql<bool> {
    let age = tx.age;
    if open.leave.is_none()
        && open.waited >= millis(timing.update_taken_within)
        && let Some(number) = next_number(tx)?
    {
        // The order goes out with this, and the updater is heard again soon.
        set_leave(tx, number, None)?;
    }
    let Some(watch) = tx.watch_mut() else {
        return Ok(false);
    };
    watch.unread = true;
    if open.leave.is_none() || watch.asked == open.asked {
        watch.replaced = None;
        return Ok(false);
    }
    let since = *watch.replaced.get_or_insert(age);
    if age.saturating_sub(since) < millis(timing.updater_silent) {
        return Ok(false);
    }
    watch.replaced = None;
    forget_run(tx)?;
    if open.phase == UpdatePhase::Leaving {
        let told = LeftUpdate {
            at: after(&now(tx), &open.since)?,
            run: open.run,
            by: open.leave.and_then(|leave| leave.by),
        };
        keep_left(tx, &told, None)?;
    } else {
        came_to_nothing(tx, open, UpdateProblem::Interrupted)?;
    }
    Ok(true)
}

/// Takes down an update that came and went while nobody heard the updater. Says whether there may be more.
fn unseen(tx: &Tx<'_>, state: &State) -> Sql<bool> {
    let run = |began: &Began, end: &Timestamp| UpdateRun {
        run_id: UpdateRunId(new_id("update")),
        by: None,
        at: began.at.clone().min(end.clone()),
    };
    if let Some(ended) = news(tx, state)? {
        let at = ended.at.clone();
        end(tx, run(&ended.run, &at), ended, at)?;
        return Ok(true);
    }
    let known = kept(tx)?.left_down;
    if let Some(left) = &state.left
        && known != Some(mark_of(&left.run))
    {
        let told = LeftUpdate {
            run: run(&left.run, &left.at),
            by: None,
            at: left.at.clone(),
        };
        keep_left(tx, &told, Some(left))?;
    }
    Ok(false)
}

/// The end that the updater tells, when it was not taken down yet.
fn news(tx: &Tx<'_>, state: &State) -> Sql<Option<Ended>> {
    let Some(ended) = &state.ended else {
        return Ok(None);
    };
    let known = kept(tx)?.taken_down == Some(mark_of(&ended.run));
    Ok((!known).then(|| ended.clone()))
}

/// What tells one update from every other. Each ends once.
fn mark_of(run: &Began) -> String {
    let order = run
        .order
        .map_or_else(String::new, |order| order.to_string());
    format!("{order} {}", run.at.0)
}

/// Takes down an update that this store did not ask for: it was typed at the computer, or its order is of a
/// newer copy of the store than this one.
fn begin_unasked(tx: &Tx<'_>, state: &State, run: &Began) -> Sql<()> {
    let Some((commit, offer)) = offer(tx, state)? else {
        return Ok(());
    };
    let since = after(&state.since, &told_since(tx)?)?;
    let begun = Run {
        run: UpdateRun {
            run_id: UpdateRunId(new_id("update")),
            by: None,
            at: run.at.clone().min(since.clone()),
        },
        commit,
        offer,
        phase: state.phase.clone(),
        since,
        asked: run.order,
        taken: true,
        began: Some(run.at.clone()),
        waited: 0,
        leave: None,
    };
    begin(tx, &begun)
}

/// The updater did not take the order to begin. The clients know this one as begun, so it ends.
fn refused(
    tx: &mut Tx<'_>,
    open: Run,
    state: &State,
    why: OrderAnswer,
    timing: &Timing,
) -> Sql<bool> {
    let age = tx.age;
    if why == OrderAnswer::Busy && open.waited < millis(timing.update_begins_within) {
        let again = tx.watch().and_then(|w| w.again);
        let due = again.is_some_and(|again| age >= again);
        if due && let Some(number) = next_number(tx)? {
            let given = "UPDATE update_run SET asked = ?1";
            tx.sql.execute(given, [crate::space::signed(number)])?;
        }
        if let Some(watch) = tx.watch_mut() {
            let next = age.saturating_add(millis(timing.update_again));
            watch.again = if due { None } else { again.or(Some(next)) };
        }
        return Ok(false);
    }
    if let Some(watch) = tx.watch_mut() {
        watch.again = None;
    }
    let needs = state.offer.as_ref().and_then(|o| o.needs_computer.as_ref());
    let problem = match (why, needs) {
        (OrderAnswer::NeedsComputer, Some(NeedsComputer::HistoryChanged)) => {
            UpdateProblem::HistoryChanged
        }
        (OrderAnswer::NeedsComputer, _) => UpdateProblem::NeedsComputer,
        _ => UpdateProblem::Interrupted,
    };
    forget_run(tx)?;
    came_to_nothing(tx, open, problem)?;
    Ok(true)
}

/// Ends an update that the updater never ended: it is none of the times that this offer failed.
fn came_to_nothing(tx: &Tx<'_>, open: Run, problem: UpdateProblem) -> Sql<()> {
    let last = EndedUpdate {
        offer_id: open.offer.offer_id,
        result: UpdateResult::Failed,
        problem: Some(problem),
        at: after(&now(tx), &open.since)?,
        run: open.run,
    };
    keep_last(tx, &last)
}

/// The update that was open is no more. Says how it ended, as far as anybody knows.
fn end_open(tx: &mut Tx<'_>, open: Run, state: &State) -> Sql<()> {
    forget_run(tx)?;
    let was_left = open.phase == UpdatePhase::Leaving;
    // One that failed as it was being left is told as left.
    let is_end = |e: &Ended| open.is(&e.run) && !(was_left && e.result == UpdateResult::Failed);
    if let Some(ended) = state.ended.clone().filter(is_end) {
        let at = after(&ended.at, &open.since)?;
        return end(tx, open.run, ended, at);
    }
    let same = |commit: Option<&Commit>| commit == Some(&open.commit);
    if !was_left && same(state.running.commit.as_ref()) {
        let ended = Ended {
            offer: open.commit,
            result: UpdateResult::Updated,
            problem: None,
            at: after(&state.since, &open.since)?,
            run: Began {
                at: open.began.unwrap_or_else(|| open.run.at.clone()),
                order: open.asked,
            },
        };
        let at = ended.at.clone();
        return end(tx, open.run, ended, at);
    }
    let left = state.left.as_ref().filter(|left| open.is(&left.run));
    let given_up = open.leave.as_ref().filter(|leave| leave.by.is_none());
    if given_up.is_some_and(|leave| left.is_none_or(|left| left.order == Some(leave.number))) {
        if let Some(left) = left {
            take_down_left(tx, &left.run)?;
        }
        return came_to_nothing(tx, open, UpdateProblem::Interrupted);
    }
    if left.is_none() && !was_left {
        // An updater that knows less than it did, or that took this order and says that it did not, lost what
        // it had to say.
        let is_lost = |asked: u64| {
            let refused = state.answer.is_some_and(|a| a != OrderAnswer::Taken);
            state.order < asked || (state.order == asked && refused)
        };
        if open.taken && open.asked.is_some_and(is_lost) {
            return came_to_nothing(tx, open, UpdateProblem::Interrupted);
        }
        // An older copy of the store came back, or the computer was set up again. Nobody can say how this one
        // ended, and nobody left it.
        return Ok(());
    }
    // The updater says which order left it. Without one, that was at the computer, whoever asked as well.
    let by = |leave: &Leave| left.is_none_or(|left| left.order == Some(leave.number));
    let told = LeftUpdate {
        by: open.leave.filter(by).and_then(|leave| leave.by),
        at: after(left.map_or(&state.since, |left| &left.at), &open.since)?,
        run: open.run,
    };
    if let Some(ended) = &state.ended {
        take_down(tx, &ended.run)?;
    }
    keep_left(tx, &told, left)
}

fn take_down_left(tx: &Tx<'_>, run: &Began) -> Sql<()> {
    tx.sql
        .execute("UPDATE updates SET left_down = ?1", [mark_of(run)])
        .map(drop)
}

fn take_down(tx: &Tx<'_>, run: &Began) -> Sql<()> {
    tx.sql
        .execute("UPDATE updates SET taken_down = ?1", [mark_of(run)])
        .map(drop)
}

/// Tells that an update was left, which `said` is the updater's word for, if it has one.
fn keep_left(tx: &Tx<'_>, told: &LeftUpdate, said: Option<&Left>) -> Sql<()> {
    if let Some(left) = said {
        take_down_left(tx, &left.run)?;
    }
    tx.sql
        .execute("UPDATE updates SET gone = ?1", [json(told)?])
        .map(drop)
}

/// Takes down how an update ended, and tells that it was at `at`.
fn end(tx: &Tx<'_>, run: UpdateRun, ended: Ended, at: Timestamp) -> Sql<()> {
    take_down(tx, &ended.run)?;
    match ended.result {
        UpdateResult::Updated => drop(tx.sql.execute("DELETE FROM update_failures", [])?),
        UpdateResult::Failed | UpdateResult::WentBack => {
            tx.sql.execute(
                "INSERT INTO update_failures VALUES (?1, 1)
                 ON CONFLICT DO UPDATE SET count = count + 1",
                [&ended.offer.0],
            )?;
        }
        UpdateResult::Unknown(_) => {}
    }
    let last = EndedUpdate {
        offer_id: offer_id(tx, &ended.offer)?,
        result: ended.result,
        problem: ended.problem,
        at,
        run,
    };
    keep_last(tx, &last)
}

fn keep_last(tx: &Tx<'_>, last: &EndedUpdate) -> Sql<()> {
    tx.sql
        .execute("UPDATE updates SET last = ?1, gone = NULL", [json(last)?])
        .map(drop)
}

/// Notes which version runs. When it is another and no update says so, somebody changed it at the computer,
/// and what is told of the updates before is of a version that runs no more.
fn another_version(tx: &Tx<'_>, state: &State, took_down: bool) -> Sql<()> {
    let runs = name(&state.running);
    let before = kept(tx)?.running;
    if before.as_ref() == Some(&runs) {
        return Ok(());
    }
    // A commit that is not known makes no other version.
    let is_other = |before: &String| {
        let (number, commit) = before.split_once(' ').unwrap_or((before, ""));
        let known = state.running.commit.as_ref().filter(|_| !commit.is_empty());
        number != state.running.number.to_string() || known.is_some_and(|c| c.0 != commit)
    };
    if before.as_ref().is_some_and(is_other) && !took_down {
        tx.sql
            .execute("UPDATE updates SET last = NULL, gone = NULL", [])?;
    }
    tx.sql
        .execute("UPDATE updates SET running = ?1", [runs])
        .map(drop)
}

/// The order that the updater has not answered yet, if any.
pub(crate) fn due(tx: &Tx<'_>) -> Sql<Option<Order>> {
    let Some(watch) = tx.watch() else {
        return Ok(None);
    };
    // Until it is heard, nobody can tell what it has answered.
    let Some(state) = &watch.state else {
        return Ok(None);
    };
    let order = match open(tx)? {
        // One that was taken is never given again, also when the updater forgot that it took it.
        Some(open) => match (open.leave, open.asked) {
            _ if open.taken && open.phase == UpdatePhase::Leaving => None,
            (Some(leave), _) => Some((leave.number, Word::Leave(open.commit))),
            (None, Some(asked)) if !open.taken => Some((asked, Word::Start(open.commit))),
            _ => None,
        },
        None => watch.look.as_ref().map(|look| (look.number, Word::Look)),
    };
    Ok(order
        .filter(|(number, _)| *number > state.order)
        .map(|(number, word)| Order { number, word }))
}

/// Whether an update changes the version now, by an updater that is there to end it.
pub(crate) fn is_changing(tx: &Tx<'_>) -> bool {
    let changes = |state: &State| state.run.is_some() && state.phase == UpdatePhase::Changing;
    tx.watch()
        .is_some_and(|watch| watch.there && watch.state.as_ref().is_some_and(changes))
}

/// Whether the updater is to be heard again soon: something is under way, or it could not be read.
pub(crate) fn is_open(tx: &Tx<'_>) -> Sql<bool> {
    let Some(watch) = tx.watch() else {
        return Ok(false);
    };
    let at_work = |state: &State| watch.there && state.phase != UpdatePhase::Idle;
    Ok(watch.look.is_some()
        || watch.garbled.is_some()
        || watch.state.as_ref().is_some_and(at_work)
        || open(tx)?.is_some())
}

// ---------- the commands ----------

/// What a client hears of its command.
pub(crate) enum Heeded {
    Now(Box<Reply>),
    /// Once the updater said whether this run can still be left.
    WithRun(UpdateRunId),
}

/// What the updater last said, and whether it is there. The caller heard it just before.
fn heard(tx: &Tx<'_>) -> (Option<State>, bool) {
    let watch = tx.watch();
    let state = watch.and_then(|w| w.state.clone());
    (state, watch.is_some_and(|w| w.there))
}

pub(crate) fn look(tx: &mut Tx<'_>, timing: &Timing) -> Sql<Reply> {
    if open(tx)?.is_some() {
        return Ok(rejected(CommandRejection::UpdateOpen));
    }
    let (state, there) = heard(tx);
    let is_looking = tx.watch().is_some_and(|w| w.look.is_some());
    let looks = tx.watch().is_some_and(Watch::is_looking);
    let asked = tx.watch().and_then(|w| w.looked.clone());
    let ended = state.and_then(|state| state.looked);
    let is_recent =
        |at: Option<Timestamp>| at.is_some_and(|at| is_recent(tx, &at, timing.look_every));
    if is_looking || is_recent(asked.map(|look| look.at)) {
        return Ok(accepted(true));
    }
    // Somebody asks now, so what a look from the computer finds or found is told.
    if looks {
        let since = told_since(tx)?;
        let age = tx.age;
        if let Some(watch) = tx.watch_mut()
            && let Some((asked, ..)) = watch.looks.clone()
        {
            watch.look = Some(Look {
                number: 0,
                asked,
                since,
                age,
            });
        }
        return Ok(accepted(true));
    }
    if is_recent(ended.as_ref().map(|(at, _)| at.clone())) {
        if let Some(watch) = tx.watch_mut() {
            watch.looked = ended.map(|(at, failed)| UpdateLook { at, failed });
        }
        tell(tx)?;
        return Ok(accepted(true));
    }
    if !there {
        return Ok(rejected(CommandRejection::ComputerUnreachable));
    }
    let Some(number) = next_number(tx)? else {
        return Ok(rejected(CommandRejection::ComputerUnreachable));
    };
    let look = Look {
        number,
        asked: now(tx),
        since: after(&now(tx), &told_since(tx)?)?,
        age: tx.age,
    };
    if let Some(watch) = tx.watch_mut() {
        watch.look = Some(look);
    }
    tell(tx)?;
    Ok(accepted(false))
}

pub(crate) fn start(
    tx: &mut Tx<'_>,
    device: &Authorised,
    limits: &Limits,
    start: &StartUpdate,
) -> Sql<Reply> {
    if open(tx)?.is_some() {
        return Ok(rejected(CommandRejection::UpdateOpen));
    }
    let (state, there) = heard(tx);
    let offer = state.as_ref().map_or(Ok(None), |state| offer(tx, state))?;
    let Some((commit, offer)) = offer.filter(|(_, o)| o.offer_id == start.offer_id) else {
        return Ok(rejected(CommandRejection::OfferGone));
    };
    if offer.needs_computer.is_some() {
        return Ok(rejected(CommandRejection::NeedsComputer));
    }
    if !there {
        return Ok(rejected(CommandRejection::ComputerUnreachable));
    }
    let looks = state.is_some_and(|state| state.phase == UpdatePhase::Looking);
    if looks || tx.watch().is_some_and(|w| w.look.is_some()) || !may_begin(tx, device, limits)? {
        return Ok(rejected(CommandRejection::Busy));
    }
    let Some(number) = next_number(tx)? else {
        return Ok(rejected(CommandRejection::ComputerUnreachable));
    };
    let at = after(&now(tx), &told_since(tx)?)?;
    let by = named(tx, device)?;
    let run = UpdateRun {
        run_id: UpdateRunId(new_id("update")),
        by: Some(by.clone()),
        at: at.clone(),
    };
    leave_notice(tx, &by, &commit, &at)?;
    let begun = Run {
        run,
        commit,
        offer,
        phase: UpdatePhase::Fetching,
        since: at,
        asked: Some(number),
        taken: false,
        began: None,
        waited: 0,
        leave: None,
    };
    begin(tx, &begun)?;
    if let Some(watch) = tx.watch_mut() {
        watch.unread = true;
    }
    tell(tx)?;
    Ok(accepted(false))
}

/// The device as it calls itself now.
fn named(tx: &Tx<'_>, device: &Authorised) -> Sql<UpdateDevice> {
    let name = "SELECT name FROM devices WHERE client_id = ?1";
    let name: String = tx.sql.query_row(name, [&device.client.0], |r| r.get(0))?;
    Ok(UpdateDevice {
        client_id: device.client.clone(),
        device_name: fits(Text::new(name))?,
    })
}

/// A device that begins the same offer again leaves no second notice while the first waits.
fn leave_notice(tx: &Tx<'_>, by: &UpdateDevice, commit: &Commit, at: &Timestamp) -> Sql<()> {
    tx.sql
        .execute(
            "INSERT INTO update_notices (notice_id, client_id, device_name, offer_commit, at, age)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE NOT EXISTS
               (SELECT 1 FROM update_notices WHERE client_id = ?2 AND offer_commit = ?4)",
            params![
                new_id("notice"),
                by.client_id.0,
                by.device_name.as_str(),
                commit.0,
                at.0,
                tx.age
            ],
        )
        .map(drop)
}

/// What a device that left began is in nobody's way: whoever removes one that did it again and again may begin
/// an update at once.
pub(crate) fn forget_starts(tx: &Tx<'_>, client: &str) -> Sql<()> {
    let starts = "DELETE FROM update_starts WHERE client_id = ?1";
    tx.sql.execute(starts, [client]).map(drop)
}

/// Whether the device may begin one more now, and counts it when it may.
fn may_begin(tx: &Tx<'_>, device: &Authorised, limits: &Limits) -> Sql<bool> {
    let since = tx.age.saturating_sub(millis(limits.update_starts_within));
    tx.sql
        .execute("DELETE FROM update_starts WHERE age <= ?1", [since])?;
    let (all, own): (i64, i64) = tx.sql.query_row(
        "SELECT count(*), count(*) FILTER (WHERE client_id = ?1) FROM update_starts",
        [&device.client.0],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if all >= limits.update_starts as i64 || own >= limits.update_starts_per_device as i64 {
        return Ok(false);
    }
    tx.sql.execute(
        "INSERT INTO update_starts VALUES (?1, ?2)",
        params![device.client.0, tx.age],
    )?;
    Ok(true)
}

/// Asks the updater to leave the update. Only it knows whether the change began, so the client hears once it
/// answered.
pub(crate) fn leave(tx: &mut Tx<'_>, device: &Authorised, leave: &LeaveUpdate) -> Sql<Heeded> {
    let run = leave.run_id.clone();
    let now = |reply| Ok(Heeded::Now(Box::new(reply)));
    let Some(open) = open(tx)?.filter(|open| open.run.run_id == run) else {
        let left = kept(tx)?.left.is_some_and(|left| left.run.run_id == run);
        return now(if left {
            accepted(true)
        } else {
            rejected(CommandRejection::NotFound)
        });
    };
    match open.phase {
        UpdatePhase::Leaving => return now(accepted(true)),
        UpdatePhase::Changing => return now(rejected(CommandRejection::UpdateChanging)),
        _ => {}
    }
    let number = match &open.leave {
        Some(leave) if leave.by.is_some() => return Ok(Heeded::WithRun(run)),
        // The service gave it up already, and the order stands there.
        Some(leave) => Some(leave.number),
        // One that the updater did not take is left also while it is away: this order takes the place of that.
        None if heard(tx).1 || !open.taken => next_number(tx)?,
        None => None,
    };
    let Some(number) = number else {
        return now(rejected(CommandRejection::ComputerUnreachable));
    };
    set_leave(tx, number, Some(&named(tx, device)?))?;
    if !open.taken {
        // Nothing began, as far as anybody knows, so nothing can have begun to change.
        set_phase(
            tx,
            &UpdatePhase::Leaving,
            &after(&self::now(tx), &open.since)?,
        )?;
        tell(tx)?;
        return now(accepted(false));
    }
    // Nothing to tell yet, and an order to give.
    tx.watch_mut();
    Ok(Heeded::WithRun(run))
}

/// What a client that asked to leave this run hears now, or `None` while the updater did not answer.
pub(crate) fn left(tx: &Tx<'_>, run: &UpdateRunId) -> Sql<Option<Reply>> {
    if let Some(open) = open(tx)?.filter(|open| open.run.run_id == *run) {
        return Ok(match open.phase {
            UpdatePhase::Leaving => Some(accepted(false)),
            UpdatePhase::Changing => Some(rejected(CommandRejection::UpdateChanging)),
            // The updater did not know what to do with the order.
            _ if open.leave.is_none() => Some(rejected(CommandRejection::ComputerUnreachable)),
            _ => None,
        });
    }
    let kept = kept(tx)?;
    let is = |of: &UpdateRun| of.run_id == *run;
    if kept.left.is_some_and(|left| is(&left.run)) {
        return Ok(Some(accepted(false)));
    }
    let changed = |last: &EndedUpdate| {
        is(&last.run) && matches!(last.result, UpdateResult::Updated | UpdateResult::WentBack)
    };
    Ok(Some(rejected(if kept.last.as_ref().is_some_and(changed) {
        CommandRejection::UpdateChanging
    } else {
        CommandRejection::NotFound
    })))
}

pub(crate) fn dismiss(
    tx: &mut Tx<'_>,
    client: &ClientId,
    seen: &DismissUpdateNotice,
) -> Sql<Reply> {
    let all = notices(tx)?;
    let named = |notice: &&UpdateNotice| notice.notice_id == seen.notice_id;
    if all
        .iter()
        .find(named)
        .is_some_and(|n| n.client_id == *client)
    {
        return Ok(rejected(CommandRejection::Invalid));
    }
    // Any other was dismissed already, or waits where the owner did not see it.
    let is_shown = all
        .iter()
        .find(|notice| notice.client_id != *client)
        .is_some_and(|notice| named(&notice));
    if is_shown {
        tx.sql.execute(
            "DELETE FROM update_notices WHERE notice_id = ?1",
            [&seen.notice_id.0],
        )?;
        tell(tx)?;
    }
    Ok(accepted(!is_shown))
}

// ---------- the notices that nobody dismissed ----------

fn old(age: i64, limits: &Limits) -> i64 {
    age.saturating_sub(millis(limits.update_notice_life))
}

/// Whether [`tick`] has something to do.
pub(crate) fn is_due(sql: &rusqlite::Connection, age: i64, limits: &Limits) -> Sql<bool> {
    let due = "SELECT EXISTS (SELECT 1 FROM update_notices WHERE age <= ?1)";
    sql.query_row(due, [old(age, limits)], |r| r.get(0))
}

pub(crate) fn tick(tx: &mut Tx<'_>, limits: &Limits) -> Sql<()> {
    let gone = tx.sql.execute(
        "DELETE FROM update_notices WHERE age <= ?1",
        [old(tx.age, limits)],
    )?;
    if gone > 0 {
        tell(tx)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_showable;

    #[test]
    fn a_sentence_with_a_path_an_address_or_a_line_of_a_log_is_not_shown() {
        for shown in [
            "O FoldBots agora se atualiza por um botão em Ajustes.",
            "A lista de conversas abre mais rápido.",
            "Cores para macOS e/ou Linux, na versão 2.5.",
            "Bots respondem em 24h: menos espera.",
            "Lembretes às 14:30.",
            "Desde 23/12/2026, tudo por aqui.",
        ] {
            assert!(is_showable(shown), "{shown}");
        }
        for hidden in [
            "",
            " Bots.",
            "Veja /home/ana/foldbots-test.",
            "Veja ~/foldbots-test.",
            "Veja ./v/3.",
            "Veja crates/central/src agora.",
            "Veja target/.",
            r"Veja C:\bots.",
            "Veja https://example.invalid.",
            "Veja WWW.example.",
            "Chame machine.example-tailnet.ts.net agora.",
            "Chame 100.64.0.1:4780 agora.",
            "Escreva a ana@example.invalid.",
            "error: could not compile `central`",
            "error[E0308]: mismatched types",
            "npm ERR! code ELIFECYCLE",
            "Versão 4f0c1e6b5a7d8c9b0a1f.",
            "12:00:01 built",
            "2026-12-28T12:00:01Z built",
            "Bots\nerror",
            "Bots\u{1b}[31m",
            "Bots\u{202e}",
        ] {
            assert!(!is_showable(hidden), "{hidden}");
        }
        assert!(is_showable(&"é".repeat(200)));
        assert!(!is_showable(&"é".repeat(201)));
    }
}
