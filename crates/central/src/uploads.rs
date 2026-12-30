//! Pictures awaiting an owner's post. Only the uploading device can spend the
//! reference. All of a post's references are checked before any is consumed.

use crate::limits::Limits;
use crate::space::{Tx, fits, json, new_id, parse};
use client_contract::*;
use rusqlite::{OptionalExtension, Result, params};
use sha2::{Digest, Sha256};
use tokio::sync::OwnedSemaphorePermit;

/// What all files take, those that wait for their message among them.
pub const HELD: &str = "SELECT coalesce(sum(size),0) + (SELECT coalesce(sum(length(bytes)),0) FROM uploads) FROM file_bytes";

/// Keeps one for its device. None when there is no room.
pub fn save(
    tx: &mut Tx<'_>,
    limits: &Limits,
    device: i64,
    picture: Picture,
    bytes: Vec<u8>,
) -> Result<Option<AttachmentRef>> {
    let count: i64 = tx
        .sql
        .query_row("SELECT count(*) FROM uploads", [], |r| r.get(0))?;
    let used: i64 = tx.sql.query_row(HELD, [], |r| r.get(0))?;
    if tx.full || used.unsigned_abs() + bytes.len() as u64 > limits.files_bytes {
        return Ok(None);
    }
    if count >= limits.uploads_waiting as i64 {
        // What a send that failed left behind keeps nobody out for long. A newer one may be of a message about to go.
        let left = tx
            .age
            .saturating_sub(crate::clock::millis(limits.upload_kept));
        let oldest =
            "DELETE FROM uploads WHERE rowid = (SELECT min(rowid) FROM uploads) AND since <= ?1";
        if tx.sql.execute(oldest, [left])? == 0 {
            return Ok(None);
        }
    }
    let reference = AttachmentRef {
        attachment_id: AttachmentId(new_id("file")),
        media_type: picture.media_type.clone(),
        size_bytes: picture.size_bytes,
        sha256: fits(Text::new(
            Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
        ))?,
    };
    tx.sql.execute(
        "INSERT INTO uploads VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            reference.attachment_id.0,
            device,
            tx.age,
            json(&reference)?,
            json(&picture)?,
            bytes
        ],
    )?;
    tx.tell_full(limits.stored_bytes)?;
    Ok(Some(reference))
}

/// Why a message may not carry these, or none. Nothing is spent yet.
pub fn check(
    tx: &Tx<'_>,
    limits: &Limits,
    device: i64,
    refs: &[AttachmentRef],
) -> Result<Option<CommandRejection>> {
    for (i, attachment) in refs.iter().enumerate() {
        let id = &attachment.attachment_id;
        if refs[..i].iter().any(|a| a.attachment_id == *id) {
            return Ok(Some(CommandRejection::Invalid));
        }
        let known: Option<String> = tx
            .sql
            .query_row(
                "SELECT reference FROM uploads WHERE id=?1 AND device=?2 AND since>?3",
                params![id.0, device, over(tx.age, limits)],
                |r| r.get(0),
            )
            .optional()?;
        if known
            .map(|s| parse::<AttachmentRef>(&s))
            .transpose()?
            .as_ref()
            != Some(attachment)
        {
            return Ok(Some(CommandRejection::NotFound));
        }
    }
    Ok(None)
}

/// Those that came before this are not to be used any more.
pub fn over(age: i64, limits: &Limits) -> i64 {
    age.saturating_sub(crate::clock::millis(limits.upload_life))
}

/// Those of a device that left go with it.
pub fn leave_with(tx: &Tx<'_>, client: &str) -> Result<()> {
    let these =
        "DELETE FROM uploads WHERE device IN (SELECT ord FROM devices WHERE client_id = ?1)";
    tx.sql.execute(these, [client]).map(drop)
}

/// Moves them into the message, in the transaction that writes it.
pub fn attach(tx: &Tx<'_>, ord: i64, refs: &[AttachmentRef], start: usize) -> Result<()> {
    for (i, reference) in refs.iter().enumerate() {
        let id = &reference.attachment_id.0;
        tx.sql.execute(
            "INSERT INTO files(file_id,message_ord,at,length,since,state,picture)
            SELECT id,?2,?3,1,since,'ready',picture FROM uploads WHERE id=?1",
            params![id, ord, (start + i) as i64],
        )?;
        tx.sql.execute(
            "INSERT INTO file_bytes SELECT ?2,length(bytes),bytes FROM uploads WHERE id=?1",
            params![id, tx.sql.last_insert_rowid()],
        )?;
        tx.sql.execute("DELETE FROM uploads WHERE id=?1", [id])?;
    }
    Ok(())
}

/// The pictures of a message of the owner's, for as long as the engine has them.
#[derive(Default)]
pub struct Pictures {
    pub(crate) all: Vec<Vec<u8>>,
    pub(crate) _place: Option<OwnedSemaphorePermit>,
}

impl std::ops::Deref for Pictures {
    type Target = [Vec<u8>];

    fn deref(&self) -> &Self::Target {
        &self.all
    }
}

pub fn has_pictures(sql: &rusqlite::Connection, id: &MessageId) -> Result<bool> {
    let has = "SELECT EXISTS (SELECT 1 FROM messages m JOIN files f ON m.ord = f.message_ord
               WHERE m.message_id = ?1 AND m.bot_id IS NULL)";
    sql.query_row(has, [&id.0], |r| r.get(0))
}

/// Those pictures, in its order.
pub fn pictures(sql: &rusqlite::Connection, id: &MessageId) -> Result<Vec<Vec<u8>>> {
    sql.prepare("SELECT bytes FROM messages m JOIN files f ON m.ord=f.message_ord JOIN file_bytes b ON b.ord=f.ord
        WHERE m.message_id=?1 AND m.bot_id IS NULL ORDER BY f.ord")?
        .query_map([&id.0],|r| r.get(0))?.collect()
}
