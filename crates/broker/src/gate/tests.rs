//! Reloads forced to overlap through `reload_with`, whose seams run where a reload reads its file
//! and where it finds another reload running.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::engine::EngineError;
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

/// What reload B did, in the order it did it.
enum B {
    /// It found reload A running and waits for it.
    Waits,
    Done(Result<u64, PolicyError>),
}

/// Runs reload A, and while A holds its read, starts reload B on another thread after `between`.
/// A lets go of its read only once B has either found it must wait, which the one-at-a-time rule
/// makes it do, or finished, which it can only do without that rule. Returns A's result, B's,
/// and whether B waited.
fn overlap(
    broker: &Broker<NoEngine>,
    path: &Path,
    between: impl FnOnce() + Send + 'static,
) -> (Result<u64, PolicyError>, Result<u64, PolicyError>, bool) {
    let (events, seen) = mpsc::channel();
    let (b, b_path) = (broker.clone(), path.to_owned());
    let mut first = None;
    let a = broker.reload_with(
        || {},
        || {
            let read = Policy::read(path);
            std::thread::spawn(move || {
                between();
                let waits = events.clone();
                let done = b.reload_with(
                    move || {
                        let _ = waits.send(B::Waits);
                    },
                    || Policy::read(&b_path),
                );
                let _ = events.send(B::Done(done));
            });
            first = Some(
                seen.recv_timeout(Duration::from_secs(10))
                    .expect("reload B starts"),
            );
            read
        },
    );
    let (b, waited) = match first.expect("reload A read") {
        B::Done(b) => (b, false),
        B::Waits => match seen.recv().expect("reload B ends") {
            B::Done(b) => (b, true),
            B::Waits => unreachable!("reload B waits once"),
        },
    };
    (a, b, waited)
}

#[test]
fn a_reload_that_starts_while_another_reads_waits_for_it() {
    let (_dir, path, broker) = broker_at(1);
    std::fs::write(&path, policy(2)).expect("write");
    let writer = path.clone();
    let (a, b, waited) = overlap(&broker, &path, move || {
        std::fs::write(&writer, policy(3)).expect("write");
    });
    assert!(waited, "reload B ran while reload A held its read");
    assert_eq!((a.ok(), b.ok()), (Some(2), Some(3)));
    assert_eq!(loaded(&broker), Some(3));
}

#[test]
fn a_reload_that_read_a_valid_file_does_not_undo_a_later_failed_one() {
    let (_dir, path, broker) = broker_at(1);
    std::fs::write(&path, policy(2)).expect("write");
    let writer = path.clone();
    let (a, b, waited) = overlap(&broker, &path, move || {
        std::fs::write(&writer, "{").expect("write");
    });
    assert!(waited, "reload B ran while reload A held its read");
    assert_eq!(a.ok(), Some(2));
    assert!(matches!(b, Err(PolicyError::Invalid(_))));
    assert_eq!(loaded(&broker), None, "the file on disk is not valid");
}

#[test]
fn a_policy_from_elsewhere_is_installed_or_leaves_none() {
    let (_dir, _path, broker) = broker_at(7);
    let next = Policy::parse(policy(8).as_bytes()).expect("valid");
    assert_eq!(broker.reload_from(|| Ok(next.clone())).ok(), Some(8));
    assert_eq!(loaded(&broker), Some(8));
    let refused = broker.reload_from(|| Err(PolicyError::Refused("the caller's".into())));
    assert!(refused.is_err());
    assert_eq!(loaded(&broker), None);
}
