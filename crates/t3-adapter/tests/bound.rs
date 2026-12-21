//! The broker's bound on one bot's engine calls, held by `T3Engine` over its one socket: a call
//! the broker dropped, as when its bot hangs up, counts against the bot until T3 Code has ended
//! its work for it.
//!
//! The stand-in server works on one request at a time, `WORK` each, in the order they came, and
//! answers every request, interrupted or not: a server whose work, once queued, still happens.

mod fake;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use broker::{BotId, Broker, Engine, MAX_ENGINE_CALLS_PER_BOT, Reason, Timing, Verdict};
use fake::*;
use futures_util::{SinkExt, StreamExt};
use node::ToolsEndpoint;
use serde_json::{Value, json};
use t3_adapter::T3Client;
use t3_adapter::cli::T3Cli;
use t3_adapter::engine::T3Engine;
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::tungstenite::Message;

/// What the stand-in spends on each request.
const WORK: Duration = Duration::from_millis(50);

/// What the stand-in server saw.
#[derive(Clone, Default)]
struct Seen {
    received: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
    /// Closes the socket when notified.
    close: Arc<Notify>,
}

impl Seen {
    fn received(&self) -> usize {
        self.received.load(Ordering::SeqCst)
    }
    fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }
    fn most(&self) -> usize {
        self.most.load(Ordering::SeqCst)
    }
}

/// How the stand-in answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Serves {
    /// One request at a time, `WORK` each, every one answered, interrupted or not.
    Serially,
    /// Reads every request and answers none, interrupts included.
    Never,
}

/// T3 Code's answer to a thread projection: thread `t-<project>` lives in `p-<project>`.
fn projection(payload: &Value) -> Value {
    let thread = payload["threadId"].as_str().unwrap_or_default();
    let project = thread.replacen("t-", "p-", 1);
    json!({
        "thread": { "id": thread, "projectId": project, "title": "Lab thread",
                    "archivedAt": null, "settledAt": null, "runtimeMode": "full-access" },
        "messages": [],
    })
}

async fn server(serves: Serves) -> (T3Client, Seen) {
    let seen = Seen::default();
    let shared = seen.clone();
    let endpoint = with_socket(move |ws| {
        let seen = shared.clone();
        async move {
            let (mut sink, mut source) = ws.split();
            let (queue, mut work) = mpsc::unbounded_channel::<(String, Value)>();
            let worker = {
                let seen = seen.clone();
                tokio::spawn(async move {
                    while let Some((id, payload)) = work.recv().await {
                        tokio::time::sleep(WORK).await;
                        let reply = success(&id, projection(&payload));
                        seen.in_flight.fetch_sub(1, Ordering::SeqCst);
                        if sink.send(Message::text(reply.to_string())).await.is_err() {
                            return;
                        }
                    }
                })
            };
            loop {
                let message = tokio::select! {
                    message = source.next() => message,
                    () = seen.close.notified() => break,
                };
                let Some(Ok(Message::Text(text))) = message else {
                    break;
                };
                let frame: Value = serde_json::from_str(&text).unwrap_or_default();
                if frame["_tag"] != "Request" {
                    continue;
                }
                seen.received.fetch_add(1, Ordering::SeqCst);
                let now = seen.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                seen.most.fetch_max(now, Ordering::SeqCst);
                if serves == Serves::Serially {
                    let id = frame["id"].as_str().unwrap_or_default().to_owned();
                    let _ = queue.send((id, frame["payload"].clone()));
                }
            }
            worker.abort();
        }
    })
    .await;
    let client = T3Client::connect(&endpoint, &token())
        .await
        .expect("connect");
    (client, seen)
}

/// Green reads `p-green`, blue reads `p-blue`, and grey reads nothing and has no budget.
fn broker_over<E: Engine>(engine: E) -> (Broker<E>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let policy = dir.path().join("policy.json");
    std::fs::write(
        &policy,
        r#"{"format":1,"revision":1,"bots":{
            "green":{"launch_budget":0,"projects":{"p-green":["read"]}},
            "blue":{"launch_budget":0,"projects":{"p-blue":["read"]}},
            "grey":{"launch_budget":0,"projects":{"p-green":[]}}}}"#,
    )
    .expect("policy");
    let (broker, loaded) = Broker::open(&policy, engine, Timing::default()).expect("timing");
    loaded.expect("policy loads");
    (broker, dir)
}

fn engine(client: T3Client) -> T3Engine {
    // Reads use the socket only; this `t3` is never run.
    T3Engine::new(
        client,
        T3Cli::new("/nonexistent/t3", "/nonexistent"),
        HashMap::new(),
    )
}

fn tool(name: &str, arguments: Value) -> http::Request<bytes::Bytes> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": name, "arguments": arguments } });
    http::Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("request")
}

fn read(thread: &str) -> http::Request<bytes::Bytes> {
    tool("thread_read", json!({ "threadId": thread }))
}

/// Sends `bot`'s read of `t-green` and hangs up once the server has its request. `false` when
/// the call ended first, as a refusal before the engine does.
async fn hang_up<E: Engine>(broker: &Broker<E>, bot: &BotId, seen: &Seen) -> bool {
    let before = seen.received();
    let call = broker.call(bot, read("t-green"));
    tokio::select! {
        _ = call => false,
        () = async {
            while seen.received() == before {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        } => true,
    }
}

fn refused<E: Engine>(broker: &Broker<E>, bot: &str, reason: Reason) -> usize {
    broker
        .decisions()
        .iter()
        .filter(|d| d.bot == BotId::new(bot) && d.verdict == Verdict::Refused(reason))
        .count()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hang_ups_never_put_more_than_the_bound_of_one_bot_in_flight() {
    let (client, seen) = server(Serves::Serially).await;
    let (broker, _dir) = broker_over(engine(client));
    let green = BotId::new("green");
    for _ in 0..60 {
        hang_up(&broker, &green, &seen).await;
    }
    assert!(
        seen.most() <= MAX_ENGINE_CALLS_PER_BOT,
        "{} requests of one bot in flight at the server",
        seen.most()
    );
    assert!(
        refused(&broker, "green", Reason::Busy) > 0,
        "the bound never held a call back"
    );
    until("the server is idle", || seen.in_flight() == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_reads_no_project_makes_no_engine_call() {
    let (client, seen) = server(Serves::Serially).await;
    let (broker, _dir) = broker_over(engine(client));
    let grey = BotId::new("grey");
    let calls = [
        read("t-green"),
        read("t-grey"),
        tool("thread_list", json!({})),
        tool("thread_list", json!({ "projectId": "p-green" })),
    ];
    for call in calls {
        tokio::time::timeout(Duration::from_secs(5), broker.call(&grey, call))
            .await
            .expect("answered");
    }
    let verdicts: Vec<_> = broker.decisions().iter().map(|d| d.verdict).collect();
    assert_eq!(verdicts, [Verdict::Refused(Reason::OutOfScope); 4]);
    assert_eq!(
        seen.received(),
        0,
        "a bot that reads nothing reached the engine"
    );
}

/// While green sits at its bound, hanging up and calling again, blue's read waits behind at most
/// green's bound of requests, twice (its locate and its read): `MARGIN`.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_at_its_bound_does_not_hold_up_another_bots_read() {
    const MARGIN: Duration = Duration::from_millis(
        WORK.as_millis() as u64 * (2 * MAX_ENGINE_CALLS_PER_BOT as u64 + 2) + 500,
    );
    let (client, seen) = server(Serves::Serially).await;
    let (broker, _dir) = broker_over(engine(client));
    let stop = Arc::new(AtomicBool::new(false));
    let hammer = {
        let (broker, seen, stop) = (broker.clone(), seen.clone(), stop.clone());
        tokio::spawn(async move {
            let green = BotId::new("green");
            while !stop.load(Ordering::SeqCst) {
                if !hang_up(&broker, &green, &seen).await {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            }
        })
    };
    until("green has hung up 60 times", || {
        seen.received() >= 60 || refused(&broker, "green", Reason::Busy) >= 60
    })
    .await;
    let started = Instant::now();
    broker.call(&BotId::new("blue"), read("t-blue")).await;
    let took = started.elapsed();
    stop.store(true, Ordering::SeqCst);
    let _ = hammer.await;
    let blue: Vec<_> = broker
        .decisions()
        .into_iter()
        .filter(|d| d.bot == BotId::new("blue"))
        .map(|d| d.verdict)
        .collect();
    assert_eq!(blue, [Verdict::Allowed], "blue's read was not answered");
    assert!(took < MARGIN, "blue waited {took:?}, more than {MARGIN:?}");
    until("the server is idle", || seen.in_flight() == 0).await;
}

/// A server that never answers, interrupts included: each interrupted read holds its slot for
/// the client's grace, then gives it back, and the client counts it.
#[tokio::test(flavor = "multi_thread")]
async fn an_interrupt_never_answered_gives_its_slot_back_after_the_grace() {
    const GRACE: Duration = Duration::from_millis(300);
    let (client, seen) = server(Serves::Never).await;
    let client = client.with_interrupt_grace(GRACE);
    let (broker, _dir) = broker_over(engine(client.clone()));
    let green = BotId::new("green");
    for _ in 0..MAX_ENGINE_CALLS_PER_BOT {
        assert!(
            hang_up(&broker, &green, &seen).await,
            "refused under the bound"
        );
    }
    let held = Instant::now();
    assert!(!hang_up(&broker, &green, &seen).await, "past the bound");
    assert_eq!(refused(&broker, "green", Reason::Busy), 1);
    assert_eq!(client.unanswered_interrupts(), 0);
    until("the slots come back", || {
        client.unanswered_interrupts() == 4
    })
    .await;
    assert!(held.elapsed() >= GRACE / 2, "given back before the grace");
    assert!(
        hang_up(&broker, &green, &seen).await,
        "a slot is still held"
    );
}

/// When the connection closes, T3 Code's work for it ends, and every slot held for it is free.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_connection_gives_back_every_slot_it_held() {
    let (client, seen) = server(Serves::Never).await;
    let (broker, _dir) = broker_over(engine(client.clone()));
    let green = BotId::new("green");
    for _ in 0..MAX_ENGINE_CALLS_PER_BOT {
        assert!(
            hang_up(&broker, &green, &seen).await,
            "refused under the bound"
        );
    }
    assert!(!hang_up(&broker, &green, &seen).await, "past the bound");
    seen.close.notify_one();
    let mut answered = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !answered && Instant::now() < deadline {
        broker.call(&green, read("t-green")).await;
        answered = refused(&broker, "green", Reason::EngineFailed) > 0;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        answered,
        "the slots were not given back when the connection closed"
    );
    assert_eq!(client.unanswered_interrupts(), 0);
}
