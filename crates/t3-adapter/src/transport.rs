//! One task owns the socket. Callers reach it through one ordered channel of commands, so a call's
//! request always goes out before its ack or its interrupt.
//!
//! The connection is open until the socket closes, T3 Code sends a `Defect`, or a frame breaks the
//! protocol. Then every call still waiting ends with that reason, and every later call with
//! `Disconnected`. The task also ends once no `T3Client` and no stream that has not ended holds
//! the transport.
//!
//! Each call id the task knows is in one of two states:
//!
//! - waiting for its `Exit`, for a unary call;
//! - streaming, for a stream. Each `Chunk` goes to the consumer unacked, and the consumer acks it
//!   when it takes it, so a slow consumer pauses T3 Code. T3 Code 0.1.17 sends one chunk and waits
//!   for its ack before the next, so a stream holds one chunk at a time. The task allows
//!   `MAX_UNACKED` before it calls the server broken, which bounds memory to that many chunks.
//!
//! An id the task does not know is gone: its call ended, or its caller dropped it. When a caller
//! drops a call before its `Exit` (a timed-out unary call, a dropped stream), the task tells T3
//! Code to stop it with `Interrupt` and forgets it. A frame for a gone id is neither delivered nor
//! acked.
//!
//! A unary call, and a stream made for a bot, carries a [`Slot`] with its request, and the slot is
//! held for as long as T3 Code may still be working on the request: until its `Exit` arrives, whether the caller still waits
//! or dropped the call, or the connection ends. T3 Code answers an interrupted request with its
//! `Exit` (contract: `an_interrupted_call_still_ends_with_its_exit`). An interrupted request
//! whose `Exit` never comes gives its slot back after the client's interrupt grace, and is
//! counted in [`Transport::unanswered_interrupts`]: past that, the work T3 Code may still be doing
//! no longer counts against a bound.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use broker::Slot;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::wire::{self, ClientFrame, Exit, ServerFrame};

/// What a connection runs over: TCP to T3 Code, a Unix socket to the node's gate.
pub(crate) trait Wire: AsyncRead + AsyncWrite + Unpin + Send + 'static {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> Wire for T {}

/// Chunks a stream may hold that its consumer has not taken. A server that sends more ignores
/// acks, and the connection ends with a protocol error.
const MAX_UNACKED: usize = 16;

/// How long an interrupted unary call holds its slot waiting for its `Exit`, by default. T3 Code
/// answers an interrupt at once, so only a server that lost the request or stopped reading waits
/// this long; a longer grace would lock its bot out for as long.
pub(crate) const INTERRUPT_GRACE: Duration = Duration::from_secs(10);

/// How a call ended without a value.
#[derive(Clone, Debug)]
pub(crate) enum CallError {
    Disconnected,
    /// T3 Code's failure cause for this call, unchanged.
    Failure(Value),
    /// T3 Code reported a protocol defect for the whole connection.
    Defect(Value),
    /// T3 Code sent a frame that breaks the protocol. The detail holds no value it sent.
    Protocol(String),
}

type Chunk = Result<Vec<Value>, CallError>;

enum Call {
    Unary {
        reply: oneshot::Sender<Result<Value, CallError>>,
        /// Held until the call's `Exit`, also after the caller dropped it.
        slot: Slot,
    },
    Stream {
        chunks: mpsc::UnboundedSender<Chunk>,
        unacked: usize,
        /// The same as a unary call's, for a stream made for a bot.
        slot: Option<Slot>,
    },
}

impl Call {
    fn end(self, error: CallError) {
        match self {
            Call::Unary { reply, .. } => {
                let _ = reply.send(Err(error));
            }
            Call::Stream { chunks, .. } => {
                let _ = chunks.send(Err(error));
            }
        }
    }
}

enum Command {
    Call {
        id: u64,
        tag: &'static str,
        payload: Value,
        call: Call,
    },
    /// The consumer took a chunk of this stream.
    Ack(u64),
    /// The caller no longer wants this call. Its slot is held until `until` at most.
    Cancel { id: u64, until: Instant },
}

#[derive(Clone)]
pub(crate) struct Transport {
    commands: mpsc::UnboundedSender<Command>,
    ids: Arc<AtomicU64>,
    /// How long a unary call this handle interrupts may hold its slot without an `Exit`.
    pub(crate) grace: Duration,
    unanswered: Arc<AtomicU64>,
}

impl Transport {
    pub(crate) fn spawn<S: Wire>(socket: WebSocketStream<S>) -> Self {
        let (commands, inbox) = mpsc::unbounded_channel();
        let unanswered = Arc::new(AtomicU64::new(0));
        tokio::spawn(run(socket, inbox, unanswered.clone()));
        Self {
            commands,
            ids: Arc::new(AtomicU64::new(1)),
            grace: INTERRUPT_GRACE,
            unanswered,
        }
    }

    /// Whether calls still go out: false once the socket closed.
    pub(crate) fn is_open(&self) -> bool {
        !self.commands.is_closed()
    }

    /// Resolves once the socket closed.
    pub(crate) async fn closed(&self) {
        self.commands.closed().await;
    }

    /// Interrupted unary calls whose `Exit` never came within the grace, since the connection
    /// opened.
    pub(crate) fn unanswered_interrupts(&self) -> u64 {
        self.unanswered.load(Ordering::Relaxed)
    }

    fn submit(&self, id: u64, tag: &'static str, payload: Value, call: Call) {
        let command = Command::Call {
            id,
            tag,
            payload,
            call,
        };
        if let Err(mpsc::error::SendError(Command::Call { call, .. })) = self.commands.send(command)
        {
            call.end(CallError::Disconnected);
        }
    }

    /// Resolves on the call's `Exit`. Dropped before that, as on a timeout, it interrupts the call.
    /// `slot` is held until the `Exit`, also when this future was dropped first.
    pub(crate) async fn unary(
        &self,
        tag: &'static str,
        payload: Value,
        slot: Slot,
    ) -> Result<Value, CallError> {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = oneshot::channel();
        self.submit(id, tag, payload, Call::Unary { reply, slot });
        let mut cancel = CancelOnDrop {
            commands: Some(&self.commands),
            id,
            grace: self.grace,
        };
        let answer = answer.await.unwrap_or(Err(CallError::Disconnected));
        cancel.commands = None;
        answer
    }

    /// `slot` is held until the `Exit`, also when the stream was dropped first.
    pub(crate) fn stream(&self, tag: &'static str, payload: Value, slot: Option<Slot>) -> Stream {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let (chunks, receiver) = mpsc::unbounded_channel();
        let unacked = 0;
        let call = Call::Stream {
            chunks,
            unacked,
            slot,
        };
        self.submit(id, tag, payload, call);
        Stream {
            commands: Some(self.commands.clone()),
            id,
            grace: self.grace,
            chunks: receiver,
        }
    }
}

struct CancelOnDrop<'a> {
    commands: Option<&'a mpsc::UnboundedSender<Command>>,
    id: u64,
    grace: Duration,
}

impl Drop for CancelOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(commands) = self.commands {
            let until = Instant::now() + self.grace;
            let _ = commands.send(Command::Cancel { id: self.id, until });
        }
    }
}

/// The chunks of one stream call. It keeps the connection open until the stream ends, and
/// dropping it before then interrupts the stream.
pub(crate) struct Stream {
    /// `None` once the stream has ended, which releases the connection.
    commands: Option<mpsc::UnboundedSender<Command>>,
    id: u64,
    grace: Duration,
    chunks: mpsc::UnboundedReceiver<Chunk>,
}

impl Stream {
    /// The next chunk. Taking it acks it. `None` once the stream has ended.
    pub(crate) async fn next_chunk(&mut self) -> Option<Chunk> {
        let chunk = self.chunks.recv().await;
        match (&chunk, &self.commands) {
            (Some(Ok(_)), Some(commands)) => {
                let _ = commands.send(Command::Ack(self.id));
            }
            // An error is the stream's last chunk.
            _ => self.commands = None,
        }
        chunk
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(commands) = &self.commands {
            let until = Instant::now() + self.grace;
            let _ = commands.send(Command::Cancel { id: self.id, until });
        }
    }
}

type Sink<S> = futures_util::stream::SplitSink<WebSocketStream<S>, WsMessage>;

/// The calls the task knows: those a caller waits on, and the interrupted ones whose `Exit` has
/// not come, each with its slot and when to stop waiting.
#[derive(Default)]
struct Calls {
    open: HashMap<u64, Call>,
    interrupted: HashMap<u64, (Instant, Slot)>,
}

impl Calls {
    /// The first time an interrupted call stops waiting.
    fn next_expiry(&self) -> Option<Instant> {
        self.interrupted.values().map(|(until, _)| *until).min()
    }

    /// Gives back the slots of interrupted calls past their grace, counting each.
    fn expire(&mut self, unanswered: &AtomicU64) {
        let now = Instant::now();
        self.interrupted.retain(|_, (until, _)| {
            let waits = *until > now;
            if !waits {
                unanswered.fetch_add(1, Ordering::Relaxed);
            }
            waits
        });
    }
}

async fn run<S: Wire>(
    socket: WebSocketStream<S>,
    mut inbox: mpsc::UnboundedReceiver<Command>,
    unanswered: Arc<AtomicU64>,
) {
    let (mut sink, mut source) = socket.split();
    let mut calls = Calls::default();
    let reason = loop {
        let expiry = calls.next_expiry();
        let step = tokio::select! {
            command = inbox.recv() => match command {
                Some(command) => obey(command, &mut calls, &mut sink).await,
                None => Err(CallError::Disconnected),
            },
            message = source.next() => match message {
                Some(Ok(WsMessage::Text(text))) => deliver(&text, &mut calls),
                Some(Ok(WsMessage::Close(_)) | Err(_)) | None => Err(CallError::Disconnected),
                Some(Ok(_)) => Ok(()),
            },
            () = sleep_until(expiry.unwrap_or_else(Instant::now)), if expiry.is_some() => {
                calls.expire(&unanswered);
                Ok(())
            }
        };
        if let Err(reason) = step {
            break reason;
        }
    };
    for (_, call) in calls.open.drain() {
        call.end(reason.clone());
    }
    // The connection is gone, and T3 Code's work for it with it.
    calls.interrupted.clear();
    inbox.close();
    while let Ok(command) = inbox.try_recv() {
        if let Command::Call { call, .. } = command {
            call.end(CallError::Disconnected);
        }
    }
    // Last, since it can wait on a peer that reads nothing.
    let _ = sink.close().await;
}

async fn write<S: Wire>(sink: &mut Sink<S>, frame: &ClientFrame<'_>) -> Result<(), CallError> {
    sink.send(WsMessage::text(wire::encode(frame)))
        .await
        .map_err(|_| CallError::Disconnected)
}

async fn obey<S: Wire>(
    command: Command,
    calls: &mut Calls,
    sink: &mut Sink<S>,
) -> Result<(), CallError> {
    match command {
        Command::Call {
            id,
            tag,
            payload,
            call,
        } => {
            let request = ClientFrame::Request {
                id: &id.to_string(),
                tag,
                payload: &payload,
                headers: [],
            };
            if let Err(error) = write(sink, &request).await {
                call.end(CallError::Disconnected);
                return Err(error);
            }
            calls.open.insert(id, call);
        }
        Command::Ack(id) => {
            if let Some(Call::Stream { unacked, .. }) = calls.open.get_mut(&id) {
                *unacked = unacked.saturating_sub(1);
                write(
                    sink,
                    &ClientFrame::Ack {
                        request_id: &id.to_string(),
                    },
                )
                .await?;
            }
        }
        Command::Cancel { id, until } => {
            if let Some(call) = calls.open.remove(&id) {
                let slot = match call {
                    Call::Unary { slot, .. } => Some(slot),
                    Call::Stream { slot, .. } => slot,
                };
                if let Some(slot) = slot {
                    calls.interrupted.insert(id, (until, slot));
                }
                write(
                    sink,
                    &ClientFrame::Interrupt {
                        request_id: &id.to_string(),
                    },
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// Hands each frame of one message to its call. A message that breaks the protocol, or a
/// `Defect`, ends the connection with that reason.
fn deliver(text: &str, calls: &mut Calls) -> Result<(), CallError> {
    for frame in wire::decode(text).map_err(CallError::Protocol)? {
        match frame {
            ServerFrame::Chunk { request_id, values } => {
                let Some(id) = known(calls, &request_id) else {
                    continue;
                };
                if let Some(Call::Stream {
                    chunks, unacked, ..
                }) = calls.open.get_mut(&id)
                {
                    if *unacked == MAX_UNACKED {
                        return Err(CallError::Protocol(format!(
                            "T3 Code sent more than {MAX_UNACKED} chunks the client had not acked"
                        )));
                    }
                    *unacked += 1;
                    // A failed send means the stream was dropped, and its `Cancel` is queued. That
                    // `Cancel` removes the stream and interrupts it.
                    let _ = chunks.send(Ok(values));
                }
            }
            ServerFrame::Exit { request_id, exit } => {
                let Ok(id) = request_id.parse::<u64>() else {
                    continue;
                };
                // An interrupted call's work has ended: its slot goes.
                calls.interrupted.remove(&id);
                let Some(call) = calls.open.remove(&id) else {
                    continue;
                };
                match (call, exit) {
                    (Call::Unary { reply, .. }, Exit::Success { value }) => {
                        let _ = reply.send(Ok(value));
                    }
                    (call, Exit::Failure { cause }) => call.end(CallError::Failure(cause)),
                    // The stream ended. Dropping its sender ends the consumer's stream.
                    (Call::Stream { .. }, Exit::Success { .. }) => {}
                }
            }
            ServerFrame::Defect { defect } => return Err(CallError::Defect(defect)),
            ServerFrame::Ignored => {}
        }
    }
    Ok(())
}

/// The id of a call a caller waits on, from the `requestId` T3 Code echoes back.
fn known(calls: &Calls, request_id: &str) -> Option<u64> {
    request_id
        .parse()
        .ok()
        .filter(|id| calls.open.contains_key(id))
}
