//! One task owns the socket. Callers reach it through channels.
//!
//! A unary call resolves on its `Exit`. A stream gets each value of each `Chunk`, and every chunk
//! is acked. When the socket closes, every pending call and every open stream ends with
//! `Disconnected`, and so does every call made afterwards.

use std::collections::HashMap;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::wire::{self, ClientFrame, Exit, ServerFrame};

pub(crate) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// How a call ended without a value.
#[derive(Debug)]
pub(crate) enum CallError {
    Disconnected,
    /// T3 Code's failure cause, unchanged.
    Failure(Value),
}

pub(crate) type StreamItems = mpsc::UnboundedReceiver<Result<Value, CallError>>;

enum Pending {
    Unary(oneshot::Sender<Result<Value, CallError>>),
    Stream(mpsc::UnboundedSender<Result<Value, CallError>>),
}

impl Pending {
    fn end(self, error: CallError) {
        match self {
            Pending::Unary(reply) => {
                let _ = reply.send(Err(error));
            }
            Pending::Stream(items) => {
                let _ = items.send(Err(error));
            }
        }
    }
}

struct Request {
    tag: &'static str,
    payload: Value,
    pending: Pending,
}

#[derive(Clone)]
pub(crate) struct Transport {
    requests: mpsc::UnboundedSender<Request>,
}

impl Transport {
    pub(crate) fn spawn(socket: Socket) -> Self {
        let (requests, inbox) = mpsc::unbounded_channel();
        tokio::spawn(run(socket, inbox));
        Self { requests }
    }

    pub(crate) async fn unary(
        &self,
        tag: &'static str,
        payload: Value,
    ) -> Result<Value, CallError> {
        let (reply, answer) = oneshot::channel();
        self.submit(Request {
            tag,
            payload,
            pending: Pending::Unary(reply),
        });
        answer.await.unwrap_or(Err(CallError::Disconnected))
    }

    pub(crate) fn stream(&self, tag: &'static str, payload: Value) -> StreamItems {
        let (items, receiver) = mpsc::unbounded_channel();
        self.submit(Request {
            tag,
            payload,
            pending: Pending::Stream(items),
        });
        receiver
    }

    fn submit(&self, request: Request) {
        if let Err(mpsc::error::SendError(request)) = self.requests.send(request) {
            request.pending.end(CallError::Disconnected);
        }
    }
}

async fn run(socket: Socket, mut inbox: mpsc::UnboundedReceiver<Request>) {
    let (mut sink, mut source) = socket.split();
    let mut pending: HashMap<String, Pending> = HashMap::new();
    let mut next_id: u64 = 0;
    loop {
        tokio::select! {
            request = inbox.recv() => {
                let Some(request) = request else {
                    let _ = sink.close().await;
                    break;
                };
                next_id += 1;
                let id = next_id.to_string();
                let frame = wire::encode(&ClientFrame::Request {
                    id: &id,
                    tag: request.tag,
                    payload: &request.payload,
                    headers: [],
                });
                if sink.send(WsMessage::text(frame)).await.is_err() {
                    request.pending.end(CallError::Disconnected);
                    break;
                }
                pending.insert(id, request.pending);
            }
            message = source.next() => {
                let text = match message {
                    Some(Ok(WsMessage::Text(text))) => text,
                    Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(frames) = wire::decode(&text) else { continue };
                if deliver(frames, &mut pending, &mut sink).await.is_err() {
                    break;
                }
            }
        }
    }
    for (_, waiting) in pending.drain() {
        waiting.end(CallError::Disconnected);
    }
    inbox.close();
    while let Ok(request) = inbox.try_recv() {
        request.pending.end(CallError::Disconnected);
    }
}

type Sink = futures_util::stream::SplitSink<Socket, WsMessage>;

/// Hands each frame to its caller. Fails only when the socket cannot take an ack.
async fn deliver(
    frames: Vec<ServerFrame>,
    pending: &mut HashMap<String, Pending>,
    sink: &mut Sink,
) -> Result<(), ()> {
    for frame in frames {
        match frame {
            ServerFrame::Chunk { request_id, values } => {
                let ack = wire::encode(&ClientFrame::Ack {
                    request_id: &request_id,
                });
                sink.send(WsMessage::text(ack)).await.map_err(|_| ())?;
                if let Some(Pending::Stream(items)) = pending.get(&request_id) {
                    let open = values
                        .into_iter()
                        .all(|value| items.send(Ok(value)).is_ok());
                    if !open {
                        pending.remove(&request_id);
                    }
                }
            }
            ServerFrame::Exit { request_id, exit } => {
                let Some(waiting) = pending.remove(&request_id) else {
                    continue;
                };
                match (waiting, exit) {
                    (Pending::Unary(reply), Exit::Success { value }) => {
                        let _ = reply.send(Ok(value));
                    }
                    (waiting, Exit::Failure { cause }) => waiting.end(CallError::Failure(cause)),
                    (Pending::Stream(_), Exit::Success { .. }) => {}
                }
            }
            ServerFrame::Other => {}
        }
    }
    Ok(())
}
