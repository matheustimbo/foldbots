//! Hostile and slow clients. Each costs itself; another client is served all along, and waits
//! for at most one job of each other lane.

mod support;

use central::engine::Report;
use central::{Clock, Limits, Options, ServeError, Store, Timing, serve};
use client_contract::bounds::FRAME_BYTES_MAX;
use client_contract::*;
use futures_util::{SinkExt, StreamExt};
use std::time::{Duration, Instant};
use support::client::*;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::{Error, Message as Ws, http::StatusCode};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// A little more than the largest page, as it goes to a client.
const PAGE_BYTES: usize = 1_576_300;

fn limited(limits: Limits) -> impl Future<Output = World> {
    World::with(seed(), limits, Timing::default())
}

fn undecodable() -> Closed {
    Some((1007, "undecodableFrame".into()))
}

/// The HTTP status an upgrade was refused with.
fn status<T>(refused: Result<T, Error>) -> StatusCode {
    match refused {
        Err(Error::Http(response)) => response.status(),
        Err(other) => panic!("not refused over HTTP: {other}"),
        Ok(_) => panic!("let in"),
    }
}

/// Holds the core in a command of `client`, until the test thaws the gate.
async fn hold_the_core(world: &World, client: &mut Client) {
    until("nothing else waits", || world.queued() == (0, 0)).await;
    // The core may still be at the last one it took. Once it answered this one, it is at none.
    served(client).await;
    world.gate.freeze();
    client.send(&envelope(Command::ReadState)).await;
    until("the core holds the command", || world.gate.holds()).await;
}

/// Waits until something holds. What it waits for has no time of its own.
async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..20_000 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("never: {what}");
}

/// A greeted client whose socket takes little, so that what it does not read waits in the
/// service and not in the kernel.
async fn small(world: &World, name: &str) -> Client {
    let socket = TcpSocket::new_v4().expect("a socket");
    socket.set_recv_buffer_size(4_096).expect("set");
    let stream = socket.connect(world.addr()).await.expect("connected");
    let stream = tokio_tungstenite::MaybeTlsStream::Plain(stream);
    let mut request = format!("ws://{}/", world.addr())
        .into_client_request()
        .expect("ok");
    let key = protocols(name).parse().expect("ok");
    request.headers_mut().insert("sec-websocket-protocol", key);
    let (socket, _) = soon(tokio_tungstenite::client_async(request, stream))
        .await
        .expect("let in");
    let mut client = Client::over(socket);
    client.hello().await;
    client
}

/// Comes back as the client called `name` until it has a seat. An upgrade says nothing of that: one too
/// many is upgraded too, and then told so.
async fn seated(world: &World, name: &str) -> Client {
    let hello = envelope(Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    }));
    let hello = serde_json::to_string(&hello).expect("json");
    soon(async {
        loop {
            let mut client = world.stranger(name).await;
            client.try_send(hello.clone()).await.ok();
            if client.next().await.is_ok() {
                return client;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

/// Shows that `client` is served now.
async fn served(client: &mut Client) {
    client.state().await;
}

// ---------- the door ----------

#[tokio::test]
async fn the_service_binds_to_loopback_and_nothing_else() {
    for listen in ["0.0.0.0:0", "[::]:0", "192.168.0.1:0", "[2001:db8::1]:0"] {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("s/central.db");
        let mut store = Store::open(&path, Clock::system()).expect("a store");
        store.seed(&seed()).expect("seeded");
        let options = Options::new(listen.parse().expect("an address"));
        let refused = serve(store, options, |_| Hand::default()).await;
        assert!(
            matches!(refused, Err(ServeError::NotLoopback(_))),
            "{listen}"
        );
    }
}

#[tokio::test]
async fn a_page_of_another_origin_and_a_client_without_a_key_are_turned_away() {
    let world = World::new().await;
    let good = protocols("web");
    let addr = world.addr();
    for origin in [
        "http://evil.example",
        "null",
        "http://127.0.0.1:5174",
        "https://127.0.0.1:5173",
        "http://127.0.0.1:5173.evil.example",
    ] {
        let refused = open(addr, Some(&good), Some(origin)).await;
        assert_eq!(status(refused), StatusCode::FORBIDDEN, "{origin}");
    }
    let short = format!("foldbots, foldbots.key.{}", "a".repeat(21));
    let strange = format!("foldbots, foldbots.key.{}+", "a".repeat(22));
    let long = format!("foldbots, foldbots.key.{}", "a".repeat(129));
    let unnamed = format!("foldbots.key.{}", "a".repeat(22));
    let bad = [None, Some("foldbots"), Some(&*short), Some(&*strange)];
    for offered in bad.into_iter().chain([Some(&*long), Some(&*unnamed)]) {
        let refused = open(addr, offered, None).await;
        assert_eq!(status(refused), StatusCode::BAD_REQUEST, "{offered:?}");
    }
    // Two origins, one of them known.
    let mut request = format!("ws://{addr}/").into_client_request().expect("ok");
    let headers = request.headers_mut();
    headers.insert("sec-websocket-protocol", good.parse().expect("ok"));
    headers.append("origin", ORIGIN.parse().expect("ok"));
    headers.append("origin", "http://evil.example".parse().expect("ok"));
    let refused = tokio_tungstenite::connect_async(request).await;
    assert_eq!(status(refused), StatusCode::FORBIDDEN);
    assert_eq!(world.connected(), 0);

    open(addr, Some(&good), Some(ORIGIN)).await.expect("let in");
    open(addr, Some(&good), None).await.expect("let in");
}

/// The origin is judged before any place: a page of another one is refused over HTTP whether or
/// not there is room, learns nothing of that, and takes no place of a client's, nor one of those
/// that tell a client why it is refused.
#[tokio::test]
async fn a_page_of_another_origin_takes_no_place_and_learns_nothing_of_them() {
    let world = limited(Limits {
        refusals: 1,
        connections: 1,
        ..Limits::default()
    })
    .await;
    let good = protocols("web");
    let evil = async || {
        let refused = open(world.addr(), Some(&good), Some("http://evil.example")).await;
        status(refused)
    };
    for _ in 0..20 {
        assert_eq!(evil().await, StatusCode::FORBIDDEN, "with room");
    }
    // They took none: there is one seat, and one place to say that there is no other.
    let mut web = world.client("web").await;
    assert_eq!(evil().await, StatusCode::FORBIDDEN, "with every seat taken");
    let mut told = world.stranger("b").await;
    assert_eq!(evil().await, StatusCode::FORBIDDEN, "with no place left");
    let third = open(world.addr(), Some(&protocols("c")), None).await;
    assert_eq!(status(third), StatusCode::SERVICE_UNAVAILABLE);
    let full = Some((1013, "tooManyConnections".to_owned()));
    assert_eq!(told.closed().await, full);
    served(&mut web).await;
}

/// The service reads on after it refused a connection, so that its reason is not lost. It reads
/// only so much, and no longer than it runs.
#[tokio::test]
async fn a_refused_connection_is_read_for_little_and_not_past_the_end_of_the_service() {
    let mut world = limited(Limits {
        connections: 1,
        ..Limits::default()
    })
    .await;
    let web = world.client("web").await;
    let refused = async || {
        let upgraded = TcpStream::connect(world.addr()).await.expect("connected");
        let mut request = format!("ws://{}/", world.addr())
            .into_client_request()
            .expect("ok");
        let key = protocols("other").parse().expect("ok");
        request.headers_mut().insert("sec-websocket-protocol", key);
        let (socket, _) = soon(tokio_tungstenite::client_async(request, upgraded))
            .await
            .expect("upgraded");
        socket.into_inner()
    };
    // One that writes on is closed long before the time it may take to hang up.
    let mut floods = refused().await;
    let began = Instant::now();
    let piece = [0; 16 << 10];
    let mut wrote = 0;
    while floods.write_all(&piece).await.is_ok() {
        wrote += piece.len();
        assert!(wrote < 64 << 20, "it reads without end");
    }
    let took = began.elapsed();
    assert!(took < Duration::from_secs(1), "{took:?}, {wrote} bytes");
    // One that says nothing holds no stop up.
    let _quiet = refused().await;
    drop(web);
    let began = Instant::now();
    world.stop().await;
    let took = began.elapsed();
    assert!(took < Duration::from_secs(1), "the stop took {took:?}");
}

#[tokio::test]
async fn a_name_that_was_made_to_lead_here_is_not_the_services() {
    let world = World::new().await;
    let port = world.addr().port();
    let connect = async |host: String| {
        let mut request = format!("ws://{}/", world.addr())
            .into_client_request()
            .expect("ok");
        let headers = request.headers_mut();
        headers.insert(
            "sec-websocket-protocol",
            protocols("web").parse().expect("ok"),
        );
        headers.insert("host", host.parse().expect("ok"));
        tokio_tungstenite::connect_async(request).await
    };
    for host in ["evil.example", "127.0.0.1.evil.example", "192.168.0.1"] {
        let refused = connect(format!("{host}:{port}")).await;
        assert_eq!(status(refused), StatusCode::FORBIDDEN, "{host}");
    }
    connect(format!("localhost:{port}")).await.expect("let in");
}

#[tokio::test]
async fn a_request_that_names_two_hosts_is_turned_away() {
    let world = World::new().await;
    let port = world.addr().port();
    // By hand: a client library sends one.
    let answer = async |hosts: &[&str]| {
        let hosts: String = hosts
            .iter()
            .map(|host| format!("Host: {host}:{port}\r\n"))
            .collect();
        let request = format!(
            "GET / HTTP/1.1\r\n{hosts}Connection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
             Sec-WebSocket-Protocol: {}\r\n\r\n",
            protocols("web")
        );
        let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
        stream.write_all(request.as_bytes()).await.expect("sent");
        let mut status = [0; 12];
        soon(stream.read_exact(&mut status))
            .await
            .expect("answered");
        String::from_utf8_lossy(&status).into_owned()
    };
    assert_eq!(answer(&["127.0.0.1"]).await, "HTTP/1.1 101");
    for hosts in [["127.0.0.1", "evil.example"], ["127.0.0.1", "127.0.0.1"]] {
        assert_eq!(answer(&hosts).await, "HTTP/1.1 403", "{hosts:?}");
    }
}

#[tokio::test]
async fn only_so_many_handshakes_wait_at_once() {
    let world = limited(Limits {
        handshakes: 4,
        ..Limits::default()
    })
    .await;
    let mut stalled = vec![];
    for _ in 0..4 {
        stalled.push(TcpStream::connect(world.addr()).await.expect("connected"));
    }
    stalled.push(TcpStream::connect(world.addr()).await.expect("connected"));
    let mut byte = [0];
    let read = soon(stalled.remove(0).read(&mut byte)).await;
    assert!(!matches!(read, Ok(1..)), "it was heard");
    // Long before their time is up, only the first was closed.
    for stream in &stalled {
        let read = stream.try_read(&mut byte);
        let waits = read.is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock);
        assert!(waits, "one that came after the first was closed");
    }
    drop(stalled);
    soon(async {
        while open(world.addr(), Some(&protocols("web")), None)
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn one_client_and_all_together_hold_only_so_many_connections() {
    let world = limited(Limits {
        connections: 5,
        connections_per_client: 2,
        ..Limits::default()
    })
    .await;
    let one = world.client("web").await;
    let _two = world.client("web").await;
    let full = Some((1013, "tooManyConnections".to_owned()));
    let mut third = world.stranger("web").await;
    assert_eq!(third.closed().await, full);
    let _others = [
        world.client("a").await,
        world.client("b").await,
        world.client("c").await,
    ];
    let mut sixth = world.stranger("d").await;
    assert_eq!(sixth.closed().await, full);
    // A seat is free again once its connection is gone.
    drop(one);
    soon(async {
        loop {
            // One that is refused may break before its reason arrives: it then has no reply.
            let mut again = world.stranger("web").await;
            let hello = serde_json::to_string(&envelope(Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            })));
            again.try_send(hello.expect("json")).await.ok();
            if again.next().await.is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

// ---------- silence ----------

#[tokio::test]
async fn a_client_that_went_silent_is_given_up_and_told_so() {
    let timing = Timing {
        ping_after: Duration::from_millis(50),
        give_up_after: Duration::from_millis(50),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    // It does not read, so its library answers no ping.
    let mut gone = world.client("web").await;
    until("it is given up", || world.connected() == 0).await;
    assert_eq!(gone.closed().await, Some((1008, "silent".into())));
}

/// A page in the background, or a client of version 2, sends nothing of its own for hours. Its
/// WebSocket library answers for it.
#[tokio::test]
async fn a_client_that_only_answers_pings_is_never_given_up() {
    let timing = Timing {
        ping_after: Duration::from_millis(50),
        // Long enough for its answer, however busy the machine.
        give_up_after: Duration::from_secs(10),
        ..Timing::default()
    };
    // A core that is slow over the hello holds the first ping back until this is over. The time to
    // answer it starts then.
    let limits = Limits {
        hello_within: Duration::from_secs(11),
        ..Limits::default()
    };
    let world = World::with(seed(), limits, timing).await;
    let socket = open(world.addr(), Some(&protocols("web")), None).await;
    let mut socket = socket.expect("let in");
    let hello = envelope(Command::Hello(Hello {
        contract_version: 2,
    }));
    let hello = serde_json::to_string(&hello).expect("json");
    world.gate.freeze();
    socket.send(Ws::text(hello)).await.expect("sent");
    until("the core holds the hello", || world.gate.holds()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    world.gate.thaw();
    let mut pings = 0;
    // Each ping waits for the answer to the one before it.
    while pings < 5 {
        match soon(socket.next()).await {
            Some(Ok(Ws::Ping(_))) => pings += 1,
            Some(Ok(Ws::Text(_))) => {}
            other => panic!("not a ping: {other:?}"),
        }
    }
    assert_eq!(world.connected(), 1);
    let mut client = Client::over(socket);
    served(&mut client).await;
}

#[tokio::test]
async fn a_connection_that_never_says_hello_is_closed_in_time() {
    // Long enough for the ones that do say it, however busy the machine.
    let hello_within = Duration::from_secs(4);
    let world = limited(Limits {
        hello_within,
        handshakes: 4,
        ..Limits::default()
    })
    .await;
    let mut greeted = world.client("web").await;
    let connecting = Instant::now();
    // It keeps talking, and still never says hello.
    let mut rude = world.stranger("rude").await;
    let mut stalled = vec![];
    for _ in 0..20 {
        stalled.push(TcpStream::connect(world.addr()).await.expect("connected"));
    }
    for _ in 0..5 {
        rude.send_raw(Ws::Ping(vec![1].into())).await;
        served(&mut greeted).await;
    }
    let closed = rude.closed().await;
    assert_eq!(closed, Some((1008, "helloTimeout".into())));
    for mut stream in stalled {
        let mut left = vec![];
        // Closed, by an end or a reset.
        soon(stream.read_to_end(&mut left)).await.ok();
    }
    // The rest is for a machine that is busy.
    let took = connecting.elapsed();
    assert!(
        took < hello_within + Duration::from_secs(26),
        "closed after {took:?}"
    );
    served(&mut greeted).await;
    world.client("late").await;
}

/// A connection may be silent before it asks. The time to say `hello` starts with the upgrade, or a
/// client that asked late would be let in only to be closed.
#[tokio::test]
async fn the_time_to_say_hello_counts_from_the_upgrade() {
    let hello_within = Duration::from_secs(3);
    let world = limited(Limits {
        hello_within,
        ..Limits::default()
    })
    .await;
    let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
    tokio::time::sleep(hello_within + Duration::from_millis(500)).await;
    let asked = http::request(world.addr(), "GET", "/service", &http::upgrade("late"));
    stream.write_all(asked.as_bytes()).await.expect("sent");
    assert_eq!(http::head(&mut stream).await.status, 101);
    let stream = MaybeTlsStream::Plain(stream);
    let socket = WebSocketStream::from_raw_socket(stream, Role::Client, None).await;
    let mut late = Client::over(socket);
    late.hello().await;
    served(&mut late).await;
}

// ---------- frames ----------

#[tokio::test]
async fn a_frame_past_the_bound_or_of_another_kind_ends_only_its_own_connection() {
    let world = World::new().await;
    let mut quiet = world.client("quiet").await;
    // The largest frame the contract allows is served: the padding is JSON's own white space.
    let read = envelope(Command::ReadState);
    let mut text = serde_json::to_string(&read).expect("json");
    text.push_str(&" ".repeat(FRAME_BYTES_MAX - text.len()));
    let mut client = world.client("web").await;
    client.send_raw(Ws::text(text.clone())).await;
    assert!(matches!(
        client.reply_to(&read.command_id).await,
        Reply::StateRead(_)
    ));
    // The same in two fragments.
    let read = envelope(Command::ReadState);
    let whole = serde_json::to_string(&read).expect("json").into_bytes();
    let (a, b) = whole.split_at(20);
    let first = Frame::message(a.to_vec(), OpCode::Data(Data::Text), false);
    let last = Frame::message(b.to_vec(), OpCode::Data(Data::Continue), true);
    client.send_raw(Ws::Frame(first)).await;
    client.send_raw(Ws::Frame(last)).await;
    client.reply_to(&read.command_id).await;

    text.push(' ');
    let text_of = |bytes: Vec<u8>| Ws::Frame(Frame::message(bytes, OpCode::Data(Data::Text), true));
    let bad = [
        ("one byte over", Ws::text(text)),
        ("binary", Ws::binary(whole.clone())),
        ("not UTF-8", text_of(b"{\"commandId\":\"\xff\"}".to_vec())),
        ("not JSON", Ws::text("hello?")),
        ("empty", Ws::text("")),
        ("deep", Ws::text("[".repeat(100_000))),
        (
            "an orphan fragment",
            Ws::Frame(Frame::message(whole, OpCode::Data(Data::Continue), true)),
        ),
    ];
    for (name, frame) in bad {
        let mut client = world.client("web").await;
        // A command before it is still answered.
        let read = envelope(Command::ReadState);
        client.send(&read).await;
        client.send_raw(frame).await;
        client.reply_to(&read.command_id).await;
        assert_eq!(client.closed().await, undecodable(), "{name}");
        served(&mut quiet).await;
    }
}

#[tokio::test]
async fn bytes_that_are_not_a_websocket_harm_no_one() {
    let world = World::new().await;
    let mut quiet = world.client("quiet").await;
    let junk: [&[u8]; 4] = [
        b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03",
        b"GET / HTTP/1.1\r\nHost: x\r\n\r\n",
        b"POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n",
        &[b'A'; 100_000],
    ];
    for bytes in junk {
        let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
        stream.write_all(bytes).await.ok();
        let mut answer = vec![];
        soon(stream.read_to_end(&mut answer)).await.ok();
        assert!(!answer.starts_with(b"HTTP/1.1 101"));
        served(&mut quiet).await;
    }
}

// ---------- commands ----------

#[tokio::test]
async fn commands_past_the_flight_bound_hear_busy_and_leave_nothing() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.gate.freeze();
    let posts: Vec<_> = (0..20)
        .map(|n| envelope(post("ch_bento", &format!("{n}"))))
        .collect();
    for post in &posts {
        client.send(post).await;
    }
    let busy = rejected(CommandRejection::Busy);
    // While the core is held, only the reader answers.
    for late in &posts[16..] {
        assert_eq!(client.reply_to(&late.command_id).await, busy);
    }
    world.gate.thaw();
    for first in &posts[..16] {
        assert_eq!(client.reply_to(&first.command_id).await, ACCEPTED);
    }
    // The same envelopes again: the first are applied already, and the last for the first time.
    assert_eq!(client.ask_with(&posts[0]).await, ALREADY);
    for late in &posts[16..] {
        assert_eq!(client.ask_with(late).await, ACCEPTED);
    }
    let mut texts = vec![];
    let mut before = None;
    loop {
        let page = client.page("ch_bento", before.as_ref()).await;
        texts.splice(..0, page.messages.iter().map(|m| m.text.to_string()));
        before = page.messages.first().map(|m| m.message_id.clone());
        if !page.has_older {
            break;
        }
    }
    let all: Vec<String> = (0..20).map(|n| n.to_string()).collect();
    assert_eq!(texts[1..], all);
}

#[tokio::test]
async fn a_full_lane_of_a_hostile_client_delays_a_command_by_one_job_each() {
    let world = World::new().await;
    let mut hostile = vec![];
    for n in 0..3 {
        hostile.push(world.client(&format!("hostile-{n}")).await);
    }
    let mut quiet = world.client("quiet").await;
    let base = quiet.state().await.position.0;
    world.gate.freeze();
    // Each fills its lane: the reader's `busy` for the 17th proves the 16 before it wait.
    for client in &mut hostile {
        for n in 0..16 {
            client
                .send(&envelope(post("ch_bento", &format!("{n}"))))
                .await;
        }
        let over = envelope(post("ch_bento", "over"));
        let reply = client.ask_with(&over).await;
        assert_eq!(reply, rejected(CommandRejection::Busy));
    }
    let reads: Vec<_> = (0..17).map(|_| envelope(Command::ReadState)).collect();
    for read in &reads {
        quiet.send(read).await;
    }
    let over = quiet.reply_to(&reads[16].command_id).await;
    assert_eq!(over, rejected(CommandRejection::Busy));
    world.gate.thaw();
    // A post causes two events. The nth read waits for n posts of each hostile client, and for
    // the one the core held.
    for (n, read) in reads[..16].iter().enumerate() {
        let Reply::StateRead(state) = quiet.reply_to(&read.command_id).await else {
            panic!("not a state");
        };
        let posts = (state.position.0 - base).div_ceil(2);
        let most = 3 * (n as u64 + 1) + 1;
        assert!(posts <= most, "read {n} waited for {posts} posts");
    }
    assert_eq!((quiet.state().await.position.0 - base) / 2, 48);
}

#[tokio::test]
async fn a_client_that_sends_too_fast_is_read_at_its_rate() {
    let world = limited(Limits {
        frames_per_second: 10,
        ..Limits::default()
    })
    .await;
    let mut client = world.client("web").await;
    let started = Instant::now();
    // Pings: every frame counts, and these cost no write, so a slow disk cannot pass for the
    // rate.
    for _ in 0..30 {
        client.send_raw(Ws::Ping(vec![1].into())).await;
    }
    client.state().await;
    // One second's worth at once, `hello` among them, the next 20 at 10 per second.
    assert!(started.elapsed() >= Duration::from_millis(1_950));
}

// ---------- connections that end with commands queued ----------

/// Commands of one connection that may wait at once, its first `hello` and its end included.
const LANE: usize = 16 + 2;

/// A world whose service does no work of its own, which would wait in one more lane.
async fn without_ticks() -> World {
    let timing = Timing {
        tick: Duration::from_secs(600),
        ..Timing::default()
    };
    World::with(seed(), Limits::default(), timing).await
}

/// Connects as one client again and again, `cycles` times, each time queues what `commands` gives
/// and hangs up. The core is held all along. Says the most lanes and jobs that waited.
async fn reconnects(
    world: &World,
    cycles: usize,
    commands: impl Fn() -> Vec<CommandEnvelope>,
) -> (usize, usize) {
    let (mut lanes, mut jobs) = (0, 0);
    let mut note = || {
        let (l, j) = world.queued();
        (lanes, jobs) = (lanes.max(l), jobs.max(j));
        (lanes, jobs)
    };
    let key = protocols("again");
    for _ in 0..cycles {
        if let Ok(socket) = open(world.addr(), Some(&key), None).await {
            let mut client = Client::over(socket);
            let hello = Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            });
            client.send(&envelope(hello)).await;
            for command in commands() {
                client.send(&command).await;
            }
        }
        note();
    }
    // What was sent last is still on its way.
    tokio::time::sleep(Duration::from_millis(300)).await;
    note()
}

/// Shows that the service is as if the connections had never been: nothing waits, and their
/// client has a seat again.
async fn recovered(world: &World) {
    world.gate.thaw();
    until("the queue is empty", || world.queued() == (0, 0)).await;
    soon(async {
        while open(world.addr(), Some(&protocols("again")), None)
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_client_that_hangs_up_and_comes_back_queues_no_more_than_its_seats_hold() {
    let world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    hold_the_core(&world, &mut quiet).await;
    let large = || {
        let unknown = serde_json::json!({ "type": "x-later", "pad": "\u{1f600}".repeat(4_000) });
        let unknown = serde_json::json!({ "commandId": new_id(), "command": unknown });
        CommandEnvelope::from_text(&unknown.to_string()).expect("a command")
    };
    let (lanes, jobs) = reconnects(&world, 60, || (0..12).map(|_| large()).collect()).await;
    println!("{lanes} lanes, {jobs} jobs");
    // The quiet client's lane is empty: the core holds its command.
    assert!(lanes <= 8, "{lanes} lanes");
    assert!(jobs <= 8 * LANE, "{jobs} jobs");
    recovered(&world).await;
    served(&mut quiet).await;
}

#[tokio::test]
async fn two_hundred_short_connections_one_at_a_time_queue_no_more_either() {
    let world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    hold_the_core(&world, &mut quiet).await;
    let read = || envelope(Command::ReadState);
    let (lanes, jobs) = reconnects(&world, 200, || (0..15).map(|_| read()).collect()).await;
    println!("{lanes} lanes, {jobs} jobs");
    assert!(lanes <= 8, "{lanes} lanes");
    assert!(jobs <= 8 * LANE, "{jobs} jobs");
    recovered(&world).await;
    served(&mut quiet).await;
}

#[tokio::test]
async fn what_a_client_that_left_had_queued_is_dropped_and_applies_when_sent_again() {
    let world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    let mut client = world.client("web").await;
    hold_the_core(&world, &mut quiet).await;
    let posts: Vec<_> = (0..3)
        .map(|n| envelope(post("ch_bento", &format!("{n}"))))
        .collect();
    for post in &posts {
        client.send(post).await;
    }
    drop(client);
    until("its end is queued", || world.queued() == (1, 4)).await;
    world.gate.thaw();
    let mut client = world.client("web").await;
    for post in &posts {
        assert_eq!(client.ask_with(post).await, ACCEPTED);
    }
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 4);
}

#[tokio::test]
async fn nothing_after_a_refused_hello_applies() {
    let world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    let mut client = world.stranger("web").await;
    hold_the_core(&world, &mut quiet).await;
    for version in [1, 2] {
        client
            .send(&envelope(Command::Hello(Hello {
                contract_version: version,
            })))
            .await;
    }
    client.send(&envelope(post("ch_bento", "late"))).await;
    until("all three wait", || world.queued() == (1, 3)).await;
    world.gate.thaw();
    let closed = client.closed().await;
    assert_eq!(closed, Some((1008, "unsupportedVersion".into())));
    assert_eq!(client.frames.len(), 1, "{:?}", client.frames);
    until("its lane is empty", || world.queued() == (0, 0)).await;
    assert_eq!(quiet.page("ch_bento", None).await.messages.len(), 1);
}

#[tokio::test]
async fn only_the_first_hello_of_a_connection_is_past_the_flight_bound() {
    let world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    let mut client = world.client("web").await;
    hold_the_core(&world, &mut quiet).await;
    for _ in 0..40 {
        let hello = Hello {
            contract_version: CONTRACT_VERSION,
        };
        client.send(&envelope(Command::Hello(hello))).await;
    }
    // The reader answers this one, so it read every one before it.
    let busy = client.ask(Command::ReadState).await;
    assert_eq!(busy, rejected(CommandRejection::Busy));
    assert_eq!(world.queued(), (1, 16));
    world.gate.thaw();
    until("they are answered", || world.queued() == (0, 0)).await;
    // One that filled its lane before it said hello is still welcomed.
    let mut late = world.stranger("late").await;
    hold_the_core(&world, &mut quiet).await;
    for _ in 0..20 {
        late.send(&envelope(Command::ReadState)).await;
    }
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    let hello = envelope(hello);
    late.send(&hello).await;
    until("the hello waits too", || world.queued() == (1, 17)).await;
    world.gate.thaw();
    let reply = late.reply_to(&hello.command_id).await;
    assert!(matches!(reply, Reply::Welcome(_)), "{reply:?}");
}

#[tokio::test]
async fn a_stop_does_not_wait_for_a_full_queue() {
    let mut world = without_ticks().await;
    let mut quiet = world.client("quiet").await;
    let mut clients = vec![];
    for n in 0..10 {
        clients.push(world.client(&format!("web-{n}")).await);
    }
    hold_the_core(&world, &mut quiet).await;
    for client in &mut clients {
        for _ in 0..16 {
            client.send(&envelope(post("ch_bento", "queued"))).await;
        }
    }
    until("every lane is full", || world.queued() == (10, 160)).await;
    let gate = world.gate.clone();
    let told = async {
        for client in &mut clients {
            let closed = tokio::time::timeout(Duration::from_secs(5), client.closed()).await;
            if closed != Ok(Some((1001, "goingAway".into()))) {
                break;
            }
        }
        gate.thaw();
    };
    tokio::join!(world.stop(), told);
    let posts = world.count("SELECT count(*) FROM messages WHERE text = 'queued'");
    assert_eq!(posts, 0, "the stop waited for them");
}

#[tokio::test]
async fn a_reply_that_was_due_arrives_however_long_the_core_took() {
    let world = World::new().await;
    let mut quiet = world.client("quiet").await;
    let mut client = world.client("web").await;
    hold_the_core(&world, &mut quiet).await;
    let due = envelope(post("ch_bento", "due"));
    client.send(&due).await;
    client.send_raw(Ws::text("junk")).await;
    // Longer than the service gives a client to read its last frames.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    world.gate.thaw();
    assert_eq!(client.reply_to(&due.command_id).await, ACCEPTED);
    assert_eq!(client.closed().await, undecodable());
}

// ---------- a reader that does not read ----------

#[cfg(target_os = "linux")]
/// The socket the service took for the connection of `client`, once it did: the test and the
/// service are one process.
async fn accepted(world: &World, client: &TcpStream) -> TcpSocket {
    use rustix::process::{PidfdFlags, PidfdGetfdFlags, getpid, pidfd_getfd, pidfd_open};
    let port = client.local_addr().expect("connected").port();
    let ends = [world.addr().port(), port].map(|port| format!(":{port:04X}"));
    let inode = || {
        let sockets = std::fs::read_to_string("/proc/net/tcp").expect("the kernel's list");
        sockets.lines().find_map(|line| {
            let of: Vec<_> = line.split_whitespace().collect();
            let found = of[1].ends_with(&ends[0]) && of[2].ends_with(&ends[1]) && of[9] != "0";
            found.then(|| of[9].to_owned())
        })
    };
    until("it is accepted", || inode().is_some()).await;
    let name = format!("socket:[{}]", inode().expect("it is open"));
    let fd = std::fs::read_dir("/proc/self/fd")
        .expect("this process's files")
        .flatten()
        .find(|fd| std::fs::read_link(fd.path()).is_ok_and(|to| to.as_os_str() == name.as_str()))
        .and_then(|fd| fd.file_name().to_str()?.parse().ok())
        .expect("the service holds it");
    let this = pidfd_open(getpid(), PidfdFlags::empty()).expect("this process");
    let copy = pidfd_getfd(this, fd, PidfdGetfdFlags::empty()).expect("a copy");
    TcpSocket::from_std_stream(copy.into())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_kernel_holds_no_more_for_a_connection_than_the_service_asked_of_it() {
    let world = World::new().await;
    let client = TcpStream::connect(world.addr()).await.expect("connected");
    // Linux grants another size than the one asked for, and no more than this machine allows.
    let asked = TcpSocket::new_v4().expect("a socket");
    asked.set_send_buffer_size(128 << 10).expect("set");
    let granted = asked.send_buffer_size().expect("asked");
    let held = accepted(&world, &client).await;
    assert_eq!(held.send_buffer_size().expect("asked"), granted);
    let unsent = socket2::SockRef::from(&held).tcp_notsent_lowat();
    assert_eq!(unsent.expect("asked"), 16 << 10);
}

#[cfg(target_os = "linux")]
/// How many sockets of the service the kernel holds bytes for, and how many bytes, whether or not
/// the service still has them open.
fn held_by_the_kernel(world: &World) -> (usize, usize) {
    let port = format!(":{:04X}", world.addr().port());
    let sockets = std::fs::read_to_string("/proc/net/tcp").expect("the kernel's list");
    let held = sockets.lines().skip(1).filter_map(|line| {
        let of: Vec<_> = line.split_whitespace().collect();
        // One that listens counts its backlog there.
        let of_the_service = of[1].ends_with(&port) && of[3] != "0A";
        let unsent = of[4].split(':').next()?;
        let bytes = usize::from_str_radix(unsent, 16).expect("a number");
        (of_the_service && bytes > 0).then_some(bytes)
    });
    held.fold((0, 0), |(sockets, sum), bytes| (sockets + 1, sum + bytes))
}

#[cfg(target_os = "linux")]
/// Waits until the kernel holds nothing for the service.
async fn let_go(world: &World) {
    soon(async {
        while held_by_the_kernel(world).0 > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

/// A client that asks for the largest page, says something no one can decode, and does not read.
async fn due_and_deaf(world: &World, name: &str) -> Client {
    due_and_deaf_on(small(world, name).await).await
}

async fn due_and_deaf_on(mut client: Client) -> Client {
    client.send(&newest_page()).await;
    client.send_raw(Ws::text("junk")).await;
    client
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_client_that_never_reads_leaves_nothing_in_the_kernel() {
    let timing = Timing {
        takes_within: Duration::from_millis(300),
        // Longer than this test waits: only the stall ends them.
        close_within: Duration::from_secs(600),
        ..Timing::default()
    };
    let world = World::with(seed(), fast_bots(Limits::default()), timing).await;
    worst_page(&world).await;
    let mut deaf = vec![];
    let mut most = (0, 0);
    // Three times as many as it has seats, and every one keeps its own end open.
    while deaf.len() < 24 {
        let seats = Limits::default().connections_per_client;
        for _ in 0..seats {
            // The seats of those before it come back with their sockets, a moment later.
            deaf.push(due_and_deaf_on(seated(&world, "deaf").await).await);
            most = most.max(held_by_the_kernel(&world));
        }
        let_go(&world).await;
    }
    println!("{} sockets held {} bytes at most", most.0, most.1);
    assert!(most.0 > 0, "nothing was ever there");
    assert!(most.0 <= 8 && most.1 <= 8 * (256 << 10), "{most:?}");
}

#[tokio::test]
async fn what_is_due_at_a_close_arrives_while_the_client_reads_it() {
    // Far less than the reading takes, and far more than a busy machine keeps this test waiting.
    let timing = Timing {
        takes_within: Duration::from_secs(5),
        ..Timing::default()
    };
    let world = World::with(seed(), fast_bots(Limits::default()), timing).await;
    worst_page(&world).await;
    let page = newest_page();
    let mut client = small(&world, "slow").await;
    client.send(&page).await;
    client.send_raw(Ws::text("junk")).await;
    let mut taken = vec![];
    for _ in 0..16 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let took = client.take_raw(&mut taken, 64 << 10).await;
        assert!(took > 0, "cut after {} bytes", taken.len());
    }
    let mut client = client.and_read(taken).await;
    let reply = client.reply_to(&page.command_id).await;
    assert!(matches!(reply, Reply::MessagesRead(_)));
    assert_eq!(client.closed().await, undecodable());
}

#[tokio::test]
async fn a_close_takes_only_so_long_however_the_client_reads() {
    let timing = Timing {
        close_within: Duration::from_secs(1),
        // So that only the time in all can end it.
        takes_within: Duration::from_secs(600),
        ..Timing::default()
    };
    let world = World::with(seed(), fast_bots(Limits::default()), timing).await;
    worst_page(&world).await;
    let mut client = due_and_deaf(&world, "slow").await;
    // It takes something all along, and would need 40 seconds for the page at this.
    let (mut taken, mut some) = (0, [0; 4 << 10]);
    while let Ok(took @ 1..) = soon(client.raw().read(&mut some)).await {
        taken += took;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(taken < 1 << 20, "it had the time to take {taken} bytes");
    #[cfg(target_os = "linux")]
    let_go(&world).await;
}

#[tokio::test]
async fn a_client_that_was_told_why_and_does_not_leave_keeps_its_seat_until_its_time_is_up() {
    let close_within = Duration::from_secs(2);
    let timing = Timing {
        close_within,
        ..Timing::default()
    };
    let one_seat = Limits {
        connections: 1,
        ..Limits::default()
    };
    let world = World::with(seed(), one_seat, timing).await;
    let mut stays = world.client("stays").await;
    let began = Instant::now();
    stays.send_raw(Ws::text("junk")).await;
    // Off the socket, so that nothing answers the close frame.
    let mut told = vec![];
    while !told.ends_with(b"undecodableFrame") {
        assert!(stays.take_raw(&mut told, 1).await > 0, "it was not told");
    }
    seated(&world, "next").await;
    let waited = began.elapsed();
    assert!(waited >= close_within, "a seat after {waited:?}");
}

#[tokio::test]
async fn a_client_that_ended_its_side_still_gets_what_is_due_to_it() {
    let world = World::with(seed(), fast_bots(Limits::default()), Timing::default()).await;
    worst_page(&world).await;
    let page = newest_page();
    let mut client = small(&world, "half").await;
    client.send(&page).await;
    client.send_raw(Ws::text("junk")).await;
    client.raw().shutdown().await.expect("shut");
    let mut taken = vec![];
    while client.take_raw(&mut taken, 64 << 10).await > 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut client = client.and_read(taken).await;
    let reply = client.reply_to(&page.command_id).await;
    assert!(matches!(reply, Reply::MessagesRead(_)));
    assert_eq!(client.closed().await, undecodable());
}

#[tokio::test]
async fn a_reply_made_before_a_stop_arrives_after_the_service_left() {
    let mut world = World::new().await;
    let mut client = small(&world, "late").await;
    let mut other = world.client("other").await;
    // Its event is 98 KB of JSON, far more than the client's buffer takes, and its reply comes behind.
    let text = "\u{1}".repeat(bounds::MESSAGE_TEXT_MAX);
    let post = envelope(post("ch_bento", &text));
    client.send(&post).await;
    let posted = |e: &Event| matches!(e, Event::MessageCreated(_)).then_some(());
    other.event(posted).await;
    served(&mut other).await;
    world.stop().await;
    assert_eq!(client.reply_to(&post.command_id).await, ACCEPTED);
    assert_eq!(client.closed().await, Some((1001, "goingAway".into())));
}

#[tokio::test]
async fn a_stop_does_not_wait_for_a_close_that_is_under_way() {
    let mut world = World::with(
        seed(),
        fast_bots(Limits::default()),
        Timing {
            takes_within: Duration::from_secs(600),
            close_within: Duration::from_secs(600),
            ..Timing::default()
        },
    )
    .await;
    worst_page(&world).await;
    let _deaf = due_and_deaf(&world, "deaf").await;
    until("it is closing", || world.connected() == 0).await;
    // It fails here when the stop waits for longer than it may.
    world.stop().await;
}

/// What a client on a slow line does for longer than the service bears silence.
#[tokio::test]
async fn a_client_whose_bytes_move_is_not_silent() {
    let timing = Timing {
        // Long enough for a busy machine, and together less than what follows takes.
        ping_after: Duration::from_secs(4),
        give_up_after: Duration::from_secs(4),
        ..Timing::default()
    };
    let world = World::with(seed(), fast_bots(Limits::default()), timing).await;
    worst_page(&world).await;
    let page = newest_page();
    let mut reads = small(&world, "reads").await;
    let mut writes = world.client("writes").await;
    reads.send(&page).await;
    let mut taken = vec![];
    // The largest frame the contract allows, as a client's library would send it: masked, and here
    // the mask is zero.
    let command = envelope(Command::ReadState);
    let mut text = serde_json::to_string(&command).expect("json");
    text.push_str(&" ".repeat(FRAME_BYTES_MAX - text.len()));
    let mut frame = vec![0x81, 0x80 | 127];
    frame.extend((text.len() as u64).to_be_bytes());
    frame.extend([0; 4]);
    frame.extend(text.into_bytes());
    let mut pieces = frame.chunks(frame.len().div_ceil(20));
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(550)).await;
        let took = reads.take_raw(&mut taken, 32 << 10).await;
        assert!(took > 0, "given up after {} bytes", taken.len());
        let piece = pieces.next().expect("twenty pieces");
        let wrote = soon(writes.raw().write_all(piece)).await;
        wrote.expect("given up in the middle of a frame");
    }
    let mut reads = reads.and_read(taken).await;
    let reply = reads.reply_to(&page.command_id).await;
    assert!(matches!(reply, Reply::MessagesRead(_)));
    let reply = writes.reply_to(&command.command_id).await;
    assert!(matches!(reply, Reply::StateRead(_)));
}

/// With the buffer a kernel gives by default, a client that reads all along is seen to take bytes in
/// steps as large as that buffer, and nothing between them.
#[tokio::test]
async fn a_steady_client_with_a_buffer_of_the_usual_size_is_not_cut_between_two_steps() {
    let world = World::with(seed(), fast_bots(Limits::default()), Timing::default()).await;
    worst_page(&world).await;
    let mut client = world.client("steady").await;
    client.send(&newest_page()).await;
    client.send_raw(Ws::text("junk")).await;
    let began = Instant::now();
    let (mut taken, mut some) = (0, [0; 2 << 10]);
    // 8 kB a second, for longer than a step.
    while began.elapsed() < Duration::from_secs(25) {
        let took = soon(client.raw().read(&mut some)).await;
        assert!(matches!(took, Ok(1..)), "{took:?} after {taken} bytes");
        taken += took.unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// The kernel goes on taking bytes for a client that is not there, until its buffer is full. That is
/// no sign of the client.
#[tokio::test]
async fn a_client_that_vanished_gives_its_seat_back_whatever_is_written_to_it() {
    let timing = Timing {
        ping_after: Duration::from_millis(300),
        give_up_after: Duration::from_millis(300),
        // Longer than this test waits: they are not for a client that is not there.
        takes_within: Duration::from_secs(600),
        close_within: Duration::from_secs(600),
        ..Timing::default()
    };
    let one_seat = Limits {
        connections: 1,
        ..Limits::default()
    };
    let world = World::with(seed(), fast_bots(one_seat), timing).await;
    let _gone = small(&world, "web").await;
    let began = Instant::now();
    let mut n = 0;
    // Little enough that all of it goes to the kernel at once.
    while world.connected() > 0 {
        world
            .report(Report::Activity(match n % 2 {
                0 => BotActivity::Thinking,
                _ => BotActivity::Working,
            }))
            .await
            .expect("taken");
        n += 1;
        assert!(began.elapsed() < HANG, "{n} events kept it");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    seated(&world, "next").await;
}

#[tokio::test]
async fn a_client_that_pings_and_never_reads_the_pongs_is_closed() {
    let world = limited(Limits {
        frames_per_second: 1_000_000,
        ..Limits::default()
    })
    .await;
    let mut quiet = world.client("quiet").await;
    let mut deaf = small(&world, "deaf").await;
    let most = std::cell::Cell::new(0);
    let closed = || {
        most.set(most.get().max(world.waiting()));
        world.connected() == 1
    };
    // A megabyte of pongs: several times what the kernel and the service may hold for it.
    for _ in 0..8_000 {
        if closed() {
            break;
        }
        // The service stops reading it once it is cut, and closes it soon after.
        let ping = Ws::Ping(vec![0; 125].into());
        let sent = tokio::time::timeout(Duration::from_millis(100), deaf.send_frame(ping));
        sent.await.ok();
    }
    until("it is closed", closed).await;
    let most = most.get();
    println!("{most} bytes of pongs waited");
    // The bound, and the one being written.
    assert!(most <= (64 << 10) + 125 + 64, "{most} bytes waited");
    served(&mut quiet).await;
}

fn newest_page() -> CommandEnvelope {
    envelope(Command::ReadMessages(ReadMessages {
        channel_id: ch("ch_bento"),
        before: None,
    }))
}

#[tokio::test]
async fn a_client_that_reads_is_not_the_one_cut_for_what_deaf_ones_hold() {
    let total = 2 * PAGE_BYTES;
    let world = limited(fast_bots(Limits {
        bytes_in_total: total,
        ..Limits::default()
    }))
    .await;
    worst_page(&world).await;
    let mut healthy = world.client("healthy").await;
    let mut deaf = vec![];
    for n in 0..2 {
        let mut client = small(&world, &format!("deaf-{n}")).await;
        client.send(&newest_page()).await;
        deaf.push(client);
    }
    until("both pages wait", || world.waiting() > total - 1_000).await;
    assert!(world.waiting() <= total);
    // Its replies are what goes past the bound, and it is not the one to go: not for a small one,
    // nor for a page as large as theirs.
    served(&mut healthy).await;
    for _ in 0..50 {
        let reply = healthy.ask_with(&newest_page()).await;
        assert!(matches!(reply, Reply::MessagesRead(_)));
        if world.connected() < 3 {
            break;
        }
    }
    assert!(world.connected() < 3, "no one was cut");
    served(&mut healthy).await;
}

#[tokio::test]
async fn a_client_that_reads_slowly_is_not_the_one_cut_for_a_deaf_one_with_more_waiting() {
    // Two pages for each of three that do not read, one for the slow one, and a little more.
    let world = limited(fast_bots(Limits {
        bytes_in_total: 7 * PAGE_BYTES,
        ..Limits::default()
    }))
    .await;
    worst_page(&world).await;
    let page = newest_page();
    let mut slow = small(&world, "slow").await;
    let asked = Instant::now();
    slow.send(&page).await;
    until("its page waits", || world.waiting() > 1_500_000).await;
    let mut taken = vec![];
    slow.take_raw(&mut taken, 600 << 10).await;
    let mut deaf = vec![];
    for n in 0..3 {
        let mut client = small(&world, &format!("deaf-{n}")).await;
        client.send(&newest_page()).await;
        client.send(&newest_page()).await;
        deaf.push(client);
    }
    until("all seven pages wait", || world.waiting() > 10_500_000).await;
    // The slow one has waited twice as long. Each of them holds more, which counts squared.
    tokio::time::sleep(asked.elapsed()).await;
    let mut healthy = world.client("healthy").await;
    for _ in 0..50 {
        healthy.ask_with(&newest_page()).await;
        if world.connected() < 5 {
            break;
        }
    }
    assert_eq!(world.connected(), 4, "one was cut");
    let mut slow = slow.and_read(taken).await;
    let reply = slow.reply_to(&page.command_id).await;
    assert!(matches!(reply, Reply::MessagesRead(_)));
    served(&mut slow).await;
}

/// Clients that read slowly, against one that asks for a page and is busy for a second before it reads.
#[tokio::test]
async fn many_that_read_slowly_do_not_get_a_client_cut_that_pauses() {
    // What the eight of them want, the owner's page, and half a page.
    let world = limited(fast_bots(Limits {
        bytes_in_total: 17 * PAGE_BYTES + PAGE_BYTES / 2,
        ..Limits::default()
    }))
    .await;
    worst_page(&world).await;
    let theirs_waits = || world.waiting() > 15 * PAGE_BYTES + PAGE_BYTES / 2;
    let reader = async |name: &str| {
        let mut client = small(&world, name).await;
        client.send(&newest_page()).await;
        client.send(&newest_page()).await;
        until("theirs waits", theirs_waits).await;
        let mut taken = vec![];
        // Twenty seconds for a page.
        while client.take_raw(&mut taken, 16 << 10).await > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        // It was cut.
        std::future::pending::<()>().await;
    };
    let four =
        async |name: &str| tokio::join!(reader(name), reader(name), reader(name), reader(name));
    let owner = async {
        until("theirs waits", theirs_waits).await;
        let mut owner = small(&world, "owner").await;
        let page = newest_page();
        owner.send(&page).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(world.connected(), 9, "there is room for all of it");
        let mut more = small(&world, "one").await;
        more.send(&newest_page()).await;
        until("one was cut", || world.connected() < 10).await;
        let reply = owner.reply_to(&page.command_id).await;
        assert!(matches!(reply, Reply::MessagesRead(_)));
        // One that was cut may still get what was being written.
        served(&mut owner).await;
    };
    tokio::select! {
        _ = four("one") => unreachable!("they go on"),
        _ = four("two") => unreachable!("they go on"),
        () = owner => {}
    }
}

/// The tabs of one browser share a key, and a hostile program draws one for each connection. What the
/// tabs hold together must not count against each.
#[tokio::test]
async fn the_tabs_of_one_client_do_not_weigh_against_each_other() {
    // Two pages for each of four that do not read, one for each of four tabs, and half a page.
    let world = limited(fast_bots(Limits {
        bytes_in_total: 12 * PAGE_BYTES + PAGE_BYTES / 2,
        ..Limits::default()
    }))
    .await;
    worst_page(&world).await;
    let mut deaf = vec![];
    for n in 0..4 {
        let mut client = small(&world, &format!("deaf-{n}")).await;
        client.send(&newest_page()).await;
        client.send(&newest_page()).await;
        deaf.push(client);
    }
    until("theirs waits", || world.waiting() > 7 * PAGE_BYTES).await;
    let mut tabs = vec![];
    for _ in 0..4 {
        let mut tab = small(&world, "owner").await;
        let page = newest_page();
        tab.send(&page).await;
        tabs.push((tab, page));
    }
    until("all waits", || world.waiting() > 11 * PAGE_BYTES).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(world.connected(), 8, "there is room for all of it");
    let mut more = small(&world, "late").await;
    more.send(&newest_page()).await;
    until("one was cut", || world.connected() < 9).await;
    for (mut tab, page) in tabs {
        let reply = tab.reply_to(&page.command_id).await;
        assert!(matches!(reply, Reply::MessagesRead(_)));
        // One that was cut may still get what was being written.
        served(&mut tab).await;
    }
}

/// Bento writes a long message in pieces, until `until` holds.
async fn flood(world: &World, until: impl Fn() -> bool) -> usize {
    let piece = "\u{1}".repeat(bounds::MESSAGE_TEXT_MAX);
    for n in 0..2_000 {
        if until() {
            return n;
        }
        let name = format!("flood-{n}");
        world.wrote(&name, 0, &piece).await;
        world.finished(&name).await;
    }
    panic!("the flood did no harm");
}

/// Fills the newest page of Bento's channel with the text that is largest on the wire.
async fn worst_page(world: &World) {
    for n in 0..bounds::PAGE_MAX {
        let name = format!("m{n}");
        let text = "\u{1}".repeat(bounds::MESSAGE_TEXT_MAX);
        world.wrote(&name, 0, &text).await;
        world.finished(&name).await;
    }
}

fn fast_bots(limits: Limits) -> Limits {
    Limits {
        reports_per_second: 100_000,
        ..limits
    }
}

#[tokio::test]
async fn a_client_that_never_reads_is_cut_and_the_others_miss_nothing() {
    let world = limited(fast_bots(Limits {
        bytes_per_connection: 1 << 20,
        ..Limits::default()
    }))
    .await;
    let mut deaf = world.client("deaf").await;
    let mut quiet = world.client("quiet").await;
    let reading = tokio::spawn(async move {
        let finished = |e: &Event| match e {
            Event::MessageAppended(_) => panic!("no piece is appended"),
            Event::BotActivityChanged(_) => Some(()),
            _ => None,
        };
        quiet.event(finished).await;
        quiet
    });
    let written = flood(&world, || {
        world.connected() == 1 || world.waiting() > 4 << 20
    })
    .await;
    assert_eq!(world.connected(), 1, "the deaf client holds too much");
    let done = Report::Activity(BotActivity::Done);
    world.report(done).await.expect("taken");
    let mut quiet = soon(reading).await.expect("it read on");
    // `Client` checked the order of every event; none is missing either.
    let seen = quiet.held.position.expect("events");
    let events = |f: &&ServiceFrame| matches!(f, ServiceFrame::Event(_));
    let count = quiet.frames.iter().filter(events).count() as u64;
    assert_eq!(seen, 100 + count);
    assert_eq!(count, written as u64 * 4 + 1);
    served(&mut quiet).await;
    let closed = deaf.closed().await;
    assert!(
        closed.is_none() || closed == Some((1013, "slowReader".into())),
        "{closed:?}"
    );
}

#[tokio::test]
async fn what_waits_for_all_connections_is_bounded_and_the_slowest_goes_first() {
    let total = 3 << 20;
    let world = limited(fast_bots(Limits {
        bytes_per_connection: 64 << 20,
        bytes_in_total: total,
        ..Limits::default()
    }))
    .await;
    let mut deaf = vec![];
    for n in 0..4 {
        deaf.push(world.client(&format!("deaf-{n}")).await);
    }
    let largest = std::cell::Cell::new(0);
    flood(&world, || {
        largest.set(largest.get().max(world.waiting()));
        world.connected() == 0
    })
    .await;
    let most = largest.get();
    // The frame being written to each is not freed by a cut.
    let frame = 6 * bounds::MESSAGE_TEXT_MAX + 1_000;
    assert!(most <= total + 5 * frame, "{most} bytes waited");
    let mut quiet = world.client("quiet").await;
    served(&mut quiet).await;
}

#[tokio::test]
async fn a_client_behind_on_its_replies_hears_busy_before_it_is_cut() {
    let world = limited(fast_bots(Limits {
        // Far more than a state, and far less than one page of what follows.
        busy_past_bytes: 64 << 10,
        frames_per_second: 10_000,
        ..Limits::default()
    }))
    .await;
    worst_page(&world).await;
    let mut quiet = world.client("quiet").await;
    let mut greedy = world.client("greedy").await;
    let pages: Vec<_> = (0..400).map(|_| newest_page()).collect();
    for page in &pages {
        greedy.send(page).await;
    }
    served(&mut quiet).await;
    let (mut read, mut busy) = (0, 0);
    for page in &pages {
        match greedy.reply_to(&page.command_id).await {
            Reply::MessagesRead(_) => read += 1,
            reply if reply == rejected(CommandRejection::Busy) => busy += 1,
            other => panic!("{other:?}"),
        }
        served(&mut quiet).await;
        if busy > 0 && read > 0 {
            break;
        }
    }
    assert!(read > 0 && busy > 0, "{read} pages, {busy} busy");
}

// ---------- everything at once ----------

#[tokio::test]
async fn a_thousand_connections_and_every_abuse_leave_another_client_served() {
    let world = World::new().await;
    let addr = world.addr();
    let mut quiet = world.client("quiet").await;
    let mut crowd = tokio::task::JoinSet::new();
    for n in 0..1_000 {
        crowd.spawn(async move {
            let key = protocols(&format!("crowd-{}", n % 200));
            let Ok(socket) = open(addr, Some(&key), None).await else {
                return false;
            };
            // Let in: it floods, or sends junk, or sits there.
            use futures_util::{SinkExt, StreamExt};
            let (mut sink, mut frames) = socket.split();
            for i in 0..100 {
                let frame = match n % 4 {
                    0 => Ws::text("junk"),
                    1 => Ws::text(" ".repeat(FRAME_BYTES_MAX + 1)),
                    2 => Ws::text(
                        serde_json::to_string(&envelope(if i == 0 {
                            Command::Hello(Hello {
                                contract_version: 2,
                            })
                        } else {
                            Command::ReadState
                        }))
                        .expect("json"),
                    ),
                    _ => Ws::Ping(vec![0; 100].into()),
                };
                if sink.send(frame).await.is_err() {
                    break;
                }
            }
            let some = Duration::from_millis(500);
            tokio::time::timeout(some, async { while frames.next().await.is_some() {} })
                .await
                .ok();
            true
        });
    }
    let mut waits = vec![];
    while !crowd.is_empty() {
        let started = Instant::now();
        served(&mut quiet).await;
        waits.push(started.elapsed());
        assert!(world.connected() <= 64);
        let (lanes, jobs) = world.queued();
        // One for each connection, each bot and the house.
        assert!(lanes <= 64 + 3 && jobs <= 64 * LANE + 3, "{lanes}, {jobs}");
        while crowd.try_join_next().is_some() {}
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    waits.sort_unstable();
    let (middle, most) = (waits[waits.len() / 2], waits[waits.len() - 1]);
    println!("{} reads: middle {middle:?}, slowest {most:?}", waits.len());
    // How long they took is the machine's. The bound the design states is one job of each other
    // lane, checked by count.
}
