//! Judging a model call's body is work on the CPU. It must not hold the threads that serve every
//! bot's connections, and one bot's bodies must not hold another's turn.

mod support;

use std::time::{Duration, Instant};

use support::*;

/// A compact model-call body of about `len` bytes that costs the judge the most per byte: text
/// blocks, each three values. It ends in a field the rule refuses, so the judge reads all of it
/// and nothing goes upstream.
fn heavy(len: usize) -> Vec<u8> {
    let head = br#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":["#;
    let block = br#"{"type":"text","text":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"}"#;
    let tail = br#"]}],"refused_at_the_end":1}"#;
    let mut body = head.to_vec();
    let blocks = (len - head.len() - tail.len()) / (block.len() + 1);
    for i in 0..blocks {
        if i > 0 {
            body.push(b',');
        }
        body.extend_from_slice(block);
    }
    body.extend_from_slice(tail);
    body
}

fn small() -> Vec<u8> {
    br#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":"hi"}]}"#.to_vec()
}

/// While an exit judges a large body, a task on the same single-threaded runtime still runs:
/// the judge works on the blocking pool, not on the thread that serves connections.
#[tokio::test]
async fn judging_holds_no_thread_that_serves_connections() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let ticking = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ticker = tokio::spawn({
        let ticking = ticking.clone();
        async move {
            let mut longest = Duration::ZERO;
            let mut last = Instant::now();
            while ticking.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(1)).await;
                longest = longest.max(last.elapsed());
                last = Instant::now();
            }
            longest
        }
    });
    let start = Instant::now();
    let answer = within_for(
        "a large body judged",
        Duration::from_secs(60),
        send(exit.socket(), post("/v1/messages", heavy(8 << 20))),
    )
    .await;
    let call = start.elapsed();
    ticking.store(false, std::sync::atomic::Ordering::Relaxed);
    let longest = ticker.await.expect("ticker");
    assert_eq!(answer.status(), http::StatusCode::FORBIDDEN);
    eprintln!("call {call:?}, longest stall of the runtime's thread {longest:?}");
    assert!(
        longest < call / 4,
        "the runtime's only thread stalled {longest:?} of a {call:?} call"
    );
    assert!(upstream.seen().is_empty());
}

/// Two bots send large bodies without pause while a third sends small calls, on a runtime with
/// two worker threads. Prints the third bot's latency.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a measurement, not a check: cargo test --release -p node --test judging victim_latency -- --ignored --nocapture"]
async fn victim_latency() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let victim = lab.exit("victim", &upstream.origin, &tools);

    let measure = |exit: &node::Exit| {
        let socket = exit.socket().to_owned();
        async move {
            let mut runs = Vec::new();
            for _ in 0..200 {
                let start = Instant::now();
                let (status, _) = text(send(&socket, post("/v1/messages", small())).await).await;
                runs.push(start.elapsed());
                assert_eq!(status, http::StatusCode::OK);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            runs.sort();
            runs
        }
    };
    let quiet = measure(&victim).await;

    let body = bytes::Bytes::from(heavy(node::MAX_MODEL_BODY - 1024));
    let hostile: Vec<node::Exit> = ["hostile-a", "hostile-b"]
        .iter()
        .map(|bot| lab.exit(bot, &upstream.origin, &tools))
        .collect();
    let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut loops = Vec::new();
    let judged = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for exit in &hostile {
        // Two connections per hostile bot, so each always has a body waiting.
        for _ in 0..2 {
            let (socket, body, running, judged) = (
                exit.socket().to_owned(),
                body.clone(),
                running.clone(),
                judged.clone(),
            );
            loops.push(tokio::spawn(async move {
                while running.load(std::sync::atomic::Ordering::Relaxed) {
                    let (status, _) =
                        text(send(&socket, post("/v1/messages", body.clone())).await).await;
                    assert_eq!(status, http::StatusCode::FORBIDDEN);
                    judged.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }));
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let loaded = measure(&victim).await;
    running.store(false, std::sync::atomic::Ordering::Relaxed);
    for running in loops {
        running.await.expect("hostile loop");
    }
    let at = |runs: &[Duration], q: f64| runs[((runs.len() - 1) as f64 * q) as usize];
    for (what, runs) in [("quiet", &quiet), ("two hostile bots", &loaded)] {
        eprintln!(
            "victim, {what}: median {:?}, p90 {:?}, p99 {:?}, max {:?}, {} calls",
            at(runs, 0.5),
            at(runs, 0.9),
            at(runs, 0.99),
            runs[runs.len() - 1],
            runs.len()
        );
    }
    eprintln!(
        "hostile bodies judged meanwhile: {}",
        judged.load(std::sync::atomic::Ordering::Relaxed)
    );
}

/// Another bot's large call, judged while `hostile` keeps sixteen large bodies in flight on
/// separate connections, each closed `hang_up` after it is written, or never. Returns how long a
/// judgment takes alone and how long the other bot's call took.
async fn beside_a_flood(hang_up: Option<Duration>) -> (Duration, Duration) {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let body = heavy(8 << 20);
    let limits = node::Limits {
        body_budget: 20 * body.len(),
        ..node::Limits::default()
    };
    let hostile = lab.exit_with("hostile", &upstream.origin, &tools, limits);
    let victim = lab.exit("victim", &upstream.origin, &tools);

    let call = |exit: &node::Exit| {
        let (socket, body) = (exit.socket().to_owned(), body.clone());
        async move {
            let start = Instant::now();
            let answer = within_for(
                "a large call",
                Duration::from_secs(60),
                send(&socket, post("/v1/messages", body)),
            )
            .await;
            assert_eq!(answer.status(), http::StatusCode::FORBIDDEN);
            start.elapsed()
        }
    };
    let one = call(&victim).await;

    let mut wire = format!(
        "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    wire.extend_from_slice(&body);
    let wire = std::sync::Arc::new(wire);
    let mut flood = Vec::new();
    for i in 0..16u32 {
        let (socket, wire) = (hostile.socket().to_owned(), wire.clone());
        flood.push(tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::UnixStream::connect(&socket)
                .await
                .expect("connect");
            stream.write_all(&wire).await.expect("write");
            match hang_up {
                // One after another, so each is dropped while its judgment may run.
                Some(step) => tokio::time::sleep(step * (i + 1)).await,
                None => {
                    let mut answer = [0u8; 64];
                    let _ = stream.read(&mut answer).await;
                }
            }
        }));
    }
    tokio::time::sleep(one).await;
    let waited = call(&victim).await;
    for flood in flood {
        flood.abort();
    }
    eprintln!("hang up {hang_up:?}: one judgment {one:?}, the other bot's call {waited:?}");
    (one, waited)
}

/// A bot with many large calls in flight holds one place in the process's judging queue, so
/// another bot's large call waits for at most one of its judgments.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bot_with_many_calls_holds_one_place_in_the_judging_queue() {
    let (one, waited) = beside_a_flood(None).await;
    assert!(waited < one * 2, "waited {waited:?}, one judgment {one:?}");
}

/// The same when the bot hangs up on each call while it is judged: the judgment keeps the
/// bot's place until it ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bot_that_hangs_up_mid_judgment_holds_one_place_in_the_judging_queue() {
    let (one, waited) = beside_a_flood(Some(Duration::from_millis(15))).await;
    assert!(waited < one * 2, "waited {waited:?}, one judgment {one:?}");
}
