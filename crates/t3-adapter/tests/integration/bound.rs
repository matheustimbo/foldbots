//! The broker's bound on one bot's engine calls, held by `T3Engine` over its one socket: a call
//! the broker dropped, as when its bot hangs up, counts against the bot until T3 Code has ended
//! its work for it.
//!
//! The stand-in server works on one request at a time, `WORK` each, in the order they came, and
//! answers every request, interrupted or not: a server whose work, once queued, still happens.

use crate::fake;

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
use t3_adapter::command::ModelSelection;
use t3_adapter::engine::T3Engine;
use t3_adapter::ids::ProviderInstanceId;
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::tungstenite::Message;

type Request = http::Request<bytes::Bytes>;
type MakeCall = fn() -> Request;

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
    /// Every request at once, a locate at once and a read's fetch after `SLOW_FETCH`.
    SlowFetches,
}

/// What a read's fetch takes under [`Serves::SlowFetches`].
const SLOW_FETCH: Duration = Duration::from_millis(500);

/// T3 Code's answer to a thread projection: thread `t-<project>` lives in `p-<project>`.
fn projection(payload: &Value) -> Value {
    let thread = payload["threadId"].as_str().unwrap_or_default();
    let project = thread.replacen("t-", "p-", 1);
    json!({
        "thread": { "id": thread, "projectId": project, "title": "Lab thread",
                    "archivedAt": null, "settledAt": null, "runtimeMode": "full-access",
                    "modelSelection": { "instanceId": "i" }, "updatedAt": "2026-12-22T00:00:00Z" },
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
            // Each request with the work it still takes, answered in the order it comes.
            let (queue, mut work) = mpsc::unbounded_channel::<(Duration, Value)>();
            let worker = {
                let seen = seen.clone();
                tokio::spawn(async move {
                    while let Some((takes, frame)) = work.recv().await {
                        tokio::time::sleep(takes).await;
                        let id = frame["id"].as_str().unwrap_or_default();
                        let listing = frame["tag"] == "orchestration.subscribeShell";
                        let value = match frame["tag"].as_str() {
                            Some("orchestration.dispatchCommand") => json!({ "sequence": 1 }),
                            _ => projection(&frame["payload"]),
                        };
                        if listing {
                            let snapshot =
                                json!({ "projects": [{ "id": "p-green" }], "threads": [] });
                            let item = json!([{ "kind": "snapshot", "snapshot": snapshot }]);
                            let first = Message::text(chunk(id, item).to_string());
                            if sink.send(first).await.is_err() {
                                return;
                            }
                        }
                        let reply = success(id, value);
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
                match serves {
                    Serves::Serially => {
                        let _ = queue.send((WORK, frame));
                    }
                    Serves::SlowFetches => {
                        let fetch = frame["payload"]["fields"] == json!(["messages"]);
                        let queue = queue.clone();
                        tokio::spawn(async move {
                            if fetch {
                                tokio::time::sleep(SLOW_FETCH).await;
                            }
                            let _ = queue.send((Duration::ZERO, frame));
                        });
                    }
                    Serves::Never => {}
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

/// Green reads and launches in `p-green`, blue reads `p-blue`, and grey reads nothing and has no
/// budget.
fn broker_over<E: Engine>(engine: E) -> (Broker<E>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let policy = dir.path().join("policy.json");
    std::fs::write(
        &policy,
        r#"{"format":1,"revision":1,"bots":{
            "green":{"launch_budget":1000,"projects":{"p-green":["read","launch"]}},
            "blue":{"launch_budget":0,"projects":{"p-blue":["read"]}},
            "grey":{"launch_budget":0,"projects":{"p-green":[]}}}}"#,
    )
    .expect("policy");
    let (broker, loaded) = Broker::open(&policy, engine, Timing::default()).expect("timing");
    loaded.expect("policy loads");
    (broker, dir)
}

fn engine(client: T3Client) -> T3Engine {
    let runs_as = HashMap::from([(
        BotId::new("green"),
        ModelSelection {
            instance_id: ProviderInstanceId::new("claudeAgent_green"),
            model: "claude-haiku-5-5".into(),
        },
    )]);
    T3Engine::new(client, runs_as)
}

fn tool(name: &str, arguments: Value) -> Request {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": name, "arguments": arguments } });
    http::Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("request")
}

fn read(thread: &str) -> Request {
    tool("thread_read", json!({ "threadId": thread }))
}

fn list() -> Request {
    tool("thread_list", json!({ "projectId": "p-green" }))
}

fn launch() -> Request {
    tool(
        "thread_launch",
        json!({ "projectId": "p-green", "prompt": "x" }),
    )
}

/// Sends `call` as `bot` and hangs up once the server has `requests` new requests from it:
/// 1 hangs up at a read's locate or a launch's first command, 2 at the read's fetch or the
/// launch's second command. `false` when the call ended first, as a refusal before the engine
/// does.
async fn hang_up_after<E: Engine>(
    broker: &Broker<E>,
    bot: &BotId,
    seen: &Seen,
    call: Request,
    requests: usize,
) -> bool {
    let before = seen.received();
    let call = broker.call(bot, call);
    tokio::select! {
        _ = call => false,
        () = async {
            while seen.received() < before + requests {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        } => true,
    }
}

/// Hangs up on a read of `t-green` once its first request reached the server.
async fn hang_up<E: Engine>(broker: &Broker<E>, bot: &BotId, seen: &Seen) -> bool {
    hang_up_after(broker, bot, seen, read("t-green"), 1).await
}

fn refused<E: Engine>(broker: &Broker<E>, bot: &str, reason: Reason) -> usize {
    broker
        .decisions()
        .iter()
        .filter(|d| d.bot == BotId::new(bot) && d.verdict == Verdict::Refused(reason))
        .count()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    until_within(what, Duration::from_secs(10), done).await;
}

async fn until_within(what: &str, within: Duration, done: impl Fn() -> bool) {
    let deadline = Instant::now() + within;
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
    let phases: [(&str, MakeCall, usize); 5] = [
        ("a listing", list, 1),
        ("a read's locate", || read("t-green"), 1),
        ("a read's fetch", || read("t-green"), 2),
        ("a launch's first command", launch, 1),
        ("a launch's second command", launch, 2),
    ];
    for (phase, call, requests) in phases {
        for _ in 0..30 {
            hang_up_after(&broker, &green, &seen, call(), requests).await;
        }
        assert!(
            seen.most() <= MAX_ENGINE_CALLS_PER_BOT,
            "{} requests of one bot in flight at the server, hanging up at {phase}",
            seen.most()
        );
        until("the server is idle", || seen.in_flight() == 0).await;
        // Every answer is in: the bot has its slots back.
        assert!(
            hang_up(&broker, &green, &seen).await,
            "a slot is still held after {phase}"
        );
        until("the server is idle", || seen.in_flight() == 0).await;
    }
    assert!(
        refused(&broker, "green", Reason::Busy) > 0,
        "the bound never held a call back"
    );
}

/// Against a server that answers a locate at once and works on a fetch for a while, a bot that
/// hangs up at each fetch still has no more than its bound of fetches in flight.
#[tokio::test(flavor = "multi_thread")]
async fn hang_ups_at_a_reads_fetch_never_put_more_than_the_bound_in_flight() {
    let (client, seen) = server(Serves::SlowFetches).await;
    let (broker, _dir) = broker_over(engine(client));
    let green = BotId::new("green");
    for _ in 0..30 {
        hang_up_after(&broker, &green, &seen, read("t-green"), 2).await;
    }
    assert!(
        seen.most() <= MAX_ENGINE_CALLS_PER_BOT,
        "{} requests of one bot in flight at the server",
        seen.most()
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
    until_within("the slots come back", GRACE * 5, || {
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
