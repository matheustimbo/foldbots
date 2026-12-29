//! Tells the owner what one bot writes and does, through the central service's reports.
//!
//! T3 Code sends a message whole each time it grows, and the owner gets only what is new of it. At
//! each start the service says what it holds, so nothing is told twice and nothing is left out:
//! see [`Written`].
//!
//! A picture that the bot shows goes apart from the words around it, with what [`Source`] says of it: see
//! [`crate::shown`]. So the owner never reads where a file is. While the text grows, what may be the start of such a
//! mark waits for the rest of it.

use std::collections::HashSet;
use std::time::Duration;

use central::Reports;
use central::engine::{Key, RawText, Refused, Report, Written};
use client_contract::{BotActivity, FailureReason};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::ids;
use super::link::Place;
use super::story::{Fate, Story};
use crate::ids::{MessageId, RunId, ThreadId};
use crate::model::Message;
use crate::shown::{self, Piece};

/// The most bytes in one piece, well within what the service takes.
const PIECE: usize = 64 << 10;

/// How long a message may stand still before the service is told that it still grows. The service
/// fails one that is silent for ten minutes, and a tool can take longer than that.
const STILL_THERE: Duration = Duration::from_secs(60);

/// How many times one message is looked up anew before the rest waits for the next look.
const ROUNDS: u32 = 8;

/// Where a picture of the bot's is, for the time that the central service asks for it. That one does not read this.
#[derive(Serialize, Deserialize)]
pub(super) struct Source {
    pub thread: ThreadId,
    pub message: MessageId,
    /// As the bot wrote it. `None` when it is no path.
    pub path: Option<String>,
}

/// A message of the bot that the owner does not have whole.
#[derive(Debug)]
struct Text {
    id: MessageId,
    run: Option<RunId>,
    text: String,
    streaming: bool,
    /// How many times the text changed where the owner had read it.
    version: u32,
    stage: Stage,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// The service was not asked yet what it holds.
    Unasked,
    /// It goes on under the `n`th key of its chain.
    Open {
        n: u32,
        /// What of the text the owner has, in code points: all of it, and under this key.
        told: usize,
        here: u64,
        /// When the service last heard of it.
        at: Instant,
    },
    /// It changed where the owner had read it, under the `n`th key.
    Changed { n: u32 },
}

/// What became of telling one message.
enum Step {
    /// Everything there is of it was told.
    Told,
    /// Nothing more is to be told of it.
    Over,
    /// The service takes nothing now. The messages after it wait too, to keep their order.
    Later,
}

pub(super) struct Teller<'a> {
    reports: &'a Reports,
    place: &'a Place,
    /// In the order of the thread.
    texts: Vec<Text>,
    over: HashSet<MessageId>,
    activity: Option<BotActivity>,
    /// The turn of a text that found the space full.
    full: Option<RunId>,
}

impl Text {
    /// The text as the owner reads it, as far as that is known. T3 Code can cut a text and say so before its turn is
    /// over, so one that does not stream is taken as whole. If it grows all the same, what was told of its end may
    /// change: see [`Teller::keep`].
    fn pieces(&self, fate: Fate) -> Vec<Piece> {
        shown::read(&self.text, !self.streaming || fate != Fate::Growing)
    }

    fn shown(&self) -> String {
        let pieces = self.pieces(Fate::Growing);
        pieces.iter().map(Piece::words).collect()
    }
}

impl<'a> Teller<'a> {
    pub fn new(reports: &'a Reports, place: &'a Place) -> Self {
        Self {
            reports,
            place,
            texts: Vec::new(),
            over: HashSet::new(),
            activity: None,
            full: None,
        }
    }

    /// Keeps a message as T3 Code has it now, to tell.
    pub fn keep(&mut self, message: Message) {
        if self.over.contains(&message.id) {
            return;
        }
        let Some(held) = self.texts.iter_mut().find(|text| text.id == message.id) else {
            self.texts.push(Text {
                id: message.id,
                run: message.run_id,
                text: message.text,
                streaming: message.streaming,
                version: 0,
                stage: Stage::Unasked,
            });
            return;
        };
        let was = held.shown();
        held.run = message.run_id;
        held.text = message.text;
        held.streaming = message.streaming;
        if let Stage::Open { n, told, .. } = held.stage
            && !was.chars().take(told).eq(held.shown().chars().take(told))
        {
            held.stage = Stage::Changed { n };
        }
    }

    pub async fn activity(&mut self, activity: BotActivity) {
        if self.activity.as_ref() == Some(&activity) {
            return;
        }
        let Place { bot, channel, .. } = self.place;
        let doing = &self.place.doing;
        if doing.is(self.reports, bot, channel, activity.clone()).await {
            self.activity = Some(activity);
        }
    }

    /// Tells what is new of every message, in their order.
    pub async fn tell(&mut self, story: &Story) {
        let mut at = 0;
        while at < self.texts.len() {
            match self.tell_one(at, story).await {
                Step::Told => at += 1,
                Step::Over => {
                    let text = self.texts.remove(at);
                    self.over.insert(text.id);
                }
                Step::Later => return,
            }
        }
    }

    /// Whether something the bot said in this turn is still to be told.
    pub fn owes(&self, run: &RunId) -> bool {
        self.texts.iter().any(|text| text.run.as_ref() == Some(run))
    }

    /// The turn of a text that found the space full, once for each.
    pub fn found_full(&mut self) -> Option<RunId> {
        self.full.take()
    }

    /// Whether the owner has some of this message, from this start of the program or one before.
    pub async fn told(&self, message: &MessageId) -> bool {
        let Some(key) = ids::link(&ids::text(message, 0), 1) else {
            return false;
        };
        let held = self.reports.message(&self.place.bot, &key).await;
        held.is_ok_and(|held| held != Written::NotHeld)
    }

    async fn tell_one(&mut self, at: usize, story: &Story) -> Step {
        for _ in 0..ROUNDS {
            let text = &self.texts[at];
            let fate = story.fate(&text.id, text.run.as_ref(), text.streaming);
            let step = match text.stage {
                Stage::Unasked => self.ask(at, fate).await,
                Stage::Open { .. } => self.write(at, fate).await,
                Stage::Changed { .. } => self.begin_again(at).await,
            };
            match step {
                Ok(Some(step)) => return step,
                Ok(None) => {}
                // It ended, or the service holds less than was thought: ask again.
                Err(Refused::Ended | Refused::Gap { .. }) => {
                    self.texts[at].stage = Stage::Unasked;
                }
                Err(Refused::Unavailable | Refused::TooMany) => return Step::Later,
                Err(Refused::Full) => {
                    self.place.say(
                        "the space is full: the message it was writing is lost, and it is stopped",
                    );
                    self.full = self.texts[at].run.clone();
                    return Step::Over;
                }
                Err(refused) => {
                    let line = format!("a message of it cannot be shown: {refused}");
                    self.place.say(&line);
                    return Step::Over;
                }
            }
        }
        Step::Later
    }

    fn key(&self, at: usize) -> Option<Key> {
        let text = &self.texts[at];
        let n = match text.stage {
            Stage::Unasked => 1,
            Stage::Open { n, .. } | Stage::Changed { n } => n,
        };
        ids::link(&ids::text(&text.id, text.version), n)
    }

    /// Ends as failed what the owner read of a text that then changed. All of it goes again.
    async fn begin_again(&mut self, at: usize) -> Result<Option<Step>, Refused> {
        if let Some(message) = self.key(at) {
            let failed = Report::Failed { message };
            match self.reports.report(&self.place.bot, failed).await {
                // It ended, or nothing went under that key yet.
                Ok(()) | Err(Refused::Ended | Refused::Unknown) => {}
                Err(refused) => return Err(refused),
            }
        }
        let text = &mut self.texts[at];
        text.version += 1;
        text.stage = Stage::Unasked;
        Ok(None)
    }

    /// Asks along the chain of keys where the text goes on.
    async fn ask(&mut self, at: usize, fate: Fate) -> Result<Option<Step>, Refused> {
        let bot = &self.place.bot;
        let text = &mut self.texts[at];
        let pieces = text.pieces(fate);
        let long: usize = pieces.iter().map(|p| p.words().chars().count()).sum();
        let mut version = text.version;
        // Whether the version before ended as failed by a report of this program.
        let mut failed = false;
        loop {
            let name = ids::text(&text.id, version);
            let mut told = 0;
            let mut n = 1;
            loop {
                let Some(key) = ids::link(&name, n) else {
                    return Ok(Some(Step::Over));
                };
                let (have, held) = match self.reports.message(bot, &key).await? {
                    // It was failed because its turn was cut, so there is no more of it.
                    Written::NotHeld if n == 1 && failed && fate == Fate::Cut => {
                        return Ok(Some(Step::Over));
                    }
                    Written::NotHeld => (0, false),
                    Written::Writing { have } => (have, true),
                    Written::Failed {
                        reason: Some(FailureReason::ServiceRestarted | FailureReason::Silent),
                        whole,
                    } => {
                        told += points(whole);
                        n += 1;
                        continue;
                    }
                    Written::Failed {
                        reason: Some(FailureReason::Stopped),
                        ..
                    } => {
                        failed = true;
                        break;
                    }
                    Written::Finished | Written::Failed { .. } => return Ok(Some(Step::Over)),
                };
                if told + points(have) <= long {
                    text.version = version;
                    text.stage = Stage::Open {
                        n,
                        told: told + points(have),
                        here: have,
                        at: Instant::now(),
                    };
                    return Ok(None);
                }
                // The owner has more than there is, so the text changed.
                if held {
                    let report = Report::Failed { message: key };
                    self.reports.report(bot, report).await?;
                }
                failed = false;
                break;
            }
            version += 1;
        }
    }

    /// Sends what the owner does not have of the text, and its end when it has one.
    async fn write(&mut self, at: usize, fate: Fate) -> Result<Option<Step>, Refused> {
        let Some(key) = self.key(at) else {
            return Ok(Some(Step::Over));
        };
        let text = &mut self.texts[at];
        let shown = text.pieces(fate);
        let Stage::Open {
            told,
            here,
            at: heard,
            ..
        } = &mut text.stage
        else {
            return Ok(None);
        };
        let wrote = |offset: u64, piece: &str| Report::Wrote {
            channel: self.place.channel.clone(),
            message: key.clone(),
            offset,
            text: RawText::from(piece),
        };
        let mut before = 0;
        for part in &shown {
            let long = part.words().chars().count();
            let had = told.saturating_sub(before).min(long);
            before += long;
            let rest: String = part.words().chars().skip(had).collect();
            let shows = match part {
                // The words of a picture go with it in one report.
                Piece::Picture { path, .. } if had == 0 => Some(Source {
                    thread: self.place.thread(),
                    message: text.id.clone(),
                    path: path.clone(),
                }),
                _ => None,
            };
            for piece in pieces(&rest) {
                let report = match &shows {
                    Some(source) => Report::Shows {
                        channel: self.place.channel.clone(),
                        message: key.clone(),
                        offset: *here,
                        words: RawText::from(piece),
                        source: serde_json::to_string(source).unwrap_or_default(),
                    },
                    None => wrote(*here, piece),
                };
                self.reports.report(&self.place.bot, report).await?;
                let long = piece.chars().count();
                *told += long;
                *here += long as u64;
                *heard = Instant::now();
            }
        }
        let end = match fate {
            Fate::Growing => {
                if *here > 0 && heard.elapsed() >= STILL_THERE {
                    let report = wrote(*here, "");
                    self.reports.report(&self.place.bot, report).await?;
                    *heard = Instant::now();
                }
                return Ok(Some(Step::Told));
            }
            // The service never heard of it: the bot wrote nothing.
            _ if *here == 0 => return Ok(Some(Step::Over)),
            Fate::Whole => Report::Finished { message: key },
            Fate::Cut => Report::Failed { message: key },
        };
        self.reports.report(&self.place.bot, end).await?;
        Ok(Some(Step::Over))
    }
}

fn points(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// The text in pieces of at most [`PIECE`] bytes, none of them empty.
fn pieces(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let (piece, rest) = text.split_at_checked(text.floor_char_boundary(PIECE))?;
        text = rest;
        (!piece.is_empty()).then_some(piece)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, OnceLock};
    use std::time::SystemTime;

    use central::engine::{Delivery, Engine, EngineError};
    use central::{Clock, Options, Store, serve};
    use serde_json::json;

    use super::*;
    use crate::command::ModelSelection;
    use crate::ids::ProviderInstanceId;

    struct Nobody;

    impl Engine for Nobody {
        async fn deliver(&self, _: Delivery) -> Result<(), EngineError> {
            Ok(())
        }
    }

    /// The service fails a message no report names for ten minutes. A bot can be at one tool for
    /// longer, in the middle of its text.
    #[tokio::test]
    async fn a_text_that_stands_still_while_its_turn_goes_on_is_not_failed() {
        let dir = tempfile::tempdir().expect("a folder");
        let steady = Arc::new(AtomicU64::new(0));
        let clock = Clock::new(SystemTime::now, {
            let steady = steady.clone();
            move || Duration::from_secs(steady.load(Ordering::SeqCst))
        });
        let store = dir.path().join("store/central.db");
        let mut store = Store::open(&store, clock).expect("a store");
        store
            .seed(&central::lab::seed().expect("a seed"))
            .expect("seeded");
        let mut options = Options::new("127.0.0.1:0".parse().expect("an address"));
        options.timing.tick = Duration::from_millis(20);
        let reports = OnceLock::new();
        let service = serve(store, options, |given| {
            reports.set(given).ok();
            Nobody
        });
        let service = service.await.expect("served");
        let reports = reports.get().expect("given");
        let (bot, channels) = reports.bots().into_iter().next().expect("a bot");
        let channel = channels.first().expect("a channel");
        let selection = ModelSelection {
            instance_id: ProviderInstanceId::new("i"),
            model: "m".into(),
        };
        let place = Place::new(
            bot.clone(),
            "b".into(),
            channel.clone(),
            "/f".into(),
            selection,
            "/p".into(),
            crate::command::RuntimeMode::FullAccess,
        );
        let mut teller = Teller::new(reports, &place);
        let message = json!({
            "id": "m", "threadId": place.thread(), "role": "assistant",
            "text": "Wait", "streaming": true,
            "createdBy": "agent", "creationSource": "provider", "attachments": []
        });
        teller.keep(serde_json::from_value(message).expect("a message"));
        let story = Story::new(place.selection.instance_id.clone());
        teller.tell(&story).await;
        let key = ids::link(&ids::text(&MessageId::new("m"), 0), 1).expect("a key");
        let held = || async { reports.message(&bot, &key).await.expect("asked") };
        let ticks = || tokio::time::sleep(Duration::from_millis(200));
        assert_eq!(held().await, Written::Writing { have: 4 });
        tokio::time::pause();
        for _ in 0..15 {
            steady.fetch_add(61, Ordering::SeqCst);
            tokio::time::advance(Duration::from_secs(61)).await;
            teller.tell(&story).await;
        }
        tokio::time::resume();
        ticks().await;
        assert_eq!(held().await, Written::Writing { have: 4 });
        // Nothing but that kept it: silent, it ends.
        steady.fetch_add(601, Ordering::SeqCst);
        let ended = async {
            while held().await == (Written::Writing { have: 4 }) {
                ticks().await;
            }
            held().await
        };
        let ended = tokio::time::timeout(Duration::from_secs(60), ended).await;
        let silent = Written::Failed {
            reason: Some(FailureReason::Silent),
            whole: 0,
        };
        assert_eq!(ended, Ok(silent));
        service.stop().await;
    }

    #[test]
    fn a_long_text_is_cut_into_pieces_between_its_characters() {
        let text = "aé日🙂".repeat(20_000);
        let cut: Vec<&str> = pieces(&text).collect();
        assert!(cut.len() > 1);
        assert!(cut.iter().all(|p| (1..=PIECE).contains(&p.len())));
        assert_eq!(cut.concat(), text);
        assert_eq!(pieces("").count(), 0);
    }
}
