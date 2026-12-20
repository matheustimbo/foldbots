//! A lab for exits: a fresh temporary directory, a fake model upstream on loopback, a recording
//! tools endpoint, and clients that speak to an exit's socket the way a bot would.

#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http::{HeaderMap, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use node::{
    BotId, Credential, CredentialKind, Exit, ExitBody, ExitConfig, ToolsEndpoint, Upstream,
    UpstreamAuth, body,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use tokio::sync::{Barrier, mpsc};
use tokio::task::{JoinHandle, JoinSet};

pub const LIMIT: Duration = Duration::from_secs(5);
/// The host's credential in tests. It looks like no real key, and [`shown`] hides it anyway.
pub const SECRET: &str = "host-credential-for-tests";

/// The values of header `name`, with the host's credential shown as `<host credential>`, so a
/// failure message never prints it.
pub fn shown(headers: &HeaderMap, name: &str) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .map(|value| String::from_utf8_lossy(value.as_bytes()).replace(SECRET, "<host credential>"))
        .collect()
}

pub async fn within<F: Future>(what: &str, future: F) -> F::Output {
    match tokio::time::timeout(LIMIT, future).await {
        Ok(output) => output,
        Err(_) => panic!("{what}: no result within {LIMIT:?}"),
    }
}

/// A helper task that ends with the test: dropping the guard aborts it.
pub struct Background(JoinHandle<()>);

impl Drop for Background {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub fn background(future: impl Future<Output = ()> + Send + 'static) -> Background {
    Background(tokio::spawn(future))
}

/// Reads until the end of an HTTP head and returns everything read. Fails if the stream ends
/// first.
pub async fn read_head(stream: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
    let mut head = Vec::new();
    let mut buffer = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buffer).await.expect("read head");
        assert!(n > 0, "the stream ended inside a head: {head:?}");
        head.extend_from_slice(&buffer[..n]);
    }
    head
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Lab {
    pub dir: tempfile::TempDir,
}

impl Lab {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("tempdir"),
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn credential(&self, kind: CredentialKind) -> Credential {
        let path = self.path("credential");
        std::fs::write(&path, format!("{SECRET}\n")).expect("write credential");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        Credential::from_file(&path, kind).expect("credential")
    }

    pub fn config(&self, bot: &str, origin: &str, auth: UpstreamAuth) -> ExitConfig {
        ExitConfig {
            bot: BotId::new(bot),
            dir: self.path(&format!("{bot}-egress")),
            upstream: Upstream::new(origin, auth).expect("upstream"),
        }
    }

    pub fn exit(&self, bot: &str, origin: &str, tools: &Tools) -> Exit {
        let auth = UpstreamAuth::HostCredential(self.credential(CredentialKind::ApiKey));
        Exit::open(self.config(bot, origin, auth), tools.clone()).expect("open exit")
    }
}

/// What the fake upstream received.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

type Reply = dyn Fn(&Seen) -> Response<ExitBody> + Send + Sync;

/// A model upstream on loopback that records every request and answers with `reply`.
pub struct FakeUpstream {
    pub origin: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    task: JoinHandle<()>,
}

impl FakeUpstream {
    pub async fn start(
        reply: impl Fn(&Seen) -> Response<ExitBody> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind upstream");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reply: Arc<Reply> = Arc::new(reply);
        let task = tokio::spawn({
            let seen = seen.clone();
            async move {
                // Aborting the accept loop drops this set, which aborts every connection.
                let mut connections = JoinSet::new();
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        return;
                    };
                    while connections.try_join_next().is_some() {}
                    let (seen, reply) = (seen.clone(), reply.clone());
                    connections.spawn(async move {
                        let service = service_fn(move |request: Request<Incoming>| {
                            let (seen, reply) = (seen.clone(), reply.clone());
                            async move {
                                let (parts, incoming) = request.into_parts();
                                let body = incoming.collect().await?.to_bytes();
                                let request = Seen {
                                    method: parts.method.to_string(),
                                    target: parts.uri.to_string(),
                                    headers: parts.headers,
                                    body,
                                };
                                let response = reply(&request);
                                lock(&seen).push(request);
                                Ok::<_, hyper::Error>(response)
                            }
                        });
                        let _ = hyper::server::conn::http1::Builder::new()
                            .serve_connection(TokioIo::new(stream), service)
                            .await;
                    });
                }
            }
        });
        Self { origin, seen, task }
    }

    pub async fn ok() -> Self {
        Self::start(|_| Response::new(body("upstream answer"))).await
    }

    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }
}

impl Drop for FakeUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// An origin on loopback where nothing listens.
pub async fn dead_origin() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    drop(listener);
    origin
}

/// A body fed chunk by chunk from the test.
pub struct ChannelBody(pub mpsc::UnboundedReceiver<Bytes>);

impl hyper::body::Body for ChannelBody {
    type Data = Bytes;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        self.0
            .poll_recv(cx)
            .map(|chunk| chunk.map(|c| Ok(Frame::data(c))))
    }
}

/// One call the tools endpoint received.
#[derive(Clone, Debug)]
pub struct ToolCall {
    pub bot: BotId,
    pub target: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

/// A tools endpoint that records each call and answers 200 with the bot's identity. With a gate,
/// its first call waits at the gate.
#[derive(Clone, Default)]
pub struct Tools {
    calls: Arc<Mutex<Vec<ToolCall>>>,
    gate: Option<(Arc<Barrier>, Arc<AtomicBool>)>,
}

impl Tools {
    pub fn gated(barrier: Arc<Barrier>) -> Self {
        Self {
            calls: Arc::default(),
            gate: Some((barrier, Arc::new(AtomicBool::new(false)))),
        }
    }

    pub fn calls(&self) -> Vec<ToolCall> {
        lock(&self.calls).clone()
    }
}

impl ToolsEndpoint for Tools {
    async fn call(&self, bot: &BotId, request: Request<Bytes>) -> Response<ExitBody> {
        let (parts, body) = request.into_parts();
        lock(&self.calls).push(ToolCall {
            bot: bot.clone(),
            target: parts.uri.to_string(),
            headers: parts.headers,
            body,
        });
        if let Some((barrier, passed)) = &self.gate
            && !passed.swap(true, Ordering::SeqCst)
        {
            barrier.wait().await;
        }
        Response::new(node::body(bot.to_string()))
    }
}

/// Sends one request on a new connection to the socket, the way a well-behaved client would.
pub async fn send(socket: &Path, request: Request<Full<Bytes>>) -> Response<Incoming> {
    let stream = UnixStream::connect(socket).await.expect("connect");
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .expect("handshake");
    tokio::spawn(connection);
    within("response head", sender.send_request(request))
        .await
        .expect("send request")
}

pub fn post(target: &str, body: impl Into<Bytes>) -> Request<Full<Bytes>> {
    Request::post(target)
        .header("host", "localhost")
        .body(Full::new(body.into()))
        .expect("request")
}

pub async fn text(response: Response<Incoming>) -> (StatusCode, String) {
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// Writes `bytes` on a new connection and reads one response head and its `content-length` body,
/// or until the exit closes the connection.
pub async fn raw(socket: &Path, bytes: &[u8]) -> String {
    let mut stream = UnixStream::connect(socket).await.expect("connect");
    // The exit may close before it reads everything; that is an answer too. An exit that neither
    // reads nor closes fails the test.
    let _ = within("raw write", stream.write_all(bytes)).await;
    let mut answer = Vec::new();
    within("raw answer", async {
        let mut buffer = [0u8; 4096];
        loop {
            if let Some(end) = answer.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&answer[..end]).to_ascii_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .and_then(|n| n.trim().parse().ok())
                    .unwrap_or(0);
                if answer.len() >= end + 4 + length {
                    return;
                }
            }
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => return,
                Ok(n) => answer.extend_from_slice(&buffer[..n]),
            }
        }
    })
    .await;
    String::from_utf8_lossy(&answer).into_owned()
}

/// Writes `bytes` on a new connection and reads until the exit has given `count` final answers
/// (an informational `1xx` does not count) or closed the connection. Each answer's body must have
/// a `content-length`.
pub async fn raw_answers(socket: &Path, bytes: &[u8], count: usize) -> String {
    let mut stream = UnixStream::connect(socket).await.expect("connect");
    let _ = within("raw write", stream.write_all(bytes)).await;
    let mut answer = Vec::new();
    within("raw answers", async {
        let mut buffer = [0u8; 4096];
        loop {
            if complete_answers(&answer) >= count {
                return;
            }
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => return,
                Ok(n) => answer.extend_from_slice(&buffer[..n]),
            }
        }
    })
    .await;
    String::from_utf8_lossy(&answer).into_owned()
}

/// How many final answers `bytes` holds whole.
fn complete_answers(bytes: &[u8]) -> usize {
    let mut done = 0;
    let mut at = 0;
    while let Some(end) = bytes[at..].windows(4).position(|w| w == b"\r\n\r\n") {
        let head = String::from_utf8_lossy(&bytes[at..at + end]).to_ascii_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0);
        let next = at + end + 4 + length;
        if next > bytes.len() {
            break;
        }
        if status_of(&head) >= 200 {
            done += 1;
        }
        at = next;
    }
    done
}

/// Writes `bytes` on a new connection, closes the writing half, and reads until the exit closes
/// the connection.
pub async fn raw_then_hang_up(socket: &Path, bytes: &[u8]) -> String {
    let mut stream = UnixStream::connect(socket).await.expect("connect");
    let _ = within("raw write", stream.write_all(bytes)).await;
    let _ = within("raw shutdown", stream.shutdown()).await;
    let mut answer = Vec::new();
    let _ = within("answer to garbage", stream.read_to_end(&mut answer)).await;
    String::from_utf8_lossy(&answer).into_owned()
}

/// The status code of the first response in `answer`, or 0 when there is none.
pub fn status_of(answer: &str) -> u16 {
    let answer = answer.to_ascii_uppercase();
    answer
        .strip_prefix("HTTP/1.1 ")
        .or_else(|| answer.strip_prefix("HTTP/1.0 "))
        .and_then(|rest| rest.get(..3))
        .and_then(|code| code.parse().ok())
        .unwrap_or(0)
}
