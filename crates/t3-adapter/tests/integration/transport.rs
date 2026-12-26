//! What the client does on the socket when the server does what T3 Code will not do on demand:
//! send a defect or a malformed frame, ping an idle socket, ignore acks. Each test runs against an
//! in-process fake server, and the fake reports what the client sent.

use crate::fake;

use std::time::Duration;

use fake::*;
use futures_util::SinkExt;
use serde::Serialize;
use serde_json::{Value, json};
use t3_adapter::rpc::{Rpc, StreamRpc};
use t3_adapter::{Endpoint, T3Client, T3Error};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const LIMIT: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_millis(500);

#[derive(Serialize)]
struct Unary {}

impl Rpc for Unary {
    const TAG: &'static str = "test.unary";
    type Response = Value;
}

#[derive(Serialize)]
struct Watch {}

impl StreamRpc for Watch {
    const TAG: &'static str = "test.watch";
    type Item = Value;
}

async fn connect(endpoint: &Endpoint, timeout: Duration) -> T3Client {
    T3Client::connect_with_timeout(endpoint, &token(), timeout)
        .await
        .expect("connect")
}

/// Reads frames until one matches, for at most `wait`.
async fn expect(ws: &mut Socket, wait: Duration, matches: impl Fn(&Value) -> bool) -> bool {
    tokio::time::timeout(wait, async {
        while let Some(frame) = receive(ws).await {
            if matches(&frame) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

fn is(tag: &'static str, id: &str) -> impl Fn(&Value) -> bool {
    let id = id.to_owned();
    move |frame| frame["_tag"] == tag && frame["requestId"] == id.as_str()
}

/// Keeps the socket open and reading until the client closes it.
async fn hold(ws: &mut Socket) {
    while receive(ws).await.is_some() {}
}

async fn within<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(LIMIT, future)
        .await
        .expect("the client answered in time")
}

#[tokio::test]
async fn a_defect_ends_every_pending_call_and_stream() {
    let endpoint = with_socket(|mut ws| async move {
        let Some((stream, _)) = next_request(&mut ws).await else {
            return;
        };
        send(&mut ws, chunk(&stream, json!([1]))).await;
        let _ = next_request(&mut ws).await;
        send(&mut ws, json!({ "_tag": "Defect", "defect": "boom" })).await;
        hold(&mut ws).await;
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let mut stream = client.subscribe(Watch {}).await.expect("subscribe");
    assert!(matches!(within(stream.next()).await, Some(Ok(_))));

    let call = within(client.call(Unary {})).await;
    assert!(
        matches!(
            call,
            Err(T3Error::Defect {
                tag: "test.unary",
                ..
            })
        ),
        "{call:?}"
    );
    let item = within(stream.next()).await;
    assert!(
        matches!(
            item,
            Some(Err(T3Error::Defect {
                tag: "test.watch",
                ..
            }))
        ),
        "{item:?}"
    );
}

#[tokio::test]
async fn a_known_frame_with_a_wrong_shape_ends_the_connection_with_decode() {
    let endpoint = with_socket(|mut ws| async move {
        let Some((id, _)) = next_request(&mut ws).await else {
            return;
        };
        let batch = format!(r#"[{{"_tag":"Pong"}},{{"_tag":"Exit","requestId":"{id}"}}]"#);
        send_text(&mut ws, &batch).await;
        hold(&mut ws).await;
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let call = within(client.call(Unary {})).await;
    assert!(
        matches!(
            call,
            Err(T3Error::Decode {
                tag: "test.unary",
                ..
            })
        ),
        "{call:?}"
    );
    let after = within(client.call(Unary {})).await;
    assert!(matches!(after, Err(T3Error::Disconnected)), "{after:?}");
}

#[tokio::test]
async fn frames_of_an_unknown_tag_are_ignored() {
    let endpoint = with_socket(|mut ws| async move {
        let Some((id, _)) = next_request(&mut ws).await else {
            return;
        };
        let answer = success(&id, json!("answer"));
        let batch = format!(r#"[{{"_tag":"Pong"}},{{"_tag":"SomethingNew","x":1}},{answer}]"#);
        send_text(&mut ws, &batch).await;
        hold(&mut ws).await;
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let call = within(client.call(Unary {})).await;
    assert_eq!(call.ok(), Some(json!("answer")));
}

#[tokio::test]
async fn a_ping_on_an_idle_socket_gets_its_pong() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let _ = ws
                .send(Message::Ping(b"are you there".to_vec().into()))
                .await;
            let pong = tokio::time::timeout(LIMIT, async {
                use futures_util::StreamExt;
                while let Some(Ok(message)) = ws.next().await {
                    if let Message::Pong(_) = message {
                        return true;
                    }
                }
                false
            })
            .await
            .unwrap_or(false);
            let _ = report.send(pong);
            hold(&mut ws).await;
        }
    })
    .await;
    let _client = connect(&endpoint, LIMIT).await;
    assert_eq!(within(reports.recv()).await, Some(true), "no pong");
}

#[tokio::test]
async fn a_chunk_is_acked_only_when_the_consumer_takes_it() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let Some((id, _)) = next_request(&mut ws).await else {
                return;
            };
            send(&mut ws, chunk(&id, json!([1]))).await;
            let _ = report.send(("first acked", expect(&mut ws, LIMIT, is("Ack", &id)).await));
            send(&mut ws, chunk(&id, json!([2]))).await;
            let _ = report.send((
                "second acked early",
                expect(&mut ws, QUIET, is("Ack", &id)).await,
            ));
            let _ = report.send(("second acked", expect(&mut ws, LIMIT, is("Ack", &id)).await));
            hold(&mut ws).await;
        }
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let mut stream = client.subscribe(Watch {}).await.expect("subscribe");
    assert_eq!(within(reports.recv()).await, Some(("first acked", true)));
    assert_eq!(
        within(reports.recv()).await,
        Some(("second acked early", false))
    );
    assert!(matches!(within(stream.next()).await, Some(Ok(_))));
    assert!(matches!(within(stream.next()).await, Some(Ok(_))));
    assert_eq!(within(reports.recv()).await, Some(("second acked", true)));
}

#[tokio::test]
async fn a_dropped_subscription_interrupts_its_stream_and_acks_nothing_more() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let Some((id, _)) = next_request(&mut ws).await else {
                return;
            };
            send(&mut ws, chunk(&id, json!([1]))).await;
            let _ = report.send((
                "interrupted",
                expect(&mut ws, LIMIT, is("Interrupt", &id)).await,
            ));
            send(&mut ws, chunk(&id, json!([2]))).await;
            let _ = report.send(("acked after", expect(&mut ws, QUIET, is("Ack", &id)).await));
            hold(&mut ws).await;
        }
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let stream = client.subscribe(Watch {}).await.expect("subscribe");
    drop(stream);
    assert_eq!(within(reports.recv()).await, Some(("interrupted", true)));
    assert_eq!(within(reports.recv()).await, Some(("acked after", false)));
}

/// Starts a fake on a thread and runtime of its own, so it keeps sending while the test's runtime
/// is blocked and the client's socket task cannot read.
fn fake_on_own_thread<S, F>(socket: S) -> Endpoint
where
    S: Fn(Socket) -> F + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let (endpoint, started) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            let _ = endpoint.send(with_socket(socket).await);
            std::future::pending::<()>().await;
        });
    });
    started.recv().expect("the fake started")
}

/// The chunk after a dropped subscription's last one can reach the client's socket task before
/// the drop does. The stream must still be interrupted. Each round leaves both waiting for the
/// task, which picks between them at random, so twenty rounds hit the race with near certainty.
#[tokio::test]
async fn a_dropped_subscription_is_interrupted_when_its_next_chunk_comes_first() {
    const ROUNDS: usize = 20;
    let (sent, chunk_sent) = std::sync::mpsc::channel();
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = fake_on_own_thread(move |mut ws| {
        let (sent, report) = (sent.clone(), report.clone());
        async move {
            while let Some((id, _)) = next_request(&mut ws).await {
                send(&mut ws, chunk(&id, json!([1]))).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
                send(&mut ws, chunk(&id, json!([2]))).await;
                let _ = sent.send(());
                let interrupted = expect(&mut ws, QUIET, is("Interrupt", &id)).await;
                let _ = report.send(interrupted);
            }
        }
    });
    let client = connect(&endpoint, LIMIT).await;
    for round in 0..ROUNDS {
        let stream = client.subscribe(Watch {}).await.expect("subscribe");
        // Blocks this runtime, so the client's socket task holds chunk 2 unread.
        chunk_sent
            .recv_timeout(LIMIT)
            .expect("the fake sent chunk 2");
        // Lets the runtime see the socket readable before the drop queues its `Cancel`.
        tokio::task::yield_now().await;
        drop(stream);
        assert_eq!(
            within(reports.recv()).await,
            Some(true),
            "round {round}: no Interrupt"
        );
    }
}

#[tokio::test]
async fn a_subscribe_that_times_out_interrupts_its_stream() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let Some((id, _)) = next_request(&mut ws).await else {
                return;
            };
            let _ = report.send(expect(&mut ws, LIMIT, is("Interrupt", &id)).await);
            hold(&mut ws).await;
        }
    })
    .await;
    let client = connect(&endpoint, Duration::from_millis(300)).await;
    let result = within(client.subscribe(Watch {})).await;
    assert!(
        matches!(result, Err(T3Error::Timeout { tag: "test.watch" })),
        "{result:?}"
    );
    assert_eq!(within(reports.recv()).await, Some(true), "no Interrupt");
}

#[tokio::test]
async fn a_call_that_times_out_is_interrupted_and_the_connection_goes_on() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let Some((late, _)) = next_request(&mut ws).await else {
                return;
            };
            let _ = report.send(expect(&mut ws, LIMIT, is("Interrupt", &late)).await);
            send(&mut ws, success(&late, json!("too late"))).await;
            if let Some((id, _)) = next_request(&mut ws).await {
                send(&mut ws, success(&id, json!("in time"))).await;
            }
            hold(&mut ws).await;
        }
    })
    .await;
    let client = connect(&endpoint, Duration::from_millis(300)).await;
    let result = within(client.call(Unary {})).await;
    assert!(
        matches!(result, Err(T3Error::Timeout { tag: "test.unary" })),
        "{result:?}"
    );
    assert_eq!(within(reports.recv()).await, Some(true), "no Interrupt");
    let client = client.with_timeout(LIMIT);
    assert_eq!(
        within(client.call(Unary {})).await.ok(),
        Some(json!("in time"))
    );
}

#[tokio::test]
async fn a_subscription_outlives_its_client() {
    let endpoint = with_socket(|mut ws| async move {
        let Some((id, _)) = next_request(&mut ws).await else {
            return;
        };
        send(&mut ws, chunk(&id, json!([1]))).await;
        if expect(&mut ws, LIMIT, is("Ack", &id)).await {
            tokio::time::sleep(Duration::from_millis(200)).await;
            send(&mut ws, chunk(&id, json!([2]))).await;
        }
        hold(&mut ws).await;
    })
    .await;
    let mut stream = connect(&endpoint, LIMIT)
        .await
        .subscribe(Watch {})
        .await
        .expect("subscribe");
    assert_eq!(
        within(stream.next()).await.and_then(Result::ok),
        Some(json!(1))
    );
    assert_eq!(
        within(stream.next()).await.and_then(Result::ok),
        Some(json!(2))
    );
}

/// A subscription kept after its stream ended holds no connection open.
#[tokio::test]
async fn an_ended_subscription_releases_the_connection() {
    let (report, mut reports) = mpsc::unbounded_channel();
    let endpoint = with_socket(move |mut ws| {
        let report = report.clone();
        async move {
            let Some((id, _)) = next_request(&mut ws).await else {
                return;
            };
            send(&mut ws, chunk(&id, json!([1]))).await;
            send(&mut ws, success(&id, Value::Null)).await;
            hold(&mut ws).await;
            let _ = report.send("closed");
        }
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let mut stream = client.subscribe(Watch {}).await.expect("subscribe");
    drop(client);
    assert!(matches!(within(stream.next()).await, Some(Ok(_))));
    assert!(within(stream.next()).await.is_none());
    assert_eq!(within(reports.recv()).await, Some("closed"), "{stream:?}");
}

#[tokio::test]
async fn a_server_that_ignores_acks_breaks_the_connection_with_decode() {
    let endpoint = with_socket(|mut ws| async move {
        let Some((id, _)) = next_request(&mut ws).await else {
            return;
        };
        for n in 0..64 {
            send(&mut ws, chunk(&id, json!([n]))).await;
        }
        hold(&mut ws).await;
    })
    .await;
    let client = connect(&endpoint, LIMIT).await;
    let mut stream = client.subscribe(Watch {}).await.expect("subscribe");
    tokio::time::sleep(QUIET).await;
    let end = within(async {
        loop {
            match stream.next().await {
                Some(Ok(_)) => continue,
                other => return other,
            }
        }
    })
    .await;
    assert!(
        matches!(
            end,
            Some(Err(T3Error::Decode {
                tag: "test.watch",
                ..
            }))
        ),
        "{end:?}"
    );
}
