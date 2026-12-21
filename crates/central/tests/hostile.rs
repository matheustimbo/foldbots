//! Hostile and slow clients. Each costs itself; another client is served all along, and waits
//! for at most one job of each other lane.

mod support;

use central::engine::Report;
use central::{Clock, Limits, Options, ServeError, Store, Timing, serve};
use client_contract::bounds::FRAME_BYTES_MAX;
use client_contract::*;
use std::time::{Duration, Instant};
use support::client::*;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::{Error, Message as Ws, http::StatusCode};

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

    open(addr, Some(&good), Some(ORIGIN)).await.expect("let in");
    open(addr, Some(&good), None).await.expect("let in");
}

#[tokio::test]
async fn one_client_and_all_together_hold_only_so_many_connections() {
    let world = limited(Limits {
        connections: 5,
        connections_per_client: 2,
        ..Limits::default()
    })
    .await;
    let addr = world.addr();
    let one = world.client("web").await;
    let _two = world.client("web").await;
    let third = open(addr, Some(&protocols("web")), None).await;
    assert_eq!(status(third), StatusCode::SERVICE_UNAVAILABLE);
    let _others = [
        world.client("a").await,
        world.client("b").await,
        world.client("c").await,
    ];
    let sixth = open(addr, Some(&protocols("d")), None).await;
    assert_eq!(status(sixth), StatusCode::SERVICE_UNAVAILABLE);
    // A seat is free again once its connection is gone.
    drop(one);
    soon(async {
        while open(addr, Some(&protocols("web")), None).await.is_err() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_connection_that_never_says_hello_is_closed_in_time() {
    let world = limited(Limits {
        hello_within: Duration::from_millis(150),
        handshakes: 4,
        ..Limits::default()
    })
    .await;
    let mut greeted = world.client("web").await;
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
    served(&mut greeted).await;
    world.client("late").await;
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

// ---------- a reader that does not read ----------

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
    for n in 0..16 {
        let name = format!("m{n}");
        let text = "\u{1}".repeat(bounds::MESSAGE_TEXT_MAX);
        world.wrote(&name, 0, &text).await;
        world.finished(&name).await;
    }
    let mut quiet = world.client("quiet").await;
    let mut greedy = world.client("greedy").await;
    let pages: Vec<_> = (0..400)
        .map(|_| {
            envelope(Command::ReadMessages(ReadMessages {
                channel_id: ch("ch_bento"),
                before: None,
            }))
        })
        .collect();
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
        while crowd.try_join_next().is_some() {}
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    waits.sort_unstable();
    let (middle, most) = (waits[waits.len() / 2], waits[waits.len() - 1]);
    println!("{} reads: middle {middle:?}, slowest {most:?}", waits.len());
    // The bound the design states is one job of each other lane, checked by count above. This
    // one only says that nothing else holds a client up for long.
    assert!(most < Duration::from_secs(2), "a read took {most:?}");
}
