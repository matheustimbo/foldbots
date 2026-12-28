//! Making a bot from the app: the wish, what the computer's answer comes to, and what each has when the two
//! meet again. The crate's docs say the four steps.

use crate::changing;
use crate::commands::{refused, rejected, settle};
use crate::computer::{BotAt, Made, Make, NotMade, Standing, State};
use crate::core::News;
use crate::engine::AppBot;
use crate::errands::{Errand, Step};
use crate::names;
use crate::notices;
use crate::removed;
use crate::roll::Authorised;
use crate::space::{Tx, fits, is_one_line, json, named, new_id, parse, random, signed, word};
use crate::spaces;
use client_contract::bounds::{BOT_ROLE_MAX, BOTS_MAX, CHANNELS_MAX};
use client_contract::*;
use rusqlite::{OptionalExtension, Row, params};
use std::collections::BTreeSet;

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

/// Ends every open wish of a device that is no longer authorised, as if the computer had not answered: no
/// bot is born of one that was removed or forgotten. A bot that is in the space already stays.
pub(crate) fn end_those_of_the_gone(tx: &mut Tx<'_>) -> Sql<()> {
    let gone = tx
        .sql
        .prepare(&format!(
            "{WISH} WHERE NOT off AND client_id NOT IN
               (SELECT client_id FROM devices WHERE gone IS NULL) ORDER BY ord"
        ))?
        .query_map([], read_wish)?
        .collect::<Sql<Vec<_>>>()?;
    for wish in gone {
        turn_off(tx, wish, rejected(CommandRejection::ComputerUnreachable))?;
    }
    Ok(())
}

/// How many wishes wait for the computer to take back what it did.
fn off(tx: &Tx<'_>) -> Sql<usize> {
    let count = "SELECT count(*) FROM wishes WHERE off";
    let count: i64 = tx.sql.query_row(count, [], |r| r.get(0))?;
    Ok(count.unsigned_abs() as usize)
}

/// Asks the computer again for each bot that the last run asked for and heard nothing of.
pub(crate) fn go_on(tx: &mut Tx<'_>) -> Sql<()> {
    end_those_of_the_gone(tx)?;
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
        .prepare("SELECT bot_id, name FROM live_bots ORDER BY ord")?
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
    Ok(count("live_bots")? + on_the_way >= BOTS_MAX
        || count("live_channels")? + on_the_way >= CHANNELS_MAX)
}

/// Whether the space has as many conversations as it may, with those of the bots on their way.
pub(crate) fn channels_are_full(tx: &Tx<'_>) -> Sql<bool> {
    let count = "SELECT count(*) FROM live_channels";
    let count: i64 = tx.sql.query_row(count, [], |r| r.get(0))?;
    Ok(count.unsigned_abs() as usize + open(tx)?.len() >= CHANNELS_MAX)
}

pub(crate) fn is_known(look: &Look) -> bool {
    !(matches!(look.shape, Shape::Unknown(_))
        || matches!(look.color, BotColor::Unknown(_))
        || matches!(look.eyes, Eyes::Unknown(_))
        || matches!(look.mouth, Mouth::Unknown(_))
        || matches!(look.cheek, Cheek::Unknown(_))
        || matches!(look.temperament, Temperament::Unknown(_)))
}

pub(crate) fn name_taken(by: BotId) -> Reply {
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
    } else if !spaces::exists(tx, &make.space_id)? {
        CommandRejection::NotFound
    } else if let Some(by) = has_name(tx, &make.name, None)? {
        return Ok(Some(name_taken(by)));
    } else if is_full(tx, open(tx)?.len())? {
        CommandRejection::TooMany
    } else if off(tx)? >= BOTS_MAX {
        // It has as many to take back as it could ever have to make, and did not come to them.
        CommandRejection::ComputerUnreachable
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
        Ok(made) => is_readable(&made.folder),
        Err(_) => true,
    });
    let reply = match came {
        Some(Ok(made)) => match add(tx, &wish, &made.folder)? {
            Ok(reply) => {
                forget(tx, bot)?;
                reply
            }
            Err(refused) => return turn_off(tx, wish, refused).map(Some),
        },
        Some(Err(not)) => {
            forget(tx, bot)?;
            if let NotMade::IsThere(state) = &not {
                tx.errands.extend(alone(wish.at.clone(), *state));
            }
            why(tx, not)?
        }
        None => {
            let unreachable = rejected(CommandRejection::ComputerUnreachable);
            return turn_off(tx, wish, unreachable).map(Some);
        }
    };
    settle(tx, &wish.client, &wish.command, &reply)?;
    Ok(Some(reply))
}

/// Whether every client takes this for a folder of the home.
pub(crate) fn is_readable(folder: &FolderPath) -> bool {
    parse::<FolderPath>(&json(folder).unwrap_or_default()).is_ok()
}

/// The folder's own name.
pub(crate) fn last_of(folder: &FolderPath) -> FolderName {
    let last = folder.0.rsplit('/').next().unwrap_or_default();
    FolderName(last.to_owned())
}

/// Ends a wish with this answer, and has the computer take back what it did for it. The wish stays, off,
/// until it did.
fn turn_off(tx: &mut Tx<'_>, wish: Wish, reply: Reply) -> Sql<Reply> {
    let off = "UPDATE wishes SET off = TRUE WHERE bot_id = ?1";
    tx.sql.execute(off, [&wish.at.bot.0])?;
    settle(tx, &wish.client, &wish.command, &reply)?;
    tx.errands.push(Errand::TakeBack(wish.at));
    Ok(reply)
}

/// What is asked of a bot the computer has in this state, when the service has nothing of it. Nothing that
/// was ever kept is taken back: an old copy of the store may have come back, and the bot be a real one.
fn alone(at: BotAt, state: State) -> Option<Errand> {
    let stop = |changing| {
        let at = at.clone();
        Some(Errand::Stop {
            at,
            changing,
            elsewhere: false,
        })
    };
    match state {
        // One that is `Undoing` holds its folder until it is gone, and the computer goes on only when asked.
        State::Held | State::Undoing => Some(Errand::TakeBack(at)),
        State::Kept | State::Leaving => stop(false),
        State::Changing => stop(true),
    }
}

/// The refusal of a folder in the contract's words. Any other word of the computer could name what is the
/// owner's. That a bot has it is said with the bot, or not at all.
pub(crate) fn folder_refused(
    tx: &Tx<'_>,
    problem: FolderProblem,
    bot: Option<BotId>,
) -> Sql<Reply> {
    let (problem, bot) = match problem {
        FolderProblem::TakenByBot => match nameable(tx, bot)? {
            Some(bot) => (FolderProblem::TakenByBot, Some(bot)),
            None => (FolderProblem::CannotWork, None),
        },
        FolderProblem::Unknown(_) => (FolderProblem::CannotWork, None),
        known => (known, None),
    };
    let reason = CommandRejection::FolderRefused;
    Ok(refused(reason, Some(problem), bot))
}

/// The bot the computer names, if a client may hear of it: one of the space, or one on the way, whose id
/// this service drew.
pub(crate) fn nameable(tx: &Tx<'_>, bot: Option<BotId>) -> Sql<Option<BotId>> {
    let Some(bot) = bot else {
        return Ok(None);
    };
    let known = "SELECT EXISTS (SELECT 1 FROM live_bots WHERE bot_id = ?1)
                 OR EXISTS (SELECT 1 FROM wishes WHERE bot_id = ?1 AND NOT off)";
    let known: bool = tx.sql.query_row(known, [&bot.0], |r| r.get(0))?;
    Ok(known.then_some(bot))
}

fn why(tx: &Tx<'_>, not: NotMade) -> Sql<Reply> {
    Ok(match not {
        NotMade::Folder { problem, bot } => folder_refused(tx, problem, bot)?,
        NotMade::LoginMayNotPublish => rejected(CommandRejection::LoginMayNotPublish),
        NotMade::Full => rejected(CommandRejection::ComputerFull),
        // The bot was there before it was asked for. A new command makes another.
        NotMade::IsThere(State::Changing | State::Leaving | State::Undoing) => {
            rejected(CommandRejection::ComputerUnreachable)
        }
        NotMade::IsThere(State::Held | State::Kept) => {
            let problem = Some(FolderProblem::CannotWork);
            refused(CommandRejection::FolderRefused, problem, None)
        }
    })
}

/// Adds the bot the computer made, with its conversation. Refuses it when its space was removed, or the
/// owner's file took its name or its place meanwhile.
fn add(tx: &mut Tx<'_>, wish: &Wish, folder: &FolderPath) -> Sql<Result<Reply, Reply>> {
    let Wish { at, make, .. } = wish;
    if !spaces::exists(tx, &make.space_id)? {
        return Ok(Err(rejected(CommandRejection::NotFound)));
    }
    if let Some(by) = has_name(tx, &make.name, Some(&at.bot))? {
        return Ok(Err(name_taken(by)));
    }
    if is_full(tx, 0)? {
        return Ok(Err(rejected(CommandRejection::TooMany)));
    }
    if matches!(make.folder, FolderChoice::Use(_)) {
        let from = (&wish.client, &wish.device_name[..]);
        if notices::leave(tx, &at.bot, from, &last_of(folder))?.is_err() {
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
        space: &make.space_id,
    })?;
    tx.sql.execute(
        "INSERT INTO app_bots (bot_id, generation, folder, acts, publishes, strength)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            at.bot.0,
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
    let joined = app_bot(tx, &at.bot)?;
    tx.news.extend(joined.map(News::Joins));
    // The fourth step, once this is on the disk.
    tx.errands.push(Errand::Keep(at.clone()));
    Ok(Ok(Reply::BotMade(BotMade {
        bot_id: at.bot.clone(),
        channel_id: channel,
        folder: folder.clone(),
    })))
}

/// What a new bot is, wherever it came from.
pub(crate) struct NewBot<'a> {
    pub id: &'a BotId,
    pub name: &'a str,
    pub role: &'a str,
    pub job: Option<&'a str>,
    pub look: &'a Look,
    pub space: &'a SpaceId,
}

impl Tx<'_> {
    /// Adds a bot, `idle`, with a conversation of its own in the same space. No event says so.
    pub fn add_bot(&self, bot: &NewBot<'_>) -> Sql<ChannelId> {
        self.sql.execute(
            "INSERT INTO bots (bot_id, name, role, job, look, pinned, activity, space_id)
             VALUES (?1, ?2, ?3, ?4, ?5, FALSE, ?6, ?7)",
            params![
                bot.id.0,
                bot.name,
                bot.role,
                bot.job,
                json(bot.look)?,
                json(&BotActivity::Idle)?,
                bot.space.0
            ],
        )?;
        let channel = ChannelId(new_id("ch"));
        self.sql.execute(
            "INSERT INTO channels (channel_id, space_id) VALUES (?1, ?2)",
            [&channel.0, &bot.space.0],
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
    Ok(kept(tx, bot)?.is_some())
}

/// The bot, as the engine is to run it, when it was made from the app.
pub(crate) fn app_bot(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<AppBot>> {
    let app = "SELECT name, folder, generation, strength, acts, paused
                 FROM app_bots JOIN bots USING (bot_id) WHERE bot_id = ?1";
    let read = |r: &Row<'_>| {
        Ok(AppBot {
            bot: bot.clone(),
            name: r.get("name")?,
            channels: vec![],
            folder: FolderPath(r.get("folder")?),
            generation: r.get::<_, i64>("generation")?.unsigned_abs(),
            strength: named(&r.get::<_, String>("strength")?)?,
            acts: named(&r.get::<_, String>("acts")?)?,
            paused: r.get("paused")?,
        })
    };
    let Some(app) = tx.sql.query_row(app, [&bot.0], read).optional()? else {
        return Ok(None);
    };
    let channels = tx.channels_of(bot)?;
    Ok(Some(AppBot { channels, ..app }))
}

/// A bot of the space that was made from the app, as the computer knows it.
pub(crate) fn kept(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<BotAt>> {
    tx.sql
        .query_row(
            "SELECT bot_id, generation FROM app_bots JOIN live_bots USING (bot_id) WHERE bot_id = ?1",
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

/// The two met again: what the service asks of the computer, by what each has. `known` are the bots there
/// were before the computer was asked. A wish with no result is not here, because the errand of each goes on
/// until it has one.
pub(crate) fn compare(tx: &mut Tx<'_>, standing: &[Standing], known: &BTreeSet<BotId>) -> Sql<()> {
    let off = tx
        .sql
        .prepare("SELECT bot_id, generation FROM wishes WHERE off ORDER BY ord")?
        .query_map([], read_at)?
        .collect::<Sql<Vec<_>>>()?;
    for at in off {
        let has = standing.iter().find(|has| has.at.bot == at.bot);
        match has.map(|has| has.state) {
            None | Some(State::Held | State::Undoing) => tx.errands.push(Errand::TakeBack(at)),
            // It was kept after all, by a service whose store is not this one. It is as any other the space
            // does not have.
            Some(State::Kept | State::Changing | State::Leaving) => {
                forget(tx, &at.bot)?;
            }
        }
    }
    for Standing { at, state } in standing {
        if let Some(own) = kept(tx, &at.bot)? {
            if changing::goes_on(tx, &own.bot)? {
                continue;
            }
            let paused = changing::is_paused(tx, &own.bot)?;
            if at.generation != own.generation {
                tx.errands.push(elsewhere(own, at.clone(), *state, paused));
                continue;
            }
            tx.errands.extend(match state {
                State::Leaving if paused => None,
                State::Held | State::Kept | State::Changing if paused => {
                    Some(Errand::Step(own, Step::Rest))
                }
                State::Kept => None,
                State::Held | State::Changing => Some(Errand::Keep(own)),
                State::Leaving => Some(Errand::BringBack(own)),
                State::Undoing => {
                    let what = "the computer is undoing it, so it cannot work";
                    Some(Errand::Say(own.bot, what))
                }
            });
            continue;
        }
        if removed::is_removed(tx, &at.bot)? {
            tx.errands.push(Errand::Step(at.clone(), Step::Forget));
            continue;
        }
        let wish = "SELECT EXISTS (SELECT 1 FROM wishes WHERE bot_id = ?1)";
        let wished: bool = tx.sql.query_row(wish, [&at.bot.0], |r| r.get(0))?;
        // One of the file wins over one of the app with its id, which the computer refuses by itself.
        if !wished && tx.bot(&at.bot)?.is_none() {
            tx.errands.extend(alone(at.clone(), *state));
        }
    }
    let app: Vec<BotId> = tx
        .sql
        .prepare("SELECT bot_id FROM app_bots JOIN live_bots USING (bot_id)")?
        .query_map([], |r| Ok(BotId(r.get(0)?)))?
        .collect::<Sql<_>>()?;
    let is_there = |bot: &BotId| standing.iter().any(|has| has.at.bot == *bot);
    for at in removed::held(tx)? {
        // The word that it is gone was lost.
        if !is_there(&at.bot) {
            tx.errands.push(Errand::Step(at, Step::Forget));
        }
    }
    for bot in app {
        if known.contains(&bot) && !is_there(&bot) && !changing::goes_on(tx, &bot)? {
            let what = "the computer does not have it, so it cannot work";
            tx.errands.push(Errand::Say(bot, what));
        }
    }
    Ok(())
}

/// What is asked of a bot of the space that the computer has in other places, so in another folder, with no
/// change of it open: an old copy of the store came back, or of what the computer keeps. One on its way there is
/// taken back. Any other is stopped, because it would work where the owner does not see it, and nobody deletes.
fn elsewhere(own: BotAt, has: BotAt, state: State, paused: bool) -> Errand {
    if state == State::Changing && has.generation == own.generation + 1 {
        let change = changing::NO_CHANGE;
        return Errand::Step(own, Step::Undo { change, paused });
    }
    Errand::Stop {
        at: has,
        changing: matches!(state, State::Held | State::Changing),
        elsewhere: true,
    }
}

/// Tells the owner's terminal of a bot, by its id alone.
pub(crate) fn say(bot: &BotId, what: &str) {
    eprintln!("foldbots-central: bot {:?}: {what}", bot.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Seed;
    use crate::clock::Clock;
    use crate::space::Facts;
    use crate::store::Store;

    fn a_space() -> (tempfile::TempDir, Store, Facts) {
        let lab = tempfile::tempdir().expect("a scratch folder");
        let path = lab.path().join("store/central.db");
        let mut store = Store::open(&path, Clock::system()).expect("a store");
        let space = Text::new("Casa").expect("short");
        let machine = Text::new("torre").expect("short");
        store.seed(&Seed::empty(space, machine)).expect("seeded");
        let facts = store.facts().expect("a space");
        (lab, store, facts)
    }

    /// Gives the space a bot of the app, of the file, or a wish for one.
    fn has(tx: &Tx<'_>, id: &str, what: &str) {
        let look = serde_json::json!({
            "shape": "cat", "color": "grape", "eyes": "moon",
            "mouth": "smile", "cheek": "spot", "temperament": "calm"
        });
        let look = serde_json::from_value(look).expect("a look");
        let bot = NewBot {
            id: &BotId(id.into()),
            name: id,
            role: "Convites",
            job: None,
            look: &look,
            space: &spaces::first(tx).expect("a space"),
        };
        let row = match what {
            "bot" | "paused" | "open" | "undone" | "removed" | "let go" => {
                "INSERT INTO app_bots
                   (bot_id, generation, folder, acts, publishes, strength)
                 VALUES (?1, 1, 'a', 'directly', 'asksToSend', 'fastest')"
            }
            "wish" | "off" => {
                "INSERT INTO wishes (bot_id, generation, client_id, device_name, command_id, command)
                 VALUES (?1, 1, 'client', 'phone', 'command', '{}')"
            }
            _ => "SELECT ?1",
        };
        if !matches!(what, "wish" | "off" | "nothing") {
            tx.add_bot(&bot).expect("added");
        }
        let mut row = tx.sql.prepare(row).expect("a row");
        row.query([id])
            .and_then(|mut rows| rows.next().map(drop))
            .expect("there");
        let change = |off: bool| {
            format!(
                "INSERT INTO changes (ord, bot_id, client_id, command_id, command, off)
                 VALUES (7, '{id}', 'client', 'command', '{{}}', {off})"
            )
        };
        let removed =
            format!("UPDATE bots SET removed_seq = 1, removed_at = 'then' WHERE bot_id = '{id}'");
        let more = match what {
            "off" => "UPDATE wishes SET off = TRUE".to_owned(),
            "paused" => "UPDATE bots SET paused = TRUE".to_owned(),
            "open" => change(false),
            "undone" => change(true),
            "removed" => removed,
            "let go" => format!("{removed}; UPDATE app_bots SET let_go = TRUE"),
            _ => return,
        };
        tx.sql.execute_batch(&more).expect("so");
    }

    /// The table of the crate's docs, each of its cells.
    #[test]
    fn what_the_two_ask_of_each_other_when_they_meet() {
        let at = || BotAt {
            bot: BotId("b".into()),
            generation: 1,
        };
        let (keep, bring) = (Errand::Keep(at()), Errand::BringBack(at()));
        let (undo, stop) = (Errand::TakeBack(at()), |changing| Errand::Stop {
            at: at(),
            changing,
            elsewhere: false,
        });
        let say = |what| Errand::Say(at().bot, what);
        let undoing = say("the computer is undoing it, so it cannot work");
        let lost = say("the computer does not have it, so it cannot work");
        let states = [
            None,
            Some(State::Held),
            Some(State::Kept),
            Some(State::Changing),
            Some(State::Leaving),
            Some(State::Undoing),
        ];
        let (first, second) = (Some(&stop(false)), Some(&stop(true)));
        let step = |step| Errand::Step(at(), step);
        let (rest, forget) = (step(Step::Rest), step(Step::Forget));
        let back = step(Step::Undo {
            change: 7,
            paused: false,
        });
        let (rest, forget, back) = (Some(&rest), Some(&forget), Some(&back));
        for (what, row) in [
            (
                "bot",
                [
                    Some(&lost),
                    Some(&keep),
                    None,
                    Some(&keep),
                    Some(&bring),
                    Some(&undoing),
                ],
            ),
            (
                "paused",
                [Some(&lost), rest, rest, rest, None, Some(&undoing)],
            ),
            // The errand of what a client waits for goes on by itself.
            ("open", [None; 6]),
            ("undone", [back; 6]),
            ("removed", [forget; 6]),
            // An old answer of the computer, or an old copy of what it holds.
            ("let go", [None, forget, forget, forget, forget, forget]),
            ("wish", [None; 6]),
            (
                "off",
                [Some(&undo), Some(&undo), first, second, first, Some(&undo)],
            ),
            (
                "nothing",
                [None, Some(&undo), first, second, first, Some(&undo)],
            ),
            ("file", [None; 6]),
        ] {
            for (state, asks) in states.into_iter().zip(row) {
                let (_lab, mut store, facts) = a_space();
                let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
                has(&tx, "b", what);
                let standing = state.map(|state| Standing { at: at(), state });
                let standing: Vec<_> = standing.into_iter().collect();
                compare(&mut tx, &standing, &[at().bot].into()).expect("compared");
                let asked: Vec<_> = tx.errands.iter().collect();
                let asks: Vec<_> = asks.into_iter().collect();
                assert_eq!(asked, asks, "the space has {what}, the computer {state:?}");
                // Of a wish that is off, what was kept after all leaves nothing.
                let kept = matches!(state, Some(State::Kept | State::Changing | State::Leaving));
                let wishes: i64 = tx
                    .sql
                    .query_row("SELECT count(*) FROM wishes", [], |r| r.get(0))
                    .expect("a count");
                let stays = what == "wish" || (what == "off" && !kept);
                assert_eq!(wishes, i64::from(stays), "{what} {state:?}");
            }
        }
    }

    /// The engine said it before it heard that the bot was removed, and its turn came after.
    #[test]
    fn nothing_is_taken_that_a_removed_bot_still_had_to_say() {
        use crate::engine::{Key, Refused, Report};
        let (_lab, mut store, facts) = a_space();
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        has(&tx, "b", "bot");
        has(&tx, "gone", "removed");
        for (bot, comes_to) in [("b", Ok(())), ("gone", Err(Refused::Unknown))] {
            let bot = BotId(bot.into());
            let channel = tx.channels_of(&bot).expect("read")[0].clone();
            let wrote = Report::Wrote {
                channel: channel.clone(),
                message: Key::parse(&bot.0).expect("a key"),
                offset: 0,
                text: "late".into(),
            };
            let (limits, timing) = Default::default();
            let took = crate::reports::take(&mut tx, (&limits, &timing), &bot, &wrote);
            assert_eq!(took.expect("no failure"), comes_to);
            let written = "SELECT count(*) FROM messages WHERE channel_id = ?1";
            let written: i64 = tx
                .sql
                .query_row(written, [&channel.0], |r| r.get(0))
                .expect("a count");
            assert_eq!(written, i64::from(comes_to.is_ok()));
        }
    }

    /// The computer said what it has, and then made one more. Nothing says that this one is missing.
    #[test]
    fn a_bot_made_after_the_computer_was_asked_is_not_missing() {
        let (_lab, mut store, facts) = a_space();
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        has(&tx, "old", "bot");
        has(&tx, "new", "bot");
        let old = BotId("old".into());
        compare(&mut tx, &[], &[old.clone()].into()).expect("compared");
        let lost = "the computer does not have it, so it cannot work";
        assert_eq!(tx.errands, [Errand::Say(old, lost)]);
    }
}
