//! The updater behind two files of one folder: the service writes `asked` and reads `state`.
//! `docs/update-files.md` is the whole interface, and this module is the service's side of it.

use crate::private;
use crate::updater::ORDER_MAX;
use crate::updater::{
    Began, Commit, Ended, Heard, Left, Mark, Offer, Order, OrderAnswer, Running, State, Updater,
    Word,
};
use client_contract::bounds::UPDATE_CHANGES_MAX;
use client_contract::{NeedsComputer, Text, Timestamp, UpdatePhase, UpdateProblem, UpdateResult};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// The most bytes `state` may hold, and `asked`.
const STATE_MAX: u64 = 8192;
const ASKED_MAX: u64 = 256;
/// The updater touches `state` every ten seconds. One older than this is of an updater that is gone.
const GONE_AFTER: Duration = Duration::from_secs(60);

/// The two files in `folder`, which is its owner's alone and is there before the service starts. While it is
/// not, or while anything about the files is not as the page says, there is no updater.
pub struct UpdateFiles {
    folder: PathBuf,
}

impl UpdateFiles {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The way to a file of the folder, with no link in it.
    fn path(&self, name: &str) -> Option<PathBuf> {
        private::within(&self.folder, OsStr::new(name)).ok()
    }

    /// A file, when it is a plain one of the owner's alone, with one name and not too long. One with no name
    /// left was replaced since it was opened, and is as whole as the new one.
    fn file(&self, name: &str, most: u64) -> Option<(File, Metadata)> {
        let file = private::open(&self.path(name)?, OpenOptions::new().read(true)).ok()?;
        let found = file.metadata().ok()?;
        let sound = found.mode() & 0o7777 == 0o600 && found.nlink() <= 1 && found.len() <= most;
        sound.then_some((file, found))
    }

    fn state(&self) -> Option<(File, Metadata)> {
        self.file("state", STATE_MAX)
    }
}

fn is_fresh(found: &Metadata) -> bool {
    // One touched later than now is of a clock that was set back.
    found.modified().is_ok_and(|touched| {
        SystemTime::now()
            .duration_since(touched)
            .unwrap_or_default()
            <= GONE_AFTER
    })
}

impl Updater for UpdateFiles {
    fn hear(&self) -> Heard {
        let Some((file, found)) = self.state() else {
            return Heard::Nobody;
        };
        let mut bytes = Vec::new();
        if file.take(STATE_MAX + 1).read_to_end(&mut bytes).is_err() {
            return Heard::Garbled;
        }
        if bytes.len() as u64 > STATE_MAX {
            return Heard::Nobody;
        }
        let is_there = is_fresh(&found);
        match read(&bytes) {
            Ok(state) if is_there => Heard::Here(Box::new(state)),
            Ok(state) => Heard::Gone(Box::new(state)),
            Err(Bad::Garbled) if is_there => Heard::Garbled,
            Err(_) => Heard::Nobody,
        }
    }

    fn mark(&self) -> Option<Mark> {
        let (_, found) = self.state().filter(|(_, found)| is_fresh(found))?;
        // A new state is a new file. A touch makes none, and a number can come again.
        let born = found.created().ok();
        Some(Mark(format!("{} {} {born:?}", found.ino(), found.len())))
    }

    fn asked(&self) -> Option<u64> {
        let (file, _) = self.file("asked", ASKED_MAX)?;
        let mut text = String::new();
        file.take(ASKED_MAX).read_to_string(&mut text).ok()?;
        let mut lines = text.strip_prefix("format=1\n")?.split('\n');
        order_number(lines.next()?.strip_prefix("number=")?)
    }

    fn order(&self, order: &Order) -> io::Result<()> {
        let gone = || io::Error::other("the folder of the updater's files is not as it must be");
        let new = self.path("asked.new").ok_or_else(gone)?;
        // What a stop left behind.
        match std::fs::remove_file(&new) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&new)?;
        file.set_permissions(PermissionsExt::from_mode(0o600))?;
        file.write_all(written(order).as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&new, new.with_file_name("asked"))?;
        File::open(new.parent().ok_or_else(gone)?)?.sync_all()
    }
}

fn written(Order { number, word }: &Order) -> String {
    let (word, offer) = match word {
        Word::Look => ("look", None),
        Word::Start(offer) => ("start", Some(offer)),
        Word::Leave(offer) => ("leave", Some(offer)),
    };
    let offer = offer.map_or_else(String::new, |Commit(offer)| format!("offer={offer}\n"));
    format!("format=1\nnumber={number}\nword={word}\n{offer}")
}

/// Why a `state` says nothing.
#[derive(Debug, PartialEq, Eq)]
enum Bad {
    /// It is of another format.
    Other,
    /// It is not whole, or not of the shape it must have.
    Garbled,
}

fn read(bytes: &[u8]) -> Result<State, Bad> {
    let whole = std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.strip_suffix('\n'));
    let mut lines = whole.ok_or(Bad::Garbled)?.split('\n');
    match lines.next().and_then(|first| first.strip_prefix("format=")) {
        Some("1") => {}
        Some(_) => return Err(Bad::Other),
        None => return Err(Bad::Garbled),
    }
    let mut said = Lines(HashMap::new());
    for line in lines {
        let (key, value) = line.split_once('=').ok_or(Bad::Garbled)?;
        let twice = said.0.insert(key, value).is_some();
        if twice || value.is_empty() || value.contains(char::is_control) {
            return Err(Bad::Garbled);
        }
    }
    state(&said).ok_or(Bad::Garbled)
}

/// The lines of a `state` under its first one. Each getter fails on a value of another shape, and each
/// `may` says whether the line is there.
struct Lines<'a>(HashMap<&'a str, &'a str>);

impl Lines<'_> {
    fn may<T>(&self, key: &str, read: impl Fn(&str) -> Option<T>) -> Option<Option<T>> {
        match self.0.get(key) {
            None => Some(None),
            Some(value) => read(value).map(Some),
        }
    }

    fn must<T>(&self, key: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        self.may(key, read)?
    }

    /// How an update began, by its two lines, or `None` when they are not there.
    fn began(&self, at: &str, order: &str) -> Option<Option<Began>> {
        let (at, order) = (self.may(at, time)?, self.may(order, order_number)?);
        match at {
            Some(at) => Some(Some(Began { at, order })),
            None => order.is_none().then_some(None),
        }
    }
}

/// `None` when a line is missing that must be there, or holds a value of another shape.
fn state(said: &Lines<'_>) -> Option<State> {
    let phase: UpdatePhase = said.must("phase", phase)?;
    let offer = match said.may("offer", commit)? {
        None => None,
        Some(commit) => Some(Offer {
            commit,
            made: said.must("offer_made", time)?,
            changes: (1..=UPDATE_CHANGES_MAX)
                .filter_map(|n| said.0.get(&*format!("change{n}")))
                .map(|&change| change.to_owned())
                .collect(),
            more: said.must("more_changes", |v| number(v, 999))? as u32,
            needs_computer: said.may("needs_computer", needs_computer)?,
            failures: said.may("failures", |v| number(v, 999))?.unwrap_or(0) as u32,
        }),
    };
    let run = said.began("run_at", "run_order")?;
    let is_at_rest = matches!(phase, UpdatePhase::Idle | UpdatePhase::Looking);
    if run.is_some() && (is_at_rest || offer.is_none()) {
        return None;
    }
    let ended = match said.may("last_offer", commit)? {
        // An end that names no update is of a file that is not whole, and it does not say that nothing ended.
        None if said.0.keys().any(|key| key.starts_with("last_")) => {
            return None;
        }
        None => None,
        Some(offer) => {
            let result = said.must("last_result", result)?;
            let failed = result == UpdateResult::Failed;
            Some(Ended {
                offer,
                problem: if failed {
                    Some(said.must("last_problem", problem)?)
                } else {
                    None
                },
                result,
                at: said.must("last_at", time)?,
                run: said.began("last_run_at", "last_run_order")??,
            })
        }
    };
    let left = match said.may("left_at", time)? {
        None if said.0.keys().any(|key| key.starts_with("left_")) => return None,
        None => None,
        Some(at) => Some(Left {
            run: said.began("left_run_at", "left_run_order")??,
            at,
            order: said.may("left_order", order_number)?,
        }),
    };
    Some(State {
        phase,
        since: said.must("since", time)?,
        run,
        order: said.must("order", |v| number(v, ORDER_MAX))?,
        answer: said.may("answer", answer)?,
        running: Running {
            number: said.must("running", |v| number(v, 999))? as u16,
            commit: said.may("running_commit", commit)?,
            made: said.may("running_made", time)?,
        },
        looked: match said.may("looked", time)? {
            None => None,
            Some(at) => {
                let yes = |v: &str| (v == "yes").then_some(());
                Some((at, said.may("look_failed", yes)?.is_some()))
            }
        },
        offer,
        ended,
        left,
    })
}

// ---------- the fixed words ----------
//
// Every word of the file goes through one of these tables, and only the contract's own come out. One that is
// not in its table is a word of a later updater, and no client hears it.

fn is_word(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What stands for a word that no table has, in the contract's open sets. No other text is a word at all.
fn unknown<const N: usize>(value: &str) -> Option<Text<N>> {
    is_word(value).then(|| Text::new("unknown").ok())?
}

fn phase(value: &str) -> Option<UpdatePhase> {
    Some(match value {
        "idle" => UpdatePhase::Idle,
        "looking" => UpdatePhase::Looking,
        "fetching" => UpdatePhase::Fetching,
        "building" => UpdatePhase::Building,
        "leaving" => UpdatePhase::Leaving,
        "changing" => UpdatePhase::Changing,
        other => UpdatePhase::Unknown(unknown(other)?),
    })
}

fn result(value: &str) -> Option<UpdateResult> {
    Some(match value {
        "updated" => UpdateResult::Updated,
        "failed" => UpdateResult::Failed,
        "wentBack" => UpdateResult::WentBack,
        other => UpdateResult::Unknown(unknown(other)?),
    })
}

fn problem(value: &str) -> Option<UpdateProblem> {
    Some(match value {
        "noRoom" => UpdateProblem::NoRoom,
        "networkLost" => UpdateProblem::NetworkLost,
        "cannotBuild" => UpdateProblem::CannotBuild,
        "interrupted" => UpdateProblem::Interrupted,
        "historyChanged" => UpdateProblem::HistoryChanged,
        "needsComputer" => UpdateProblem::NeedsComputer,
        other => UpdateProblem::Unknown(unknown(other)?),
    })
}

/// The file had words of its own for these once, and an updater of then may write it.
fn needs_computer(value: &str) -> Option<NeedsComputer> {
    Some(match value {
        "failedThreeTimes" | "failures" => NeedsComputer::FailedThreeTimes,
        "needsAnswer" | "question" => NeedsComputer::NeedsAnswer,
        "historyChanged" | "history" => NeedsComputer::HistoryChanged,
        other => NeedsComputer::Unknown(unknown(other)?),
    })
}

fn answer(value: &str) -> Option<OrderAnswer> {
    Some(match value {
        "taken" => OrderAnswer::Taken,
        "offerGone" => OrderAnswer::OfferGone,
        "needsComputer" => OrderAnswer::NeedsComputer,
        "updateOpen" => OrderAnswer::UpdateOpen,
        "tooLate" => OrderAnswer::TooLate,
        "tooSoon" => OrderAnswer::TooSoon,
        other => return is_word(other).then_some(OrderAnswer::Busy),
    })
}

fn commit(value: &str) -> Option<Commit> {
    let is_one = (40..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    is_one.then(|| Commit(value.to_owned()))
}

/// A number up to `most`, with no zero in front.
fn number(value: &str, most: u64) -> Option<u64> {
    let plain = value.bytes().all(|b| b.is_ascii_digit());
    let zero = value.len() > 1 && value.starts_with('0');
    let number = value.parse().ok().filter(|n| *n <= most);
    number.filter(|_| plain && !zero)
}

/// The number of an order that was given.
fn order_number(value: &str) -> Option<u64> {
    number(value, ORDER_MAX).filter(|n| *n > 0)
}

fn time(value: &str) -> Option<Timestamp> {
    // The parser takes a space for the `T`, and parts of a second.
    let whole = value.len() == "2026-12-23T14:20:00Z".len()
        && value.as_bytes()[10] == b'T'
        && value.ends_with('Z');
    let is_one = whole && OffsetDateTime::parse(value, &Rfc3339).is_ok();
    is_one.then(|| Timestamp(value.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    const ONE: &str = "9d3b0c2a1f4e5d6c7b8a99887766554433221100";
    const TWO: &str = "4f0c1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253";

    /// The page's own example.
    const BUILDING: &str = "format=1
phase=building
since=2026-12-28T17:20:31Z
order=17
answer=taken
running=3
running_commit=9d3b0c2a1f4e5d6c7b8a99887766554433221100
running_made=2026-12-23T19:40:02Z
run_at=2026-12-28T17:20:04Z
run_order=17
looked=2026-12-28T17:19:55Z
offer=4f0c1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253
offer_made=2026-12-28T11:02:44Z
change1=O FoldBots agora se atualiza por um botão em Ajustes.
change2=A lista de conversas abre mais rápido.
more_changes=0
";

    struct Lab(tempfile::TempDir);

    impl Lab {
        fn new() -> Self {
            let alone = std::fs::Permissions::from_mode(0o700);
            let folder = tempfile::Builder::new().permissions(alone).tempdir();
            Self(folder.expect("a folder"))
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }
        fn files(&self) -> UpdateFiles {
            UpdateFiles::new(self.0.path().to_owned())
        }
        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            let path = self.path(name);
            std::fs::write(&path, text).expect("written");
            chmod(&path, 0o600);
        }
    }

    fn chmod(path: &Path, mode: u32) {
        std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).expect("chmod");
    }

    fn at(time: &str) -> Timestamp {
        Timestamp(time.into())
    }

    #[test]
    fn the_state_of_the_page_is_read_whole() {
        let lab = Lab::new();
        lab.write("state", BUILDING);
        let building = State {
            phase: UpdatePhase::Building,
            since: at("2026-12-28T17:20:31Z"),
            run: Some(Began {
                at: at("2026-12-28T17:20:04Z"),
                order: Some(17),
            }),
            order: 17,
            answer: Some(OrderAnswer::Taken),
            running: Running {
                number: 3,
                commit: Some(Commit(ONE.into())),
                made: Some(at("2026-12-23T19:40:02Z")),
            },
            looked: Some((at("2026-12-28T17:19:55Z"), false)),
            offer: Some(Offer {
                commit: Commit(TWO.into()),
                made: at("2026-12-28T11:02:44Z"),
                changes: vec![
                    "O FoldBots agora se atualiza por um botão em Ajustes.".into(),
                    "A lista de conversas abre mais rápido.".into(),
                ],
                more: 0,
                needs_computer: None,
                failures: 0,
            }),
            ended: None,
            left: None,
        };
        assert_eq!(lab.files().hear(), Heard::Here(Box::new(building)));
    }

    #[test]
    fn the_lines_come_in_any_order_and_an_unknown_one_is_ignored() {
        let mut lines: Vec<&str> = BUILDING.lines().skip(1).collect();
        lines.reverse();
        lines.push("tomorrow=/home/ana/x");
        let turned = format!("format=1\n{}\n", lines.join("\n"));
        assert_eq!(read(turned.as_bytes()), read(BUILDING.as_bytes()));
    }

    fn said(from: &str, to: &str) -> Result<State, Bad> {
        assert!(BUILDING.contains(from), "{from}");
        read(BUILDING.replacen(from, to, 1).as_bytes())
    }

    /// The same without the update that is under way, and with these lines.
    fn at_rest(phase: &str, more: &str) -> Result<State, Bad> {
        let run = "run_at=2026-12-28T17:20:04Z\nrun_order=17\n";
        let phase = format!("phase={phase}");
        let rest = BUILDING.replace(run, "").replace("phase=building", &phase);
        read((rest + more).as_bytes())
    }

    #[test]
    fn only_words_of_the_contract_come_out_of_the_file() {
        fn word(value: &impl serde::Serialize) -> String {
            let value = serde_json::to_value(value).expect("json");
            value.as_str().expect("a word").to_owned()
        }
        let phase = |word: &str| at_rest(word, "").map(|s| s.phase);
        let result = |word: &str| {
            let end = format!(
                "last_offer={TWO}\nlast_result={word}\nlast_at=2026-12-28T17:30:00Z\nlast_run_at=2026-12-28T17:20:00Z\n"
            );
            let end = if word == "failed" {
                end + "last_problem=noRoom\n"
            } else {
                end
            };
            at_rest("idle", &end).map(|s| s.ended.expect("an end"))
        };
        let problem = |word: &str| {
            let end = format!(
                "last_offer={TWO}\nlast_result=failed\nlast_problem={word}\nlast_at=2026-12-28T17:30:00Z\nlast_run_at=2026-12-28T17:20:00Z\n"
            );
            at_rest("idle", &end).map(|s| s.ended.expect("an end").problem.expect("one"))
        };
        let needs = |word: &str| {
            let with = format!("more_changes=0\nneeds_computer={word}\nfailures=3");
            let offer = said("more_changes=0", &with).map(|s| s.offer.expect("an offer"));
            offer.map(|offer| (offer.needs_computer.expect("a reason"), offer.failures))
        };
        for known in [
            "idle", "looking", "fetching", "building", "leaving", "changing",
        ] {
            assert_eq!(word(&phase(known).expect("read")), known);
        }
        for known in ["updated", "failed", "wentBack"] {
            let ended = result(known).expect("read");
            assert_eq!(word(&ended.result), known);
            assert_eq!(ended.problem.is_some(), known == "failed");
        }
        for known in [
            "noRoom",
            "networkLost",
            "cannotBuild",
            "interrupted",
            "historyChanged",
            "needsComputer",
        ] {
            assert_eq!(word(&problem(known).expect("read")), known);
        }
        for (old, known) in [
            ("failures", "failedThreeTimes"),
            ("question", "needsAnswer"),
            ("history", "historyChanged"),
        ] {
            for written in [old, known] {
                let (reason, failures) = needs(written).expect("read");
                assert_eq!((word(&reason).as_str(), failures), (known, 3));
            }
        }
        // A made-up word says that there is one more, and not which.
        assert_eq!(word(&phase("verifying").expect("read")), "unknown");
        assert_eq!(word(&result("melted").expect("read").result), "unknown");
        assert_eq!(word(&problem("moonPhase").expect("read")), "unknown");
        assert_eq!(word(&needs("aFriend").expect("read").0), "unknown");
        let answer = said("answer=taken", "answer=perhaps").expect("read").answer;
        assert_eq!(answer, Some(OrderAnswer::Busy));
        // And what is no word at all makes a file that is not whole.
        for none in ["/home/ana", "machine.example-tailnet.ts.net", "error: x"] {
            assert_eq!(phase(none), Err(Bad::Garbled));
            assert_eq!(result(none), Err(Bad::Garbled));
            assert_eq!(problem(none), Err(Bad::Garbled));
            assert_eq!(needs(none), Err(Bad::Garbled));
        }
    }

    #[test]
    fn an_end_that_is_not_whole_is_garbled_and_not_an_end_of_nothing() {
        let end =
            "last_result=updated\nlast_at=2026-12-28T17:30:00Z\nlast_run_at=2026-12-28T17:20:00Z";
        let with = |end: &str| at_rest("idle", &format!("{end}\n"));
        assert_eq!(with(end), Err(Bad::Garbled));
        assert_eq!(with("last_at=2026-12-28T17:30:00Z"), Err(Bad::Garbled));
        assert_eq!(with(&format!("last_offer={TWO}")), Err(Bad::Garbled));
        let failed = format!("last_offer={TWO}\n{}", end.replace("updated", "failed"));
        assert_eq!(with(&failed), Err(Bad::Garbled), "failed for no reason");
        assert!(with(&format!("last_offer={TWO}\n{end}")).is_ok());
    }

    /// An update is under way while the file says when it began, and at no other time.
    #[test]
    fn a_change_without_a_run_is_no_update_and_needs_no_offer() {
        let run = "run_at=2026-12-28T17:20:04Z\nrun_order=17\n";
        let at = BUILDING.find("offer=").expect("there");
        let repair = BUILDING[..at]
            .replace(run, "")
            .replace("building", "changing");
        let state = read(repair.as_bytes()).expect("read");
        assert_eq!((state.phase, state.run), (UpdatePhase::Changing, None));
        assert_eq!(
            said("run_order=17\n", "").map(|s| s.run.expect("one").order),
            Ok(None)
        );
        for (from, to) in [
            ("run_order=17", "run_order=0"),
            ("run_order=17", "run_order=1000000000000000000"),
            ("run_at=2026-12-28T17:20:04Z\n", ""),
            ("phase=building", "phase=idle"),
            ("phase=building", "phase=looking"),
        ] {
            assert_eq!(said(from, to), Err(Bad::Garbled), "{from} {to}");
        }
        let bare = &BUILDING[..at];
        assert_eq!(
            read(bare.as_bytes()),
            Err(Bad::Garbled),
            "it brings nothing"
        );
    }

    #[test]
    fn who_began_and_who_left_an_update_is_read_whole_or_not_at_all() {
        let lines = "left_at=2026-12-28T17:40:00Z\nleft_run_at=2026-12-28T17:30:00Z\nleft_run_order=18\nleft_order=19\n";
        let with = |lines: &str| said("more_changes=0\n", &format!("more_changes=0\n{lines}"));
        let left = with(lines).expect("read").left.expect("one");
        assert_eq!((left.run.order, left.order), (Some(18), Some(19)));
        assert_eq!(
            (left.run.at, left.at),
            (at("2026-12-28T17:30:00Z"), at("2026-12-28T17:40:00Z"))
        );
        let typed = lines.replace("left_run_order=18\nleft_order=19\n", "");
        let left = with(&typed).expect("read").left.expect("one");
        assert_eq!((left.run.order, left.order), (None, None));
        for gone in [
            "left_at=2026-12-28T17:40:00Z\n",
            "left_run_at=2026-12-28T17:30:00Z\n",
        ] {
            assert_eq!(with(&lines.replace(gone, "")), Err(Bad::Garbled), "{gone}");
        }
        assert_eq!(with(&lines.replace("=19", "=0")), Err(Bad::Garbled));
    }

    #[test]
    fn a_state_that_is_half_or_of_another_shape_is_garbled() {
        for cut in 0..BUILDING.len() {
            // A cut after a whole line that nothing needs leaves a whole state.
            let part = &BUILDING.as_bytes()[..cut];
            if cut < BUILDING.find("offer=").expect("there") && read(part).is_ok() {
                assert_eq!(part.last(), Some(&b'\n'));
                continue;
            }
            assert_eq!(read(part), Err(Bad::Garbled), "{cut}");
        }
        for (from, to) in [
            ("since=2026-12-28T17:20:31Z\n", ""),
            ("order=17\n", ""),
            ("running=3\n", ""),
            ("phase=building\n", ""),
            ("offer_made=2026-12-28T11:02:44Z\n", ""),
            ("more_changes=0\n", ""),
            ("order=17", "order=17\norder=18"),
            ("order=17", "order=017"),
            ("order=17", "order=+17"),
            ("order=17", "order=1000000000000000000"),
            ("order=17", "order="),
            ("order=17", "order = 17"),
            ("order=17", "order=17\r"),
            ("order=17", "order=17\n"),
            ("order=17", "order=17\nerror: could not compile"),
            ("running=3", "running=1000"),
            ("building", "/home/ana/foldbots-test"),
            ("building", "https://example.invalid"),
            ("building", "machine.example-tailnet.ts.net"),
            ("building", "error: could not compile"),
            ("taken", "/home/ana"),
            (ONE, "main"),
            (TWO, "4F0C1e6b5a7d8c9b0a1f2e3d4c5b6a7980716253"),
            ("2026-12-28T17:20:31Z", "2026-12-28T17:20:31.5Z"),
            ("2026-12-28T17:20:31Z", "2026-13-28T17:20:31Z"),
            ("2026-12-28T17:20:31Z", "2026-12-28 17:20:31Z"),
            ("2026-12-28T17:20:31Z", "2026-12-28T17:20:31+01"),
        ] {
            assert_eq!(said(from, to), Err(Bad::Garbled), "{to}");
        }
        assert_eq!(read(b"format=1\nphase=\xff\n"), Err(Bad::Garbled));
        assert_eq!(said("format=1", "format=2"), Err(Bad::Other));
    }

    #[test]
    fn a_state_that_is_no_plain_file_of_the_owners_alone_is_nobodys() {
        let lab = Lab::new();
        let files = lab.files();
        let nobody = |why: &str| {
            assert_eq!(files.hear(), Heard::Nobody, "{why}");
            assert_eq!(files.mark(), None, "{why}");
        };
        nobody("missing");
        lab.write("other", BUILDING);
        symlink(lab.path("other"), lab.path("state")).expect("link");
        nobody("a link");
        std::fs::remove_file(lab.path("state")).expect("removed");
        std::fs::hard_link(lab.path("other"), lab.path("state")).expect("link");
        nobody("a second name");
        std::fs::remove_file(lab.path("state")).expect("removed");
        std::fs::create_dir(lab.path("state")).expect("made");
        nobody("a folder");
        std::fs::remove_dir(lab.path("state")).expect("removed");
        lab.write("state", BUILDING);
        for mode in [0o640, 0o604, 0o400, 0o700] {
            chmod(&lab.path("state"), mode);
            nobody(&format!("mode {mode:o}"));
        }
        lab.write("state", format!("{BUILDING}x={}\n", "x".repeat(8192)));
        nobody("too long");
        lab.write("state", BUILDING.replace("format=1", "format=2"));
        assert_eq!(files.hear(), Heard::Nobody, "another format");
        lab.write("state", BUILDING);
        chmod(lab.0.path(), 0o755);
        nobody("a folder open to others");
        chmod(lab.0.path(), 0o700);
        assert!(matches!(files.hear(), Heard::Here(_)));
    }

    /// The updater puts a new file in the place of the one that is being read, at any moment.
    #[test]
    fn a_state_that_is_replaced_while_it_is_read_is_there_all_the_time() {
        let lab = Lab::new();
        let files = lab.files();
        lab.write("state", BUILDING);
        let over = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    lab.write("state.new", BUILDING);
                    std::fs::rename(lab.path("state.new"), lab.path("state")).expect("renamed");
                }
            });
            let whole = |n| {
                let heard = files.hear();
                (matches!(heard, Heard::Here(_)) && files.mark().is_some())
                    .then_some(())
                    .ok_or(format!("{n}: {heard:?}"))
            };
            let read: Result<(), String> = (0..20_000).try_for_each(whole);
            over.store(true, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(read, Ok(()));
        });
    }

    #[test]
    fn a_state_that_nobody_touched_for_a_minute_is_of_one_that_is_gone() {
        let lab = Lab::new();
        let files = lab.files();
        let touched = |ago: u64| {
            let when = SystemTime::now() - Duration::from_secs(ago);
            let state = OpenOptions::new().write(true).open(lab.path("state"));
            state.and_then(|f| f.set_modified(when)).expect("touched");
        };
        lab.write("state", BUILDING);
        touched(50);
        assert!(matches!(files.hear(), Heard::Here(_)));
        let mark = files.mark();
        assert!(mark.is_some());
        touched(5);
        assert_eq!(files.mark(), mark, "a touch is nothing new");
        lab.write("state.new", BUILDING);
        std::fs::rename(lab.path("state.new"), lab.path("state")).expect("renamed");
        assert_ne!(files.mark(), mark, "a new file is");
        touched(70);
        assert!(matches!(files.hear(), Heard::Gone(_)));
        assert_eq!(files.mark(), None);
        lab.write("state", "format=1\nph");
        touched(70);
        assert_eq!(files.hear(), Heard::Nobody);
    }

    #[test]
    fn an_order_is_a_new_file_as_the_page_has_it() {
        let lab = Lab::new();
        let files = lab.files();
        let order = |number, word| files.order(&Order { number, word }).expect("written");
        let asked = || std::fs::read_to_string(lab.path("asked")).expect("read");
        assert_eq!(files.asked(), None);
        order(16, Word::Look);
        assert_eq!(files.asked(), Some(16));
        assert_eq!(asked(), "format=1\nnumber=16\nword=look\n");
        let old = File::open(lab.path("asked")).expect("open");
        // A stop left one half written, and closed to its owner.
        lab.write("asked.new", "format=1\nnum");
        chmod(&lab.path("asked.new"), 0o000);
        order(17, Word::Start(Commit(TWO.into())));
        let start = format!("format=1\nnumber=17\nword=start\noffer={TWO}\n");
        assert_eq!(asked(), start);
        order(18, Word::Leave(Commit("a".repeat(64))));
        assert!(asked().len() <= 256);
        assert_eq!(files.asked(), Some(18));
        // One that the updater does not take for an order has no number.
        for (from, to) in [("number=18", "number=018"), ("format=1", "format=2")] {
            let good = asked();
            lab.write("asked", good.replace(from, to));
            assert_eq!(files.asked(), None, "{to}");
            lab.write("asked", good);
        }
        let found = std::fs::symlink_metadata(lab.path("asked")).expect("stat");
        assert!(found.is_file());
        assert_eq!((found.mode() & 0o7777, found.nlink()), (0o600, 1));
        // Whoever had the old one open still reads all of it: it was never written over.
        assert_ne!(old.metadata().expect("stat").ino(), found.ino());
        assert_eq!(old.metadata().expect("stat").len(), 29);
        assert!(!lab.path("asked.new").exists());
    }

    #[test]
    fn an_order_is_not_written_through_a_link_or_in_a_folder_open_to_others() {
        let lab = Lab::new();
        let files = lab.files();
        let look = Order {
            number: 1,
            word: Word::Look,
        };
        lab.write("victim", "mine");
        symlink(lab.path("victim"), lab.path("asked.new")).expect("link");
        symlink(lab.path("victim"), lab.path("asked")).expect("link");
        files.order(&look).expect("written");
        assert_eq!(std::fs::read(lab.path("victim")).expect("read"), b"mine");
        assert!(!lab.path("asked").is_symlink());
        chmod(lab.0.path(), 0o755);
        let refused = files.order(&look).expect_err("open to others").to_string();
        assert!(!refused.contains('/'), "{refused}");
    }
}
