//! What waits to be written to one connection, bounded in bytes.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// Why the service closes a connection. A client sees the name as the close frame's reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// The client sent a frame the service cannot decode.
    UndecodableFrame,
    /// The client's contract version is older than the oldest served.
    UnsupportedVersion,
    /// The client did not say `hello` in time.
    HelloTimeout,
    /// The client reads slower than the service writes, past the bound.
    SlowReader,
    /// The service is stopping.
    GoingAway,
    /// The client closed the connection, or it broke.
    Gone,
}

impl CloseReason {
    /// The close frame's status code and reason.
    pub fn code(self) -> (u16, &'static str) {
        match self {
            Self::UndecodableFrame => (1007, "undecodableFrame"),
            Self::UnsupportedVersion => (1008, "unsupportedVersion"),
            Self::HelloTimeout => (1008, "helloTimeout"),
            Self::SlowReader => (1013, "slowReader"),
            Self::GoingAway => (1001, "goingAway"),
            Self::Gone => (1000, ""),
        }
    }
}

pub(crate) struct Outbox {
    inner: Mutex<Inner>,
    changed: Notify,
    max: usize,
    /// Bytes waiting for every connection.
    total: Arc<AtomicUsize>,
}

struct Inner {
    frames: VecDeque<Utf8Bytes>,
    /// Bytes waiting, the frame being written included.
    bytes: usize,
    /// Why the connection ends, once the frames before it are written.
    ending: Option<CloseReason>,
    /// The connection ends now, whatever waits.
    cut: bool,
}

pub(crate) enum Next {
    Frame(Utf8Bytes),
    Close(CloseReason),
}

impl Outbox {
    pub fn new(max: usize, total: Arc<AtomicUsize>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                frames: VecDeque::new(),
                bytes: 0,
                ending: None,
                cut: false,
            }),
            changed: Notify::new(),
            max,
            total,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a frame. Past the bound the connection is cut instead: a client that lost a frame
    /// must not go on, and one that comes back reads the state.
    pub fn push(&self, frame: Utf8Bytes) {
        let mut inner = self.lock();
        if inner.ending.is_some() {
            return;
        }
        let len = frame.len();
        if inner.bytes + len > self.max {
            drop(inner);
            return self.cut(CloseReason::SlowReader);
        }
        inner.bytes += len;
        inner.frames.push_back(frame);
        self.total.fetch_add(len, Ordering::Relaxed);
        drop(inner);
        self.changed.notify_one();
    }

    /// Ends the connection once what waits is written. The first reason holds.
    pub fn end(&self, why: CloseReason) {
        self.lock().ending.get_or_insert(why);
        self.changed.notify_one();
    }

    /// Ends the connection now, and frees what waits.
    pub fn cut(&self, why: CloseReason) {
        let mut inner = self.lock();
        inner.ending.get_or_insert(why);
        inner.cut = true;
        let freed: usize = inner.frames.drain(..).map(|f| f.len()).sum();
        inner.bytes -= freed;
        self.total.fetch_sub(freed, Ordering::Relaxed);
        drop(inner);
        self.changed.notify_one();
    }

    /// Bytes waiting, the frame being written included.
    pub fn waiting(&self) -> usize {
        self.lock().bytes
    }

    /// Bytes that cutting the connection would free at once.
    pub fn queued(&self) -> usize {
        self.lock().frames.iter().map(|f| f.len()).sum()
    }

    /// The next thing to write. One task calls it, and [`Outbox::written`] after each frame.
    pub async fn next(&self) -> Next {
        loop {
            {
                let mut inner = self.lock();
                if let Some(frame) = inner.frames.pop_front() {
                    return Next::Frame(frame);
                }
                if let Some(why) = inner.ending {
                    return Next::Close(why);
                }
            }
            self.changed.notified().await;
        }
    }

    /// The frame from [`Outbox::next`] left, or never will.
    pub fn written(&self, len: usize) {
        self.lock().bytes -= len;
        self.total.fetch_sub(len, Ordering::Relaxed);
    }

    /// Resolves once the connection is cut. The task that writes awaits it beside a write.
    pub async fn is_cut(&self) {
        loop {
            if self.lock().cut {
                return;
            }
            self.changed.notified().await;
        }
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let left = self.lock().bytes;
        self.total.fetch_sub(left, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outbox(max: usize) -> (Outbox, Arc<AtomicUsize>) {
        let total = Arc::new(AtomicUsize::new(0));
        (Outbox::new(max, total.clone()), total)
    }

    #[tokio::test]
    async fn an_outbox_past_its_bound_frees_what_it_holds_and_closes() {
        let (out, total) = outbox(10);
        out.push("12345".into());
        out.push("67890".into());
        assert_eq!((out.waiting(), total.load(Ordering::Relaxed)), (10, 10));
        let Next::Frame(first) = out.next().await else {
            panic!("a frame waits");
        };
        // The one being written still counts: it is still in memory.
        out.push("x".into());
        out.is_cut().await;
        assert_eq!(total.load(Ordering::Relaxed), first.len());
        out.written(first.len());
        assert_eq!((out.waiting(), total.load(Ordering::Relaxed)), (0, 0));
        assert!(matches!(
            out.next().await,
            Next::Close(CloseReason::SlowReader)
        ));
        out.push("late".into());
        assert_eq!(total.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn an_end_waits_for_the_frames_before_it() {
        let (out, total) = outbox(100);
        out.push("reply".into());
        out.end(CloseReason::UndecodableFrame);
        out.end(CloseReason::GoingAway);
        assert!(matches!(out.next().await, Next::Frame(_)));
        assert!(matches!(
            out.next().await,
            Next::Close(CloseReason::UndecodableFrame)
        ));
        drop(out);
        assert_eq!(total.load(Ordering::Relaxed), 0);
    }
}
