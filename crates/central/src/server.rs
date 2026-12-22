//! The WebSocket listener, and the task of each connection.

use crate::Clock;
use crate::core::{Conn, Core, Job, Lane, OnStep, Shared, Step, busy, reply_frame};
use crate::courier::{Reports, carry};
use crate::engine::Engine;
use crate::limits::{Bucket, Limits, Timing};
use crate::origin::{self, Origin};
use crate::outbox::{CloseReason, Next, Outbox, PONGS_MAX};
use crate::space::digest;
use crate::store::{Store, StoreError};
use client_contract::bounds::FRAME_BYTES_MAX;
use client_contract::{Command, CommandEnvelope};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode, header};
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message, error::ProtocolError};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async_with_config};

/// The subprotocol every client offers, and the one the service answers with.
pub const PROTOCOL: &str = "foldbots";
/// What the offered subprotocol that carries the client's key starts with.
pub const KEY_PREFIX: &str = "foldbots.key.";
/// The characters of a client's key: 128 random bits in base64url take 22.
const KEY_LENGTH: std::ops::RangeInclusive<usize> = 22..=128;

/// How long the service takes over closing a connection whose client does not help.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);
/// What each connection's send buffer is set to, in bytes. Linux grants twice that, for its own
/// bookkeeping, and by default allows any process a little more than this.
const SEND_BUFFER: u32 = 128 << 10;

/// How a service runs.
pub struct Options {
    /// A loopback address. Port 0 takes a free one.
    pub listen: SocketAddr,
    /// The web origins whose pages may connect. A client that is not a browser sends none, and may
    /// connect.
    pub origins: Vec<Origin>,
    pub limits: Limits,
    pub timing: Timing,
    /// Called on the core's thread at each step of each unit of work, for tests of crashes.
    pub on_step: Option<Box<dyn Fn(Step) + Send>>,
}

impl Options {
    pub fn new(listen: SocketAddr) -> Self {
        Self {
            listen,
            origins: vec![],
            limits: Limits::default(),
            timing: Timing::default(),
            on_step: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("{0} is not a loopback address, and the service has no way to know its clients yet")]
    NotLoopback(SocketAddr),
    #[error("cannot listen on {0}: {1}")]
    Listen(SocketAddr, io::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot start the core's thread: {0}")]
    Thread(io::Error),
}

/// A running service.
pub struct Central {
    addr: SocketAddr,
    reports: Reports,
    shared: Arc<Shared>,
    stop: watch::Sender<bool>,
    listening: tokio::task::JoinHandle<()>,
    around: JoinSet<()>,
    core: std::thread::JoinHandle<()>,
    core_ended: oneshot::Receiver<()>,
}

/// Starts the service over an open store that holds a space, with the engine `engine` makes from
/// the handle its bots report through.
pub async fn serve<E: Engine>(
    store: Store,
    options: Options,
    engine: impl FnOnce(Reports) -> E,
) -> Result<Central, ServeError> {
    let Options {
        listen,
        origins,
        limits,
        timing,
        on_step,
    } = options;
    if !listen.ip().is_loopback() {
        return Err(ServeError::NotLoopback(listen));
    }
    let clock = store.clock.clone();
    let core = Core::start(store, limits, timing, on_step as Option<OnStep>)?;
    let shared = core.shared.clone();
    let failed = |e| ServeError::Listen(listen, e);
    let listener = bind(listen).map_err(failed)?;
    let addr = listener.local_addr().map_err(failed)?;

    let (alive, core_ended) = oneshot::channel();
    let core = std::thread::Builder::new()
        .name("central-core".into())
        .spawn(move || {
            let _alive: oneshot::Sender<()> = alive;
            core.run();
        })
        .map_err(ServeError::Thread)?;

    let reports = Reports::new(shared.clone());
    let engine = Arc::new(engine(reports.clone()));
    let mut around = JoinSet::new();
    for bot in shared.deliveries.keys() {
        around.spawn(carry(shared.clone(), engine.clone(), bot.clone()));
    }
    let ticking = shared.clone();
    around.spawn(async move {
        loop {
            sleep(ticking.timing.tick).await;
            if ticking.queue.push(Lane::House, Job::Tick).is_err() {
                return;
            }
        }
    });
    let (stop, stopped) = watch::channel(false);
    let door = Arc::new(Door {
        connections: Arc::new(Semaphore::new(shared.limits.connections)),
        by_client: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(0),
        shared: shared.clone(),
        origins,
        clock,
        stopped,
    });
    let listening = tokio::spawn(accept(listener, door));
    Ok(Central {
        addr,
        reports,
        shared,
        stop,
        listening,
        around,
        core,
        core_ended,
    })
}

impl Central {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The handle the engine was made with.
    pub fn reports(&self) -> Reports {
        self.reports.clone()
    }

    /// How many connections were welcomed and have not ended.
    pub fn connected(&self) -> usize {
        self.shared.welcomed.load(Ordering::Relaxed)
    }

    /// Bytes waiting to be written to all connections.
    pub fn waiting(&self) -> usize {
        self.shared.waiting.bytes()
    }

    /// How many lanes wait for the core, and how many jobs they hold.
    pub fn queued(&self) -> (usize, usize) {
        self.shared.queue.size()
    }

    /// Resolves when the core's thread ended on its own, which only a bug makes it do.
    pub async fn failed(&mut self) {
        (&mut self.core_ended).await.ok();
    }

    /// Closes every connection, and then the store. The core finishes the job it is at and the
    /// reports already queued; the commands still queued are dropped, so a full queue does not
    /// hold the stop up, and their clients send them again to the next run.
    pub async fn stop(mut self) {
        self.stop.send_replace(true);
        (&mut self.listening).await.ok();
        self.around.shutdown().await;
        self.shared.queue.close();
        tokio::task::spawn_blocking(move || self.core.join().ok())
            .await
            .ok();
    }
}

/// What every connection comes through.
struct Door {
    connections: Arc<Semaphore>,
    /// Open connections by the hash of the client's key.
    by_client: Mutex<HashMap<[u8; 32], usize>>,
    next_id: AtomicU64,
    shared: Arc<Shared>,
    origins: Vec<Origin>,
    clock: Clock,
    stopped: watch::Receiver<bool>,
}

/// One client's place among the open connections, given back when it drops.
pub(crate) struct Seat {
    door: Arc<Door>,
    pub key_hash: [u8; 32],
    _permit: OwnedSemaphorePermit,
}

impl Door {
    /// Judges an upgrade request. A client is known by the key it offers, never by its address.
    fn admit(self: &Arc<Self>, request: &Request) -> Result<Seat, (StatusCode, &'static str)> {
        // A page can make a name of its own lead here, and the browser then names that host.
        let mut hosts = request.headers().get_all(header::HOST).iter();
        let host = hosts.next().and_then(|host| host.to_str().ok());
        if !host.is_some_and(origin::is_loopback_host) || hosts.next().is_some() {
            return Err((StatusCode::FORBIDDEN, "this host is not the service's"));
        }
        let mut origins = request.headers().get_all(header::ORIGIN).iter();
        if let Some(origin) = origins.next() {
            let known = self
                .origins
                .iter()
                .any(|o| o.as_str().as_bytes() == origin.as_bytes());
            if !known || origins.next().is_some() {
                return Err((StatusCode::FORBIDDEN, "this origin may not connect"));
            }
        }
        let offered = request
            .headers()
            .get_all(header::SEC_WEBSOCKET_PROTOCOL)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim);
        let (mut speaks, mut key) = (false, None);
        for protocol in offered {
            speaks |= protocol == PROTOCOL;
            key = key.or(protocol.strip_prefix(KEY_PREFIX));
        }
        let base64url = |k: &&str| {
            KEY_LENGTH.contains(&k.len())
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        let Some(key) = key.filter(base64url).filter(|_| speaks) else {
            return Err((
                StatusCode::BAD_REQUEST,
                "offer the subprotocols foldbots and foldbots.key.<22 to 128 characters of base64url>",
            ));
        };
        let full = (StatusCode::SERVICE_UNAVAILABLE, "too many connections");
        let permit = self
            .connections
            .clone()
            .try_acquire_owned()
            .map_err(|_| full)?;
        let key_hash = digest(key.as_bytes());
        let mut by_client = self
            .by_client
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let open = by_client.entry(key_hash).or_default();
        if *open >= self.shared.limits.connections_per_client {
            return Err(full);
        }
        *open += 1;
        drop(by_client);
        Ok(Seat {
            door: self.clone(),
            key_hash,
            _permit: permit,
        })
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let by_client = &self.door.by_client;
        let mut by_client = by_client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = by_client.get_mut(&self.key_hash) {
            *open -= 1;
            if *open == 0 {
                by_client.remove(&self.key_hash);
            }
        }
    }
}

/// Listens at `addr`. Every connection takes its send buffer from the listener: left alone, the
/// kernel grows each to megabytes (`tcp_wmem`), and those would wait for a client that does not
/// read without the service seeing them.
fn bind(addr: SocketAddr) -> io::Result<TcpListener> {
    let socket = if addr.is_ipv4() {
        TcpSocket::new_v4()
    } else {
        TcpSocket::new_v6()
    }?;
    socket.set_reuseaddr(true)?;
    socket.set_send_buffer_size(SEND_BUFFER)?;
    socket.bind(addr)?;
    socket.listen(1_024)
}

async fn accept(listener: TcpListener, door: Arc<Door>) {
    let handshakes = Arc::new(Semaphore::new(door.shared.limits.handshakes));
    let mut stopped = door.stopped.clone();
    let mut open = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            _ = stopped.wait_for(|stop| *stop) => break,
            Some(_) = open.join_next() => continue,
            accepted = listener.accept() => accepted,
        };
        match accepted {
            Ok((stream, _)) => {
                if let Ok(slot) = handshakes.clone().try_acquire_owned() {
                    open.spawn(connection(stream, door.clone(), slot));
                }
            }
            // Out of file descriptors, say: the next one may fare better.
            Err(_) => sleep(Duration::from_millis(50)).await,
        }
    }
    while open.join_next().await.is_some() {}
}

type Socket = WebSocketStream<TcpStream>;

async fn connection(stream: TcpStream, door: Arc<Door>, slot: OwnedSemaphorePermit) {
    let deadline = Instant::now() + door.shared.limits.hello_within;
    let mut stopped = door.stopped.clone();
    // A refused write is an error the write itself reports.
    stream.set_nodelay(true).ok();
    let mut seat = None;
    #[allow(clippy::result_large_err)] // The type is the WebSocket library's.
    let judge = |request: &Request, mut response: Response| match door.admit(request) {
        Ok(admitted) => {
            seat = Some(admitted);
            response.headers_mut().insert(
                header::SEC_WEBSOCKET_PROTOCOL,
                HeaderValue::from_static(PROTOCOL),
            );
            Ok(response)
        }
        Err((status, why)) => {
            let mut refusal = ErrorResponse::new(Some(why.to_owned()));
            *refusal.status_mut() = status;
            Err(refusal)
        }
    };
    let config = WebSocketConfig::default()
        .read_buffer_size(16 << 10)
        .write_buffer_size(0)
        // The library keeps its pongs here too, whether or not the client reads them.
        .max_write_buffer_size(FRAME_BYTES_MAX + 2 * PONGS_MAX)
        .max_message_size(Some(FRAME_BYTES_MAX))
        .max_frame_size(Some(FRAME_BYTES_MAX));
    let upgraded = tokio::select! {
        upgraded = timeout_at(deadline, accept_hdr_async_with_config(stream, judge, Some(config))) => upgraded,
        _ = stopped.wait_for(|stop| *stop) => return,
    };
    drop(slot);
    let (Ok(Ok(socket)), Some(seat)) = (upgraded, seat) else {
        return;
    };

    let shared = &door.shared;
    let conn = Arc::new(Conn {
        id: door.next_id.fetch_add(1, Ordering::Relaxed),
        seat,
        out: shared.waiting.outbox(shared.limits.bytes_per_connection),
        in_flight: AtomicUsize::new(0),
        greeted: AtomicBool::new(false),
    });
    let (mut sink, mut frames) = socket.split();
    let end = |why| {
        let job = Job::End(conn.clone(), why);
        // A closed queue means the service is stopping, and the connection with it.
        if shared.queue.push(Lane::Conn(conn.id), job).is_err() {
            conn.out.end(why);
        }
    };
    {
        let mut reading = pin!(read(&mut frames, &conn, &door, deadline));
        let mut writing = pin!(write(&mut sink, &conn.out));
        let why = tokio::select! {
            why = &mut reading => Some(why),
            _ = stopped.wait_for(|stop| *stop) => Some(CloseReason::GoingAway),
            () = &mut writing => None,
        };
        match why {
            // No one is there to answer.
            None | Some(CloseReason::Gone) => conn.out.cut(CloseReason::Gone),
            // The commands before what ended the connection are still answered, unless the service
            // stops: `read_out` then ends it at once.
            Some(_) => {}
        }
        end(why.unwrap_or(CloseReason::Gone));
        // However long the core takes to answer those, the client then has this long to read.
        let read_out = async {
            tokio::select! {
                () = conn.out.ended() => {}
                _ = stopped.wait_for(|stop| *stop) => conn.out.end(CloseReason::GoingAway),
            }
            sleep(CLOSE_WITHIN).await;
        };
        if why.is_some() {
            tokio::select! {
                () = writing => {}
                () = read_out => {}
            }
        }
    }
    if let Ok(socket) = sink.reunite(frames) {
        linger(socket.into_inner()).await;
    }
}

/// Reads and throws away what the client still sends, for a moment. Closing a socket with bytes
/// unread resets it, and the client could then lose the close frame and its reason.
async fn linger(mut stream: TcpStream) {
    stream.shutdown().await.ok();
    let mut dropped = [0; 16 << 10];
    let drain = async { while matches!(stream.read(&mut dropped).await, Ok(n) if n > 0) {} };
    timeout(CLOSE_WITHIN, drain).await.ok();
}

/// Reads commands and queues them, until the connection ends. Says why it did.
async fn read(
    frames: &mut SplitStream<Socket>,
    conn: &Arc<Conn>,
    door: &Door,
    deadline: Instant,
) -> CloseReason {
    let shared = &door.shared;
    let mut bucket = Bucket::new(shared.limits.frames_per_second);
    let mut said_hello = false;
    loop {
        let next = if conn.greeted.load(Ordering::Relaxed) {
            frames.next().await
        } else {
            match timeout_at(deadline, frames.next()).await {
                Ok(next) => next,
                Err(_) if conn.greeted.load(Ordering::Relaxed) => continue,
                Err(_) => return CloseReason::HelloTimeout,
            }
        };
        let (text, size) = match next {
            Some(Ok(Message::Text(text))) => {
                let size = text.len();
                (Some(text), size)
            }
            Some(Ok(Message::Ping(ping))) => {
                conn.out.pong(ping.len());
                (None, 0)
            }
            Some(Ok(Message::Pong(_))) => (None, 0),
            Some(Ok(Message::Binary(_) | Message::Frame(_))) => {
                return CloseReason::UndecodableFrame;
            }
            Some(Ok(Message::Close(_))) | None => return CloseReason::Gone,
            Some(Err(e)) => return broken(&e),
        };
        if let Some(text) = text {
            let Ok(envelope) = CommandEnvelope::from_text(&text) else {
                return CloseReason::UndecodableFrame;
            };
            drop(text);
            let first_hello = !said_hello && matches!(envelope.command, Command::Hello(_));
            said_hello |= first_hello;
            queue(conn, door, envelope, first_hello);
        }
        sleep(bucket.take(1.0 + size as f64 / 65_536.0)).await;
    }
}

/// Queues a command, or answers `busy` when as many as may be are in flight. A connection's first
/// `hello` always has room: without it the connection is good for nothing.
fn queue(conn: &Arc<Conn>, door: &Door, envelope: CommandEnvelope, first_hello: bool) {
    let shared = &door.shared;
    let taken = conn.in_flight.fetch_add(1, Ordering::Relaxed);
    if taken >= shared.limits.commands_in_flight && !first_hello {
        conn.in_flight.fetch_sub(1, Ordering::Relaxed);
        let reply = reply_frame(&door.clock, &envelope.command_id, busy());
        return conn.out.push(reply);
    }
    let job = Job::Command(conn.clone(), Box::new(envelope));
    // Refused only when the service is stopping: the client sends it again to the next one.
    shared.queue.push(Lane::Conn(conn.id), job).ok();
}

/// What a read error means. One the peer's frames caused is a frame no one can decode; any
/// other means the connection broke.
fn broken(error: &Error) -> CloseReason {
    match error {
        Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => CloseReason::Gone,
        Error::Capacity(_) | Error::Utf8(_) | Error::Protocol(_) => CloseReason::UndecodableFrame,
        _ => CloseReason::Gone,
    }
}

/// Writes what waits for the connection, then its close frame.
async fn write(sink: &mut SplitSink<Socket, Message>, out: &Outbox) {
    // What was being written when the connection was cut: the library may still hold it.
    let mut held = 0;
    loop {
        let (cost, message) = match out.next().await {
            Next::Frame(frame) => (frame.len(), Some(Message::Text(frame))),
            Next::Pong(cost) => (cost, None),
            Next::Close(why) => {
                let (code, reason) = why.code();
                let close = Message::Close(Some(CloseFrame {
                    code: code.into(),
                    reason: reason.into(),
                }));
                // The client may be gone, or not reading: it learns the reason if it can.
                timeout(CLOSE_WITHIN, sink.send(close)).await.ok();
                out.written(held);
                return;
            }
        };
        let write = async {
            match message {
                Some(message) => sink.send(message).await,
                None => sink.flush().await,
            }
        };
        let sent = tokio::select! {
            sent = write => sent.is_ok(),
            () = out.is_cut() => {
                held += cost;
                continue;
            }
        };
        out.written(cost);
        if !sent {
            return;
        }
    }
}
