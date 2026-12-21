//! The store: one SQLite file, opened by one process.
//!
//! This module holds the file's rules, the schema, and its migrations. What the rows mean is in
//! `space.rs` and the modules beside it.

use crate::clock::Clock;
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use rustix::fs::OFlags;
use std::fs::{DirBuilder, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Marks the file as this service's, in SQLite's `application_id`: "FBct".
const APPLICATION_ID: i32 = 0x4642_6374;

/// The schema, one step per version. A step that shipped never changes: a change to the schema
/// is a new step at the end. `user_version` holds how many a file has had.
const MIGRATIONS: &[&str] = &[include_str!("schema/001.sql")];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the store's path must be absolute: {0}")]
    NotAbsolute(PathBuf),
    #[error("{path}: {why}")]
    Unsafe { path: PathBuf, why: &'static str },
    #[error("{0}: another process has the store open")]
    InUse(PathBuf),
    #[error("{0} is not a store of this service")]
    NotAStore(PathBuf),
    #[error("the store has schema version {found}, newer than this build's {newest}")]
    Newer { found: i64, newest: i64 },
    #[error("the store already holds a space")]
    AlreadySeeded,
    #[error("the seed is not a valid space: {0}")]
    BadSeed(&'static str),
    #[error("the store holds no space yet")]
    Empty,
    #[error("the store: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the store: {0}")]
    Io(#[from] io::Error),
}

/// The open store. Whoever holds it is the only one: the file stays locked until it drops.
pub struct Store {
    pub(crate) sql: Connection,
    pub(crate) clock: Clock,
}

impl Store {
    /// Opens the store at `path`, creating it when it is missing, and brings its schema up to
    /// this build's.
    ///
    /// The file and its folder belong to this process's user and are closed to everyone else;
    /// a folder that is missing is created so. A file that is a symlink, a file or a folder of
    /// someone else, or one open to others, is refused. The way to the folder may pass a link:
    /// it is resolved once, and the rules hold for the folder it ends at.
    pub fn open(path: &Path, clock: Clock) -> Result<Self, StoreError> {
        let path = &prepare_file(path)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut sql = Connection::open_with_flags(path, flags)?;
        // Another process holding the file is an error to report, not to wait for.
        sql.busy_timeout(std::time::Duration::ZERO)?;
        let named = |e: rusqlite::Error| match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                StoreError::InUse(path.to_owned())
            }
            Some(rusqlite::ErrorCode::NotADatabase) => StoreError::NotAStore(path.to_owned()),
            _ => StoreError::Sql(e),
        };
        // Exclusive before WAL: the lock is then held from the first read until the connection
        // closes, and SQLite keeps the WAL's index in memory instead of a shared file.
        sql.pragma_update_and_check(None, "locking_mode", "exclusive", |_| Ok(()))
            .map_err(named)?;
        sql.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))
            .map_err(named)?;
        // A commit is on the disk before the service answers for it.
        sql.pragma_update(None, "synchronous", "full")?;
        sql.pragma_update(None, "foreign_keys", true)?;
        sql.pragma_update(None, "trusted_schema", false)?;
        sql.execute_batch("BEGIN EXCLUSIVE; COMMIT")
            .map_err(named)?;

        let application: i32 = sql.pragma_query_value(None, "application_id", |r| r.get(0))?;
        let tables: i64 = sql.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        match (application, tables) {
            (APPLICATION_ID, _) => {}
            (0, 0) => sql.pragma_update(None, "application_id", APPLICATION_ID)?,
            _ => return Err(StoreError::NotAStore(path.to_owned())),
        }
        migrate(&mut sql, MIGRATIONS)?;
        Ok(Self { sql, clock })
    }

    pub(crate) fn begin(&mut self) -> rusqlite::Result<Transaction<'_>> {
        self.sql
            .transaction_with_behavior(TransactionBehavior::Immediate)
    }

    /// Whether the store holds a space.
    pub fn has_space(&self) -> Result<bool, StoreError> {
        Ok(self
            .sql
            .query_row("SELECT count(*) FROM space", [], |r| r.get::<_, i64>(0))?
            > 0)
    }
}

/// Runs the steps the file has not had, each with its version in one transaction, so a crash
/// leaves the file at a whole version.
fn migrate(sql: &mut Connection, steps: &[&str]) -> Result<(), StoreError> {
    let newest = steps.len() as i64;
    let found: i64 = sql.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let Some(rest) = usize::try_from(found).ok().and_then(|n| steps.get(n..)) else {
        return Err(StoreError::Newer { found, newest });
    };
    for (version, step) in (found + 1..).zip(rest) {
        let tx = sql.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(step)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

/// Makes the folder and the file when they are missing, and refuses ones that are not this
/// user's alone. Returns the path with no link in it. SQLite gives its WAL the file's own mode.
fn prepare_file(path: &Path) -> Result<PathBuf, StoreError> {
    let (true, Some(folder), Some(name)) = (path.is_absolute(), path.parent(), path.file_name())
    else {
        return Err(StoreError::NotAbsolute(path.to_owned()));
    };
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let owned = |path: &Path, found: &std::fs::Metadata| {
        let why = if found.uid() != rustix::process::geteuid().as_raw() {
            "belongs to another user"
        } else if found.mode() & 0o077 != 0 {
            "is open to other users: allow it to its owner alone (chmod go=)"
        } else {
            return Ok(());
        };
        Err(StoreError::Unsafe {
            path: path.to_owned(),
            why,
        })
    };
    let folder = &std::fs::canonicalize(folder)?;
    owned(folder, &std::fs::metadata(folder)?)?;
    let path = &folder.join(name);
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(flags.bits() as i32)
        .open(path)?;
    let found = file.metadata()?;
    if !found.is_file() {
        return Err(StoreError::Unsafe {
            path: path.to_owned(),
            why: "is not a regular file",
        });
    }
    owned(path, &found)?;
    Ok(path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    struct Lab(tempfile::TempDir);

    impl Lab {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap_or_else(|e| panic!("{e}")))
        }
        fn path(&self) -> PathBuf {
            self.0.path().join("store/central.db")
        }
        fn open(&self) -> Result<Store, StoreError> {
            Store::open(&self.path(), Clock::system())
        }
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).expect("stat").mode() & 0o777
    }

    #[test]
    fn a_new_store_is_its_owners_alone_and_opens_again() {
        let lab = Lab::new();
        let store = lab.open().expect("a new store");
        assert!(!store.has_space().expect("asked"));
        assert_eq!(mode(&lab.path()), 0o600);
        assert_eq!(mode(&lab.path().with_extension("db-wal")), 0o600);
        assert_eq!(mode(lab.path().parent().expect("a folder")), 0o700);
        drop(store);
        lab.open().expect("the same store again");
    }

    #[test]
    fn a_store_open_once_is_not_opened_twice() {
        let lab = Lab::new();
        let held = lab.open().expect("a new store");
        assert!(matches!(lab.open(), Err(StoreError::InUse(_))));
        drop(held);
        lab.open().expect("free again");
    }

    #[test]
    fn a_store_open_to_others_or_reached_by_a_link_is_refused() {
        let lab = Lab::new();
        drop(lab.open().expect("a new store"));
        let chmod = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        };
        chmod(&lab.path(), 0o640);
        assert!(matches!(lab.open(), Err(StoreError::Unsafe { .. })));
        chmod(&lab.path(), 0o600);
        let folder = lab.path().parent().expect("a folder").to_owned();
        chmod(&folder, 0o755);
        assert!(matches!(lab.open(), Err(StoreError::Unsafe { .. })));
        chmod(&folder, 0o700);
        let link = folder.join("link.db");
        symlink(lab.path(), &link).expect("link");
        assert!(Store::open(&link, Clock::system()).is_err());
        assert!(matches!(
            Store::open(Path::new("central.db"), Clock::system()),
            Err(StoreError::NotAbsolute(_))
        ));
        lab.open().expect("closed to others again");
    }

    #[test]
    fn a_file_that_is_not_a_store_is_refused_and_left_as_it_was() {
        let lab = Lab::new();
        drop(lab.open().expect("a new store"));
        let folder = lab.path().parent().expect("a folder").to_owned();
        let other = folder.join("other.db");
        let sql = Connection::open(&other).expect("another database");
        sql.execute_batch("CREATE TABLE theirs(x)")
            .expect("a table");
        drop(sql);
        let text = folder.join("notes.txt");
        std::fs::write(&text, "x".repeat(4096)).expect("write");
        for path in [&other, &text] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
            assert!(
                matches!(
                    Store::open(path, Clock::system()),
                    Err(StoreError::NotAStore(_))
                ),
                "{}",
                path.display()
            );
        }
        assert_eq!(std::fs::read(&text).expect("read").len(), 4096);
        let sql = Connection::open(&other).expect("still theirs");
        sql.execute("INSERT INTO theirs VALUES (1)", [])
            .expect("still there");
    }

    #[test]
    fn a_store_moves_up_one_whole_version_at_a_time_and_never_down() {
        let mut sql = Connection::open_in_memory().expect("memory");
        let version = |sql: &Connection| -> i64 {
            sql.pragma_query_value(None, "user_version", |r| r.get(0))
                .expect("version")
        };
        let one = "CREATE TABLE a(x); INSERT INTO a VALUES (7)";
        migrate(&mut sql, &[one]).expect("the first version");
        migrate(&mut sql, &[one]).expect("nothing to do");
        assert_eq!(version(&sql), 1);

        let broken = "ALTER TABLE a ADD COLUMN y; INSERT INTO nowhere VALUES (1)";
        assert!(migrate(&mut sql, &[one, broken]).is_err());
        assert_eq!(version(&sql), 1);
        assert!(
            sql.prepare("SELECT y FROM a").is_err(),
            "half a step stayed"
        );

        migrate(&mut sql, &[one, "ALTER TABLE a ADD COLUMN y"]).expect("the second version");
        assert_eq!(version(&sql), 2);
        let kept: i64 = sql
            .query_row("SELECT x FROM a", [], |r| r.get(0))
            .expect("kept");
        assert_eq!(kept, 7);
        assert!(matches!(
            migrate(&mut sql, &[one]),
            Err(StoreError::Newer {
                found: 2,
                newest: 1
            })
        ));
    }
}
