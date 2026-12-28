//! What the owner does with a bot that is there: edits it, pauses and resumes it, and removes it. The crate's
//! docs say what the computer is asked of each, and when.

use crate::channels;
use crate::commands::{end_request, refused, rejected, settle};
use crate::computer::{BotAt, Make, NotChanged};
use crate::core::News;
use crate::engine::{Body, Moved};
use crate::errands::{Change, Changed, Errand, Step};
use crate::making::{
    app_bot, folder_refused, has_name, is_known, is_readable, kept, last_of, name_taken,
};
use crate::notices;
use crate::removed;
use crate::reports;
use crate::roll::Authorised;
use crate::routines;
use crate::space::{Tx, is_one_line, json, parse, signed, word};
use crate::tasks;
use client_contract::*;
use rusqlite::{OptionalExtension, params};

type Sql<T> = rusqlite::Result<T>;

fn accepted(already_applied: bool) -> Reply {
    Reply::CommandAccepted(CommandAccepted { already_applied })
}

/// What the computer is asked to do with a bot of the space, for a command that waits for it.
struct Asked {
    bot: BotId,
    client: ClientId,
    command: CommandId,
    what: Command,
    /// When, in milliseconds since 1970.
    at: i64,
}

const ASKED: &str = "SELECT bot_id, client_id, command_id, command, at FROM changes";

/// The number no change has.
pub(crate) const NO_CHANGE: i64 = 0;

/// Whether a bot of `bots` is asked to go to another folder, or is yet to be back from there. Nothing goes to it
/// meanwhile: it would be told, or answer, in one of the two folders and be in the other.
pub(crate) const IS_ON_ITS_WAY: &str = "EXISTS (SELECT 1 FROM changes
  WHERE changes.bot_id = bots.bot_id AND json_type(command, '$.folder') IS NOT NULL)";

fn read_asked(r: &rusqlite::Row<'_>) -> Sql<Asked> {
    Ok(Asked {
        bot: BotId(r.get("bot_id")?),
        client: ClientId(r.get("client_id")?),
        command: CommandId(r.get("command_id")?),
        what: parse(&r.get::<_, String>("command")?)?,
        at: r.get("at")?,
    })
}

/// The change the computer is asked for of this bot.
struct Row {
    change: i64,
    /// What the computer did for it is to be taken back.
    off: bool,
}

fn row(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<Row>> {
    let row = "SELECT ord, off FROM changes WHERE bot_id = ?1";
    let read = |r: &rusqlite::Row<'_>| {
        Ok(Row {
            change: r.get(0)?,
            off: r.get(1)?,
        })
    };
    tx.sql.query_row(row, [&bot.0], read).optional()
}

pub(crate) fn is_paused(tx: &Tx<'_>, bot: &BotId) -> Sql<bool> {
    let paused = "SELECT paused FROM bots WHERE bot_id = ?1";
    tx.sql.query_row(paused, [&bot.0], |r| r.get(0))
}

/// Tells the engine how the bot is to run now.
fn tell_engine(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    let news = match app_bot(tx, bot)? {
        Some(app) => News::Runs(app),
        None => News::Pauses(bot.clone(), is_paused(tx, bot)?),
    };
    tx.news.push(news);
    Ok(())
}

/// What the computer is asked so that it has a bot of the app as the space does: it runs, or it is stopped.
/// Nothing while it is asked for more than that, because the end of that says it.
fn settle_down(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    let Some(at) = kept(tx, bot)? else {
        return Ok(());
    };
    let paused = is_paused(tx, bot)?;
    let step = match row(tx, bot)? {
        Some(Row { off: false, .. }) => return Ok(()),
        Some(Row { change, .. }) => Step::Undo { change, paused },
        None if paused => Step::Rest,
        None => Step::Wake,
    };
    tx.errands.push(Errand::Step(at, step));
    Ok(())
}

// ---------- pause and resume ----------

/// Pauses a bot, or resumes it. The computer hears of it when it is in reach.
pub(crate) fn pause(tx: &mut Tx<'_>, bot: &BotId, paused: bool) -> Sql<Reply> {
    if !tx.facts.abilities.contains(&Ability::PauseBots) {
        return Ok(rejected(CommandRejection::NotOffered));
    }
    if tx.bot(bot)?.is_none() {
        return Ok(rejected(CommandRejection::NotFound));
    }
    if is_paused(tx, bot)? == paused {
        return Ok(accepted(true));
    }
    let set = "UPDATE bots SET paused = ?2 WHERE bot_id = ?1";
    tx.sql.execute(set, params![bot.0, paused])?;
    if paused {
        end_requests(tx, bot, None)?;
        drop_the_wordless(tx, bot)?;
        // What it did ends now, so that is not what it does when it is resumed.
        let idle = "UPDATE bots SET activity = ?2 WHERE bot_id = ?1 AND activity <> ?3";
        let (now, away) = (json(&BotActivity::Idle)?, json(&BotActivity::Paused)?);
        tx.sql.execute(idle, [&bot.0, &now, &away])?;
    } else {
        tx.deliver(bot, &Body::Resumed)?;
    }
    if let Some(bot) = tx.bot(bot)? {
        tx.emit(Event::BotChanged(BotChanged { bot }))?;
    }
    tasks::paused(tx, bot, paused)?;
    tell_engine(tx, bot)?;
    settle_down(tx, bot)?;
    Ok(accepted(false))
}

/// Nothing the owner allowed before is done after, and the task they stopped ends with it. What holds words of
/// theirs waits, as the messages do.
fn drop_the_wordless(tx: &Tx<'_>, bot: &BotId) -> Sql<()> {
    let answers = "DELETE FROM deliveries WHERE bot_id = ?1 AND (body = ?2
         OR json_extract(body, '$.Answer.answer')
            IN ('ApproveOnce', 'ApproveForSession', 'CancelTask'))";
    let resumed = json(&Body::Resumed)?;
    tx.sql.execute(answers, [&bot.0, &resumed]).map(drop)
}

/// The order of the deliveries, before their ids: each [`Body::Left`] and [`Body::Moved`], each [`Body::Stop`],
/// [`Body::Resumed`], the answers, and then each [`Body::Message`] and [`Body::GoOn`].
pub(crate) const ORDER: &str = r#"CASE
  WHEN substr(body, 1, 8) IN ('{"Left":', '{"Moved"') THEN 0
  WHEN substr(body, 1, 8) = '{"Stop":' THEN 1
  WHEN body = '"Resumed"' THEN 2
  WHEN substr(body, 1, 11) = '{"Message":' OR substr(body, 1, 8) = '{"GoOn":' THEN 4
  ELSE 3 END"#;

/// Ends what the bot asked and nobody answered, in one channel or in all.
pub(crate) fn end_requests(tx: &mut Tx<'_>, bot: &BotId, only: Option<&ChannelId>) -> Sql<()> {
    let open = tx
        .sql
        .prepare(
            "SELECT request_id, channel_id FROM requests
             WHERE bot_id = ?1 AND (?2 IS NULL OR channel_id = ?2) AND resolution IS NULL ORDER BY ord",
        )?
        .query_map(params![bot.0, only.map(|only| &only.0)], |r| {
            Ok((BotRequestId(r.get(0)?), ChannelId(r.get(1)?)))
        })?
        .collect::<Sql<Vec<_>>>()?;
    for (request, channel) in open {
        end_request(tx, &request, &channel, Resolution::TaskCancelled)?;
    }
    Ok(())
}

// ---------- an edit ----------

/// Whether the edit has the bot go to another folder. The one it is in is no other, and to choose that again
/// takes nothing from it.
fn goes_elsewhere(tx: &Tx<'_>, edit: &EditBot) -> Sql<bool> {
    let own = "SELECT folder FROM app_bots WHERE bot_id = ?1";
    let read = |r: &rusqlite::Row<'_>| r.get::<_, String>(0);
    let own = tx.sql.query_row(own, [&edit.bot_id.0], read).optional()?;
    Ok(match (&edit.folder, own) {
        (Some(FolderChoice::Use(UseFolder { path })), Some(own)) => path.0 != own,
        (Some(_), Some(_)) => true,
        _ => false,
    })
}

/// Why the service itself does not make this edit. One the bot has `gone` to its new folder for ended there
/// whatever it was at.
fn wrong_with(tx: &Tx<'_>, edit: &EditBot, gone: bool) -> Sql<Option<Reply>> {
    let offers = |ability| tx.facts.abilities.contains(&ability);
    if !offers(Ability::EditBots) {
        return Ok(Some(rejected(CommandRejection::NotOffered)));
    }
    let EditBot {
        bot_id,
        name,
        job,
        look,
        folder,
        acts,
        publishes,
        strength,
    } = edit;
    let unknown = matches!(folder, Some(FolderChoice::Unknown(_)))
        || matches!(acts, Some(Acts::Unknown(_)))
        || matches!(publishes, Some(Publishes::Unknown(_)))
        || matches!(strength, Some(Strength::Unknown(_)))
        || look.as_ref().is_some_and(|look| !is_known(look));
    let uses = matches!(folder, Some(FolderChoice::Use(_)));
    let not_offered = (folder.is_some() && !offers(Ability::ChangeFolder))
        || (uses && !offers(Ability::ExistingFolders))
        || (*acts == Some(Acts::AsksFirst) && !offers(Ability::AsksFirst))
        || (*publishes == Some(Publishes::OnItsOwn) && !offers(Ability::PublishOnItsOwn));
    let nothing = name.is_none()
        && job.is_none()
        && look.is_none()
        && folder.is_none()
        && acts.is_none()
        && publishes.is_none()
        && strength.is_none();
    let blank = name.as_ref().is_some_and(|name| is_blank(name))
        || job.as_ref().is_some_and(|job| !is_one_line(job));
    let reason = if unknown {
        CommandRejection::UnknownCommand
    } else if not_offered {
        CommandRejection::NotOffered
    } else if nothing || blank {
        CommandRejection::Invalid
    } else {
        let Some(bot) = tx.bot(bot_id)? else {
            return Ok(Some(rejected(CommandRejection::NotFound)));
        };
        if bot.made_in_file == Some(true) {
            CommandRejection::MadeInFile
        } else if (folder.is_some() || acts.is_some() || strength.is_some())
            && is_at_work(&bot.activity)
            && !gone
        {
            CommandRejection::BotWorking
        } else if let Some(name) = name
            && let Some(by) = has_name(tx, name, Some(bot_id))?
        {
            return Ok(Some(name_taken(by)));
        } else if uses && goes_elsewhere(tx, edit)? && notices::is_full(tx, bot_id)? {
            CommandRejection::NoticesFull
        } else {
            return Ok(None);
        }
    };
    Ok(Some(rejected(reason)))
}

fn is_at_work(activity: &BotActivity) -> bool {
    matches!(
        activity,
        BotActivity::Thinking
            | BotActivity::Working
            | BotActivity::Writing
            | BotActivity::AwaitingApproval
            | BotActivity::Asking
    )
}

/// An edit that is the service's alone, or a refusal of one.
pub(crate) fn edit(tx: &mut Tx<'_>, edit: &EditBot) -> Sql<Reply> {
    if let Some(refused) = wrong_with(tx, edit, false)? {
        return Ok(refused);
    }
    apply(tx, edit, None)?;
    Ok(accepted(false))
}

/// Writes all of an edit that nothing is wrong with, `went` when the computer has the bot in this other folder.
fn apply(tx: &mut Tx<'_>, edit: &EditBot, went: Option<(&FolderPath, &Asked)>) -> Sql<()> {
    let Some(before) = tx.bot(&edit.bot_id)? else {
        return Ok(());
    };
    let id = &edit.bot_id;
    let of_engine = app_bot(tx, id)?;
    let set = |column: &str, to: &str| {
        let set = format!("UPDATE bots SET {column} = ?2 WHERE bot_id = ?1");
        tx.sql.execute(&set, [&id.0, to]).map(drop)
    };
    if let Some(name) = &edit.name {
        set("name", name)?;
    }
    if let Some(job) = &edit.job {
        set("job", job)?;
        // Without words of the owner's own, the job is what they are.
        if before.job.as_deref() == Some(before.role.as_str()) {
            set("role", job)?;
        }
    }
    if let Some(look) = &edit.look {
        set("look", &json(look)?)?;
    }
    let works = [
        ("acts", edit.acts.as_ref().map(word).transpose()?),
        ("publishes", edit.publishes.as_ref().map(word).transpose()?),
        ("strength", edit.strength.as_ref().map(word).transpose()?),
    ];
    for (column, to) in works {
        if let Some(to) = to {
            let set = format!("UPDATE app_bots SET {column} = ?2 WHERE bot_id = ?1");
            tx.sql.execute(&set, [&id.0, &to])?;
        }
    }
    if let Some((folder, asked)) = went {
        start_over(tx, edit, folder, asked)?;
    }
    if let Some(bot) = tx.bot(id)?
        && bot != before
    {
        tx.emit(Event::BotChanged(BotChanged { bot }))?;
    }
    if app_bot(tx, id)? != of_engine {
        tell_engine(tx, id)?;
    }
    Ok(())
}

/// The bot is in the folder `to` from here on, with nothing of what it heard, did or asked until now. What the
/// owner wrote to it and it did not get waits for it there. The conversation stays.
fn start_over(tx: &mut Tx<'_>, edit: &EditBot, to: &FolderPath, asked: &Asked) -> Sql<()> {
    let bot = &edit.bot_id;
    let Some(before) = app_bot(tx, bot)? else {
        return Ok(());
    };
    if matches!(edit.folder, Some(FolderChoice::Use(_))) {
        let name = "SELECT name FROM devices WHERE client_id = ?1";
        let read = |r: &rusqlite::Row<'_>| r.get::<_, String>(0);
        let name = tx.sql.query_row(name, [&asked.client.0], read)?;
        // There is room: that was looked at before.
        notices::leave(tx, bot, (&asked.client, &name), &last_of(to))?.ok();
    }
    end_requests(tx, bot, None)?;
    reports::stop_writing(tx, bot, None)?;
    drop_the_wordless(tx, bot)?;
    if is_at_work(&reports::activity(tx, bot)?) {
        // All that changes is told at once, by whoever has the edit.
        let idle = "UPDATE bots SET activity = ?2 WHERE bot_id = ?1";
        tx.sql.execute(idle, [&bot.0, &json(&BotActivity::Idle)?])?;
    }
    let (channels, left) = channels::start_over(tx, bot)?;
    let now = "UPDATE app_bots SET folder = ?2, generation = ?3 WHERE bot_id = ?1";
    let next = signed(before.generation + 1);
    tx.sql.execute(now, params![bot.0, to.0, next])?;
    let moved = Moved {
        generation: before.generation,
        folder: before.folder,
        channels,
        left,
        since: asked.at,
    };
    tx.deliver(bot, &Body::Moved(moved))
}

// ---------- what the computer is asked ----------

/// How an edit or a removal goes on.
pub(crate) enum Goes {
    /// The computer has no part in it, or it is refused.
    Now,
    /// Once the computer did its part.
    Asks(BotId),
    /// It would, and the computer is asked for something else of the bot.
    Not(CommandRejection),
}

/// Whether this edit or removal takes the computer.
pub(crate) fn goes(tx: &Tx<'_>, command: &Command) -> Sql<Goes> {
    let bot = match command {
        Command::EditBot(edit) => {
            if edit.publishes.is_none() && edit.folder.is_none()
                || wrong_with(tx, edit, false)?.is_some()
            {
                return Ok(Goes::Now);
            }
            let own = own_publishes(tx, &edit.bot_id)?;
            let same = edit.publishes.as_ref().is_none_or(|to| own == *to);
            if same && !goes_elsewhere(tx, edit)? {
                return Ok(Goes::Now);
            }
            &edit.bot_id
        }
        Command::RemoveBot(remove) if cannot_go(tx, &remove.bot_id)?.is_none() => &remove.bot_id,
        _ => return Ok(Goes::Now),
    };
    Ok(match row(tx, bot)? {
        None => Goes::Asks(bot.clone()),
        Some(Row { off: false, .. }) => Goes::Not(CommandRejection::Busy),
        Some(_) => Goes::Not(CommandRejection::ComputerUnreachable),
    })
}

fn own_publishes(tx: &Tx<'_>, bot: &BotId) -> Sql<Publishes> {
    let own = "SELECT publishes FROM app_bots WHERE bot_id = ?1";
    let own: String = tx.sql.query_row(own, [&bot.0], |r| r.get(0))?;
    crate::space::named(&own)
}

/// Writes what the computer is asked, and asks it once that is on the disk.
pub(crate) fn ask(
    tx: &mut Tx<'_>,
    device: &Authorised,
    id: &CommandId,
    bot: &BotId,
    command: &Command,
) -> Sql<()> {
    tx.sql.execute(
        "INSERT INTO changes (bot_id, client_id, command_id, command, at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![bot.0, device.client.0, id.0, json(command)?, tx.now.0],
    )?;
    tasks::excuse(tx, bot)?;
    let errand = errand(tx, bot, command)?;
    tx.errands.extend(errand);
    Ok(())
}

fn errand(tx: &Tx<'_>, bot: &BotId, command: &Command) -> Sql<Option<Errand>> {
    let Some(at) = kept(tx, bot)? else {
        return Ok(None);
    };
    let what = match command {
        Command::EditBot(edit) => {
            let publishes = match &edit.publishes {
                Some(publishes) => publishes.clone(),
                None => own_publishes(tx, bot)?,
            };
            match &edit.folder {
                Some(folder) if goes_elsewhere(tx, edit)? => Change::Goes(Box::new(Make {
                    at: BotAt {
                        bot: bot.clone(),
                        generation: at.generation + 1,
                    },
                    folder: folder.clone(),
                    publishes,
                })),
                _ => Change::Publishes(publishes),
            }
        }
        _ => Change::Stops,
    };
    Ok(Some(Errand::Change(at, what)))
}

/// Whether the command of a client waits for what the computer is asked.
pub(crate) fn of(tx: &Tx<'_>, client: &ClientId, command: &CommandId) -> Sql<Option<BotId>> {
    let bot = "SELECT bot_id FROM changes WHERE client_id = ?1 AND command_id = ?2 AND NOT off";
    tx.sql
        .query_row(bot, [&client.0, &command.0], |r| Ok(BotId(r.get(0)?)))
        .optional()
}

/// Asks the computer again for each change that the last run heard nothing of.
pub(crate) fn go_on(tx: &mut Tx<'_>) -> Sql<()> {
    let open = tx
        .sql
        .prepare(&format!("{ASKED} WHERE NOT off ORDER BY ord"))?
        .query_map([], read_asked)?
        .collect::<Sql<Vec<_>>>()?;
    for asked in open {
        match errand(tx, &asked.bot, &asked.what)? {
            Some(errand) => tx.errands.push(errand),
            // The owner's file took it over.
            None => drop(finish(tx, &asked.bot, None)?),
        }
    }
    Ok(())
}

/// Ends every open change of a device that is no longer authorised, as if the computer had not answered.
pub(crate) fn end_those_of_the_gone(tx: &mut Tx<'_>) -> Sql<()> {
    let gone = tx
        .sql
        .prepare(&format!(
            "{ASKED} WHERE NOT off AND client_id NOT IN
               (SELECT client_id FROM devices WHERE gone IS NULL) ORDER BY ord"
        ))?
        .query_map([], read_asked)?
        .collect::<Sql<Vec<_>>>()?;
    for asked in gone {
        finish(tx, &asked.bot, None)?;
    }
    Ok(())
}

/// What the computer said of a change. `None` when it said nothing in the time it has.
pub(crate) type Came = Option<Changed>;

/// Writes what the computer's answer comes to, with the events and the answer to the command. **This is the
/// moment it happened.** No answer when the change is over already.
pub(crate) fn finish(tx: &mut Tx<'_>, bot: &BotId, came: Came) -> Sql<Option<Reply>> {
    let asked = tx
        .sql
        .query_row(
            &format!("{ASKED} WHERE bot_id = ?1 AND NOT off"),
            [&bot.0],
            read_asked,
        )
        .optional()?;
    let Some(asked) = asked else {
        return Ok(None);
    };
    let went = match &came {
        Some(Ok(folder)) => folder.clone().filter(is_readable),
        _ => None,
    };
    let wrong = match came {
        // What was right when it was asked for may not be so any more.
        Some(Ok(_)) => match &asked.what {
            // A path no client could read is no answer. It could be the real one.
            Command::EditBot(edit) if went.is_none() && goes_elsewhere(tx, edit)? => {
                Some(rejected(CommandRejection::ComputerUnreachable))
            }
            Command::EditBot(edit) => wrong_with(tx, edit, went.is_some())?,
            _ => cannot_go(tx, bot)?,
        },
        Some(Err(NotChanged::Folder { problem, bot })) => Some(folder_refused(tx, problem, bot)?),
        Some(Err(NotChanged::Full)) => Some(rejected(CommandRejection::ComputerFull)),
        Some(Err(NotChanged::LoginMayNotPublish)) => {
            Some(rejected(CommandRejection::LoginMayNotPublish))
        }
        Some(Err(NotChanged::Cannot)) | None => {
            Some(rejected(CommandRejection::ComputerUnreachable))
        }
    };
    let reply = match wrong {
        Some(reply) => {
            if kept(tx, bot)?.is_some() {
                let off = "UPDATE changes SET off = TRUE WHERE bot_id = ?1";
                tx.sql.execute(off, [&bot.0])?;
                settle_down(tx, bot)?;
            } else {
                forget(tx, bot)?;
            }
            reply
        }
        None => {
            forget(tx, bot)?;
            match &asked.what {
                Command::EditBot(edit) => {
                    apply(tx, edit, went.as_ref().map(|to| (to, &asked)))?;
                    settle_down(tx, bot)?;
                }
                _ => take_out(tx, bot)?,
            }
            accepted(false)
        }
    };
    settle(tx, &asked.client, &asked.command, &reply)?;
    Ok(Some(reply))
}

/// The computer took back what it did for this change.
pub(crate) fn undone(tx: &mut Tx<'_>, change: i64) -> Sql<bool> {
    let gone = "DELETE FROM changes WHERE ord = ?1 AND off RETURNING *";
    let gone = tx.sql.query_row(gone, [change], read_asked).optional()?;
    let Some(gone) = gone else { return Ok(false) };
    // The computer may have stopped it in a turn, and the engine then holds what waited behind that one, also
    // when nobody told it to: see [`Engine::deliver`](crate::engine::Engine::deliver).
    let stops = match &gone.what {
        Command::EditBot(edit) => edit.folder.is_some(),
        _ => true,
    };
    // The word wakes who hands over what waited for the change too. A paused bot gets nothing before it resumes.
    if stops && !is_paused(tx, &gone.bot)? {
        tx.deliver(&gone.bot, &Body::Resumed)?;
        if tx.facts.tasks {
            tasks::go_on(tx)?;
        }
    }
    Ok(true)
}

/// The change is over on both sides. What waited for it goes to the bot now: see [`IS_ON_ITS_WAY`].
fn forget(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    tx.wake.insert(bot.clone());
    let gone = "DELETE FROM changes WHERE bot_id = ?1";
    tx.sql.execute(gone, [&bot.0]).map(drop)
}

/// Asks for what a bot of the space has a change for that is not over, when the two meet, and says whether it
/// has one. The errand of one that is open goes on by itself.
pub(crate) fn goes_on(tx: &mut Tx<'_>, bot: &BotId) -> Sql<bool> {
    let has = row(tx, bot)?.is_some();
    if has {
        settle_down(tx, bot)?;
    }
    Ok(has)
}

// ---------- a removal ----------

/// Why the service itself does not remove this bot, or that it did.
fn cannot_go(tx: &Tx<'_>, bot: &BotId) -> Sql<Option<Reply>> {
    if !tx.facts.abilities.contains(&Ability::RemoveBots) {
        return Ok(Some(rejected(CommandRejection::NotOffered)));
    }
    Ok(match tx.bot(bot)? {
        Some(bot) if bot.made_in_file == Some(true) => {
            Some(refused(CommandRejection::MadeInFile, None, None))
        }
        Some(_) => None,
        None if removed::is_removed(tx, bot)? => Some(accepted(true)),
        None => Some(rejected(CommandRejection::NotFound)),
    })
}

/// A removal that the computer has no part in: it is refused, or was done before.
pub(crate) fn remove(tx: &Tx<'_>, remove: &RemoveBot) -> Sql<Reply> {
    let answer = cannot_go(tx, &remove.bot_id)?;
    Ok(answer.unwrap_or_else(|| rejected(CommandRejection::Busy)))
}

/// Takes a stopped bot out of the space, for good. What it wrote stays, and what waited for it is dropped.
fn take_out(tx: &mut Tx<'_>, bot: &BotId) -> Sql<()> {
    let (app, at) = (app_bot(tx, bot)?, kept(tx, bot)?);
    routines::leave(tx, bot)?;
    tasks::leave(tx, bot, None)?;
    end_requests(tx, bot, None)?;
    reports::stop_writing(tx, bot, None)?;
    let waiting = "DELETE FROM deliveries WHERE bot_id = ?1";
    tx.sql.execute(waiting, [&bot.0])?;
    let shared = removed::leave_space(tx, bot)?;
    if let Some(bot) = removed::removed(tx, bot)? {
        tx.emit(Event::BotRemoved(BotRemoved { bot }))?;
    }
    for channel in shared {
        let channel = tx.channel(&channel)?;
        tx.emit(Event::ChannelChanged(ChannelChanged { channel }))?;
    }
    tx.news.extend(app.map(News::Leaves));
    tx.errands
        .extend(at.map(|at| Errand::Step(at, Step::Forget)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which goes first, and in which channel each waits, is read from the text the store keeps.
    #[test]
    fn a_delivery_has_its_place_and_its_channel_by_its_text() {
        use crate::engine::{Answer, GoOn, Key, Turn};
        let channel = || ChannelId("c".into());
        let message = || MessageId("m".into());
        let sql = rusqlite::Connection::open_in_memory().expect("a store");
        let read = format!(
            "SELECT {ORDER}, {} FROM (SELECT ?1 AS body)",
            crate::space::OF_CHANNEL
        );
        let bodies = [
            (Body::Left { channel: channel() }, None),
            (
                Body::Moved(Moved {
                    generation: 1,
                    folder: FolderPath("a".into()),
                    channels: vec![],
                    left: vec![channel()],
                    since: 0,
                }),
                None,
            ),
            (
                Body::Stop {
                    channel: channel(),
                    turn: Turn::first(message()),
                },
                Some("c"),
            ),
            (Body::Resumed, None),
            (
                Body::Answer {
                    channel: channel(),
                    request: Key::parse("k").expect("a key"),
                    answer: Answer::Deny,
                },
                Some("c"),
            ),
            (
                Body::Message {
                    channel: channel(),
                    message: message(),
                    text: "hi".into(),
                    shared: None,
                },
                Some("c"),
            ),
            (
                Body::GoOn(GoOn {
                    channel: channel(),
                    turn: Turn {
                        message: message(),
                        attempt: 2,
                    },
                    request: "hi".into(),
                    steps: vec![],
                }),
                Some("c"),
            ),
        ];
        let places = bodies.map(|(body, of)| {
            let text = json(&body).expect("text");
            let row =
                |r: &rusqlite::Row<'_>| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?));
            let (place, channel) = sql.query_row(&read, [text], row).expect("a row");
            assert_eq!(channel.as_deref(), of, "{body:?}");
            place
        });
        assert_eq!(places, [0, 0, 1, 2, 3, 4, 4]);
    }
}
