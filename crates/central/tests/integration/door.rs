//! The step before a seat: connections that ask for nothing, or ask slowly, or take slowly, beside
//! the owner's.

use crate::support;

use central::{Limits, Timing};
use std::time::{Duration, Instant};
use support::client::open;
use support::http::*;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};

/// Longer than any test runs: a bound that is not the one a test is about.
const NEVER: Duration = Duration::from_secs(3_600);

async fn silent(world: &World, count: usize) -> Vec<TcpStream> {
    let mut silent = vec![];
    for _ in 0..count {
        silent.push(TcpStream::connect(world.addr()).await.expect("connected"));
    }
    silent
}

/// Waits until the service ends a connection, by an end or a reset. Gives back what came first.
async fn ended(stream: &mut TcpStream) -> Vec<u8> {
    let mut left = vec![];
    soon(stream.read_to_end(&mut left)).await.ok();
    left
}

/// Whether the service still holds the connection, and said nothing on it.
fn is_held(stream: &TcpStream) -> bool {
    let read = stream.try_read(&mut [0]);
    read.is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
}

/// As many as could once be in their handshake at once.
#[tokio::test]
async fn sixty_four_connections_that_say_nothing_do_not_keep_the_owner_out() {
    let world = World::with(seed(), Limits::default(), Timing::default()).await;
    let _silent = silent(&world, 64).await;
    let owner = open(world.addr(), "owner").await;
    assert!(owner.is_ok(), "kept out: {:?}", owner.err());
}

/// The 257th takes the place of the one that has been there longest, and of no other.
#[tokio::test]
async fn when_all_256_places_are_taken_the_longest_there_goes() {
    let world = World::with(seed(), Limits::default(), Timing::default()).await;
    // It has a seat, and no place to lose.
    let mut seated = world.client("seated").await;
    let mut all = silent(&world, 256).await;
    // The service took all of them in once it answers one that came later, and that one gave its
    // place back.
    assert!(all.iter().all(is_held));
    for gone in 0..3 {
        let owner = open(world.addr(), "owner").await;
        assert!(owner.is_ok(), "kept out: {:?}", owner.err());
        assert_eq!(ended(&mut all[gone]).await, b"");
        assert!(all[gone + 1..].iter().all(is_held), "another went");
        // The owner's place is free again: this one takes it, and no one goes.
        all.extend(silent(&world, 1).await);
    }
    seated.state().await;
}

/// A file on its way is no better a claim than silence: the oldest goes, whatever it does.
#[tokio::test]
async fn a_download_goes_too_when_it_has_been_there_longest() {
    let two = Limits {
        handshakes: 2,
        ..Limits::default()
    };
    let world = World::with_web(two, Timing::default()).await;
    let mut deaf = asks_for_the_big_file(&world).await;
    assert_eq!(head(&mut deaf).await.status, 200);
    let quiet = silent(&world, 1).await.remove(0);
    let page = get(world.addr(), "/").await;
    assert_eq!(page.status, 200);
    // macOS loses a reset that comes while the reader's window is full, and this one's is. The next byte
    // to a peer that is gone brings another. Elsewhere it would take the error that the read is to see.
    // So there this says that the service let go, by a reset or by an end. That it is a reset, Linux says.
    #[cfg(target_os = "macos")]
    deaf.write_all(b"a").await.ok();
    let mut left = vec![];
    let end = soon(deaf.read_to_end(&mut left)).await;
    assert!(end.is_err(), "it got {} bytes and an end", left.len());
    assert!(is_held(&quiet));
}

#[tokio::test]
async fn a_connection_that_asks_for_nothing_is_closed_in_time() {
    let timing = Timing {
        asks_within: Duration::from_millis(700),
        request_within: NEVER,
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    let mut talks = TcpStream::connect(world.addr()).await.expect("connected");
    talks.write_all(b"G").await.expect("sent");
    let began = Instant::now();
    let mut quiet = silent(&world, 1).await.remove(0);
    assert_eq!(ended(&mut quiet).await, b"");
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(700), "{took:?}");
    // One that began to ask has the time of a request.
    assert!(is_held(&talks));
}

#[tokio::test]
async fn a_request_that_arrives_slowly_is_closed_in_time() {
    let timing = Timing {
        asks_within: NEVER,
        request_within: Duration::from_millis(700),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    let quiet = silent(&world, 1).await.remove(0);
    let (mut from, mut to) = TcpStream::connect(world.addr())
        .await
        .expect("connected")
        .into_split();
    let began = Instant::now();
    // Bytes that go on coming do not keep it.
    let talks = tokio::spawn(async move {
        to.write_all(b"GET /service HTTP/1.1\r\nA: ").await.ok();
        while to.write_all(b"a").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let mut left = vec![];
    soon(from.read_to_end(&mut left)).await.ok();
    assert_eq!(left, b"");
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(700), "{took:?}");
    soon(talks).await.expect("ended");
    assert!(is_held(&quiet));
}

#[tokio::test]
async fn a_head_of_16_kib_is_heard_and_a_byte_more_is_refused() {
    let world = World::with_web(Limits::default(), Timing::default()).await;
    let addr = world.addr();
    let of = |size: usize| {
        let bare = request(addr, "GET", "/", "A: \r\n").len();
        let head = request(
            addr,
            "GET",
            "/",
            &format!("A: {}\r\n", "a".repeat(size - bare)),
        );
        assert_eq!(head.len(), size);
        head
    };
    assert_eq!(say(addr, of(16 << 10).as_bytes()).await.status, 200);
    let refused = say(addr, of((16 << 10) + 1).as_bytes()).await;
    assert_eq!(refused.status, 431);
    let headers = |count: usize| "A: b\r\n".repeat(count - 1);
    for (count, status) in [(100, 200), (101, 431)] {
        let asked = request(addr, "GET", "/", &headers(count));
        let answer = say(addr, asked.as_bytes()).await;
        assert_eq!(answer.status, status, "{count} headers");
    }
    // The rest of a longer one is on its way when the answer is made, and does not cost it.
    assert_eq!(say(addr, of(30 << 10).as_bytes()).await.status, 431);
}

/// A small socket, so that a file waits in the service and not in the client's kernel.
async fn asks_for_the_big_file(world: &World) -> TcpStream {
    let socket = TcpSocket::new_v4().expect("a socket");
    socket.set_recv_buffer_size(16 << 10).expect("set");
    let mut stream = socket.connect(world.addr()).await.expect("connected");
    let asked = request(world.addr(), "GET", "/big.bin", "");
    stream.write_all(asked.as_bytes()).await.expect("sent");
    stream
}

#[tokio::test]
async fn a_client_that_takes_no_byte_of_a_file_is_closed_and_one_that_reads_slowly_is_not() {
    let takes_within = Duration::from_secs(4);
    let timing = Timing {
        takes_within,
        ..Timing::default()
    };
    let deaf = async {
        let world = World::with_web(Limits::default(), timing.clone()).await;
        let began = Instant::now();
        let mut deaf = asks_for_the_big_file(&world).await;
        assert_eq!(head(&mut deaf).await.status, 200);
        // Its socket has a peer until the service lets go of it, and it reads nothing meanwhile.
        soon(async {
            while deaf.peer_addr().is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        let took = began.elapsed();
        assert!(took >= takes_within, "{took:?}");
        // A reset: the kernel holds nothing more for it.
        let mut left = vec![];
        let end = soon(deaf.read_to_end(&mut left)).await;
        assert!(end.is_err(), "it got {} bytes and an end", left.len());
    };
    let slow = async {
        let world = World::with_web(Limits::default(), timing.clone()).await;
        let mut slow = asks_for_the_big_file(&world).await;
        assert_eq!(head(&mut slow).await.status, 200);
        let (began, mut body) = (Instant::now(), Vec::<u8>::new());
        let mut piece = vec![0; 64 << 10];
        loop {
            let read = soon(slow.read(&mut piece)).await.expect("it was cut");
            if read == 0 {
                break;
            }
            body.extend(&piece[..read]);
            // Twice as long over the whole as it may pause.
            let due = takes_within.mul_f64(2.0 * body.len() as f64 / f64::from(4 << 20));
            tokio::time::sleep(due.saturating_sub(began.elapsed())).await;
        }
        assert!(body == big(), "{} bytes", body.len());
        let took = began.elapsed();
        assert!(took >= takes_within.mul_f64(1.9), "{took:?}");
    };
    tokio::join!(deaf, slow);
}

/// The answer to a request is the end of its connection, and its place is free for the next.
#[tokio::test]
async fn an_answered_request_gives_its_place_back() {
    let one = Limits {
        handshakes: 1,
        ..Limits::default()
    };
    let world = World::with_web(one, Timing::default()).await;
    let addr = world.addr();
    for target in ["/", "/none", "/big.bin", "/service"] {
        soon(async {
            loop {
                let mut stream = TcpStream::connect(addr).await.expect("connected");
                let asked = request(addr, "GET", target, "Connection: keep-alive\r\n");
                stream.write_all(asked.as_bytes()).await.ok();
                if ended(&mut stream).await.starts_with(b"HTTP/1.1 ") {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
    }
}

fn one_place() -> Limits {
    Limits {
        handshakes: 1,
        ..Limits::default()
    }
}

#[tokio::test]
async fn a_request_that_is_there_is_answered_by_one_that_must_go() {
    let world = World::with_web(one_place(), Timing::default()).await;
    let addr = world.addr();
    let mut first = TcpStream::connect(addr).await.expect("connected");
    let asked = request(addr, "GET", "/", "");
    first.write_all(asked.as_bytes()).await.expect("sent");
    // Takes the only place, so the first is told to go with its whole request already there.
    let _next = TcpStream::connect(addr).await.expect("connected");
    let mut answer = vec![];
    soon(first.read_to_end(&mut answer)).await.ok();
    assert!(
        answer.starts_with(b"HTTP/1.1 200"),
        "{} bytes",
        answer.len()
    );
}

#[tokio::test]
async fn an_answered_one_that_never_ends_its_side_makes_way_too() {
    let never = Duration::from_secs(3_600);
    let timing = Timing {
        close_within: never,
        close_hurried: never,
        ..Timing::default()
    };
    let world = World::with_web(one_place(), timing).await;
    let addr = world.addr();
    let mut first = TcpStream::connect(addr).await.expect("connected");
    let asked = request(addr, "GET", "/", "");
    first.write_all(asked.as_bytes()).await.expect("sent");
    // Reads the answer and stays, its own side open.
    let got = head(&mut first).await;
    assert_eq!(got.status, 200);
    let next = tokio::time::timeout(Duration::from_secs(20), get(addr, "/")).await;
    assert_eq!(next.expect("the place was not given up").status, 200);
}
