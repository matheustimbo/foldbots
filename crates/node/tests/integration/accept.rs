//! After accepting fails, the exit pauses instead of retrying at once. The child fills its
//! table of file descriptors.

use crate::support;

use std::io::Write;
use std::os::unix::net::UnixStream as StdUnixStream;

use node::ACCEPT_ERROR_PAUSE;
use rustix::io::Errno;
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use support::*;

/// Opens files until the process is out of descriptors, under a soft limit of 256 so the table
/// fills fast.
fn fill_descriptors() -> Vec<std::fs::File> {
    let limit = getrlimit(Resource::Nofile);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(256),
            maximum: limit.maximum,
        },
    )
    .expect("lower the soft limit on open files");
    let mut files = Vec::new();
    loop {
        match std::fs::File::open("/dev/null") {
            Ok(file) => files.push(file),
            Err(error) if error.raw_os_error() == Some(Errno::MFILE.raw_os_error()) => {
                return files;
            }
            Err(error) => panic!("open /dev/null: {error}"),
        }
    }
}

async fn yield_many(times: usize) {
    for _ in 0..times {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn after_accepting_fails_the_exit_pauses_instead_of_retrying_at_once() {
    if !crate::isolated::in_child(&[]) {
        return;
    }
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", "http://127.0.0.1:9", &tools);

    // A connection waits in the backlog with its request written. The exit has not run yet:
    // nothing here yields.
    let bot = StdUnixStream::connect(exit.socket()).expect("connect");
    (&bot)
        .write_all(b"POST /mcp HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}")
        .expect("write");
    bot.set_nonblocking(true).expect("nonblocking");
    let bot = tokio::net::UnixStream::from_std(bot).expect("register");

    // With no descriptor left, accepting fails with EMFILE.
    let files = fill_descriptors();
    yield_many(100).await;
    assert!(exit.decisions().is_empty());

    // Descriptors are free again. A loop that retried at once would serve the connection while
    // the clock stands still; this one waits out its pause first.
    drop(files);
    yield_many(1000).await;
    assert!(
        exit.decisions().is_empty(),
        "served without pausing after an accept error"
    );

    tokio::time::advance(ACCEPT_ERROR_PAUSE).await;
    let answer = within("the answer after the pause", async {
        let mut bot = bot;
        let mut got = Vec::new();
        let mut buffer = [0u8; 1024];
        while complete_answers(&got) < 1 {
            match tokio::io::AsyncReadExt::read(&mut bot, &mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => got.extend_from_slice(&buffer[..n]),
            }
        }
        String::from_utf8_lossy(&got).into_owned()
    })
    .await;
    assert_eq!(status_of(&answer), 200, "{answer}");
    assert_eq!(tools.calls().len(), 1);
}
