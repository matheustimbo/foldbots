//! The owner's spaces: which there are, and what each command does to them. The crate's docs say the rules.

use crate::commands::{accepted, rejected};
use crate::names;
use crate::space::{Tx, fits, new_id};
use client_contract::bounds::SPACES_MAX;
use client_contract::*;
use rusqlite::OptionalExtension;

type Sql<T> = rusqlite::Result<T>;

/// The channels that are the own conversation of a removed bot. It left every other.
pub(crate) const OF_REMOVED_BOTS: &str =
    "SELECT channel_id FROM channel_bots JOIN bots USING (bot_id)
     WHERE removed_at IS NOT NULL";

/// Every space, the one made first first.
pub(crate) fn all(tx: &Tx<'_>) -> Sql<Vec<Space>> {
    tx.sql
        .prepare("SELECT space_id, name FROM spaces ORDER BY ord")?
        .query_map([], |r| {
            Ok(Space {
                space_id: SpaceId(r.get(0)?),
                name: fits(Text::new(r.get::<_, String>(1)?))?,
            })
        })?
        .collect()
}

/// The first space of those there are: that of the bots of the file.
pub(crate) fn first(tx: &Tx<'_>) -> Sql<SpaceId> {
    let first = "SELECT space_id FROM spaces ORDER BY ord LIMIT 1";
    tx.sql.query_row(first, [], |r| Ok(SpaceId(r.get(0)?)))
}

pub(crate) fn exists(tx: &Tx<'_>, space: &SpaceId) -> Sql<bool> {
    let there = "SELECT 1 FROM spaces WHERE space_id = ?1";
    let there = tx.sql.query_row(there, [&space.0], |_| Ok(())).optional()?;
    Ok(there.is_some())
}

/// Whether another space than `but` has the name, whatever its capitals, accents, and extra spaces.
fn has_name(tx: &Tx<'_>, name: &str, but: Option<&SpaceId>) -> Sql<bool> {
    let key = names::key(name);
    let same = |space: &Space| but != Some(&space.space_id) && names::key(&space.name) == key;
    Ok(all(tx)?.iter().any(same))
}

/// Tells every client the whole list.
fn tell(tx: &mut Tx<'_>) -> Sql<()> {
    let spaces = fits(List::new(all(tx)?))?;
    tx.emit(Event::SpacesChanged(SpacesChanged { spaces }))
        .map(drop)
}

pub(crate) fn make(tx: &mut Tx<'_>, make: &MakeSpace) -> Sql<Reply> {
    if is_blank(&make.name) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if has_name(tx, &make.name, None)? {
        return Ok(rejected(CommandRejection::NameTaken));
    }
    if all(tx)?.len() >= SPACES_MAX {
        return Ok(rejected(CommandRejection::TooMany));
    }
    let space_id = SpaceId(new_id("sp"));
    tx.sql.execute(
        "INSERT INTO spaces (space_id, name) VALUES (?1, ?2)",
        [&space_id.0, make.name.as_str()],
    )?;
    tell(tx)?;
    Ok(Reply::SpaceMade(SpaceMade { space_id }))
}

pub(crate) fn rename(tx: &mut Tx<'_>, rename: &RenameSpace) -> Sql<Reply> {
    let spaces = all(tx)?;
    let Some(space) = spaces.iter().find(|s| s.space_id == rename.space_id) else {
        return Ok(rejected(CommandRejection::NotFound));
    };
    if is_blank(&rename.name) {
        return Ok(rejected(CommandRejection::Invalid));
    }
    if space.name != rename.name {
        if has_name(tx, &rename.name, Some(&space.space_id))? {
            return Ok(rejected(CommandRejection::NameTaken));
        }
        tx.sql.execute(
            "UPDATE spaces SET name = ?2 WHERE space_id = ?1",
            [&space.space_id.0, rename.name.as_str()],
        )?;
        tell(tx)?;
    }
    Ok(accepted(false))
}

/// Whether a bot or a channel is in the space, but for the removed bots and their conversations. A store can
/// be filled with a bot that is in no channel ([`Seed`](crate::Seed)), so the channels do not say it all.
fn is_in_use(tx: &Tx<'_>, space: &SpaceId) -> Sql<bool> {
    let used = format!(
        "SELECT EXISTS (SELECT 1 FROM bots WHERE space_id = ?1 AND removed_at IS NULL)
             OR EXISTS (SELECT 1 FROM channels
                        WHERE space_id = ?1 AND channel_id NOT IN ({OF_REMOVED_BOTS}))"
    );
    tx.sql.query_row(&used, [&space.0], |r| r.get(0))
}

pub(crate) fn remove(tx: &mut Tx<'_>, remove: &RemoveSpace) -> Sql<Reply> {
    let gone = &remove.space_id;
    if !exists(tx, gone)? {
        return Ok(rejected(CommandRejection::NotFound));
    }
    let others = all(tx)?;
    let first = others.iter().find(|space| space.space_id != *gone);
    let (Some(first), false) = (first, is_in_use(tx, gone)?) else {
        return Ok(rejected(CommandRejection::SpaceNotEmpty));
    };
    // What is left in it is of removed bots.
    for table in ["bots", "channels"] {
        let moves = format!("UPDATE {table} SET space_id = ?2 WHERE space_id = ?1");
        tx.sql.execute(&moves, [&gone.0, &first.space_id.0])?;
    }
    tx.sql
        .execute("DELETE FROM spaces WHERE space_id = ?1", [&gone.0])?;
    tell(tx)?;
    Ok(accepted(false))
}
