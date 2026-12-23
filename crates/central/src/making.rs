//! Making a bot from the app: the wish, what the computer's answer comes to, and what each has when the two
//! meet again. The crate's docs say the four steps.

use crate::commands::{refused, rejected, settle};
use crate::computer::{BotAt, Made, Make, NotMade, Standing, State};
use crate::errands::Errand;
use crate::names;
use crate::notices;
use crate::roll::Authorised;
use crate::space::{Tx, fits, is_one_line, json, named, new_id, parse, random, signed, word};
use client_contract::bounds::{BOT_ROLE_MAX, BOTS_MAX, CHANNELS_MAX};
use client_contract::*;
use rusqlite::{OptionalExtension, Row, params};

type Sql<T> = rusqlite::Result<T>;

/// The generation of a bot that never moved to another folder.
const FIRST: u64 = 1;

/// A bot the computer is asked to make.
struct Wish {
    at: BotAt,
    client: ClientId,
    device_name: String,
    command: CommandId,
    make: MakeBot,
}

const WISH: &str =
    "SELECT bot_id, generation, client_id, device_name, command_id, command FROM wishes";

fn read_wish(r: &Row<'_>) -> Sql<Wish> {
    Ok(Wish {
        at: read_at(r)?,
        client: ClientId(r.get("client_id")?),
        device_name: r.get("device_name")?,
        command: CommandId(r.get("command_id")?),
        make: parse(&r.get::<_, String>("command")?)?,
    })
}

fn read_at(r: &Row<'_>) -> Sql<BotAt> {
    Ok(BotAt {
        bot: BotId(r.get("bot_id")?),
        generation: r.get::<_, i64>("generation")?.unsigned_abs(),
    })
}

impl Wish {
    fn errand(&self) -> Errand {
        Errand::Make(Box::new(Make {
            at: self.at.clone(),
            folder: self.make.folder.clone(),
            publishes: self.make.publishes.clone(),
        }))
    }
}

/// The bots the computer was asked for, and that the owner was not told of either way.
fn open(tx: &Tx<'_>) -> Sql<Vec<Wish>> {
    tx.sql
        .prepare(&format!("{WISH} WHERE NOT off ORDER BY ord"))?
        .query_map([], read_wish)?
        .collect()
}

/// Asks the computer again for each bot that the last run asked for and heard nothing of.
pub(crate) fn go_on(tx: &mut Tx<'_>) -> Sql<()> {
    let errands = open(tx)?;
    tx.errands.extend(errands.iter().map(Wish::errand));
    Ok(())
}

/// The bot whose name is `name` but for capitals, accents, and extra spaces: one of the space, or one on
/// the way.
pub(crate) fn has_name(tx: &Tx<'_>, name: &str, but: Option<&BotId>) -> Sql<Option<BotId>> {
    let key = names::key(name);
    let bots = tx
        .sql
        .prepare("SELECT bot_id, name FROM bots ORDER BY ord")?
        .query_map([], |r| Ok((BotId(r.get(0)?), r.get::<_, String>(1)?)))?
        .collect::<Sql<Vec<_>>>()?;
    let on_the_way = open(tx)?;
    let on_the_way = on_the_way
        .into_iter()
        .map(|wish| (wish.at.bot, wish.make.name.as_str().to_owned()));
    Ok(bots
        .into_iter()
        .chain(on_the_way)
        .find(|(bot, name)| but != Some(bot) && names::key(name) == key)
        .map(|(bot, _)| bot))
}

/// Whether the space has as many bots or conversations as it may, with `on_the_way` more.
fn is_full(tx: &Tx<'_>, on_the_way: usize) -> Sql<bool> {
    let count = |table: &str| -> Sql<usize> {
        let count = format!("SELECT count(*) FROM {table}");
        let count: i64 = tx.sql.query_row(&count, [], |r| r.get(0))?;
        Ok(count.unsigned_abs() as usize)
    };
    Ok(count("bots")? + on_the_way >= BOTS_MAX || count("channels")? + on_the_way >= CHANNELS_MAX)
}

fn is_known(look: &Look) -> bool {
    !(matches!(look.shape, Shape::Unknown(_))
        || matches!(look.color, BotColor::Unknown(_))
        || matches!(look.eyes, Eyes::Unknown(_))
        || matches!(look.mouth, Mouth::Unknown(_))
        || matches!(look.cheek, Cheek::Unknown(_))
        || matches!(look.temperament, Temperament::Unknown(_)))
}

fn name_taken(by: BotId) -> Reply {
    refused(CommandRejection::NameTaken, None, Some(by))
}

/// Why the service itself does not make this bot, before the computer is asked.
pub(crate) fn wrong_with(tx: &Tx<'_>, make: &MakeBot) -> Sql<Option<Reply>> {
    let offers = |ability| tx.facts.abilities.contains(&ability);
    let unknown = matches!(make.folder, FolderChoice::Unknown(_))
        || matches!(make.acts, Acts::Unknown(_))
        || matches!(make.publishes, Publishes::Unknown(_))
        || matches!(make.strength, Strength::Unknown(_))
        || !is_known(&make.look);
    let not_offered = !offers(Ability::MakeBots)
        || (matches!(make.folder, FolderChoice::Use(_)) && !offers(Ability::ExistingFolders))
        || (make.acts == Acts::AsksFirst && !offers(Ability::AsksFirst))
        || (make.publishes == Publishes::OnItsOwn && !offers(Ability::PublishOnItsOwn));
    let blank = is_blank(&make.name)
        || !is_one_line(&make.job)
        || make.role.as_ref().is_some_and(|role| is_blank(role));
    let reason = if unknown && offers(Ability::MakeBots) {
        CommandRejection::UnknownCommand
    } else if not_offered {
        CommandRejection::NotOffered
    } else if blank {
        CommandRejection::Invalid
    } else if make.space_id != tx.facts.space {
        CommandRejection::NotFound
    } else if let Some(by) = has_name(tx, &make.name, None)? {
        return Ok(Some(name_taken(by)));
    } else if is_full(tx, open(tx)?.len())? {
        CommandRejection::TooMany
    } else {
        return Ok(None);
    };
    Ok(Some(rejected(reason)))
}

/// The first step: writes the wish, and asks the computer once that is on the disk.
pub(crate) fn wish(
    tx: &mut Tx<'_>,
    device: &Authorised,
    command: &CommandId,
    make: &MakeBot,
) -> Sql<BotId> {
    let device_name = tx.sql.query_row(
        "SELECT name FROM devices WHERE client_id = ?1",
        [&device.client.0],
        |r| r.get(0),
    )?;
    let wish = Wish {
        at: BotAt {
            bot: draw()?,
            generation: FIRST,
        },
        client: device.client.clone(),
        device_name,
        command: command.clone(),
        make: make.clone(),
    };
    tx.sql.execute(
        "INSERT INTO wishes (bot_id, generation, client_id, device_name, command_id, command)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            wish.at.bot.0,
            signed(wish.at.generation),
            wish.client.0,
            wish.device_name,
            wish.command.0,
            json(&wish.make)?
        ],
    )?;
    tx.errands.push(wish.errand());
    Ok(wish.at.bot)
}

/// An id no bot had: 26 characters of 5 random bits each, which every service takes as the name of a file.
fn draw() -> Sql<BotId> {
    const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut bytes = [0; 26];
    random(&mut bytes)?;
    let letter = |byte: &u8| char::from(LETTERS[usize::from(byte % 32)]);
    Ok(BotId(bytes.iter().map(letter).collect()))
}

/// The bot that the command of a client is making.
pub(crate) fn of(tx: &Tx<'_>, client: &ClientId, command: &CommandId) -> Sql<Option<BotId>> {
    tx.sql
        .query_row(
            "SELECT bot_id FROM wishes WHERE client_id = ?1 AND command_id = ?2 AND NOT off",
            [&client.0, &command.0],
            |r| Ok(BotId(r.get(0)?)),
        )
        .optional()
}

/// What the computer said of a wish. `None` when it said nothing in the time it has.
pub(crate) type Came = Option<Result<Made, NotMade>>;

/// The third step: writes what the computer's answer comes to, with the events and the answer to the
/// command. **This is the moment it happened.** No answer when the wish is over already.
pub(crate) fn finish(tx: &mut Tx<'_>, bot: &BotId, came: Came) -> Sql<Option<Reply>> {
    let wish = tx
        .sql
        .query_row(
            &format!("{WISH} WHERE bot_id = ?1 AND NOT off"),
            [&bot.0],
            read_wish,
        )
        .optional()?;
    let Some(wish) = wish else {
        return Ok(None);
    };
    // A path no client could read is no answer. It could be the real one.
    let came = came.filter(|came| match came {
        Ok(made) => parse::<FolderPath>(&json(&made.folder).unwrap_or_default()).is_ok(),
        Err(_) => true,
    });
    // Whether the computer has something of this bot that is to go.
    let (reply, left) = match came {
        Some(Ok(made)) => match add(tx, &wish, &made.folder)? {
            Ok(reply) => (reply, false),
            Err(refused) => (refused, true),
        },
        Some(Err(not)) => (why(not), false),
        None => (rejected(CommandRejection::ComputerUnreachable), true),
    };
    if left {
        let off = "UPDATE wishes SET off = TRUE WHERE bot_id = ?1";
        tx.sql.execute(off, [&bot.0])?;
        tx.errands.push(Errand::TakeBack(wish.at));
    } else {
        forget(tx, bot)?;
    }
    settle(tx, &wish.client, &wish.command, &reply)?;
    Ok(Some(reply))
}

fn why(not: NotMade) -> Reply {
    match not {
        NotMade::Folder { problem, bot } => {
            let bot = bot.filter(|_| problem == FolderProblem::TakenByBot);
            refused(CommandRejection::FolderRefused, Some(problem), bot)
        }
        NotMade::LoginMayNotPublish => rejected(CommandRejection::LoginMayNotPublish),
        NotMade::Full => rejected(CommandRejection::ComputerFull),
        NotMade::DoesNotRun => {
            let problem = Some(FolderProblem::CannotWork);
            refused(CommandRejection::FolderRefused, problem, None)
        }
    }
}

/// Adds the bot the computer made, with its conversation. Refuses it when the owner's file took its name or
/// its place meanwhile.
fn add(tx: &mut Tx<'_>, wish: &Wish, folder: &FolderPath) -> Sql<Result<Reply, Reply>> {
    let Wish { at, make, .. } = wish;
    if let Some(by) = has_name(tx, &make.name, Some(&at.bot))? {
        return Ok(Err(name_taken(by)));
    }
    if is_full(tx, 0)? {
        return Ok(Err(rejected(CommandRejection::TooMany)));
    }
    if matches!(make.folder, FolderChoice::Use(_)) {
        let last = folder.0.rsplit('/').next().unwrap_or_default();
        let from = (&wish.client, &wish.device_name[..]);
        if notices::leave(tx, &at.bot, from, &FolderName(last.to_owned()))?.is_err() {
            return Ok(Err(rejected(CommandRejection::NoticesFull)));
        }
    }
    let role: Text<BOT_ROLE_MAX> = match &make.role {
        Some(role) => role.clone(),
        None => fits(Text::new(make.job.as_str()))?,
    };
    let channel = tx.add_bot(&NewBot {
        id: &at.bot,
        name: &make.name,
        role: &role,
        job: Some(&make.job),
        look: &make.look,
    })?;
    tx.sql.execute(
        "INSERT INTO app_bots (bot_id, space_id, generation, folder, acts, publishes, strength)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            at.bot.0,
            make.space_id.0,
            signed(at.generation),
            folder.0,
            word(&make.acts)?,
            word(&make.publishes)?,
            word(&make.strength)?
        ],
    )?;
    if let Some(bot) = tx.bot(&at.bot)? {
        tx.emit(Event::BotChanged(BotChanged { bot }))?;
    }
    let shown = tx.channel(&channel)?;
    tx.emit(Event::ChannelChanged(ChannelChanged { channel: shown }))?;
    tx.joined.push((at.bot.clone(), vec![channel.clone()]));
    // The fourth step, once this is on the disk.
    tx.errands.push(Errand::Keep(at.clone()));
    Ok(Ok(Reply::BotMade(BotMade {
        bot_id: at.bot.clone(),
        channel_id: channel,
        folder: folder.clone(),
    })))
}

/// What a new bot of the space is, wherever it came from.
pub(crate) struct NewBot<'a> {
    pub id: &'a BotId,
    pub name: &'a str,
    pub role: &'a str,
    pub job: Option<&'a str>,
    pub look: &'a Look,
}

impl Tx<'_> {
    /// Adds a bot, `idle`, with a conversation of its own. No event says so.
    pub fn add_bot(&self, bot: &NewBot<'_>) -> Sql<ChannelId> {
        self.sql.execute(
            "INSERT INTO bots (bot_id, name, role, job, look, pinned, activity)
             VALUES (?1, ?2, ?3, ?4, ?5, FALSE, ?6)",
            params![
                bot.id.0,
                bot.name,
                bot.role,
                bot.job,
                json(bot.look)?,
                json(&BotActivity::Idle)?
            ],
        )?;
        let channel = ChannelId(new_id("ch"));
        self.sql.execute(
            "INSERT INTO channels (channel_id) VALUES (?1)",
            [&channel.0],
        )?;
        self.sql.execute(
            "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES (?1, 0, ?2)",
            [&channel.0, &bot.id.0],
        )?;
        Ok(channel)
    }
}

/// The computer took back what it did for a wish, or the wish came to nothing.
pub(crate) fn forget(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    let gone = "DELETE FROM wishes WHERE bot_id = ?1";
    Ok(tx.sql.execute(gone, [&bot.0])? > 0)
}

/// Whether the bot was made from the app.
pub(crate) fn is_app_bot(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    Ok(app_bot(tx, bot)?.is_some())
}

fn app_bot(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<BotAt>> {
    tx.sql
        .query_row(
            "SELECT bot_id, generation FROM app_bots WHERE bot_id = ?1",
            [&bot.0],
            read_at,
        )
        .optional()
}

pub(crate) fn settings(tx: &Tx<'_>, read: &ReadBotSettings) -> Sql<Reply> {
    let bot = &read.bot_id;
    if tx.bot(bot)?.is_none() {
        return Ok(rejected(CommandRejection::NotFound));
    }
    let settings = tx
        .sql
        .query_row(
            "SELECT folder, acts, publishes, strength FROM app_bots WHERE bot_id = ?1",
            [&bot.0],
            |r| {
                Ok(BotSettings {
                    folder: FolderPath(r.get(0)?),
                    acts: named(&r.get::<_, String>(1)?)?,
                    publishes: named(&r.get::<_, String>(2)?)?,
                    strength: named(&r.get::<_, String>(3)?)?,
                })
            },
        )
        .optional()?;
    Ok(match settings {
        None => rejected(CommandRejection::MadeInFile),
        Some(settings) => Reply::BotSettingsRead(BotSettingsRead {
            bot_id: bot.clone(),
            settings,
        }),
    })
}

/// The two met again: what the service asks of the computer, by what each has. A wish with no result is not
/// here, because the errand of each goes on until it has one.
pub(crate) fn compare(tx: &Tx<'_>, standing: &[Standing]) -> Sql<Vec<Errand>> {
    let mut errands: Vec<Errand> = tx
        .sql
        .prepare("SELECT bot_id, generation FROM wishes WHERE off ORDER BY ord")?
        .query_map([], |r| read_at(r).map(Errand::TakeBack))?
        .collect::<Sql<_>>()?;
    for Standing { at, state } in standing {
        if let Some(own) = app_bot(tx, &at.bot)? {
            match state {
                State::Kept => {}
                State::Held | State::Changing | State::Leaving => errands.push(Errand::Keep(own)),
                State::Undoing => say(&at.bot, "the computer is undoing it"),
            }
            continue;
        }
        let wish = "SELECT EXISTS (SELECT 1 FROM wishes WHERE bot_id = ?1)";
        let wished: bool = tx.sql.query_row(wish, [&at.bot.0], |r| r.get(0))?;
        // One of the file wins over one of the app with its id, which the computer refuses by itself.
        if wished || tx.bot(&at.bot)?.is_some() {
            continue;
        }
        match state {
            State::Held => errands.push(Errand::TakeBack(at.clone())),
            State::Kept | State::Changing | State::Leaving => {
                say(
                    &at.bot,
                    "the computer has it and the space does not, as after an old copy of the store \
                     came back. It is stopped, and nothing of it is deleted",
                );
                errands.push(Errand::Stop(at.clone()));
            }
            State::Undoing => {}
        }
    }
    let app: Vec<BotId> = tx
        .sql
        .prepare("SELECT bot_id FROM app_bots")?
        .query_map([], |r| Ok(BotId(r.get(0)?)))?
        .collect::<Sql<_>>()?;
    for bot in &app {
        if standing.iter().all(|s| s.at.bot != *bot) {
            say(bot, "the computer does not have it, so it cannot work");
        }
    }
    Ok(errands)
}

/// Tells the owner's terminal of a bot, by its id alone.
pub(crate) fn say(bot: &BotId, what: &str) {
    eprintln!("foldbots-central: bot {:?}: {what}", bot.0);
}
