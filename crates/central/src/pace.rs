//! When bytes last moved on a connection: what tells a client that reads slowly from one that does
//! not read, and a quiet network from a dead one.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;
use tokio::time::Instant;

/// When bytes last moved, each way.
pub(crate) struct Pace(Mutex<Moved>);

#[derive(Clone, Copy)]
struct Moved {
    /// The client sent some.
    sent: Instant,
    /// The client took some.
    took: Instant,
}

impl Default for Pace {
    fn default() -> Self {
        let now = Instant::now();
        Self(Mutex::new(Moved {
            sent: now,
            took: now,
        }))
    }
}

impl Pace {
    fn lock(&self) -> MutexGuard<'_, Moved> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When the client last took bytes, as far as the service can tell: when a write that had to
    /// wait went on. The kernel then had room again, which only bytes that reached the client make.
    /// What it takes at once says nothing: it does so for a client that is long gone, until its
    /// buffer is full.
    pub fn took(&self) -> Instant {
        self.lock().took
    }

    /// Notes that the client took bytes.
    pub fn take(&self) {
        self.lock().took = Instant::now();
    }

    /// When bytes last moved, whichever way.
    pub fn moved(&self) -> Instant {
        let moved = self.lock();
        moved.sent.max(moved.took)
    }
}

/// A stream that notes its pace.
pub(crate) struct Paced<S> {
    stream: S,
    pace: Arc<Pace>,
    /// The last write had to wait.
    waits: bool,
    stopped: watch::Receiver<bool>,
    /// Called once, before the first write after the service began to stop.
    at_stop: Option<fn(&S)>,
}

impl<S> Paced<S> {
    pub fn new(
        stream: S,
        pace: Arc<Pace>,
        stopped: watch::Receiver<bool>,
        at_stop: fn(&S),
    ) -> Self {
        Self {
            stream,
            pace,
            waits: false,
            stopped,
            at_stop: Some(at_stop),
        }
    }

    pub fn into_inner(self) -> S {
        self.stream
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Paced<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(cx, buf))?;
        if buf.filled().len() > before {
            self.pace.lock().sent = Instant::now();
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Paced<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if *self.stopped.borrow()
            && let Some(at_stop) = self.at_stop.take()
        {
            at_stop(&self.stream);
        }
        let wrote = Pin::new(&mut self.stream).poll_write(cx, bytes);
        if self.waits && matches!(wrote, Poll::Ready(Ok(1..))) {
            self.pace.take();
        }
        self.waits = wrote.is_pending();
        wrote
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::advance;

    #[tokio::test(start_paused = true)]
    async fn only_a_write_that_had_to_wait_is_a_sign_of_the_client() {
        // Ten bytes fit between the two, as in a kernel's buffer.
        let (service, mut client) = tokio::io::duplex(10);
        let pace = Arc::new(Pace::default());
        let (_stop, stopped) = watch::channel(false);
        let mut service = Paced::new(service, pace.clone(), stopped, |_| ());
        let second = Duration::from_secs(1);
        let start = Instant::now();
        advance(second).await;
        service.write_all(&[0; 10]).await.expect("it fits");
        assert_eq!(pace.took(), start, "no one took it");

        assert_eq!(try_write(&mut service).await, None, "it is full");
        advance(second).await;
        client.read_exact(&mut [0; 4]).await.expect("read");
        assert_eq!(try_write(&mut service).await, Some(4));
        assert_eq!(pace.took(), start + 2 * second);
        assert_eq!(pace.moved(), pace.took());

        advance(second).await;
        client.write_all(&[0; 1]).await.expect("sent");
        service.read_exact(&mut [0; 1]).await.expect("read");
        assert_eq!(pace.moved(), start + 3 * second);
        assert_eq!(pace.took(), start + 2 * second, "it took nothing more");
    }

    /// Tries once to write ten bytes. None when it has to wait.
    async fn try_write(stream: &mut Paced<tokio::io::DuplexStream>) -> Option<usize> {
        std::future::poll_fn(|cx| {
            Poll::Ready(match Pin::new(&mut *stream).poll_write(cx, &[0; 10]) {
                Poll::Ready(wrote) => Some(wrote.expect("open")),
                Poll::Pending => None,
            })
        })
        .await
    }
}
