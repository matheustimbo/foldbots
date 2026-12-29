//! An engine with no model behind it, for tests and for trying a client by hand. Its bots follow
//! a script picked by the first word of the owner's message:
//!
//! | Word | What the bot does |
//! |---|---|
//! | `ask` | Asks to run a command, and says what the owner answered |
//! | `question` | Asks two questions, and says what the owner answered |
//! | `wonder` | Asks the rest of the message as one question, to answer in the owner's own words |
//! | `fail` | Stops in the middle of its message |
//! | `silent` | Stops in the middle of its message and never says so |
//! | `long` | Writes more than one message holds |
//! | `flood` | Writes two thousand small pieces as fast as the service takes them |
//! | `task` | Gives four steps, does them one by one, and ends |
//! | `task-left` | The same, and ends with the last two undone |
//! | `task-cut` | Is cut after the second step, and does the rest when it is to go on |
//! | `task-limit` | The same, at the usage limit |
//! | `task-fail` | Fails after the second step, each time |
//! | `task-hold` | Gives its steps, and goes on until it is stopped |
//! | `picture` | Shows a picture in the middle of its message |
//! | `no-picture` | Shows one that is not there |
//! | anything else | Answers in a few pieces |
//!
//! The lab holds nothing on disk. It keeps the port's promise all the same: a script reports
//! under keys made from the delivery's id and answers `Ok` only once every report was taken, so a
//! delivery handed over again repeats reports the service has.

use crate::config::Config;
use crate::engine::{
    Answer, Ask, Asked, AskedQuestion, Body, Delivery, Engine, EngineError, GivenStep, GoOn, Key,
    Recommended, Refused, Report, Shown, Turn, TurnEnd,
};
use crate::program::{self, Told};
use crate::server::Options;
use crate::space::{Seed, SeedChannel};
use crate::{Reports, Step};
use client_contract::*;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub struct Lab {
    reports: Reports,
    /// How long a bot rests between two pieces.
    pace: Duration,
}

/// Why a script stopped before its end.
enum Stop {
    /// The service has the whole reply, or gave it up: nothing is left to do.
    Over,
    /// The service could not take a report now.
    Later,
}

impl From<Refused> for Stop {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Unavailable => Self::Later,
            _ => Self::Over,
        }
    }
}

impl Engine for Lab {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        let bot = &delivery.bot;
        let run = async {
            match &delivery.body {
                Body::Message {
                    channel,
                    message,
                    text,
                    ..
                } => {
                    let turn = Turn::first(message.clone());
                    self.turn(bot, channel, delivery.id, &turn, text).await
                }
                Body::GoOn(GoOn {
                    channel,
                    turn,
                    request,
                    ..
                }) => self.turn(bot, channel, delivery.id, turn, request).await,
                Body::Stop { turn, .. } => {
                    self.of_turn(bot, ended(turn, TurnEnd::Stopped)).await?;
                    self.activity(bot, BotActivity::Idle).await
                }
                Body::Answer {
                    request, answer, ..
                } => self.answered(bot, delivery.id, request, answer).await,
                // It holds nothing back, and does nothing that lasts.
                Body::Resumed | Body::Left { .. } | Body::Moved(_) => Ok(()),
            }
        };
        match run.await {
            Ok(()) | Err(Stop::Over) => Ok(()),
            Err(Stop::Later) => Err(EngineError),
        }
    }

    async fn fetch(&self, file: Shown) -> Result<Result<Vec<u8>, FileMissing>, EngineError> {
        // Long enough for a client to show that it comes.
        tokio::time::sleep(self.pace * 20).await;
        Ok(match file.source.as_str() {
            "picture" => Ok(picture()),
            _ => Err(FileMissing::NotFound),
        })
    }
}

const PIECE: usize = 12;

/// What the bot says around a picture, with the words that stand for it in the middle.
const SHOWS: [&str; 3] = [
    "Here is what I drew:\n\n",
    "Four tiles in a row",
    "\n\nSay if you want another one.",
];

/// Four tiles, as a PNG that nothing had to draw: each has one colour, and nothing is compressed.
fn picture() -> Vec<u8> {
    const SIDES: (u32, u32) = (320, 200);
    const COLOURS: [[u8; 3]; 5] = [
        [246, 241, 232],
        [241, 148, 104],
        [96, 184, 150],
        [92, 150, 220],
        [164, 120, 210],
    ];
    let mut rows = Vec::new();
    for y in 0..SIDES.1 {
        rows.push(0);
        rows.extend((0..SIDES.0).map(|x| {
            let inside = (50..150).contains(&y) && (10..70).contains(&(x % 80));
            if inside { (x / 80) as u8 + 1 } else { 0 }
        }));
    }
    let mut packed = vec![0x78, 0x01];
    let mut pieces = rows.chunks(0xffff).peekable();
    while let Some(piece) = pieces.next() {
        let length = piece.len() as u16;
        packed.push(pieces.peek().is_none().into());
        packed.extend(length.to_le_bytes());
        packed.extend((!length).to_le_bytes());
        packed.extend(piece);
    }
    let (a, b) = rows.iter().fold((1_u32, 0_u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    packed.extend(((b << 16) | a).to_be_bytes());

    let mut head = [SIDES.0.to_be_bytes(), SIDES.1.to_be_bytes()].concat();
    head.extend([8, 3, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [
        (b"IHDR", head),
        (b"PLTE", COLOURS.concat()),
        (b"IDAT", packed),
        (b"IEND", vec![]),
    ] {
        bytes.extend((data.len() as u32).to_be_bytes());
        let body = [&kind[..], &data].concat();
        let sum = body.iter().fold(u32::MAX, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
            })
        });
        bytes.extend(body);
        bytes.extend((!sum).to_be_bytes());
    }
    bytes
}

const STEPS: [&str; 4] = [
    "Read the documents",
    "Try the links",
    "Mend the broken ones",
    "Look once more",
];

impl Lab {
    pub fn new(reports: Reports, pace: Duration) -> Self {
        Self { reports, pace }
    }

    /// Says that every bot is up, as an engine does when it starts.
    async fn wake(reports: &Reports) {
        for (bot, _) in reports.bots() {
            let idle = Report::Activity(BotActivity::Idle);
            // A service that is stopping needs no news.
            reports.report(&bot, idle).await.ok();
        }
    }

    /// A whole turn. A script that asks something ends its turn there, since the lab keeps nothing that waits.
    async fn turn(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        id: u64,
        turn: &Turn,
        text: &str,
    ) -> Result<(), Stop> {
        self.of_turn(
            bot,
            Report::Began {
                turn: turn.clone(),
                at: None,
            },
        )
        .await?;
        let word = first_word(text);
        let how = if word == "task" || word.starts_with("task-") {
            self.task(bot, channel, id, turn, &word).await?
        } else {
            self.message(bot, channel, id, text).await?;
            match word.as_str() {
                "silent" => None,
                "fail" => Some(TurnEnd::Failed),
                _ => Some(TurnEnd::Completed),
            }
        };
        match how {
            Some(how) => self.of_turn(bot, ended(turn, how)).await,
            None => Ok(()),
        }
    }

    /// The steps of a task, and how its turn ends. A new try begins where the first one stops.
    async fn task(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        id: u64,
        turn: &Turn,
        word: &str,
    ) -> Result<Option<TurnEnd>, Stop> {
        let first = turn.attempt == 1;
        self.activity(bot, BotActivity::Working).await?;
        let (last, how) = match word {
            "task-left" => (2, Some(TurnEnd::Completed)),
            "task-cut" if first => (2, Some(TurnEnd::Cut)),
            "task-limit" if first => (2, Some(TurnEnd::Limit)),
            "task-fail" => (2, Some(TurnEnd::Failed)),
            "task-hold" => (0, None),
            _ => (STEPS.len(), Some(TurnEnd::Completed)),
        };
        for done in if first { 0 } else { 2 }..=last {
            let steps = STEPS.iter().enumerate().map(|(at, text)| GivenStep {
                text: (*text).into(),
                done: at < done,
            });
            let steps = Report::Steps {
                turn: turn.clone(),
                at: None,
                title: "A task of the lab".into(),
                steps: steps.collect(),
            };
            self.of_turn(bot, steps).await?;
            tokio::time::sleep(self.pace).await;
        }
        match how {
            Some(TurnEnd::Completed) => {
                let key = Key::parse(&format!("reply-{id}")).map_err(|_| Stop::Over)?;
                let said = format!("I did {last} of {} steps.", STEPS.len());
                self.reply(bot, channel, key, &said, PIECE).await?;
            }
            Some(_) => self.activity(bot, BotActivity::Error).await?,
            None => {}
        }
        Ok(how)
    }

    /// Reports something of a turn. One the service does not wait for is no reason to stop.
    async fn of_turn(&self, bot: &BotId, report: Report) -> Result<(), Stop> {
        match self.report(bot, report).await {
            Err(Stop::Later) => Err(Stop::Later),
            Ok(()) | Err(Stop::Over) => Ok(()),
        }
    }

    async fn message(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        id: u64,
        text: &str,
    ) -> Result<(), Stop> {
        let key = |kind: &str| Key::parse(&format!("{kind}-{id}")).map_err(|_| Stop::Over);
        self.activity(bot, BotActivity::Thinking).await?;
        let word = first_word(text);
        match word.as_str() {
            "ask" => {
                let asked = Asked {
                    request: key(&channel_key(channel))?,
                    channel: channel.clone(),
                    summary: "May I push the fix?".into(),
                    reason: Some("The tests pass on this branch.".into()),
                    ask: Ask::RunCommand {
                        command: "git push origin fix/tile-stack".into(),
                        directory: Some("/srv/lume".into()),
                        destination: vec!["torre".into(), "lume".into(), "origin".into()],
                    },
                    approvals: vec![Approval::ApproveOnce, Approval::ApproveForSession],
                    refusals: vec![Refusal::Deny, Refusal::DenyWithNote, Refusal::CancelTask],
                    recommended: None,
                };
                self.report(bot, Report::Asked(Box::new(asked))).await?;
                self.activity(bot, BotActivity::AwaitingApproval).await
            }
            "question" => {
                let asked = Asked {
                    request: key(&channel_key(channel))?,
                    channel: channel.clone(),
                    summary: "Two things before I open the issues".into(),
                    reason: None,
                    ask: Ask::Questions(vec![
                        AskedQuestion {
                            header: "Labels".into(),
                            prompt: "Which labels do I use?".into(),
                            options: vec![
                                ("bug".into(), "Something is broken".into()),
                                ("mobile".into(), "".into()),
                            ],
                            multiple: true,
                            own_words: true,
                            required: true,
                        },
                        AskedQuestion {
                            header: "Note".into(),
                            prompt: "Anything to add?".into(),
                            options: vec![],
                            multiple: false,
                            own_words: true,
                            required: false,
                        },
                    ]),
                    approvals: vec![Approval::Reply],
                    refusals: vec![Refusal::Dismiss],
                    recommended: Some(Recommended {
                        question: 0,
                        option: "mobile".into(),
                    }),
                };
                self.report(bot, Report::Asked(Box::new(asked))).await?;
                self.activity(bot, BotActivity::Asking).await
            }
            "wonder" => {
                let rest = text.trim_start().get(word.len()..).unwrap_or_default();
                let question: String = rest.trim().chars().take(200).collect();
                let asked = Asked {
                    request: key(&channel_key(channel))?,
                    channel: channel.clone(),
                    summary: question.clone().into(),
                    reason: None,
                    ask: Ask::Questions(vec![AskedQuestion {
                        header: "".into(),
                        prompt: question.into(),
                        options: vec![],
                        multiple: false,
                        own_words: true,
                        required: true,
                    }]),
                    approvals: vec![Approval::Reply],
                    refusals: vec![Refusal::Dismiss],
                    recommended: None,
                };
                self.report(bot, Report::Asked(Box::new(asked))).await?;
                self.activity(bot, BotActivity::Asking).await
            }
            "fail" => {
                let key = key("reply")?;
                self.write(bot, channel, &key, "I started on this and")
                    .await?;
                self.report(bot, Report::Failed { message: key }).await?;
                self.activity(bot, BotActivity::Error).await
            }
            "silent" => {
                let key = key("reply")?;
                self.write(bot, channel, &key, "Let me think about").await
            }
            "long" => {
                let text = "All work and no play. ".repeat(1_600);
                self.reply(bot, channel, key("reply")?, &text, 4_000).await
            }
            "flood" => {
                let text = "0123456789ab".repeat(2_000);
                self.reply(bot, channel, key("reply")?, &text, PIECE).await
            }
            "picture" | "no-picture" => {
                let key = key("reply")?;
                self.write(bot, channel, &key, SHOWS[0]).await?;
                let place = |parts: &[&str]| parts.concat().chars().count() as u64;
                let shows = Report::Shows {
                    channel: channel.clone(),
                    message: key.clone(),
                    offset: place(&SHOWS[..1]),
                    words: SHOWS[1].into(),
                    source: word,
                };
                self.report(bot, shows).await?;
                tokio::time::sleep(self.pace).await;
                let rest = Report::Wrote {
                    channel: channel.clone(),
                    message: key.clone(),
                    offset: place(&SHOWS[..2]),
                    text: SHOWS[2].into(),
                };
                self.report(bot, rest).await?;
                self.report(bot, Report::Finished { message: key }).await?;
                self.activity(bot, BotActivity::Done).await
            }
            _ => {
                let start: String = text.chars().take(200).collect();
                let text =
                    format!("You said: {start}. I am a bot of the lab, and this is all I do.");
                self.reply(bot, channel, key("reply")?, &text, PIECE).await
            }
        }
    }

    async fn answered(
        &self,
        bot: &BotId,
        id: u64,
        request: &Key,
        answer: &Answer,
    ) -> Result<(), Stop> {
        // The request's key says which channel it came from: `<channel>:-<delivery>`.
        let channel = request
            .as_str()
            .rsplit_once(":-")
            .map(|(channel, _)| channel);
        let channel = ChannelId(channel.unwrap_or_default().to_owned());
        let said = match answer {
            Answer::ApproveOnce => "You said yes, once.".to_owned(),
            Answer::ApproveForSession => "You said yes, until I rest.".to_owned(),
            Answer::Reply(replies) => format!("You answered {} questions.", replies.len()),
            Answer::Deny => "You said no.".to_owned(),
            Answer::DenyWithNote(note) => {
                format!(
                    "You said no: {}",
                    note.chars().take(200).collect::<String>()
                )
            }
            Answer::CancelTask => "You told me to stop.".to_owned(),
            Answer::Dismiss => "You left it unanswered.".to_owned(),
        };
        let key = Key::parse(&format!("reply-{id}")).map_err(|_| Stop::Over)?;
        self.reply(bot, &channel, key, &said, PIECE).await
    }

    /// Writes a whole message in pieces of `size` characters, and finishes it.
    async fn reply(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        key: Key,
        text: &str,
        size: usize,
    ) -> Result<(), Stop> {
        self.activity(bot, BotActivity::Writing).await?;
        let ended = match self.pieces(bot, channel, &key, text, size).await {
            Ok(()) => self.report(bot, Report::Finished { message: key }).await,
            stopped => stopped,
        };
        if let Err(Stop::Later) = ended {
            return ended;
        }
        self.activity(bot, BotActivity::Done).await
    }

    async fn write(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        key: &Key,
        text: &str,
    ) -> Result<(), Stop> {
        self.activity(bot, BotActivity::Writing).await?;
        self.pieces(bot, channel, key, text, PIECE).await
    }

    async fn pieces(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        key: &Key,
        text: &str,
        size: usize,
    ) -> Result<(), Stop> {
        let mut offset = 0;
        let mut chars = text.chars();
        loop {
            let piece: String = chars.by_ref().take(size).collect();
            if piece.is_empty() {
                return Ok(());
            }
            let count = piece.chars().count() as u64;
            self.report(
                bot,
                Report::Wrote {
                    channel: channel.clone(),
                    message: key.clone(),
                    offset,
                    text: piece.into(),
                },
            )
            .await?;
            offset += count;
            tokio::time::sleep(self.pace).await;
        }
    }

    async fn activity(&self, bot: &BotId, activity: BotActivity) -> Result<(), Stop> {
        self.report(bot, Report::Activity(activity)).await
    }

    async fn report(&self, bot: &BotId, report: Report) -> Result<(), Stop> {
        Ok(self.reports.report(bot, report).await?)
    }
}

fn first_word(text: &str) -> String {
    let word = text.split_whitespace().next();
    word.unwrap_or_default().to_lowercase()
}

fn ended(turn: &Turn, how: TurnEnd) -> Report {
    let turn = turn.clone();
    Report::Ended {
        turn,
        at: None,
        how,
    }
}

fn channel_key(channel: &ChannelId) -> String {
    format!("{}:", channel.0)
}

/// What a test changes in the service it starts.
#[derive(Default)]
pub struct Trial {
    /// The step of its work at which it ends itself with SIGKILL, counted from 1.
    pub kill_at: Option<u64>,
    /// How long a link for another device lasts, in place of the time in [`crate::Limits`]. It is no longer.
    pub link_life: Option<Duration>,
    /// The service keeps tasks, and each wait of a task is this long, in place of those in [`crate::Timing`].
    pub tasks: Option<Duration>,
}

/// Runs the service over the configuration file at `path` with the lab as its engine, until SIGTERM
/// or SIGINT. Without `bots` in the file, a new store starts as [`seed`], and the lab plays every bot
/// a store has, one that left an earlier list included. With a step to end at, the scripts
/// have no pauses.
pub fn run(path: &Path, trial: Trial) -> ExitCode {
    let Trial {
        kill_at,
        link_life,
        tasks,
    } = trial;
    program::in_runtime(async |told: Told| {
        let config = Config::read(path)?;
        let seed = config.bots.is_none().then(seed).transpose()?;
        let on_step = kill_at.map(|at| {
            let steps = AtomicU64::new(0);
            Box::new(move |_: Step| {
                if steps.fetch_add(1, Ordering::Relaxed) + 1 == at {
                    let own = rustix::process::getpid();
                    rustix::process::kill_process(own, rustix::process::Signal::KILL).ok();
                }
            }) as _
        });
        let pace = Duration::from_millis(if kill_at.is_some() { 0 } else { 40 });
        let lab = |reports| Lab::new(reports, pace);
        let change = |options: &mut Options, _: &Path| {
            options.on_step = on_step;
            if let Some(life) = link_life {
                options.limits.link_life = life;
            }
            if let Some(wait) = tasks {
                options.tasks = true;
                let timing = &mut options.timing;
                timing.task_tries.fill(wait);
                (timing.task_limit, timing.task_heard) = (wait, wait);
                timing.tick = timing.tick.min(wait);
            }
        };
        let (central, folder) = program::start(config, seed, change, lab).await?;
        Lab::wake(&central.reports()).await;
        program::until_told(central, told, path, &folder).await
    })
}

/// A small space to try a client with: three bots, a channel for each, and one for two of them.
pub fn seed() -> Result<Seed, OverBound> {
    let look = |shape, color, eyes, mouth, cheek, temperament| Look {
        shape,
        color,
        eyes,
        mouth,
        cheek,
        temperament,
    };
    let bot = |id: &str, name: &str, job: Option<&str>, role: &str, look: Look, pinned| {
        Ok::<_, OverBound>(Bot {
            bot_id: BotId(id.into()),
            name: Text::new(name)?,
            role: Text::new(role)?,
            job: job.map(Text::new).transpose()?,
            look,
            pinned,
            activity: BotActivity::Idle,
            space_id: None,
            paused: None,
            made_in_file: None,
            trouble: None,
            folder_notice: None,
        })
    };
    let owner = PersonId("p_owner".into());
    let (bento, lola, nino) = ("bot_bento", "bot_lola", "bot_nino");
    let said = |id: &str, channel: &str, bot: Option<&str>, minute: u8, text: &str| {
        Ok::<_, OverBound>(Message {
            message_id: MessageId(id.into()),
            channel_id: ChannelId(channel.into()),
            author: match bot {
                Some(bot) => Author::Bot(BotAuthor {
                    bot_id: BotId(bot.into()),
                }),
                None => Author::Person(PersonAuthor {
                    person_id: owner.clone(),
                }),
            },
            sent_at: Timestamp(format!("2026-12-21T07:{minute:02}:00Z")),
            text: Text::new(text)?,
            attachments: List::default(),
            reply_to: None,
            command_id: None,
            state: MessageState::Complete,
            failure: None,
            routine: None,
            file_count: None,
        })
    };
    let channel =
        |id: &str, name: Option<&str>, bots: &[&str], history: Vec<Message>, read: Option<&str>| {
            Ok::<_, OverBound>(SeedChannel {
                channel_id: ChannelId(id.into()),
                name: name.map(Text::new).transpose()?,
                bots: bots.iter().map(|b| BotId((*b).into())).collect(),
                history,
                read_up_to: read.map(|m| MessageId(m.into())),
            })
        };
    Ok(Seed {
        space: Text::new("Lume")?,
        owner: owner.clone(),
        machine: Text::new("torre")?,
        seq: 0,
        bots: vec![
            bot(
                bento,
                "Bento",
                Some("Release"),
                "Keeps the release green",
                look(
                    Shape::Cat,
                    BotColor::Peach,
                    Eyes::Sparkle,
                    Mouth::Double,
                    Cheek::Freckles,
                    Temperament::Calm,
                ),
                true,
            )?,
            bot(
                lola,
                "Lola",
                Some("Alerts"),
                "Reads the alerts",
                look(
                    Shape::Clover,
                    BotColor::Mint,
                    Eyes::Moon,
                    Mouth::Smile,
                    Cheek::Heart,
                    Temperament::Lively,
                ),
                false,
            )?,
            bot(
                nino,
                "Nino",
                None,
                "Answers what others ask",
                look(
                    Shape::Bolt,
                    BotColor::Sky,
                    Eyes::Star,
                    Mouth::Dot,
                    Cheek::Plain,
                    Temperament::Curious,
                ),
                false,
            )?,
        ],
        channels: vec![
            channel(
                "ch_bento",
                None,
                &[bento],
                vec![
                    said("m_0", "ch_bento", Some(bento), 30, "Good morning")?,
                    said("m_1", "ch_bento", None, 40, "Can you fix the HEIC test?")?,
                ],
                Some("m_1"),
            )?,
            channel(
                "ch_lola",
                None,
                &[lola],
                vec![said(
                    "m_2",
                    "ch_lola",
                    Some(lola),
                    35,
                    "No alert since yesterday.",
                )?],
                None,
            )?,
            channel("ch_nino", None, &[nino], vec![], None)?,
            channel("ch_release", Some("Release"), &[bento, lola], vec![], None)?,
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Job;

    fn bot() -> BotId {
        BotId("b".into())
    }

    fn turn(attempt: u32) -> Turn {
        Turn {
            message: MessageId("m".into()),
            attempt,
        }
    }

    /// What the lab says of the turn that this delivery is, in order: `n` for steps of which `n` are done.
    async fn says(body: Body) -> Vec<String> {
        let shared = crate::courier::tests::shared();
        let lab = Lab::new(Reports::new(shared.clone()), Duration::ZERO);
        let (id, bot) = (7, bot());
        let mut told = Vec::new();
        let delivering = lab.deliver(Delivery { id, bot, body });
        tokio::pin!(delivering);
        loop {
            tokio::select! {
                taken = &mut delivering => {
                    taken.expect("taken");
                    return told;
                }
                () = tokio::time::sleep(Duration::from_millis(1)) => {}
            }
            while shared.queue.size().1 > 0 {
                let Some(Job::Report(_, report, _place, answer)) = shared.queue.pop() else {
                    panic!("not a report")
                };
                let (of, word) = match *report {
                    Report::Began { turn, .. } => (turn, "began".to_owned()),
                    Report::Steps { turn, steps, .. } => {
                        assert_eq!(steps.len(), 4);
                        let done = steps.iter().filter(|step| step.done).count();
                        (turn, done.to_string())
                    }
                    Report::Ended { turn, how, .. } => (turn, format!("{how:?}")),
                    _ => {
                        answer.send(Ok(())).ok();
                        continue;
                    }
                };
                told.push(format!("{}: {word}", of.attempt));
                // The script goes on when the service waits for no such turn.
                answer.send(Err(Refused::Unknown)).ok();
            }
        }
    }

    fn asks(text: &str) -> Body {
        Body::Message {
            channel: ChannelId("c".into()),
            message: MessageId("m".into()),
            text: text.into(),
            shared: None,
        }
    }

    fn goes_on(text: &str) -> Body {
        Body::GoOn(GoOn {
            channel: ChannelId("c".into()),
            turn: turn(2),
            request: text.into(),
            steps: vec![],
        })
    }

    #[tokio::test]
    async fn each_script_says_how_its_turn_goes() {
        let stop = Body::Stop {
            channel: ChannelId("c".into()),
            turn: turn(1),
        };
        for (body, told) in [
            (asks("hello"), "1: began, 1: Completed"),
            (asks("fail"), "1: began, 1: Failed"),
            (asks("silent"), "1: began"),
            (
                asks("task it"),
                "1: began, 1: 0, 1: 1, 1: 2, 1: 3, 1: 4, 1: Completed",
            ),
            (
                asks("task-left"),
                "1: began, 1: 0, 1: 1, 1: 2, 1: Completed",
            ),
            (asks("task-cut"), "1: began, 1: 0, 1: 1, 1: 2, 1: Cut"),
            (
                goes_on("task-cut"),
                "2: began, 2: 2, 2: 3, 2: 4, 2: Completed",
            ),
            (asks("task-limit"), "1: began, 1: 0, 1: 1, 1: 2, 1: Limit"),
            (goes_on("task-fail"), "2: began, 2: 2, 2: Failed"),
            (asks("task-hold"), "1: began, 1: 0"),
            (stop, "1: Stopped"),
        ] {
            let said = says(body.clone()).await.join(", ");
            assert_eq!(said, told, "{body:?}");
        }
    }
}
