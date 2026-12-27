//! What one bot can take from the host through its exit, and where it stops. Tests whose deadlines
//! run on the exit's own constants use Tokio's paused clock: they talk to the exit over a Unix
//! socket only, which delivers in the same call, so the clock moves only when the exit has
//! nothing left to do. Tests of the upstream's silence need a TCP upstream, whose bytes may still
//! be on their way when the runtime has nothing to do: they hold the paused clock ([`Held`]) and
//! let it move only once what they wait for has arrived.

use crate::support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use http::{Response, StatusCode};
use http_body_util::BodyExt;
use node::{
    BODY_READ_TIMEOUT, BUDGET_WAIT, Exit, ExitConfig, ExitError, HEADER_READ_TIMEOUT,
    IDLE_UPSTREAM_CONNECTIONS, Limits, MAX_HEAD, MAX_MODEL_BODY, MAX_TOOLS_BODY,
    MAX_UPSTREAM_SILENCE, UpstreamAuth,
};
use support::*;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use tokio::sync::{Barrier, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;

/// An origin for exits whose tests make no model call.
const NO_UPSTREAM: &str = "http://127.0.0.1:9";

/// A tool call whose body is `len` bytes, as the bot would write it.
fn tools_call(len: usize) -> Vec<u8> {
    let mut request =
        format!("POST /mcp HTTP/1.1\r\nhost: x\r\ncontent-length: {len}\r\n\r\n").into_bytes();
    request.resize(request.len() + len, b'x');
    request
}

const MODEL_CALL: &[u8] = b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}";

/// A new connection to `socket` with `bytes` written on it.
async fn sent(socket: &std::path::Path, bytes: &[u8]) -> UnixStream {
    let mut stream = UnixStream::connect(socket).await.expect("connect");
    stream.write_all(bytes).await.expect("write");
    stream
}

/// Reads until `stream` holds one whole final answer or the exit closes it.
async fn answer(stream: &mut UnixStream) -> String {
    let mut got = Vec::new();
    let mut buffer = [0u8; 4096];
    while complete_answers(&got) < 1 {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(n) => got.extend_from_slice(&buffer[..n]),
        }
    }
    String::from_utf8_lossy(&got).into_owned()
}

/// Reads one request, head and `content-length` body. False when the stream ends first.
async fn read_request(stream: &mut (impl AsyncRead + Unpin)) -> bool {
    let mut got = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&got[..end]).to_ascii_lowercase();
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            if got.len() >= end + 4 + length {
                return true;
            }
        }
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return false,
            Ok(n) => got.extend_from_slice(&buffer[..n]),
        }
    }
}

fn alive_tasks() -> usize {
    tokio::runtime::Handle::current()
        .metrics()
        .num_alive_tasks()
}

#[tokio::test(start_paused = true)]
async fn a_connection_over_the_cap_waits_unaccepted_until_one_ends() {
    let lab = Lab::new();
    let barrier = Arc::new(Barrier::new(2));
    let tools = Tools::gated(barrier.clone());
    let limits = Limits {
        max_connections: 1,
        ..Limits::default()
    };
    let exit = lab.exit_with("bot-a", NO_UPSTREAM, &tools, limits);

    let mut first = sent(exit.socket(), &tools_call(2)).await;
    until("the first call reaches the tools endpoint", || {
        tools.calls().len() == 1
    })
    .await;
    let tasks = alive_tasks();

    let mut second = sent(exit.socket(), &tools_call(2)).await;
    // The clock moves only once the exit has nothing left to do, so by then it has done all it
    // would for the second connection: nothing, not even a task.
    let early = tokio::time::timeout(Duration::from_secs(30), answer(&mut second)).await;
    assert!(early.is_err(), "served over the cap: {early:?}");
    assert_eq!(tools.calls().len(), 1);
    assert_eq!(alive_tasks(), tasks, "the waiting connection has a task");

    barrier.wait().await;
    assert_eq!(
        status_of(&within("first answer", answer(&mut first)).await),
        200
    );
    drop(first);
    assert_eq!(
        status_of(&within("second answer", answer(&mut second)).await),
        200
    );
    assert_eq!(tools.calls().len(), 2);
}

/// Fills `count` MiB of `socket`'s budget with tool calls. The recording endpoint keeps every
/// body, and with it the body's share of the budget, for as long as it lives.
async fn fill_budget(socket: &std::path::Path, count: usize) {
    for _ in 0..count {
        let mut call = sent(socket, &tools_call(MAX_TOOLS_BODY)).await;
        assert_eq!(
            status_of(&within("a filling call", answer(&mut call)).await),
            200
        );
    }
}

/// The smallest budget an exit takes, in whole tool calls.
const BUDGET_IN_TOOL_CALLS: usize = MAX_MODEL_BODY / MAX_TOOLS_BODY;

#[tokio::test(start_paused = true)]
async fn a_body_waits_for_its_own_exits_budget_and_gets_503_past_the_deadline() {
    let lab = Lab::new();
    let limits = Limits {
        body_budget: MAX_MODEL_BODY,
        ..Limits::default()
    };
    let tools = Tools::default();
    let exit = lab.exit_with("bot-a", NO_UPSTREAM, &tools, limits);
    let other_tools = Tools::default();
    let other = lab.exit_with("bot-b", NO_UPSTREAM, &other_tools, limits);

    // bot-a's tools endpoint holds bodies that take all of bot-a's budget.
    fill_budget(exit.socket(), BUDGET_IN_TOOL_CALLS).await;

    // bot-b's exit has a budget of its own.
    let start = Instant::now();
    let mut theirs = sent(other.socket(), &tools_call(MAX_TOOLS_BODY)).await;
    assert_eq!(status_of(&within("bot-b", answer(&mut theirs)).await), 200);
    assert!(start.elapsed() < BUDGET_WAIT, "bot-b waited for bot-a");

    // bot-a's next body waits for budget, then gets 503 and goes nowhere.
    let start = Instant::now();
    let mut next = sent(exit.socket(), &tools_call(1)).await;
    let refused = within_for("the budget deadline", 2 * BUDGET_WAIT, answer(&mut next)).await;
    assert_eq!(status_of(&refused), 503, "{refused}");
    assert!(start.elapsed() >= BUDGET_WAIT, "{:?}", start.elapsed());
    assert_eq!(tools.calls().len(), BUDGET_IN_TOOL_CALLS);
}

#[tokio::test(start_paused = true)]
async fn a_head_that_does_not_finish_in_time_ends_its_connection() {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", NO_UPSTREAM, &tools);

    let start = Instant::now();
    let mut bot = sent(exit.socket(), b"POST /mcp HTTP/1.1\r\nhost: x\r\n").await;
    let early = tokio::time::timeout(
        HEADER_READ_TIMEOUT - Duration::from_secs(1),
        answer(&mut bot),
    )
    .await;
    assert!(early.is_err(), "ended early: {early:?}");
    // hyper's header timer ends the connection with no answer, mid-head or idle alike.
    let late = within_for("the head deadline", HEADER_READ_TIMEOUT, answer(&mut bot)).await;
    assert_eq!(late, "", "an answer to an unfinished head");
    assert!(start.elapsed() >= HEADER_READ_TIMEOUT);
    assert!(tools.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_kept_alive_connection_serves_calls_minutes_apart_and_closes_when_idle_past_the_head_deadline()
 {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", NO_UPSTREAM, &tools);

    let mut bot = sent(exit.socket(), &tools_call(2)).await;
    assert_eq!(
        status_of(&within("first answer", answer(&mut bot)).await),
        200
    );
    tokio::time::sleep(HEADER_READ_TIMEOUT - Duration::from_secs(60)).await;
    bot.write_all(&tools_call(2)).await.expect("write");
    assert_eq!(
        status_of(&within("second answer", answer(&mut bot)).await),
        200
    );

    let idle = Instant::now();
    let mut rest = Vec::new();
    within_for(
        "the idle close",
        2 * HEADER_READ_TIMEOUT,
        bot.read_to_end(&mut rest),
    )
    .await
    .expect("read");
    assert!(rest.is_empty(), "an idle close writes nothing: {rest:?}");
    assert!(
        idle.elapsed() >= HEADER_READ_TIMEOUT,
        "{:?}",
        idle.elapsed()
    );
    assert_eq!(tools.calls().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_does_not_finish_in_time_gets_408_and_frees_its_budget() {
    let lab = Lab::new();
    let limits = Limits {
        body_budget: MAX_MODEL_BODY,
        ..Limits::default()
    };
    let tools = Tools::default();
    let exit = lab.exit_with("bot-a", NO_UPSTREAM, &tools, limits);
    // All of the budget but one tool call's worth is held.
    fill_budget(exit.socket(), BUDGET_IN_TOOL_CALLS - 1).await;

    let whole = tools_call(MAX_TOOLS_BODY);
    let head = whole
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("head")
        + 4;
    let start = Instant::now();
    let mut slow = sent(exit.socket(), &whole[..head + 10]).await;
    let early = tokio::time::timeout(
        BODY_READ_TIMEOUT - Duration::from_secs(1),
        answer(&mut slow),
    )
    .await;
    assert!(early.is_err(), "answered early: {early:?}");
    let late = within_for("the body deadline", BODY_READ_TIMEOUT, answer(&mut slow)).await;
    assert_eq!(status_of(&late), 408, "{late}");
    assert!(start.elapsed() >= BODY_READ_TIMEOUT);

    // The late body's budget is free again: a body that needs all that is left goes through at
    // once.
    let start = Instant::now();
    let mut next = sent(exit.socket(), &whole).await;
    assert_eq!(
        status_of(&within("next answer", answer(&mut next)).await),
        200
    );
    assert!(start.elapsed() < BUDGET_WAIT, "{:?}", start.elapsed());
    assert_eq!(tools.calls().len(), BUDGET_IN_TOOL_CALLS);
}

#[tokio::test]
async fn a_head_over_the_buffer_gets_431_and_one_well_under_it_goes_through() {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", NO_UPSTREAM, &tools);

    for (size, expected) in [(MAX_HEAD * 3 / 4, 200), (MAX_HEAD + 1024, 431)] {
        let request = format!(
            "POST /mcp HTTP/1.1\r\nhost: x\r\nx-filler: {}\r\ncontent-length: 2\r\n\r\n{{}}",
            "f".repeat(size)
        );
        let answer = raw(exit.socket(), request.as_bytes()).await;
        assert_eq!(status_of(&answer), expected, "a {size}-byte header");
    }
    assert_eq!(tools.calls().len(), 1);
}

/// A paused clock that stands still even when the runtime has nothing to do, until this is dropped:
/// Tokio does not advance a paused clock while a blocking task runs (`tokio::time::pause`). Without
/// an end of its own, a wait for something that never comes would never end, so past [`HUNG`] of
/// real time the clock runs again, and that wait's limit ends it.
struct Held {
    _until_dropped: std::sync::mpsc::Sender<()>,
}

impl Held {
    fn clock() -> Self {
        let (until_dropped, dropped) = std::sync::mpsc::channel();
        tokio::task::spawn_blocking(move || dropped.recv_timeout(HUNG));
        Self {
            _until_dropped: until_dropped,
        }
    }
}

/// The silence deadline for tests that meet it, on a clock they hold.
const SILENCE: Duration = Duration::from_secs(1);

fn quick_silence() -> Limits {
    Limits {
        upstream_silence: SILENCE,
        ..Limits::default()
    }
}

#[tokio::test(start_paused = true)]
async fn an_upstream_silent_before_its_answer_gets_504() {
    let clock = Held::clock();
    // Reads the call and never answers.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let (arrived_tx, arrived) = oneshot::channel();
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_request(&mut stream).await;
        let _ = arrived_tx.send(());
        std::future::pending::<()>().await;
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit_with("bot-a", &origin, &tools, quick_silence());

    let start = Instant::now();
    let _runs_again = background(async move {
        arrived.await.expect("the call reaches the upstream");
        drop(clock);
    });
    let (status, _) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert!(start.elapsed() >= SILENCE, "{:?}", start.elapsed());
}

/// An upstream whose every answer is a stream that the test writes to, with the end to write to.
async fn dictated_upstream() -> (
    FakeUpstream,
    mpsc::UnboundedReceiver<mpsc::UnboundedSender<Bytes>>,
) {
    let (streams, opened) = mpsc::unbounded_channel();
    let upstream = FakeUpstream::start(move |_| {
        let (sender, receiver) = mpsc::unbounded_channel();
        let _ = streams.send(sender);
        Response::new(ChannelBody(receiver).boxed_unsync())
    })
    .await;
    (upstream, opened)
}

#[tokio::test(start_paused = true)]
async fn an_upstream_silent_mid_answer_ends_the_call() {
    let clock = Held::clock();
    let (upstream, mut opened) = dictated_upstream().await;
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit_with("bot-a", &upstream.origin, &tools, quick_silence());

    let start = Instant::now();
    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    assert_eq!(response.status(), StatusCode::OK);
    // Kept open, and never written to again after this.
    let stream = opened.recv().await.expect("the answer's stream");
    stream
        .send(Bytes::from_static(b"event: ping\n\n"))
        .expect("send");
    let mut answer = response.into_body();
    let first = within("first chunk", answer.frame()).await.expect("frame");
    assert_eq!(
        first.expect("data").into_data().expect("data").as_ref(),
        b"event: ping\n\n"
    );
    drop(clock);
    let rest = within("the end of the answer", answer.collect()).await;
    assert!(rest.is_err(), "a silent upstream's answer ended cleanly");
    assert!(start.elapsed() >= SILENCE, "{:?}", start.elapsed());
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_keeps_talking_runs_past_the_silence_deadline() {
    const EVENTS: u32 = 25;
    /// Just under the silence that would end the call.
    const GAP: Duration = Duration::from_millis(950);
    const { assert!(GAP.as_millis() < SILENCE.as_millis()) };
    let _clock = Held::clock();
    let (upstream, mut opened) = dictated_upstream().await;
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit_with("bot-a", &upstream.origin, &tools, quick_silence());

    let start = Instant::now();
    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let stream = opened.recv().await.expect("the answer's stream");
    let mut answer = response.into_body();
    for n in 0..EVENTS {
        tokio::time::advance(GAP).await;
        let event = format!("event {n}\n");
        stream.send(Bytes::from(event.clone())).expect("send");
        let mut got = Vec::new();
        while got.len() < event.len() {
            let frame = within("an event", answer.frame()).await.expect("frame");
            got.extend_from_slice(&frame.expect("data").into_data().expect("data"));
        }
        assert_eq!(got, event.as_bytes());
    }
    drop(stream);
    let rest = within("the end of the answer", answer.collect()).await;
    assert!(rest.expect("a clean end").to_bytes().is_empty());
    assert!(start.elapsed() >= GAP * EVENTS, "{:?}", start.elapsed());
    assert!(GAP * EVENTS > SILENCE);
}

#[tokio::test]
async fn a_call_whose_bot_left_a_trailing_byte_and_hung_up_keeps_its_connection_until_it_ends() {
    // The upstream reads the call and answers only when the test says so.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let (arrived_tx, arrived) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_request(&mut stream).await;
        let _ = arrived_tx.send(());
        let _ = released.await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
            .await;
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let limits = Limits {
        max_connections: 1,
        ..Limits::default()
    };
    let exit = lab.exit_with("bot-a", &origin, &tools, limits);

    // One byte after the request sits unread in hyper's buffer, so hyper does not see the
    // hang-up, and the call goes on.
    let mut call = MODEL_CALL.to_vec();
    call.push(b'X');
    let abandoned = sent(exit.socket(), &call).await;
    within("the call reaches the upstream", arrived)
        .await
        .expect("arrived");
    drop(abandoned);

    let mut next = sent(exit.socket(), &tools_call(2)).await;
    // Nothing may serve it while the call runs. The wait can only miss a fault, never fail on a
    // slow runner, so it is long enough to give the fault a whole second to show.
    let early = tokio::time::timeout(Duration::from_secs(1), answer(&mut next)).await;
    assert!(
        early.is_err(),
        "served while the abandoned call ran: {early:?}"
    );
    assert!(tools.calls().is_empty());

    release.send(()).expect("release");
    assert_eq!(
        status_of(&within("next answer", answer(&mut next)).await),
        200
    );
    assert_eq!(tools.calls().len(), 1);
}

#[tokio::test]
async fn the_exit_keeps_only_a_few_idle_upstream_connections() {
    const CALLS: usize = IDLE_UPSTREAM_CONNECTIONS + 2;
    // Each call gets its own upstream connection: none is answered until all have arrived.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let open = Arc::new(AtomicUsize::new(0));
    let all_arrived = Arc::new(Barrier::new(CALLS));
    let _upstream = background({
        let open = open.clone();
        async move {
            let mut connections = JoinSet::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                let (open, all_arrived) = (open.clone(), all_arrived.clone());
                open.fetch_add(1, Ordering::SeqCst);
                connections.spawn(async move {
                    let mut first = true;
                    while read_request(&mut stream).await {
                        if std::mem::take(&mut first) {
                            all_arrived.wait().await;
                        }
                        let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                        if stream.write_all(answer).await.is_err() {
                            break;
                        }
                    }
                    open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let mut calls = JoinSet::new();
    for _ in 0..CALLS {
        let socket = exit.socket().to_owned();
        calls.spawn(async move { text(send(&socket, post("/v1/messages", "{}")).await).await });
    }
    while let Some(done) = calls.join_next().await {
        assert_eq!(done.expect("call").0, StatusCode::OK);
    }
    until("the extra idle connections close", || {
        open.load(Ordering::SeqCst) == IDLE_UPSTREAM_CONNECTIONS
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(open.load(Ordering::SeqCst), IDLE_UPSTREAM_CONNECTIONS);
}

#[tokio::test]
async fn limits_out_of_range_are_refused_before_anything_is_created() {
    let lab = Lab::new();
    let cases = [
        (
            "max_connections",
            Limits {
                max_connections: 0,
                ..Limits::default()
            },
        ),
        (
            "upstream_silence",
            Limits {
                upstream_silence: Duration::ZERO,
                ..Limits::default()
            },
        ),
        (
            "upstream_silence",
            Limits {
                upstream_silence: MAX_UPSTREAM_SILENCE + Duration::from_nanos(1),
                ..Limits::default()
            },
        ),
        (
            "upstream_silence",
            Limits {
                upstream_silence: Duration::MAX,
                ..Limits::default()
            },
        ),
        (
            "body_budget",
            Limits {
                body_budget: MAX_MODEL_BODY - 1,
                ..Limits::default()
            },
        ),
    ];
    for (i, (field, limits)) in cases.into_iter().enumerate() {
        let auth = UpstreamAuth::BotSupplied;
        let config = ExitConfig {
            limits,
            ..lab.config(&format!("bot-{i}"), NO_UPSTREAM, auth)
        };
        let dir = config.dir.clone();
        match Exit::open(config, Tools::default()) {
            Err(error @ ExitError::InvalidLimits { field: named, .. }) => {
                assert_eq!(named, field, "{limits:?}");
                assert!(error.to_string().contains(field), "{error}");
            }
            other => panic!("{limits:?}: {other:?}"),
        }
        assert!(!dir.exists(), "{limits:?}");
    }

    // Each bound itself is accepted.
    let at_the_bounds = Limits {
        max_connections: 1,
        body_budget: MAX_MODEL_BODY,
        upstream_silence: MAX_UPSTREAM_SILENCE,
    };
    let tools = Tools::default();
    let exit = lab.exit_with("bot-bounds", NO_UPSTREAM, &tools, at_the_bounds);
    let mut bot = sent(exit.socket(), &tools_call(2)).await;
    assert_eq!(status_of(&within("answer", answer(&mut bot)).await), 200);
    let tiny_silence = Limits {
        upstream_silence: Duration::from_nanos(1),
        ..Limits::default()
    };
    drop(lab.exit_with("bot-tiny", NO_UPSTREAM, &tools, tiny_silence));
}

/// A model call with a two-byte body and no declared length.
const CHUNKED_MODEL_CALL: &[u8] = b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n";

#[tokio::test]
async fn a_small_chunked_body_holds_only_its_own_size_of_the_budget() {
    // The upstream reads each call and answers only once the test releases it, so each call
    // keeps its body, and its share of the budget, until then.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let arrived = Arc::new(AtomicUsize::new(0));
    let (release, released) = tokio::sync::watch::channel(false);
    let _upstream = background({
        let arrived = arrived.clone();
        async move {
            let mut connections = JoinSet::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                let (arrived, mut released) = (arrived.clone(), released.clone());
                connections.spawn(async move {
                    if read_request(&mut stream).await {
                        arrived.fetch_add(1, Ordering::SeqCst);
                        let _ = released.wait_for(|go| *go).await;
                        let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                        let _ = stream.write_all(answer).await;
                    }
                    let mut rest = Vec::new();
                    let _ = stream.read_to_end(&mut rest).await;
                });
            }
        }
    });
    let lab = Lab::new();
    let tools = Tools::default();
    // The default budget holds two bodies at the model cap.
    let exit = lab.exit("bot-a", &origin, &tools);

    let mut calls = Vec::new();
    for n in 1..=2 {
        calls.push(sent(exit.socket(), CHUNKED_MODEL_CALL).await);
        until(&format!("call {n} reaches the upstream"), || {
            arrived.load(Ordering::SeqCst) == n
        })
        .await;
    }
    // Two unanswered calls hold four bytes, so a third goes through without waiting.
    calls.push(sent(exit.socket(), CHUNKED_MODEL_CALL).await);
    until("the third call reaches the upstream at once", || {
        arrived.load(Ordering::SeqCst) == 3
    })
    .await;

    release.send(true).expect("release");
    for call in &mut calls {
        assert_eq!(status_of(&within("an answer", answer(call)).await), 200);
    }
}
