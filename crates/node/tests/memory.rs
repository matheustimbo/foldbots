//! A body is held once, not copied again on its way upstream. Its own test binary, because it
//! reads the process's peak memory. Linux only: it reads and resets the peak through `/proc`.

#![cfg(target_os = "linux")]

mod support;

use node::MAX_MODEL_BODY;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};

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

#[tokio::test]
async fn a_model_body_at_the_cap_is_held_once() {
    // An upstream that reads the call into a small buffer, drops it, and answers.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut buffer = vec![0u8; 64 * 1024];
        let mut got = 0usize;
        let mut head_end = None;
        let mut head = Vec::new();
        while head_end.is_none_or(|end| got < end + MAX_MODEL_BODY) {
            let n = stream.read(&mut buffer).await.expect("read");
            assert!(n > 0, "the call ended early");
            if head_end.is_none() {
                head.extend_from_slice(&buffer[..n]);
                head_end = head
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|at| at + 4);
            }
            got += n;
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
            .await
            .expect("answer");
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    reset_peak();
    let before = peak();
    // The bot writes its body from one small buffer, so the bot side holds next to nothing.
    let mut bot = UnixStream::connect(exit.socket()).await.expect("connect");
    let head = format!(
        "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {MAX_MODEL_BODY}\r\n\r\n"
    );
    bot.write_all(head.as_bytes()).await.expect("write head");
    let chunk = vec![b'x'; 64 * 1024];
    for _ in 0..MAX_MODEL_BODY / chunk.len() {
        bot.write_all(&chunk).await.expect("write body");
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

    let grew = peak().saturating_sub(before);
    let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    // Once is 32 MiB plus buffers. Twice would be 64 MiB.
    assert!(
        grew < MAX_MODEL_BODY + MAX_MODEL_BODY / 2,
        "the peak grew by {:.1} MiB for a {:.0} MiB body",
        mib(grew),
        mib(MAX_MODEL_BODY)
    );
    eprintln!(
        "peak grew by {:.1} MiB for a {:.0} MiB body",
        mib(grew),
        mib(MAX_MODEL_BODY)
    );
}
