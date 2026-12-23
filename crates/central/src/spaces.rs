//! The owner's spaces: which there are, and what each command does to them. The crate's docs say the rules.

use crate::space::{Tx, fits};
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
