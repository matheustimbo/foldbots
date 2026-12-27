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
//! | anything else | Answers in a few pieces |
//!
//! The lab holds nothing on disk. It keeps the port's promise all the same: a script reports
//! under keys made from the delivery's id and answers `Ok` only once every report was taken, so a
//! delivery handed over again repeats reports the service has.

use crate::config::Config;
use crate::engine::{
    Answer, Ask, Asked, AskedQuestion, Body, Delivery, Engine, EngineError, Key, Recommended,
    Refused, Report,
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
                Body::Message { channel, text, .. } => {
                    self.message(bot, channel, delivery.id, text).await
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
}

const PIECE: usize = 12;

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

    async fn message(
        &self,
        bot: &BotId,
        channel: &ChannelId,
        id: u64,
        text: &str,
    ) -> Result<(), Stop> {
        let key = |kind: &str| Key::parse(&format!("{kind}-{id}")).map_err(|_| Stop::Over);
        self.activity(bot, BotActivity::Thinking).await?;
        let word = text
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_lowercase();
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
}

/// Runs the service over the configuration file at `path` with the lab as its engine, until SIGTERM
/// or SIGINT. Without `bots` in the file, a new store starts as [`seed`], and the lab plays every bot
/// a store has, one that left an earlier list included. With a step to end at, the scripts
/// have no pauses.
pub fn run(path: &Path, Trial { kill_at, link_life }: Trial) -> ExitCode {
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
