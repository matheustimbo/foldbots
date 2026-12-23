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
    BotId, Credential, CredentialKind, Exit, ExitBody, ExitConfig, Limits, ModelPolicy,
    ToolsEndpoint, Upstream, UpstreamAuth, body,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use tokio::sync::{Barrier, mpsc};
use tokio::task::{JoinHandle, JoinSet};

/// When a wait counts as hung, on the clock of [`within_for`].
pub const LIMIT: Duration = Duration::from_secs(5);
/// When a call whose body takes the exit long to judge counts as hung. Judging the largest body is
/// over a second's work in a debug build, and how long that takes is the machine's to say, so this
/// is far past it. It need not be shorter than the exit's own waits of a minute: an exit that sits
/// one of those out answers 408 or 503, and every test that waits this long asserts another status.
pub const HUNG: Duration = Duration::from_secs(5 * 60);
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
    within_for(what, LIMIT, future).await
}

/// Like [`within`], with its own limit. The limit is counted in short sleeps of this runtime, not
/// between two looks at the clock: a machine that gives this process no time for some seconds
/// takes one of them, and what was due meanwhile still gets its turn. On a paused clock they add
/// up to the limit and cost no real time.
pub async fn within_for<F: Future>(what: &str, limit: Duration, future: F) -> F::Output {
    const SLEEPS: u32 = 500;
    let run_out = async {
        for _ in 0..SLEEPS {
            tokio::time::sleep(limit / SLEEPS).await;
        }
    };
    tokio::select! {
        biased;
        output = future => output,
        () = run_out => panic!("{what}: no result within {limit:?}"),
    }
}

/// Waits until `done` holds, checking every millisecond.
pub async fn until(what: &str, done: impl Fn() -> bool) {
    within(what, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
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
    /// The directory's canonical path, the form an exit reports its socket in.
    pub root: PathBuf,
}

impl Lab {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical temporary directory");
        Self { dir, root }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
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
            limits: Limits::default(),
            policy: ModelPolicy::default(),
        }
    }

    pub fn exit(&self, bot: &str, origin: &str, tools: &Tools) -> Exit {
        self.exit_with(bot, origin, tools, Limits::default())
    }

    /// An exit whose bot's model calls may do what `policy` opens.
    pub fn exit_with_policy(
        &self,
        bot: &str,
        origin: &str,
        tools: &Tools,
        policy: ModelPolicy,
    ) -> Exit {
        let auth = UpstreamAuth::HostCredential(self.credential(CredentialKind::ApiKey));
        let config = ExitConfig {
            policy,
            ..self.config(bot, origin, auth)
        };
        Exit::open(config, tools.clone()).expect("open exit")
    }

    pub fn exit_with(&self, bot: &str, origin: &str, tools: &Tools, limits: Limits) -> Exit {
        let auth = UpstreamAuth::HostCredential(self.credential(CredentialKind::ApiKey));
        let config = ExitConfig {
            limits,
            ..self.config(bot, origin, auth)
        };
        Exit::open(config, tools.clone()).expect("open exit")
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

/// A model upstream on loopback that records every request and answers with `reply`. Over TLS,
/// it also records the protocol each handshake agreed on, and counts the handshakes that failed.
pub struct FakeUpstream {
    pub origin: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    tls: Arc<Mutex<TlsLog>>,
    task: JoinHandle<()>,
}

#[derive(Clone, Debug, Default)]
pub struct TlsLog {
    /// The ALPN protocol of each handshake that succeeded.
    pub alpn: Vec<Option<String>>,
    pub failed_handshakes: usize,
}

impl FakeUpstream {
    pub async fn start(
        reply: impl Fn(&Seen) -> Response<ExitBody> + Send + Sync + 'static,
    ) -> Self {
        Self::serve(None, Arc::new(reply)).await
    }

    /// Serves over TLS with `config`, which offers `h2` and `http/1.1` but speaks only HTTP/1.
    pub async fn start_tls(
        config: rustls::ServerConfig,
        reply: impl Fn(&Seen) -> Response<ExitBody> + Send + Sync + 'static,
    ) -> Self {
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        Self::serve(Some(acceptor), Arc::new(reply)).await
    }

    async fn serve(tls: Option<tokio_rustls::TlsAcceptor>, reply: Arc<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind upstream");
        let scheme = if tls.is_some() { "https" } else { "http" };
        let origin = format!("{scheme}://{}", listener.local_addr().expect("addr"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::new(Mutex::new(TlsLog::default()));
        let task = tokio::spawn({
            let (seen, log) = (seen.clone(), log.clone());
            async move {
                // Aborting the accept loop drops this set, which aborts every connection.
                let mut connections = JoinSet::new();
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        return;
                    };
                    while connections.try_join_next().is_some() {}
                    let (seen, log, reply, tls) =
                        (seen.clone(), log.clone(), reply.clone(), tls.clone());
                    connections.spawn(async move {
                        match tls {
                            None => serve_http(TokioIo::new(stream), seen, reply).await,
                            Some(acceptor) => match acceptor.accept(stream).await {
                                Ok(stream) => {
                                    let alpn = stream.get_ref().1.alpn_protocol();
                                    let alpn =
                                        alpn.map(|p| String::from_utf8_lossy(p).into_owned());
                                    lock(&log).alpn.push(alpn);
                                    serve_http(TokioIo::new(stream), seen, reply).await
                                }
                                Err(_) => lock(&log).failed_handshakes += 1,
                            },
                        }
                    });
                }
            }
        });
        Self {
            origin,
            seen,
            tls: log,
            task,
        }
    }

    pub async fn ok() -> Self {
        Self::start(|_| Response::new(body("upstream answer"))).await
    }

    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }

    pub fn tls(&self) -> TlsLog {
        lock(&self.tls).clone()
    }
}

async fn serve_http<I>(io: I, seen: Arc<Mutex<Vec<Seen>>>, reply: Arc<Reply>)
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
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
        .serve_connection(io, service)
        .await;
}

impl Drop for FakeUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A certificate authority made when the test runs. Nothing of it is written to the repository.
pub struct TestCa {
    certified: rcgen::CertifiedIssuer<'static, rcgen::KeyPair>,
}

impl TestCa {
    pub fn new(name: &str) -> Self {
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).expect("ca params");
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params.key_usages = vec![
            rcgen::KeyUsagePurpose::KeyCertSign,
            rcgen::KeyUsagePurpose::CrlSign,
            rcgen::KeyUsagePurpose::DigitalSignature,
        ];
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, name);
        let key = rcgen::KeyPair::generate().expect("ca key");
        Self {
            certified: rcgen::CertifiedIssuer::self_signed(params, key).expect("ca"),
        }
    }

    /// The authority's certificate, as a PEM file the exit can be told to trust.
    pub fn pem(&self) -> String {
        self.certified.pem()
    }

    /// A server config for `127.0.0.1`, its certificate signed by this authority. It offers `h2`
    /// and `http/1.1`, so a client that offers `h2` gets it.
    pub fn server(&self) -> rustls::ServerConfig {
        let mut params =
            rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()]).expect("leaf params");
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        let key = rcgen::KeyPair::generate().expect("leaf key");
        let leaf = params.signed_by(&key, &self.certified).expect("leaf");
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
            )
            .expect("server config");
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        config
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
    send_for(LIMIT, socket, request).await
}

/// Like [`send`], for a body that takes the exit long to judge: see [`HUNG`].
pub async fn send_large(socket: &Path, request: Request<Full<Bytes>>) -> Response<Incoming> {
    send_for(HUNG, socket, request).await
}

async fn send_for(
    limit: Duration,
    socket: &Path,
    request: Request<Full<Bytes>>,
) -> Response<Incoming> {
    let stream = UnixStream::connect(socket).await.expect("connect");
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .expect("handshake");
    tokio::spawn(connection);
    within_for("response head", limit, sender.send_request(request))
        .await
        .expect("send request")
}

/// A model-call body of exactly `len` bytes that the default rule lets through as it is: one
/// long model name. `len` is at least 12.
pub fn json_of_len(len: usize) -> Vec<u8> {
    let mut body = br#"{"model":""#.to_vec();
    body.extend(std::iter::repeat_n(b'x', len - 12));
    body.extend_from_slice(br#""}"#);
    body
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
pub fn complete_answers(bytes: &[u8]) -> usize {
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
