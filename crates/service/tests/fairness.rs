//! What bot a at its limits costs bot b: b's ordinary model call and tool call, timed before and
//! while a holds every connection its exit serves, while it holds bodies at the cap, and while
//! it floods refused tool calls. The node runs on a runtime of its own; a's load and b's calls run
//! on another, as they would in two jails.

#![allow(clippy::unwrap_used)]

mod support;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The most b's ordinary call may take while a is at its limits.
const BOUND: Duration = Duration::from_secs(1);
/// Calls b makes per phase, of each kind.
const SAMPLES: usize = 30;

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

/// b's calls in one phase: the slowest model call and the slowest tool call, and the median of
/// each.
async fn time_b(socket: &Path) -> [Duration; 4] {
    let mut model = Vec::new();
    let mut tools = Vec::new();
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let answer = send(socket, model_call()).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        model.push(started.elapsed());
        let started = Instant::now();
        let answer = tool(socket, "thread_read", json!({"threadId": "t-p-b"})).await;
        assert!(text(&answer).contains("secret of p-b"), "{answer:?}");
        tools.push(started.elapsed());
    }
    model.sort();
    tools.sort();
    [
        model[SAMPLES / 2],
        model[SAMPLES - 1],
        tools[SAMPLES / 2],
        tools[SAMPLES - 1],
    ]
}

/// Holds `n` connections on a's socket, each with a request head that declares a model body at
/// the cap and then sends a byte now and then, so each holds its connection and, while the
/// budget lasts, its reservation.
fn hold_bodies(socket: PathBuf, n: usize, stop: Arc<AtomicBool>) {
    for _ in 0..n {
        let socket = socket.clone();
        let stop = stop.clone();
        tokio::spawn(async move {
            let Ok(mut stream) = UnixStream::connect(&socket).await else {
                return;
            };
            let head = format!(
                "POST /v1/messages HTTP/1.1\r\nhost: localhost\r\ncontent-length: {}\r\n\r\n",
                node::MAX_MODEL_BODY
            );
            let _ = stream.write_all(head.as_bytes()).await;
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
fn hold_connections(socket: PathBuf, n: usize, stop: Arc<AtomicBool>) {
    for _ in 0..n {
        let socket = socket.clone();
        let stop = stop.clone();
        tokio::spawn(async move {
            let Ok(_stream) = UnixStream::connect(&socket).await else {
                return;
            };
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
    }
}

/// `n` loops of tool calls a's policy refuses, and model calls with 1 MiB bodies, as fast as a's
/// exit takes them.
fn flood(socket: PathBuf, n: usize, stop: Arc<AtomicBool>) {
    for i in 0..n {
        let socket = socket.clone();
        let stop = stop.clone();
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
    let baseline = bots_rt.block_on(time_b(&b));
    table.push(("baseline, a idle", baseline));
    type Load = fn(PathBuf, usize, Arc<AtomicBool>);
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
            load(a.clone(), n, stop.clone());
            tokio::time::sleep(Duration::from_millis(500)).await;
            let timed = time_b(&b).await;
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
    println!("phase | b model p50 | b model max | b tool p50 | b tool max ({SAMPLES} each)");
    for (name, [mp, mm, tp, tm]) in &table {
        println!("{name} | {mp:?} | {mm:?} | {tp:?} | {tm:?}");
    }
    for (name, timed) in &table {
        assert!(
            timed.iter().all(|t| *t < BOUND),
            "{name}: b waited past {BOUND:?}: {timed:?}"
        );
    }
    drop(bots_rt);
    drop(node);
}
