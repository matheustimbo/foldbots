//! A body is held once, not copied again on its way upstream when it is compact JSON, and takes
//! memory only for the bytes that arrive. Its own test binary, because it reads the process's peak memory. Linux only: it
//! reads and resets the peak through `/proc`.

#![cfg(target_os = "linux")]

mod support;

use node::MAX_MODEL_BODY;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};

/// Held by each test while it reads the peak, which belongs to the whole process.
static PEAK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The process's peak resident memory since it was last reset, in bytes.
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let kib: usize = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|n| n.trim().parse().ok())
        .expect("VmHWM in /proc/self/status");
    kib * 1024
}

/// Sets the peak to what the process holds now. Needs Linux 4.0 or later.
fn reset_peak() {
    std::fs::write("/proc/self/clear_refs", "5").expect(
        "reset the peak through /proc/self/clear_refs (Linux 4.0 or later; run on such a kernel)",
    );
}

/// The length of a request's head and its `content-length` body, once `bytes` holds the head.
fn head_and_body_len(bytes: &[u8]) -> Option<usize> {
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .and_then(|n| n.trim().parse().ok())
        .expect("the exit sends a content-length upstream");
    Some(end + length)
}

/// An upstream on loopback that reads each call into a small buffer, drops it, and answers.
fn draining_upstream(listener: TcpListener) -> Background {
    background(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 64 * 1024];
            let mut got = 0usize;
            let mut end = None;
            let mut head = Vec::new();
            while end.is_none_or(|end| got < end) {
                let n = stream.read(&mut buffer).await.expect("read");
                assert!(n > 0, "the call ended early");
                if end.is_none() {
                    head.extend_from_slice(&buffer[..n]);
                    end = head_and_body_len(&head);
                }
                got += n;
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
                .await
                .expect("answer");
        }
    })
}

/// Sends a model call whose body is `len` bytes of compact JSON, one long model name, from one
/// small buffer so the bot side holds next to nothing, and returns how much the process's peak
/// memory grew. `len` is at least 13.
async fn peak_growth(socket: &std::path::Path, len: usize, chunked: bool) -> usize {
    reset_peak();
    let before = peak();
    let mut bot = UnixStream::connect(socket).await.expect("connect");
    let framing = if chunked {
        "transfer-encoding: chunked".to_owned()
    } else {
        format!("content-length: {len}")
    };
    let head = format!("POST /v1/messages HTTP/1.1\r\nhost: x\r\n{framing}\r\n\r\n");
    bot.write_all(head.as_bytes()).await.expect("write head");
    let (open, close) = (br#"{"model":""#, br#""}"#);
    let filler = len - open.len() - close.len();
    let chunk = vec![b'x'; filler.clamp(1, 64 * 1024)];
    let mut pieces: Vec<&[u8]> = vec![open];
    pieces.extend(std::iter::repeat_n(&chunk[..], filler / chunk.len()));
    pieces.push(&chunk[..filler % chunk.len()]);
    pieces.push(close);
    for piece in pieces.into_iter().filter(|piece| !piece.is_empty()) {
        if chunked {
            let size = format!("{:x}\r\n", piece.len());
            bot.write_all(size.as_bytes())
                .await
                .expect("write chunk size");
        }
        bot.write_all(piece).await.expect("write body");
        if chunked {
            bot.write_all(b"\r\n").await.expect("write chunk end");
        }
    }
    if chunked {
        bot.write_all(b"0\r\n\r\n").await.expect("write last chunk");
    }
    let mut answer = Vec::new();
    within("the answer", async {
        let mut buffer = [0u8; 1024];
        while complete_answers(&answer) < 1 {
            match bot.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => answer.extend_from_slice(&buffer[..n]),
            }
        }
    })
    .await;
    assert_eq!(status_of(&String::from_utf8_lossy(&answer)), 200);
    peak().saturating_sub(before)
}

#[tokio::test]
async fn a_model_body_takes_memory_once_and_only_for_what_arrives() {
    let _peak = PEAK.lock().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let _upstream = draining_upstream(listener);
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    // One after the other: the peak belongs to the whole process.
    for (what, chunked) in [("declared", false), ("chunked", true)] {
        let grew = peak_growth(exit.socket(), MAX_MODEL_BODY, chunked).await;
        eprintln!(
            "{what}: peak grew by {:.1} MiB for a {:.0} MiB body",
            mib(grew),
            mib(MAX_MODEL_BODY)
        );
        // Once is 32 MiB plus buffers. Twice would be 64 MiB.
        assert!(
            grew < MAX_MODEL_BODY + MAX_MODEL_BODY / 2,
            "{what}: the peak grew by {:.1} MiB for a {:.0} MiB body",
            mib(grew),
            mib(MAX_MODEL_BODY)
        );
    }

    // A small chunked body reserves its route's whole cap from the budget, but takes memory
    // only for what arrives.
    let grew = peak_growth(exit.socket(), 13, true).await;
    eprintln!("a 13-byte chunked body: peak grew by {:.1} MiB", mib(grew));
    assert!(
        grew < MAX_MODEL_BODY / 8,
        "the peak grew by {:.1} MiB for a 13-byte body",
        mib(grew)
    );
}

/// Bodies with as many values as the rule allows, so the judge's tree is as large as it gets for
/// its bytes: numbers in a list, and keys of an object in a tool's schema.
fn dense(kind: &str) -> Vec<u8> {
    let values = node::MAX_JSON_VALUES - 16;
    match kind {
        "list" => format!(r#"{{"stop_sequences":[{}]}}"#, vec!["0"; values].join(",")),
        _ => {
            let keys: Vec<String> = (0..values).map(|i| format!(r#""k{i}":0"#)).collect();
            format!(
                r#"{{"tools":[{{"name":"t","input_schema":{{{}}}}}]}}"#,
                keys.join(",")
            )
        }
    }
    .into_bytes()
}

/// How much the process's peak memory grows while `bodies` are sent at once, each on its own
/// connection, written whole and then, with `hang_up`, abandoned one after another.
async fn peak_during(socket: &std::path::Path, bodies: Vec<Vec<u8>>, hang_up: bool) -> usize {
    reset_peak();
    let before = peak();
    let mut calls = Vec::new();
    for (i, body) in bodies.into_iter().enumerate() {
        let socket = socket.to_owned();
        calls.push(tokio::spawn(async move {
            let mut bot = UnixStream::connect(&socket).await.expect("connect");
            let head = format!(
                "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n",
                body.len()
            );
            bot.write_all(head.as_bytes()).await.expect("head");
            bot.write_all(&body).await.expect("body");
            drop(body);
            if hang_up {
                tokio::time::sleep(std::time::Duration::from_millis(i as u64 + 1)).await;
            } else {
                let mut answer = [0u8; 256];
                let _ = bot.read(&mut answer).await;
            }
        }));
    }
    for call in calls {
        call.await.expect("call");
    }
    // Whatever is still judged after the last hang-up.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    peak().saturating_sub(before)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_judgment_holds_at_most_its_cost_and_one_exit_judges_one_body_at_a_time() {
    let _peak = PEAK.lock().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let _upstream = draining_upstream(listener);
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);
    let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);

    // One judgment of each dense body: its growth is the body, its tree, and buffers.
    let mut tree = 0;
    for kind in ["list", "object"] {
        let body = dense(kind);
        let len = body.len();
        let grew = peak_during(exit.socket(), vec![body], false).await;
        let per_value = grew.saturating_sub(len) / node::MAX_JSON_VALUES;
        eprintln!(
            "{kind}: {:.1} MiB body, peak grew {:.1} MiB, {per_value} bytes per value beyond the body",
            mib(len),
            mib(grew)
        );
        assert!(per_value <= 160, "{kind}: {per_value} bytes per value");
        tree = tree.max(grew.saturating_sub(len));
    }

    // Then sixteen at once on one exit, abandoned one after another while judged. The calls
    // before left room for one body and one tree; judged one at a time, the sixteen need less
    // than one more tree. Judged side by side, as many as the budget allows, they need more.
    let bodies: Vec<Vec<u8>> = (0..16).map(|_| dense("list")).collect();
    let held: usize = bodies.iter().map(Vec::len).sum();
    let grew = peak_during(exit.socket(), bodies, true).await;
    eprintln!(
        "sixteen abandoned: {:.1} MiB of bodies, peak grew {:.1} MiB, one tree {:.1} MiB",
        mib(held),
        mib(grew),
        mib(tree)
    );
    assert!(
        grew < tree,
        "the peak grew {:.1} MiB for {:.1} MiB of bodies and trees of {:.1} MiB",
        mib(grew),
        mib(held),
        mib(tree)
    );

    // The most one judgment holds: text blocks at the cap, written anew for one space.
    let block = format!(r#"{{"type":"text","text":"{}"}}"#, "a".repeat(400));
    let head = r#"{ "model":"m","max_tokens":1,"messages":[{"role":"user","content":["#;
    let count = (MAX_MODEL_BODY - head.len() - 8) / (block.len() + 1);
    let mut body = head.as_bytes().to_vec();
    body.extend_from_slice(vec![block.as_str(); count].join(",").as_bytes());
    body.extend_from_slice(b"]}]}");
    let len = body.len();
    let grew = peak_during(exit.socket(), vec![body], false).await;
    eprintln!(
        "text blocks written anew: {:.1} MiB body, peak grew {:.1} MiB",
        mib(len),
        mib(grew)
    );
    assert!(grew < 4 * MAX_MODEL_BODY, "{:.1} MiB", mib(grew));
}
