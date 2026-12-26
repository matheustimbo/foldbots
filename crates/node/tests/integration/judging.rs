//! Judging a model call's body is work on the CPU. It must not hold the threads that serve every
//! bot's connections. That one bot's bodies do not hold another's turn is counted, not timed, by
//! the unit tests in `src/exit/tests.rs`.

use crate::support;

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

/// The CPU time this process has taken, on every thread. While the machine gives the process no
/// time, it stands still.
fn worked() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::try_from(time).expect("a time since the process began")
}

/// While an exit judges a large body, a task on the same single-threaded runtime still runs:
/// the judge works on the blocking pool, not on the thread that serves connections. How long the
/// task was kept from running is counted in the work the process did meanwhile, so a judge that
/// holds the thread shows, on it or on another it waits for, and a busy machine shows far less.
/// What it does not see: a thread held by something that takes no CPU time, such as a sleep.
#[tokio::test]
async fn judging_holds_no_thread_that_serves_connections() {
    if !crate::isolated::in_child(&[]) {
        return;
    }
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let ticking = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ticker = tokio::spawn({
        let ticking = ticking.clone();
        async move {
            let mut longest = Duration::ZERO;
            let mut last = worked();
            while ticking.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(1)).await;
                longest = longest.max(worked() - last);
                last = worked();
            }
            longest
        }
    });
    let start = worked();
    let answer = send_large(exit.socket(), post("/v1/messages", heavy(8 << 20))).await;
    let call = worked() - start;
    ticking.store(false, std::sync::atomic::Ordering::Relaxed);
    let longest = ticker.await.expect("ticker");
    assert_eq!(answer.status(), http::StatusCode::FORBIDDEN);
    eprintln!("call {call:?}, longest stall of the runtime's thread {longest:?}, in CPU time");
    assert!(
        longest < call / 4,
        "the runtime's only thread stalled {longest:?} of a {call:?} call"
    );
    assert!(upstream.seen().is_empty());
}

/// Two bots send large bodies without pause while a third sends small calls, on a runtime with
/// two worker threads. Prints the third bot's latency.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a measurement, not a check: cargo test --release -p node --test integration judging::victim_latency -- --ignored --nocapture"]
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
