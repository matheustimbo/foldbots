//! What bot a at its limits costs bot b: b's ordinary model call and tool call, timed before and
//! while a holds every connection its exit serves, while it holds bodies at the cap, and while
//! it floods refused tool calls. The node runs on a runtime of its own; a's load and b's calls run
//! on another, as they would in two jails.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http::Request;
use http_body_util::{BodyExt, Full};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::json;
use service::Node;
use support::*;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, UnixStream};

/// The most b's ordinary call may take while a is at its limits, without what the computer itself was
/// late meanwhile ([`Late`]).
const BOUND: Duration = Duration::from_secs(1);
/// Calls b makes per phase, of each kind.
const SAMPLES: usize = 30;

/// How late this computer runs what is due, on a thread that has nothing to do with any bot. A computer
/// that stands still for a second makes b's call last a second, and a has no part in that.
struct Late {
    /// In microseconds, since the start, and how many times it looked.
    seen: Arc<(AtomicU64, AtomicUsize)>,
    ends: Arc<AtomicBool>,
}

impl Late {
    fn new() -> Late {
        let (seen, ends) = (Arc::<(AtomicU64, AtomicUsize)>::default(), Arc::default());
        let late = Late { seen, ends };
        let (seen, ends) = (late.seen.clone(), Arc::clone(&late.ends));
        std::thread::spawn(move || {
            const EVERY: Duration = Duration::from_millis(2);
            while !ends.load(Ordering::Relaxed) {
                let began = Instant::now();
                std::thread::sleep(EVERY);
                let late = began.elapsed().saturating_sub(EVERY).as_micros();
                seen.0.fetch_add(late as u64, Ordering::SeqCst);
                seen.1.fetch_add(1, Ordering::SeqCst);
            }
        });
        late
    }

    /// How long `call` took, and that without what the computer was late.
    async fn time<T>(&self, call: impl Future<Output = T>) -> (T, Took) {
        let before = self.seen.0.load(Ordering::SeqCst);
        let began = Instant::now();
        let answer = call.await;
        let whole = began.elapsed();
        // What stood still at the end of the call is seen at the next look.
        let looked = self.seen.1.load(Ordering::SeqCst);
        while self.seen.1.load(Ordering::SeqCst) == looked {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let late = self.seen.0.load(Ordering::SeqCst) - before;
        let own = whole.saturating_sub(Duration::from_micros(late));
        (answer, Took { own, whole })
    }
}

impl Drop for Late {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Relaxed);
    }
}

/// How long a call of b took: without what the computer was late, and by the clock.
#[derive(Clone, Copy, Debug, Default)]
struct Took {
    own: Duration,
    whole: Duration,
}

/// b's calls of one kind in one phase.
#[derive(Debug, Default)]
struct Calls {
    /// The median by the clock. The computer may be late in a few calls and not in half of them.
    median: Duration,
    /// The slowest, each without what the computer was late.
    slowest: Duration,
}

impl Calls {
    fn of(took: &[Took]) -> Calls {
        let mut whole: Vec<_> = took.iter().map(|took| took.whole).collect();
        whole.sort();
        let slowest = took.iter().map(|took| took.own).max();
        Calls {
            median: whole[whole.len() / 2],
            slowest: slowest.expect("a call"),
        }
    }

    /// Whether neither is `bound` over that of `base`.
    fn are_within(&self, bound: Duration, base: &Calls) -> bool {
        self.median < base.median + bound && self.slowest < base.slowest + bound
    }
}

/// Waits until `there`: what a does has begun.
async fn until(what: &str, there: impl Fn() -> bool) {
    let waits = async {
        while !there() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let came = tokio::time::timeout(Duration::from_secs(60), waits).await;
    came.unwrap_or_else(|_| panic!("it did not come to this: {what}"));
}

/// A model upstream on loopback that reads each body whole and answers at once.
async fn upstream() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let service = service_fn(|request: Request<hyper::body::Incoming>| async move {
                    let _ = request.into_body().collect().await;
                    Ok::<_, std::convert::Infallible>(hyper::Response::new(Full::new(
                        Bytes::from_static(b"{\"type\":\"message\"}"),
                    )))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    addr
}

fn model_call() -> Request<Full<Bytes>> {
    Request::post("/v1/messages")
        .header("host", "localhost")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from_static(
            b"{\"model\":\"m\",\"messages\":[]}",
        )))
        .unwrap()
}

/// `samples` calls of b, of each kind: its model calls and its tool calls.
async fn time_b(socket: &Path, late: &Late, samples: usize) -> [Calls; 2] {
    let mut model = Vec::new();
    let mut tools = Vec::new();
    for _ in 0..samples {
        let (answer, took) = late.time(send(socket, model_call())).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        model.push(took);
        let read = tool(socket, "thread_read", json!({"threadId": "t-p-b"}));
        let (answer, took) = late.time(read).await;
        assert!(text(&answer).contains("secret of p-b"), "{answer:?}");
        tools.push(took);
    }
    [Calls::of(&model), Calls::of(&tools)]
}

/// Holds `n` connections on a's socket, each with a request head that declares a model body at
/// the cap and then sends a byte now and then, so each holds its connection and, while the
/// budget lasts, its reservation.
fn hold_bodies(socket: PathBuf, n: usize, stop: Arc<AtomicBool>, begun: Arc<AtomicUsize>) {
    for _ in 0..n {
        let socket = socket.clone();
        let (stop, begun) = (stop.clone(), begun.clone());
        tokio::spawn(async move {
            let Ok(mut stream) = UnixStream::connect(&socket).await else {
                return;
            };
            let head = format!(
                "POST /v1/messages HTTP/1.1\r\nhost: localhost\r\ncontent-length: {}\r\n\r\n",
                node::MAX_MODEL_BODY
            );
            let _ = stream.write_all(head.as_bytes()).await;
            begun.fetch_add(1, Ordering::SeqCst);
            while !stop.load(Ordering::Relaxed) {
                if stream.write_all(b"x").await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        });
    }
}

/// Opens `n` connections on a's socket and sends nothing on them.
fn hold_connections(socket: PathBuf, n: usize, stop: Arc<AtomicBool>, begun: Arc<AtomicUsize>) {
    for _ in 0..n {
        let socket = socket.clone();
        let (stop, begun) = (stop.clone(), begun.clone());
        tokio::spawn(async move {
            let Ok(_stream) = UnixStream::connect(&socket).await else {
                return;
            };
            begun.fetch_add(1, Ordering::SeqCst);
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
    }
}

/// `n` loops of tool calls a's policy refuses, and model calls with 1 MiB bodies, as fast as a's
/// exit takes them.
fn flood(socket: PathBuf, n: usize, stop: Arc<AtomicBool>, begun: Arc<AtomicUsize>) {
    for i in 0..n {
        let socket = socket.clone();
        let (stop, begun) = (stop.clone(), begun.clone());
        tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                if i % 2 == 0 {
                    let _ = tool(&socket, "thread_read", json!({"threadId": "t-p-b"})).await;
                } else {
                    let body = Bytes::from(vec![b' '; 1 << 20]);
                    let request = Request::post("/v1/messages")
                        .header("host", "localhost")
                        .body(Full::new(body))
                        .unwrap();
                    let _ = send(&socket, request).await;
                }
                begun.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
}

#[test]
fn bot_a_at_its_limits_does_not_hold_up_bot_b() {
    let lab = Lab::new();
    let node_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let addr = node_rt.block_on(upstream());
    let engine = LabEngine {
        delay: Duration::from_millis(2),
        ..LabEngine::default()
    };
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], &format!("http://{addr}")));
    let node: Node<LabEngine> = node_rt.block_on(Node::start(config, engine)).unwrap();
    assert!(node.refused().is_empty(), "{:?}", node.refused());

    let bots_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let (a, b) = (lab.socket("a"), lab.socket("b"));
    let mut table = Vec::new();
    let mut held = Vec::new();
    let late = Late::new();
    let baseline = bots_rt.block_on(time_b(&b, &late, SAMPLES));
    table.push(("baseline, a idle", baseline));
    type Load = fn(PathBuf, usize, Arc<AtomicBool>, Arc<AtomicUsize>);
    let phases: [(&str, Load, usize); 3] = [
        (
            "a holds 64 connections, sends nothing",
            hold_connections,
            64,
        ),
        ("a holds 64 bodies declared at the cap", hold_bodies, 64),
        (
            "a floods refused tool calls and 1 MiB model calls (16 loops)",
            flood,
            16,
        ),
    ];
    for (name, load, n) in phases {
        let stop = Arc::new(AtomicBool::new(false));
        let (timed, a_held) = bots_rt.block_on(async {
            let begun = Arc::new(AtomicUsize::new(0));
            load(a.clone(), n, stop.clone(), begun.clone());
            until(name, || begun.load(Ordering::SeqCst) >= n).await;
            let timed = time_b(&b, &late, SAMPLES).await;
            // The control: the same ordinary call on a's own exit, which a's load fills. Had b
            // shared a's exit, this is what b would wait.
            let a_held = tokio::time::timeout(BOUND, send(&a, model_call()))
                .await
                .is_err();
            stop.store(true, Ordering::Relaxed);
            (timed, a_held)
        });
        held.push((name, a_held));
        table.push((name, timed));
    }
    for (name, a_held) in &held {
        println!(
            "control, an ordinary call on a's own exit: {name}: {}",
            if *a_held {
                "waited past the bound"
            } else {
                "answered"
            }
        );
    }
    assert!(
        held[0].1 && held[1].1,
        "the control: a's load did not fill a's exit: {held:?}"
    );
    println!("phase | b's model calls | b's tool calls ({SAMPLES} each)");
    for (name, [model, tools]) in &table {
        println!("{name} | {model:?} | {tools:?}");
    }
    for (name, timed) in &table {
        assert!(
            timed
                .iter()
                .all(|calls| calls.are_within(BOUND, &Calls::default())),
            "{name}: b waited past {BOUND:?}: {timed:?}"
        );
    }
    drop(bots_rt);
    drop(node);
}

/// A model upstream that answers a body naming the model `stall` with an event stream it starts
/// and never ends, counting the streams it holds open, and any other body at once.
async fn stalling_upstream(open: Arc<AtomicUsize>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let open = open.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request: Request<hyper::body::Incoming>| {
                    let open = open.clone();
                    async move {
                        let body = request.into_body().collect().await.unwrap().to_bytes();
                        if !body.windows(7).any(|w| w == b"\"stall\"") {
                            return Ok::<_, std::convert::Infallible>(hyper::Response::new(
                                StreamBody::Full(Some(Bytes::from_static(
                                    b"{\"type\":\"message\"}",
                                ))),
                            ));
                        }
                        open.fetch_add(1, Ordering::SeqCst);
                        let mut response = hyper::Response::new(StreamBody::Stalled(
                            Some(Bytes::from_static(b"event: message_start\ndata: {}\n\n")),
                            Some(Counted(open)),
                        ));
                        response.headers_mut().insert(
                            "content-type",
                            http::HeaderValue::from_static("text/event-stream"),
                        );
                        Ok(response)
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    addr
}

/// Takes one off the count of open streams when its stream ends.
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A whole body, or one event and then nothing, ever.
enum StreamBody {
    Full(Option<Bytes>),
    /// The stream's first event, and its place in the count, held until the stream ends.
    Stalled(Option<Bytes>, #[allow(dead_code)] Option<Counted>),
}

impl hyper::body::Body for StreamBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        use std::task::Poll;
        match self.get_mut() {
            StreamBody::Full(chunk) => {
                Poll::Ready(chunk.take().map(|c| Ok(hyper::body::Frame::data(c))))
            }
            StreamBody::Stalled(first, _) => match first.take() {
                Some(c) => Poll::Ready(Some(Ok(hyper::body::Frame::data(c)))),
                None => Poll::Pending,
            },
        }
    }
}

/// Opens a model call on a's socket whose answer streams and stalls; returns once the stream's
/// first event arrived, and holds the stream until `stop`.
async fn stall(socket: PathBuf, stop: Arc<AtomicBool>, started: Arc<AtomicUsize>) {
    use tokio::io::AsyncReadExt;
    let Ok(mut stream) = UnixStream::connect(&socket).await else {
        return;
    };
    let body = br#"{"model":"stall","stream":true,"messages":[]}"#;
    let head = format!(
        "POST /v1/messages HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    if stream.write_all(head.as_bytes()).await.is_err() || stream.write_all(body).await.is_err() {
        return;
    }
    let mut seen = Vec::new();
    let mut buf = [0u8; 1024];
    while !String::from_utf8_lossy(&seen).contains("message_start") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
    }
    started.fetch_add(1, Ordering::SeqCst);
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Against an engine that takes 200 ms a call, a holds 32 stalled streaming model answers, then
/// keeps more of its own engine calls going than it has slots; b's model and tool calls stay
/// within a bound of what they take with a idle.
#[test]
fn bot_a_with_stalled_streams_and_full_engine_slots_does_not_hold_up_bot_b() {
    const SLOW: Duration = Duration::from_millis(200);
    const STREAMS: usize = 32;
    const SAMPLES: usize = 8;
    let lab = Lab::new();
    let node_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let open = Arc::new(AtomicUsize::new(0));
    let addr = node_rt.block_on(stalling_upstream(open.clone()));
    let engine = LabEngine {
        delay: SLOW,
        ..LabEngine::default()
    };
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], &format!("http://{addr}")));
    let node: Node<LabEngine> = node_rt
        .block_on(Node::start(config, engine.clone()))
        .unwrap();
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let bots_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let (a, b) = (lab.socket("a"), lab.socket("b"));
    let late = Late::new();
    let base = bots_rt.block_on(time_b(&b, &late, SAMPLES));

    // a's every connection holds a stalled stream.
    let stop = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicUsize::new(0));
    let (streams, held, upstream_open) = bots_rt.block_on(async {
        for _ in 0..STREAMS {
            tokio::spawn(stall(a.clone(), stop.clone(), started.clone()));
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while started.load(Ordering::SeqCst) < STREAMS && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let held = started.load(Ordering::SeqCst);
        let upstream_open = open.load(Ordering::SeqCst);
        let timed = time_b(&b, &late, SAMPLES).await;
        stop.store(true, Ordering::Relaxed);
        (timed, held, upstream_open)
    });

    // a keeps twice its engine slots busy with its own reads, each 200 ms in the engine.
    let stop = Arc::new(AtomicBool::new(false));
    let (answered, refused) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let loops = 2 * broker::MAX_ENGINE_CALLS_PER_BOT;
    let slots = bots_rt.block_on(async {
        for _ in 0..loops {
            let (a, stop, answered, refused) =
                (a.clone(), stop.clone(), answered.clone(), refused.clone());
            tokio::spawn(async move {
                while !stop.load(Ordering::Relaxed) {
                    let answer = tool(&a, "thread_read", json!({"threadId": "t-p-a"})).await;
                    if text(&answer).contains("secret of p-a") {
                        answered.fetch_add(1, Ordering::SeqCst);
                    } else {
                        refused.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                }
            });
        }
        until("a's calls fill its slots, and one more is refused", || {
            let most = engine.most_at_once("t-p-a");
            most >= broker::MAX_ENGINE_CALLS_PER_BOT && refused.load(Ordering::SeqCst) > 0
        })
        .await;
        let timed = time_b(&b, &late, SAMPLES).await;
        stop.store(true, Ordering::Relaxed);
        tokio::time::sleep(SLOW * 2).await;
        timed
    });
    let a_most = engine.most_at_once("t-p-a");
    let b_most = engine.most_at_once("t-p-b");

    println!("a's stalled streams: {held} of {STREAMS} started, {upstream_open} open upstream");
    println!(
        "a's engine loops ({loops}): {} answered, {} refused, at most {a_most} in the engine at once; b at most {b_most}",
        answered.load(Ordering::SeqCst),
        refused.load(Ordering::SeqCst)
    );
    println!("phase | b's model calls | b's tool calls ({SAMPLES} each, engine {SLOW:?} a call)");
    let table = [
        ("baseline, a idle", &base),
        ("a holds 32 stalled streams", &streams),
        ("a keeps its engine slots full", &slots),
    ];
    for (name, [model, tools]) in &table {
        println!("{name} | {model:?} | {tools:?}");
    }
    assert_eq!(held, STREAMS, "a's streams did not all start");
    assert_eq!(
        upstream_open, STREAMS,
        "the upstream did not hold a's streams"
    );
    assert_eq!(
        a_most,
        broker::MAX_ENGINE_CALLS_PER_BOT,
        "a's engine calls at once"
    );
    assert!(
        refused.load(Ordering::SeqCst) > 0,
        "a's calls over its slots were not refused"
    );
    // Generous: one more second than b's calls took with a idle.
    let more = Duration::from_secs(1);
    for (name, timed) in &table[1..] {
        assert!(
            timed
                .iter()
                .zip(&base)
                .all(|(calls, base)| calls.are_within(more, base)),
            "{name}: b waited {more:?} more than {base:?}: {timed:?}"
        );
    }
    drop(bots_rt);
    drop(node);
}
