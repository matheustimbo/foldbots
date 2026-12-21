//! Reloads forced to overlap through `reload_with`, the seam where a reload reads its file.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::engine::{ThreadEntry, ThreadView};

/// An engine the reload tests never reach.
struct NoEngine;

impl Engine for NoEngine {
    async fn threads(&self, _: &ProjectId, _: Slot) -> Result<Vec<ThreadEntry>, EngineError> {
        Err(EngineError)
    }

    async fn locate(&self, _: &ThreadId, _: Slot) -> Result<Option<ProjectId>, EngineError> {
        Err(EngineError)
    }

    async fn thread(&self, _: &ThreadId, _: Slot) -> Result<Option<ThreadView>, EngineError> {
        Err(EngineError)
    }

    async fn launch(&self, _: &BotId, _: &Launch, _: Slot) -> Result<ThreadId, EngineError> {
        Err(EngineError)
    }
}

fn policy(revision: u64) -> String {
    format!(
        r#"{{"format":1,"revision":{revision},"bots":{{"green":{{"launch_budget":1,
            "projects":{{"p":["read"]}}}}}}}}"#
    )
}

fn broker_at(revision: u64) -> (tempfile::TempDir, PathBuf, Broker<NoEngine>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("policy.json");
    std::fs::write(&path, policy(revision)).expect("write");
    let (broker, loaded) = Broker::open(&path, NoEngine, Timing::default()).expect("timing");
    assert_eq!(loaded.ok(), Some(revision));
    (dir, path, broker)
}

fn loaded(broker: &Broker<NoEngine>) -> Option<u64> {
    broker.lock().policy.as_ref().map(Policy::revision)
}

/// Runs reload A with `between` started while A holds its read: a second reload B on another
/// thread. Returns A's result, B's, and whether B finished while A still held its read.
fn overlap(
    broker: &Broker<NoEngine>,
    path: &Path,
    between: impl FnOnce() + Send + 'static,
) -> (Result<u64, PolicyError>, Result<u64, PolicyError>, bool) {
    let (done, finished) = mpsc::channel();
    let b = broker.clone();
    let mut early = None;
    let a = broker.reload_with(|| {
        let read = Policy::read(path);
        std::thread::spawn(move || {
            between();
            let _ = done.send(b.reload());
        });
        // Long enough for B to finish, if nothing makes it wait for A.
        early = finished.recv_timeout(Duration::from_millis(300)).ok();
        read
    });
    let b_finished_early = early.is_some();
    let b = early.unwrap_or_else(|| finished.recv().expect("reload B ends"));
    (a, b, b_finished_early)
}

#[test]
fn a_reload_that_starts_while_another_reads_waits_for_it() {
    let (_dir, path, broker) = broker_at(1);
    std::fs::write(&path, policy(2)).expect("write");
    let writer = path.clone();
    let (a, b, early) = overlap(&broker, &path, move || {
        std::fs::write(&writer, policy(3)).expect("write");
    });
    assert!(!early, "reload B ran while reload A held its read");
    assert_eq!((a.ok(), b.ok()), (Some(2), Some(3)));
    assert_eq!(loaded(&broker), Some(3));
}

#[test]
fn a_reload_that_read_a_valid_file_does_not_undo_a_later_failed_one() {
    let (_dir, path, broker) = broker_at(1);
    std::fs::write(&path, policy(2)).expect("write");
    let writer = path.clone();
    let (a, b, early) = overlap(&broker, &path, move || {
        std::fs::write(&writer, "{").expect("write");
    });
    assert!(!early, "reload B ran while reload A held its read");
    assert_eq!(a.ok(), Some(2));
    assert!(matches!(b, Err(PolicyError::Invalid(_))));
    assert_eq!(loaded(&broker), None, "the file on disk is not valid");
}
