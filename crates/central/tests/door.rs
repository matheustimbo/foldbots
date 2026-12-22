//! The step before a seat: connections that ask for nothing, or ask slowly, or take slowly, beside
//! the owner's.

mod support;

use central::{Limits, Timing};
use std::time::{Duration, Instant};
use support::client::{open, protocols};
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
    let owner = open(world.addr(), Some(&protocols("owner")), None).await;
    assert!(owner.is_ok(), "kept out: {:?}", owner.err());
}

/// A place is a connection's until it was upgraded or answered.
#[tokio::test]
async fn there_are_256_places_before_a_seat() {
    let world = World::with(seed(), Limits::default(), Timing::default()).await;
    let all = silent(&world, 256).await;
    let mut one_more = silent(&world, 1).await.remove(0);
    assert_eq!(ended(&mut one_more).await, b"");
    assert!(all.iter().all(is_held));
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
    // One place: it comes back only when the deaf client lost it.
    let one = Limits {
        handshakes: 1,
        ..Limits::default()
    };
    let deaf = async {
        let world = World::with_web(one, timing.clone()).await;
        let began = Instant::now();
        let mut deaf = asks_for_the_big_file(&world).await;
        assert_eq!(head(&mut deaf).await.status, 200);
        soon(async {
            while open(world.addr(), Some(&protocols("owner")), None)
                .await
                .is_err()
            {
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
