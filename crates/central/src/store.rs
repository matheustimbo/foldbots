//! The store: one SQLite file, opened by one process.
//!
//! This module holds the file's rules, the schema, and its migrations. What the rows mean is in
//! `space.rs` and the modules beside it.

use crate::clock::Clock;
use crate::private::{self, NotPrivate};
use rusqlite::config::DbConfig;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::{Batch, Connection, OpenFlags, Transaction, TransactionBehavior};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Marks the file as this service's, in SQLite's `application_id`: "FBct".
const APPLICATION_ID: i32 = 0x4642_6374;

/// The schema, one step per version. A step that shipped never changes: a change to the schema
/// is a new step at the end. `user_version` holds how many a file has had.
const MIGRATIONS: &[&str] = &[
    include_str!("schema/001.sql"),
    include_str!("schema/002.sql"),
    include_str!("schema/003.sql"),
    include_str!("schema/004.sql"),
    include_str!("schema/005.sql"),
    include_str!("schema/006.sql"),
    include_str!("schema/007.sql"),
    include_str!("schema/008.sql"),
    include_str!("schema/009.sql"),
    include_str!("schema/010.sql"),
    include_str!("schema/011.sql"),
    include_str!("schema/012.sql"),
    include_str!("schema/013.sql"),
    include_str!("schema/014.sql"),
    include_str!("schema/015.sql"),
    include_str!("schema/016.sql"),
    include_str!("schema/017.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the store's path must be absolute: {0}")]
    NotAbsolute(PathBuf),
    #[error(transparent)]
    NotPrivate(#[from] NotPrivate),
    #[error("{0}: another process has the store open, or this one has")]
    InUse(PathBuf),
    #[error("{0} is not a store of this service")]
    NotAStore(PathBuf),
    #[error("the store has schema version {found}, newer than this build's {newest}")]
    Newer { found: i64, newest: i64 },
    #[error("the store already holds a space")]
    AlreadySeeded,
    #[error("the seed is not a valid space: {0}")]
    BadSeed(&'static str),
    #[error(
        "the space would hold {found} {what}, with those of bots that left the configuration, and it holds at most {most}: take the new ones out of the file, since a bot cannot be removed for good yet"
    )]
    TooMany {
        what: &'static str,
        found: i64,
        most: usize,
    },
    /// The place of the bot in the list, counted from 1.
    #[error(
        "bot {0} of `bots`: the space has a bot whose `id` differs from this one only in its capitals: write the `id` as it was before, or, for another bot, one that differs in more"
    )]
    OtherCapitals(usize),
    #[error("the store holds no space yet")]
    Empty,
    #[error("the store: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the store: {0}")]
    Io(#[from] io::Error),
}

/// The open store. Whoever holds it is the only one: it stays locked until it drops.
pub struct Store {
    pub(crate) sql: Connection,
    pub(crate) clock: Clock,
    /// Where the file is: a folder of its owner's alone.
    pub(crate) folder: PathBuf,
    /// The lock on the store's folder. It goes last, after SQLite closed the file.
    _folder: FolderLock,
}

/// The lock on a store's folder, let go when this drops. Closing the descriptor is not enough: a
/// process that another thread is starting holds a copy of it until its program runs, and the
/// lock lasts until every copy is closed or one of them unlocks.
struct FolderLock(File);

impl FolderLock {
    fn take(folder: &Path) -> Result<Self, TryLockError> {
        let folder = File::open(folder).map_err(TryLockError::Error)?;
        folder.try_lock()?;
        Ok(Self(folder))
    }
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        // Closing the descriptor, next, is what is left to do if this fails.
        let _ = self.0.unlock();
    }
}

/// The place of a store, held before its file is looked at or made.
pub(crate) struct Place {
    path: PathBuf,
    /// A folder of its owner's alone, with no link on the way to it.
    pub folder: PathBuf,
    lock: FolderLock,
}

impl Place {
    /// Creates the folder of the store at `path` when it is missing, judges it, and locks it.
    pub fn take(path: &Path) -> Result<Self, StoreError> {
        let (true, Some(folder), Some(name)) =
            (path.is_absolute(), path.parent(), path.file_name())
        else {
            return Err(StoreError::NotAbsolute(path.to_owned()));
        };
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let path = private::within(folder, name)?;
        // SQLite's own locks belong to the process, and closing any descriptor of the file in it
        // drops them all. So a second open must stop here, before it touches the file.
        let folder = path.parent().unwrap_or(&path).to_owned();
        let lock = FolderLock::take(&folder).map_err(|e| match e {
            TryLockError::WouldBlock => StoreError::InUse(path.clone()),
            TryLockError::Error(e) => StoreError::Io(e),
        })?;
        Ok(Self { path, folder, lock })
    }

    /// As [`Store::open`], from here on.
    pub fn open(self, clock: Clock) -> Result<Store, StoreError> {
        Store::open_watched(self, clock, &|| ())
    }
}

impl Store {
    /// Opens the store at `path`, creating it when it is missing, and brings its schema up to
    /// this build's.
    ///
    /// The file and its folder belong to this process's user and are closed to everyone else;
    /// a folder that is missing is created so. A file that is a symlink, a file or a folder of
    /// someone else, or one open to others, is refused. The way to the folder may pass a link:
    /// it is resolved once, and the rules hold for the folder it ends at. A folder holds one open
    /// store at a time.
    ///
    /// A file that is not a store, or a store of a newer version, is refused and left as it was:
    /// what it is is read before anything is written.
    pub fn open(path: &Path, clock: Clock) -> Result<Self, StoreError> {
        Place::take(path)?.open(clock)
    }

    /// As [`Store::open`]. Calls `at` before and after everything a migration does.
    fn open_watched(place: Place, clock: Clock, at: &dyn Fn()) -> Result<Self, StoreError> {
        let Place { path, folder, lock } = place;
        let path = &path;
        identify(path)?;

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
        // The write-ahead log may say more than the file does. Until that is read too, closing
        // must not write the log into the file.
        sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        // Exclusive before anything is read: the lock is then held from the first read until the
        // connection closes, and SQLite keeps the log's index in memory instead of a shared file.
        sql.pragma_update_and_check(None, "locking_mode", "exclusive", |_| Ok(()))
            .map_err(named)?;
        let application: i32 = sql
            .pragma_query_value(None, "application_id", |r| r.get(0))
            .map_err(named)?;
        let tables: i64 = sql.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        match (application, tables) {
            (APPLICATION_ID, _) => {
                let found = sql.pragma_query_value(None, "user_version", |r| r.get(0))?;
                known(found, MIGRATIONS.len())?;
            }
            // Before the log exists, so the mark is in the file itself whatever happens next.
            (0, 0) => sql.pragma_update(None, "application_id", APPLICATION_ID)?,
            _ => return Err(StoreError::NotAStore(path.to_owned())),
        }
        sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        sql.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))
            .map_err(named)?;
        // A commit is on the disk before the service answers for it.
        sql.pragma_update(None, "synchronous", "full")?;
        sql.pragma_update(None, "foreign_keys", true)?;
        sql.pragma_update(None, "trusted_schema", false)?;
        sql.execute_batch("BEGIN EXCLUSIVE; COMMIT")
            .map_err(named)?;
        migrate(&mut sql, MIGRATIONS, at)?;
        Ok(Self {
            sql,
            clock,
            folder,
            _folder: lock,
        })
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

    /// Whether the space has a bot written by hand.
    pub(crate) fn has_bots(&self) -> Result<bool, StoreError> {
        let has =
            "SELECT EXISTS (SELECT 1 FROM bots WHERE bot_id NOT IN (SELECT bot_id FROM app_bots))";
        Ok(self.sql.query_row(has, [], |r| r.get(0))?)
    }
}

/// Runs the steps the file has not had, each with its version in one transaction, so a crash
/// leaves the file at a whole version.
fn migrate(sql: &mut Connection, steps: &[&str], at: &dyn Fn()) -> Result<(), StoreError> {
    let found: i64 = sql.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let done = known(found, steps.len())?;
    for (version, step) in (found + 1..).zip(&steps[done..]) {
        let tx = sql.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut statements = Batch::new(&tx, step);
        while let Some(mut statement) = statements.next()? {
            at();
            statement.execute([])?;
        }
        at();
        tx.pragma_update(None, "user_version", version)?;
        at();
        tx.commit()?;
        at();
    }
    Ok(())
}

/// How many steps a file of version `found` has had, when this build knows them all.
fn known(found: i64, steps: usize) -> Result<usize, StoreError> {
    usize::try_from(found)
        .ok()
        .filter(|done| *done <= steps)
        .ok_or(StoreError::Newer {
            found,
            newest: steps as i64,
        })
}

/// Makes the file when it is missing, and reads what it is from its first bytes, without SQLite:
/// SQLite may write to a file it opens, or beside it. An empty file is a new store. SQLite gives
/// its log the file's own mode.
fn identify(path: &Path) -> Result<(), StoreError> {
    let created = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path);
    match created {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let mut start = Vec::new();
    private::open(path, OpenOptions::new().read(true))?
        .take(100)
        .read_to_end(&mut start)?;
    if start.is_empty() {
        return Ok(());
    }
    // SQLite's file format, section 1.3: the header's numbers are big-endian.
    let number = |at: usize| {
        let bytes = start.get(at..at + 4)?.try_into().ok()?;
        Some(i32::from_be_bytes(bytes))
    };
    match (number(68), number(60)) {
        (Some(APPLICATION_ID), Some(version)) if start.starts_with(b"SQLite format 3\0") => {
            known(version.into(), MIGRATIONS.len()).map(drop)
        }
        _ => Err(StoreError::NotAStore(path.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Tx;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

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

    /// A process starting in another thread holds a copy of every descriptor until its program
    /// runs, so the lock's descriptor closes only then. The clone here is such a copy.
    #[test]
    fn a_closed_store_is_free_even_while_a_starting_process_holds_its_descriptors() {
        let lab = Lab::new();
        let held = lab.open().expect("a new store");
        let copy = held._folder.0.try_clone().expect("a copy");
        drop(held);
        let again = lab.open().map(drop);
        assert!(again.is_ok(), "{again:?}");
        drop(copy);
    }

    #[test]
    fn a_store_open_to_others_or_reached_by_a_link_is_refused() {
        let lab = Lab::new();
        drop(lab.open().expect("a new store"));
        let chmod = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        };
        chmod(&lab.path(), 0o640);
        let refused = lab.open().map(|_| "a store open to others");
        assert!(
            matches!(refused, Err(StoreError::NotPrivate(NotPrivate::Unsafe(..)))),
            "{refused:?}"
        );
        chmod(&lab.path(), 0o600);
        let folder = lab.path().parent().expect("a folder").to_owned();
        chmod(&folder, 0o755);
        let refused = lab.open().map(|_| "a store open to others");
        assert!(
            matches!(refused, Err(StoreError::NotPrivate(NotPrivate::Unsafe(..)))),
            "{refused:?}"
        );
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

    /// Every file of a folder, with its bytes.
    fn contents(folder: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        std::fs::read_dir(folder)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").path())
            .map(|path| (path.clone(), std::fs::read(&path).expect("read")))
            .collect()
    }

    fn alone(path: &Path) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
    }

    #[test]
    fn a_file_that_is_not_a_store_is_refused_and_left_as_it_was() {
        let lab = Lab::new();
        drop(lab.open().expect("a new store"));
        let folder = lab.path().parent().expect("a folder").to_owned();
        std::fs::remove_file(lab.path()).expect("removed");
        for (name, setup) in [
            ("rollback.db", "CREATE TABLE theirs(x)"),
            (
                "wal.db",
                "PRAGMA journal_mode = wal; CREATE TABLE theirs(x)",
            ),
            (
                "marked.db",
                "PRAGMA application_id = 7; PRAGMA user_version = 1",
            ),
        ] {
            let path = folder.join(name);
            let sql = Connection::open(&path).expect("another database");
            sql.execute_batch(setup).expect("made");
            drop(sql);
            alone(&path);
        }
        for (name, bytes) in [
            ("notes.txt", "x".repeat(4096).into_bytes()),
            ("short.txt", b"x".to_vec()),
            ("cut.db", b"SQLite format 3\0".to_vec()),
            ("zeros", vec![0; 200]),
        ] {
            std::fs::write(folder.join(name), bytes).expect("written");
            alone(&folder.join(name));
        }
        let before = contents(&folder);
        assert_eq!(before.len(), 7);
        for path in before.keys() {
            let refused = Store::open(path, Clock::system());
            assert!(
                matches!(refused, Err(StoreError::NotAStore(_))),
                "{}",
                path.display()
            );
            // Not a byte of it, and no journal or log beside it.
            assert!(contents(&folder) == before, "{} changed", path.display());
        }
    }

    #[test]
    fn a_store_of_a_newer_version_is_refused_and_left_as_it_was() {
        // The version in the file itself, and only in the log a crash left beside it.
        for in_log in [false, true] {
            let lab = Lab::new();
            drop(lab.open().expect("a new store"));
            let sql = Connection::open(lab.path()).expect("the file");
            sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, in_log)
                .expect("set");
            sql.pragma_update_and_check(None, "locking_mode", "exclusive", |_| Ok(()))
                .expect("set");
            sql.pragma_update(None, "user_version", 99).expect("set");
            drop(sql);
            let folder = lab.path().parent().expect("a folder").to_owned();
            let before = contents(&folder);
            assert_eq!(before.len(), 1 + usize::from(in_log));
            for _ in 0..2 {
                let refused = lab.open();
                assert!(matches!(refused, Err(StoreError::Newer { found: 99, .. })));
                assert!(contents(&folder) == before, "it changed (log: {in_log})");
            }
        }
    }

    #[test]
    fn a_store_a_crash_left_empty_or_unmarked_is_taken_up_again() {
        let lab = Lab::new();
        drop(lab.open().expect("a new store"));
        std::fs::write(lab.path(), b"").expect("cut to nothing");
        let store = lab.open().expect("a new store again");
        assert!(!store.has_space().expect("asked"));
        // The mark is in the file before anything is in the log.
        let start = std::fs::read(lab.path()).expect("read");
        assert_eq!(start[68..72], APPLICATION_ID.to_be_bytes());
    }

    #[test]
    fn a_store_of_the_first_version_keeps_what_it_held() {
        use crate::space::{json, parse, summary};
        use client_contract::*;
        let id = |s: &str| s.to_owned();
        let request = BotRequest {
            request_id: BotRequestId(id("req_1")),
            bot_id: BotId(id("bot_1")),
            channel_id: ChannelId(id("ch_1")),
            opened_at: Timestamp(id("2026-12-21T07:30:00Z")),
            machine: Text::new("torre").expect("short"),
            title: Text::new("May I \"run\" this?").expect("short"),
            summary: ClaimedSummary(id("Olá \u{1}\u{1f600}")),
            reason: None,
            detail: RequestDetail::ReadFiles(ReadFiles {
                paths: List::new(vec![FilePath(id("/a"))]).expect("one"),
            }),
            approvals: List::new(vec![Approval::ApproveOnce]).expect("one"),
            refusals: List::new(vec![Refusal::Deny]).expect("one"),
            recommended: None,
        };
        let mut sql = Connection::open_in_memory().expect("memory");
        migrate(&mut sql, &MIGRATIONS[..1], &|| ()).expect("the first version");
        sql.execute_batch(
            "INSERT INTO space (id, name, owner, machine, secret, seq)
               VALUES (1, 's', 'p', 'm', x'00', 5);
             INSERT INTO bots VALUES (1, 'bot_1', 'b', 'r', '{}', 0, '{}');
             INSERT INTO channels (channel_id) VALUES ('ch_1');
             INSERT INTO clients VALUES ('c', x'01', 1797839100000, 2);
             INSERT INTO clients VALUES ('d', x'02', 1797839100000, 1);
             INSERT INTO commands VALUES ('d', 'theirs', x'06', 'accepted', 1797839100000);
             INSERT INTO commands VALUES ('c', 'post', x'02', 'accepted', 1797839100000);
             INSERT INTO commands VALUES ('c', 'read', x'03', 'read', 1797839100000);
             INSERT INTO requests (request_id, bot_id, key, channel_id, opened_seq, digest, resolution)
               VALUES ('req_0', 'bot_1', 'k0', 'ch_1', 1, x'04', '{}')",
        )
        .expect("filled");
        sql.execute(
            "INSERT INTO requests (request_id, bot_id, key, channel_id, opened_seq, digest, request)
             VALUES ('req_1', 'bot_1', 'k1', 'ch_1', 2, x'05', ?1)",
            [json(&request).expect("json")],
        )
        .expect("a request");
        // One of the two clients was let in later. The other never proved who it is.
        sql.pragma_update(None, "foreign_keys", true).expect("set");
        migrate(&mut sql, &MIGRATIONS[..4], &|| ()).expect("the fourth version");
        sql.execute(
            "INSERT INTO devices (client_id, name, token, added_at, seen_at, seen, way, noticed)
             VALUES ('c', 'laptop', x'07', '', '', 0, 'thisComputer', 1)",
            [],
        )
        .expect("a device");
        // One that left is a device still, for as long as it is told why.
        sql.execute_batch(
            "INSERT INTO clients VALUES ('e', x'03', 0, 0);
             INSERT INTO devices
               (client_id, name, token, added_at, seen_at, seen, way, noticed, gone, gone_age)
             VALUES ('e', 'phone', x'08', '', '', 0, 'thisComputer', 1, 'removed', 0)",
        )
        .expect("a device that left");
        migrate(&mut sql, MIGRATIONS, &|| ()).expect("this version");
        let text =
            |of: &str| -> Option<String> { sql.query_row(of, [], |r| r.get(0)).expect("a row") };
        let held = text("SELECT summary FROM requests WHERE request_id = 'req_1'");
        let held: RequestSummary = parse(&held.expect("a summary")).expect("the contract's");
        // The channel has no message, so the bot asked before the first one.
        assert_eq!(held, summary(&request, RequestPlace { after: None }));
        assert_eq!(
            text("SELECT summary FROM requests WHERE request_id = 'req_0'"),
            None
        );
        // The command that did something is remembered as if it came now.
        let kept = text("SELECT group_concat(command_id || ' ' || at) FROM commands");
        assert_eq!(kept.as_deref(), Some("post 0"));
        let clients = text("SELECT group_concat(client_id || ' ' || remembered) FROM clients");
        assert_eq!(clients.as_deref(), Some("c 1,e 0"));
    }

    /// Makes `lab`'s store the one version 2 of the service wrote.
    fn version_two(lab: &Lab) {
        recorded(lab, include_str!("schema/testdata/v2.sql"));
    }

    /// Makes `lab`'s store the one schema 7 had: a bot of the file, one of the app, and one on the way.
    fn schema_seven(lab: &Lab) {
        recorded(lab, include_str!("schema/testdata/v7.sql"));
    }

    fn recorded(lab: &Lab, dump: &str) {
        drop(lab.open().expect("a new store"));
        std::fs::remove_file(lab.path()).expect("removed");
        let sql = Connection::open(lab.path()).expect("a file");
        sql.pragma_update(None, "foreign_keys", false).expect("set");
        sql.execute_batch(dump).expect("the recorded store");
        drop(sql);
        alone(&lab.path());
    }

    /// Checks everything of the recorded store that this version reads otherwise, and that nothing
    /// of the rest is gone.
    fn holds_what_version_two_wrote(store: &mut Store) {
        use client_contract::*;
        let count = |sql: &str| -> i64 {
            let count = store.sql.query_row(sql, [], |r| r.get(0));
            count.expect("a count")
        };
        for (what, expected) in [
            ("bots", 3),
            ("messages", 14),
            ("events", 62),
            ("requests", 2),
            // Its one client never proved who it was.
            ("commands", 0),
            ("clients", 0),
            ("pragma_foreign_key_check", 0),
        ] {
            assert_eq!(
                count(&format!("SELECT count(*) FROM {what}")),
                expected,
                "{what}"
            );
        }
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(store, &facts, false).expect("begun");
        let channel = ChannelId("ch_bento".into());
        let messages = tx.page(&channel, None, 100).expect("a page").messages;
        let after = |text: &str| {
            let message = messages.iter().find(|m| m.text.as_str() == text);
            let after = Some(message.expect("the message").message_id.clone());
            Some(RequestPlace { after })
        };
        let failed = messages.iter().find(|m| m.state == MessageState::Failed);
        assert_eq!(failed.expect("one failed").failure, None);

        let ended = tx.ended_requests(&channel, None, 32).expect("a page");
        assert!(!ended.has_older);
        let [ended] = &ended.requests[..] else {
            panic!("not one request: {ended:?}");
        };
        assert_eq!(ended.request.kind, Some(RequestKind::RunCommand));
        assert_eq!(ended.request.place, after("ask first"));
        assert_eq!(ended.request.summary.0, "May I push the fix?");
        assert!(matches!(ended.resolution, Resolution::Client(_)));

        let state = tx.state().expect("the state");
        let [waits] = &state.requests[..] else {
            panic!("not one request: {state:?}");
        };
        assert_eq!(waits.kind, Some(RequestKind::Questions));
        assert_eq!(waits.place, after("question"));

        // What a client asks a bot into, and which bots it may not change.
        let [space] = state.spaces.as_deref().expect("spaces") else {
            panic!("not one space: {state:?}");
        };
        assert_eq!(space.space_id.0.len(), "sp_".len() + 32);
        assert!(state.bots.iter().all(|bot| bot.made_in_file == Some(true)));
    }

    /// Checks that all the recorded store of schema 7 had is there, in the first space, which kept its name.
    fn holds_what_schema_seven_had(store: &mut Store) {
        use client_contract::*;
        for (what, expected) in [
            ("spaces", 1),
            ("bots", 2),
            ("app_bots", 1),
            ("channels", 2),
            ("channel_bots", 2),
            ("messages", 3),
            ("events", 11),
            ("devices", 2),
            ("commands", 4),
            ("answers", 1),
            ("wishes", 1),
            ("notices", 2),
            ("bots WHERE removed_at IS NOT NULL", 0),
            ("pragma_foreign_key_check", 0),
        ] {
            let count = format!("SELECT count(*) FROM {what}");
            let count = store.sql.query_row(&count, [], |r| r.get::<_, i64>(0));
            assert_eq!(count.expect("a count"), expected, "{what}");
        }
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(store, &facts, false).expect("begun");
        let state = tx.state().expect("the state");
        let first = Space {
            space_id: SpaceId("sp_62599fcc68dc4ab2b9a50308730afcfc".into()),
            name: Text::new("Casa").expect("short"),
        };
        assert_eq!(state.space.name, first.name);
        let its = Some(&first.space_id);
        assert!(state.bots.iter().all(|bot| bot.space_id.as_ref() == its));
        assert!(state.channels.iter().all(|c| c.space_id.as_ref() == its));
        assert_eq!(state.spaces.as_deref(), Some(&[first][..]));
        let bots = state.bots.iter();
        let bots: Vec<_> = bots.map(|b| (b.name.as_str(), b.made_in_file)).collect();
        assert_eq!(bots, [("Lia", Some(true)), ("Pipa", Some(false))]);
        let notice = state.bots[1].folder_notice.as_ref().expect("a notice");
        assert_eq!(notice.folder_name.0, "cartazes");
        // A bot that is gone is known by the notice it left.
        let gone = ReadFolderNotices {
            bot_id: BotId("gone_bot".into()),
        };
        let gone = crate::notices::read(&tx, &gone).expect("read");
        assert!(matches!(gone, Reply::FolderNoticesRead(n) if n.notices.len() == 1));
        let page = tx.page(&state.channels[1].channel_id, None, 100);
        let page = page.expect("a page").messages;
        let texts: Vec<_> = page.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["oi, Pipa", "Oi!"]);
    }

    #[test]
    fn a_store_of_schema_seven_opens_with_all_it_held_in_the_first_space() {
        let lab = Lab::new();
        schema_seven(&lab);
        holds_what_schema_seven_had(&mut lab.open().expect("the recorded store"));
        holds_what_schema_seven_had(&mut lab.open().expect("the same store again"));
    }

    /// What waited for the engine before a bot could be in several channels goes to it as it would have.
    #[test]
    fn an_answer_that_waited_says_where_the_bot_asked() {
        use crate::engine::{Answer, Body, Delivery};
        let lab = Lab::new();
        schema_seven(&lab);
        let sql = Connection::open(lab.path()).expect("the recorded store");
        sql.execute_batch(
            r#"DELETE FROM deliveries;
               INSERT INTO requests (request_id, bot_id, key, channel_id, opened_seq, digest, resolution)
               SELECT 'r1', 'lia', 'k1', channel_id, 1, x'00', '{}' FROM channel_bots
               WHERE bot_id = 'lia';
               INSERT INTO deliveries (bot_id, body) VALUES
                 ('lia', '{"Answer":{"request":"k1","answer":"Deny"}}'), ('lia', '"Resumed"');"#,
        )
        .expect("what waits");
        let own = "SELECT channel_id FROM channel_bots WHERE bot_id = 'lia'";
        let own: String = sql.query_row(own, [], |r| r.get(0)).expect("a channel");
        drop(sql);
        let store = lab.open().expect("the recorded store");
        let mut waits = store
            .sql
            .prepare("SELECT body FROM deliveries ORDER BY id")
            .expect("prepared");
        let waits = waits
            .query_map([], |r| r.get::<_, String>(0))
            .expect("read");
        let waits = waits.map(|body| serde_json::from_str(&body.expect("one")).expect("a body"));
        let waits: Vec<Body> = waits.collect();
        let [answer, Body::Resumed] = &waits[..] else {
            panic!("other things wait: {waits:?}")
        };
        let answer = Delivery {
            id: 1,
            bot: client_contract::BotId("lia".into()),
            body: answer.clone(),
        };
        assert_eq!(answer.channel().map(|c| c.0.as_str()), Some(&own[..]));
        assert!(matches!(
            answer.body,
            Body::Answer {
                answer: Answer::Deny,
                ..
            }
        ));
    }

    /// Whatever a command forgets to look at, the store takes no channel over two spaces.
    #[test]
    fn a_channel_takes_only_bots_of_its_own_space() {
        let lab = Lab::new();
        schema_seven(&lab);
        let mut store = lab.open().expect("the recorded store");
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(&mut store, &facts, false).expect("begun");
        tx.sql
            .execute_batch(
                "INSERT INTO spaces (space_id, name) VALUES ('sp_b', 'B');
                 INSERT INTO channels (channel_id, name, space_id) VALUES ('ch_b', 'Equipe', 'sp_b')",
            )
            .expect("another space, with a channel");
        let joins = "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES ('ch_b', 0, 'lia')";
        let refused = tx.sql.execute(joins, []).expect_err("of another space");
        assert!(
            refused.to_string().contains("a bot of another space"),
            "{refused}"
        );
        tx.sql
            .execute("UPDATE channels SET space_id = (SELECT space_id FROM bots WHERE bot_id = 'lia') WHERE channel_id = 'ch_b'", [])
            .expect("in the space of the bot");
        tx.sql.execute(joins, []).expect("of its own");
    }

    #[test]
    fn nothing_is_in_a_space_that_does_not_exist() {
        let lab = Lab::new();
        schema_seven(&lab);
        let store = lab.open().expect("the recorded store");
        for of_none in [
            "INSERT INTO bots (bot_id, name, role, look, pinned, activity, space_id)
             VALUES ('b', 'b', 'r', '{}', FALSE, '{}', 'sp_none')",
            "INSERT INTO channels (channel_id, space_id) VALUES ('ch_b', 'sp_none')",
            "UPDATE bots SET space_id = 'sp_none'",
            "UPDATE channels SET space_id = 'sp_none'",
            "DELETE FROM spaces",
        ] {
            let refused = store.sql.execute(of_none, []).expect_err(of_none);
            assert!(refused.to_string().contains("FOREIGN KEY"), "{refused}");
        }
    }

    /// One without its place among the others would be out of the order they left in.
    #[test]
    fn a_removed_bot_has_a_time_and_a_place() {
        let lab = Lab::new();
        schema_seven(&lab);
        let store = lab.open().expect("the recorded store");
        for half in ["removed_at = ''", "removed_seq = 1"] {
            let half = format!("UPDATE bots SET {half}");
            let refused = store.sql.execute(&half, []).expect_err(&half);
            assert!(refused.to_string().contains("CHECK"), "{refused}");
        }
        let both = "UPDATE bots SET removed_at = '', removed_seq = 1";
        store.sql.execute(both, []).expect("removed");
    }

    /// The version that brings the spaces can come by the update button. It then opens the store with that very
    /// update under way, and has to say how it ended.
    #[test]
    fn an_update_under_way_is_there_after_the_step_of_the_spaces() {
        let lab = Lab::new();
        schema_seven(&lab);
        let before = with_spaces() as usize - 1;
        let mut sql = Connection::open(lab.path()).expect("the recorded store");
        migrate(&mut sql, &MIGRATIONS[..before], &|| ()).expect("the version before");
        sql.execute_batch(
            "UPDATE updates SET number = 4, running = 'r', last = 'l';
             INSERT INTO update_run
               (run_id, client_id, device_name, at, wall, age, offer_commit, offer, phase, since, asked, taken)
             VALUES ('run', 'c', 'phone', 'at', 1, 2, 'commit', '{}', 'changing', 'since', 4, 1);
             INSERT INTO update_notices (notice_id, client_id, device_name, offer_commit, at, age)
             VALUES ('n', 'c', 'phone', 'commit', 'at', 2);
             INSERT INTO update_failures VALUES ('older', 2);
             INSERT INTO update_starts VALUES ('c', 2);",
        )
        .expect("an update under way");
        let held = |sql: &Connection| {
            let all = "SELECT (SELECT number || running || last FROM updates),
                              (SELECT run_id || client_id || phase || asked || taken FROM update_run),
                              (SELECT notice_id || device_name FROM update_notices),
                              (SELECT offer_commit || count FROM update_failures),
                              (SELECT client_id || age FROM update_starts)";
            let row = |r: &rusqlite::Row<'_>| (0..5).map(|n| r.get(n)).collect();
            sql.query_row(all, [], row).map(|held: Vec<String>| held)
        };
        let was = held(&sql).expect("all of it");
        drop(sql);
        let mut store = lab.open().expect("this version");
        assert_eq!(held(&store.sql).expect("all of it"), was);
        holds_what_schema_seven_had(&mut store);
    }

    /// The owner may have answered what a bot left before this version came. That stays their word on it.
    #[test]
    fn an_older_store_knows_what_was_the_owners_word_on_the_steps_left() {
        let words = |wait: &str, turn: &str| {
            let lab = Lab::new();
            schema_seven(&lab);
            let mut sql = Connection::open(lab.path()).expect("the recorded store");
            migrate(&mut sql, &MIGRATIONS[..14], &|| ()).expect("the version before");
            let of = "SELECT bot_id FROM bots LIMIT 1";
            let bot: String = sql.query_row(of, [], |r| r.get(0)).expect("a bot");
            // The third began when the newest message was the fourth. The fifth came while the bot was at it.
            sql.execute_batch(&format!(
                "INSERT INTO channels (channel_id) VALUES ('here'), ('there');
                 INSERT INTO messages (ord, message_id, channel_id, sent_at, text, length, state)
                   SELECT 1000 + value, 'm' || value, 'here', '', '', 0, 'complete'
                   FROM json_each('[1, 2, 3, 4, 5, 6]');
                 INSERT INTO turns (ord, bot_id, channel_id, message_id, attempt, began, since_ord) VALUES
                   (2, '{bot}', 'here', 'm2', 1, FALSE, NULL), (3, '{bot}', 'here', 'm3', 1, TRUE, 1004),
                   (4, '{bot}', 'here', 'm4', 1, FALSE, NULL), (5, '{bot}', 'here', 'm5', 1, FALSE, NULL),
                   (6, '{bot}', 'there', 'm6', 1, FALSE, NULL);
                 INSERT INTO tasks (task_id, bot_id, channel_id, message_ord, title, steps, state, since, attempt,
                   turns, turn, wait, left_ord)
                 VALUES ('t', '{bot}', 'here', 1001, '', '[]', '{{}}', '', 1, 1, {turn}, {wait}, 2)"
            ))
            .expect("a task that was left");
            drop(sql);
            let store = lab.open().expect("this version");
            let of = "SELECT coalesce(group_concat(ord, ' '), '') FROM
                      (SELECT ord FROM turns WHERE for_task = (SELECT ord FROM tasks) ORDER BY ord)";
            let words = store.sql.query_row(of, [], |r| r.get::<_, String>(0));
            words.expect("the words")
        };
        assert_eq!(words("'steps'", "NULL"), "3 4 5");
        assert_eq!(words("NULL", "3"), "3 4");
        assert_eq!(words("'try'", "NULL"), "");
    }

    #[test]
    fn a_store_the_second_version_wrote_opens_with_all_it_held() {
        let lab = Lab::new();
        version_two(&lab);
        holds_what_version_two_wrote(&mut lab.open().expect("the recorded store"));
        // A request whose opening event is no longer kept cannot come back, and is not shown.
        let lab = Lab::new();
        version_two(&lab);
        Connection::open(lab.path())
            .and_then(|sql| sql.execute("DELETE FROM events", []))
            .expect("the log's oldest events go");
        let mut store = lab.open().expect("the recorded store");
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(&mut store, &facts, false).expect("begun");
        let channel = client_contract::ChannelId("ch_bento".into());
        let ended = tx.ended_requests(&channel, None, 32).expect("a page");
        assert!(ended.requests.is_empty());
        assert_eq!(tx.state().expect("the state").requests.len(), 1);
    }

    /// Versions 4 to 6 kept where a device stands and not that its author had left: of the devices they have,
    /// nobody can tell which had been handed on.
    #[test]
    fn an_older_store_does_not_say_who_let_its_devices_in_until_one_leaves() {
        // Version 5 dropped a column of the clients that has no default.
        let before = "INSERT INTO clients (client_id, key_hash, last_seen) VALUES (?1, ?2, 0)";
        let since = "INSERT INTO clients (client_id, key_hash) VALUES (?1, ?2)";
        for (version, client) in [(4, before), (5, since), (6, since)] {
            an_older_store_says_nothing_until_one_leaves(version, client);
        }
    }

    fn an_older_store_says_nothing_until_one_leaves(version: usize, client: &str) {
        use crate::devices::{Removal, list, remove};
        use client_contract::ClientId;
        let lab = Lab::new();
        version_two(&lab);
        let mut sql = Connection::open(lab.path()).expect("the recorded store");
        migrate(&mut sql, &MIGRATIONS[..version], &|| ()).expect("the older version");
        for (id, key) in [("a", 1_u8), ("b", 2), ("c", 3), ("d", 4)] {
            sql.execute(client, rusqlite::params![id, [key; 32]])
                .expect("a client");
        }
        sql.execute_batch(
            "INSERT INTO devices (client_id, name, token, added_at, seen_at, seen, way, noticed, added_by) VALUES
               ('a', 'laptop', CAST(zeroblob(31) || x'05' AS BLOB), '2026-12-21T07:30:00Z', '2026-12-21T07:30:00Z', 0, 'thisComputer', 1, NULL),
               ('b', 'phone', CAST(zeroblob(31) || x'06' AS BLOB), '2026-12-21T07:30:00Z', '2026-12-21T07:30:00Z', 0, 'network', 0, 'a'),
               ('c', 'tablet', CAST(zeroblob(31) || x'07' AS BLOB), '2026-12-21T07:30:00Z', '2026-12-21T07:30:00Z', 0, 'network', 1, 'b'),
               ('d', 'watch', CAST(zeroblob(31) || x'08' AS BLOB), '2026-12-21T07:30:00Z', '2026-12-21T07:30:00Z', 0, 'network', 1, 'c')",
        )
        .expect("devices");
        drop(sql);
        let mut store = lab.open().expect("the store");
        let facts = store.facts().expect("a space");
        let mut tx = Tx::begin(&mut store, &facts, false).expect("begun");
        let line = |tx: &Tx<'_>| -> Vec<(String, Option<String>, bool, Option<bool>)> {
            let devices = list(tx).expect("a list");
            let told = devices.iter().map(|d| {
                let by = d.added_by.as_ref().map(|by| by.0.clone());
                (d.name.to_string(), by, d.noticed, d.author_removed)
            });
            told.collect()
        };
        let device = |name: &str, by: Option<&str>, noticed, left| {
            (name.to_owned(), by.map(str::to_owned), noticed, left)
        };
        assert_eq!(
            line(&tx),
            [
                device("laptop", None, true, None),
                device("phone", Some("a"), false, None),
                device("tablet", Some("b"), true, None),
                device("watch", Some("c"), true, None),
            ]
        );
        // Whoever let the tablet in, the phone or one before it, is gone from now on. Of the watch it still cannot say.
        let done = remove(&mut tx, &ClientId("b".into()), &crate::Limits::default());
        assert_eq!(done.expect("removed"), Removal::Done);
        assert_eq!(
            line(&tx),
            [
                device("laptop", None, true, None),
                device("tablet", Some("a"), true, Some(true)),
                device("watch", Some("c"), true, None),
            ]
        );
    }

    /// Version 2 of the service kept no kind of a request that ended, only its heading, in the
    /// event that opened it. These are the six headings it wrote.
    #[test]
    fn an_ended_request_of_the_second_version_gets_its_kind_back_from_its_heading() {
        use client_contract::{ChannelId, RequestKind, Resolution};
        let headings = [
            ("May I run this command?", RequestKind::RunCommand),
            ("May I read these files?", RequestKind::ReadFiles),
            ("May I change these files?", RequestKind::ChangeFiles),
            ("May an app act for you?", RequestKind::AppPermission),
            ("May I reach a connected app?", RequestKind::AppAccess),
            ("Questions for you", RequestKind::Questions),
        ];
        let lab = Lab::new();
        version_two(&lab);
        let sql = Connection::open(lab.path()).expect("the recorded store");
        for (n, (heading, _)) in (1..).zip(&headings) {
            let id = format!("req_{n}");
            let event = serde_json::json!({
                "type": "botRequestOpened",
                "request": {
                    "requestId": id,
                    "botId": "bot_bento",
                    "channelId": "ch_bento",
                    "openedAt": format!("2026-12-21T09:{n:02}:00Z"),
                    "title": heading,
                    "summary": "s",
                },
            });
            sql.execute(
                "INSERT INTO events (seq, at, event) VALUES (?1, '2026-12-21T09:00:00Z', ?2)",
                rusqlite::params![1000 + n, event.to_string()],
            )
            .expect("the event that opened it");
            sql.execute(
                r#"INSERT INTO requests (request_id, bot_id, key, channel_id, opened_seq, digest, resolution)
                   VALUES (?1, 'bot_bento', ?1, 'ch_bento', ?2, x'00', '{"by":"expired"}')"#,
                rusqlite::params![id, 1000 + n],
            )
            .expect("a request that ended");
        }
        drop(sql);
        let mut store = lab.open().expect("the recorded store");
        let facts = store.facts().expect("a space");
        let tx = Tx::begin(&mut store, &facts, false).expect("begun");
        let ended = tx.ended_requests(&ChannelId("ch_bento".into()), None, 32);
        let ended = ended.expect("a page").requests.to_vec();
        let found: Vec<_> = ended
            .iter()
            .filter(|e| e.resolution == Resolution::Expired)
            .map(|e| {
                (
                    e.request.title.as_str(),
                    e.request.kind.clone().expect("a kind"),
                )
            })
            .collect();
        assert_eq!(found, headings);
    }

    const KILL_AT: &str = "FOLDBOTS_TEST_KILL_AT";
    const STORE: &str = "FOLDBOTS_TEST_STORE";

    /// The version that has the owner's spaces, whichever steps come before it.
    fn with_spaces() -> i64 {
        let mut steps = MIGRATIONS.iter();
        let step = steps.position(|step| step.contains("CREATE TABLE spaces"));
        step.expect("the step of the spaces") as i64 + 1
    }

    /// Runs itself again as a process that opens the store and kills itself at one step of the
    /// migration, for every step there is.
    #[test]
    fn a_kill_at_any_step_of_a_migration_leaves_a_whole_store() {
        if let (Ok(at), Some(path)) = (std::env::var(KILL_AT), std::env::var_os(STORE)) {
            let left = std::cell::Cell::new(at.parse::<u32>().expect("a number"));
            let step = || {
                left.set(left.get().saturating_sub(1));
                if left.get() == 0 {
                    let own = rustix::process::getpid();
                    rustix::process::kill_process(own, rustix::process::Signal::KILL).ok();
                    // On macOS this thread runs on for a moment, and would take the next step.
                    loop {
                        std::thread::park();
                    }
                }
            };
            let store = Place::take(Path::new(&path))
                .and_then(|place| Store::open_watched(place, Clock::system(), &step));
            drop(store.expect("the recorded store"));
            return;
        }
        let from_two = killed_at_each_step(version_two, holds_what_version_two_wrote);
        // Only the last kill came after the commit.
        let at = |versions: &[i64], version| versions.iter().filter(|v| **v == version).count();
        assert!(
            at(&from_two, 2) >= 7 && at(&from_two, 3) >= 3,
            "{from_two:?}"
        );
        assert!(
            at(&from_two, 4) >= 4 && at(&from_two, 5) >= 7,
            "{from_two:?}"
        );
        assert!(at(&from_two, 6) >= 4, "{from_two:?}");
        let from_seven = killed_at_each_step(schema_seven, holds_what_schema_seven_had);
        for versions in [from_two, from_seven] {
            assert!(at(&versions, with_spaces() - 1) >= 9, "{versions:?}");
            assert_eq!(at(&versions, MIGRATIONS.len() as i64), 1, "{versions:?}");
        }
    }

    /// Opens the store that `before` makes, once for each step, in a process that kills itself there. What
    /// it leaves is at a whole version, which is given for each, and opens again with all it `holds`.
    fn killed_at_each_step(before: fn(&Lab), holds: fn(&mut Store)) -> Vec<i64> {
        use std::os::unix::process::ExitStatusExt;
        let mut versions = vec![];
        for at in 1.. {
            let lab = Lab::new();
            before(&lab);
            let ended = std::process::Command::new(std::env::current_exe().expect("this test"))
                .args([
                    "--exact",
                    "store::tests::a_kill_at_any_step_of_a_migration_leaves_a_whole_store",
                ])
                .env_clear()
                .env(KILL_AT, at.to_string())
                .env(STORE, lab.path())
                .output()
                .expect("it runs");
            if ended.status.success() {
                break;
            }
            let said = String::from_utf8_lossy(&ended.stdout).into_owned();
            assert_eq!(ended.status.signal(), Some(9), "step {at}: {said}");
            let sql = Connection::open(lab.path()).expect("the store");
            let version: i64 = sql
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .expect("a version");
            for (step, made) in [
                (3, "SELECT failure FROM messages"),
                (4, "SELECT name FROM devices"),
                (6, "SELECT folder FROM app_bots"),
                (7, "SELECT author_removed FROM devices"),
                (8, "SELECT id FROM updates"),
                (with_spaces(), "SELECT space_id, removed_at FROM bots"),
                (
                    10,
                    "SELECT paused FROM bots JOIN live_channels JOIN changes",
                ),
                (13, "SELECT turn, began FROM tasks JOIN turns"),
                (15, "SELECT for_task FROM turns"),
                (16, "SELECT picture FROM files JOIN file_bytes"),
                (17, "SELECT reference FROM uploads"),
            ] {
                let made = sql.prepare(made).is_ok();
                assert_eq!(made, version >= step, "step {at}: half a step stayed");
            }
            let clients: i64 = sql
                .query_row("SELECT count(*) FROM clients", [], |r| r.get(0))
                .expect("a count");
            // Version 5 let those go that never were a device, and the store of schema 7 has none.
            let gone = (5..7).contains(&version);
            assert!(!gone || clients == 0, "step {at}: half a step stayed");
            assert!(version >= 5 || clients > 0, "step {at}: half a step stayed");
            drop(sql);
            versions.push(version);
            holds(&mut lab.open().expect("whole again"));
        }
        println!("killed at {} steps", versions.len());
        assert!(versions.is_sorted(), "{versions:?}");
        versions
    }

    /// The number in a step's name is the version it brings a store to. One that is left out, or in another place,
    /// would leave a store that shipped at a version it does not have.
    #[test]
    fn each_step_of_the_schema_is_at_its_number() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/schema");
        let files = std::fs::read_dir(&folder).expect("the folder");
        let files = files.map(|entry| entry.expect("an entry").file_name());
        let mut steps: Vec<_> = files
            .map(|name| name.into_string().expect("text"))
            .collect();
        steps.retain(|name| name.ends_with(".sql"));
        steps.sort();
        let numbered = (1..=MIGRATIONS.len()).map(|n| format!("{n:03}.sql"));
        assert_eq!(steps, numbered.collect::<Vec<_>>());
        for (step, name) in MIGRATIONS.iter().zip(&steps) {
            let file = std::fs::read_to_string(folder.join(name)).expect("a step");
            assert!(*step == file, "{name} is not at its number");
        }
        // Each of these shipped, or ships, at this number.
        for (number, makes) in [
            (8, "CREATE TABLE updates"),
            (9, "CREATE TABLE spaces"),
            (10, "CREATE VIEW removed_bots"),
            (13, "CREATE TABLE tasks"),
            (14, "CREATE TABLE routines"),
            (15, "ADD COLUMN for_task"),
        ] {
            assert!(MIGRATIONS[number - 1].contains(makes), "{number}: {makes}");
        }
    }

    #[test]
    fn a_store_moves_up_one_whole_version_at_a_time_and_never_down() {
        let mut sql = Connection::open_in_memory().expect("memory");
        let version = |sql: &Connection| -> i64 {
            sql.pragma_query_value(None, "user_version", |r| r.get(0))
                .expect("version")
        };
        let one = "CREATE TABLE a(x); INSERT INTO a VALUES (7)";
        migrate(&mut sql, &[one], &|| ()).expect("the first version");
        migrate(&mut sql, &[one], &|| ()).expect("nothing to do");
        assert_eq!(version(&sql), 1);

        let broken = "ALTER TABLE a ADD COLUMN y; INSERT INTO nowhere VALUES (1)";
        assert!(migrate(&mut sql, &[one, broken], &|| ()).is_err());
        assert_eq!(version(&sql), 1);
        assert!(
            sql.prepare("SELECT y FROM a").is_err(),
            "half a step stayed"
        );

        migrate(&mut sql, &[one, "ALTER TABLE a ADD COLUMN y"], &|| ())
            .expect("the second version");
        assert_eq!(version(&sql), 2);
        let kept: i64 = sql
            .query_row("SELECT x FROM a", [], |r| r.get(0))
            .expect("kept");
        assert_eq!(kept, 7);
        assert!(matches!(
            migrate(&mut sql, &[one], &|| ()),
            Err(StoreError::Newer {
                found: 2,
                newest: 1
            })
        ));
    }
}
