//! What the service serves over plain HTTP: the web app's files and nothing else, the headers of
//! every answer, and the page of its own that may connect.

use crate::support;

use central::{Limits, Timing};
use std::io::ErrorKind;
use support::client::{Client, protocols};
use support::device::*;
use support::http::*;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn web() -> World {
    World::with_web(Limits::default(), Timing::default()).await
}

#[tokio::test]
async fn the_page_and_the_files_of_the_build_are_served() {
    let world = web().await;
    let addr = world.addr();
    for target in ["/", "/pair", "/index.html", "/?a=b", "/pair?a"] {
        let page = get(addr, target).await;
        assert_eq!(page.status, 200, "{target}");
        let told = r#"<html><meta name="foldbots-service" content="/service" /></html>"#;
        assert_eq!(page.body, told.as_bytes(), "{target}");
        let kind = page.header("content-type");
        assert_eq!(kind, Some("text/html; charset=utf-8"));
        assert_eq!(page.header("cache-control"), Some("no-store"), "{target}");
    }
    let script = get(addr, "/assets/index-8lZb2NOX.js").await;
    assert_eq!((script.status, &script.body[..]), (200, &b"let a = 1;"[..]));
    let kind = script.header("content-type");
    assert_eq!(kind, Some("text/javascript; charset=utf-8"));
    let cached = script.header("cache-control");
    assert_eq!(cached, Some("public, max-age=31536000, immutable"));
    let big_one = get(addr, "/big.bin").await;
    assert_eq!(big_one.header("cache-control"), Some("no-cache"));
    assert_eq!(big_one.header("content-length"), Some("4194304"));
    assert!(big_one.body == big(), "the file changed on its way");
}

#[tokio::test]
async fn no_request_reaches_what_the_build_did_not_hold_at_the_start() {
    let world = web().await;
    let addr = world.addr();
    let folder = world.web.clone().expect("a folder");
    assert!(folder.join("../secret.txt").exists());
    std::fs::write(folder.join("late.txt"), "late").expect("written");
    for target in [
        "/secret.txt",
        "/../secret.txt",
        "/assets/../../secret.txt",
        "/assets/../index.html",
        "/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/..\\secret.txt",
        "//index.html",
        "/./index.html",
        "/index.html/",
        "/INDEX.HTML",
        "/index%2ehtml",
        "/assets",
        "/assets/",
        "/late.txt",
        "/session/",
        "/service/",
    ] {
        assert_eq!(get(addr, target).await.status, 404, "{target}");
    }
    // What it held then it still serves, whatever became of the folder.
    std::fs::remove_dir_all(&folder).expect("removed");
    assert_eq!(get(addr, "/index.html").await.status, 200);
}

#[tokio::test]
async fn only_get_is_served_but_where_a_device_gets_in() {
    let world = web().await;
    let addr = world.addr();
    for method in ["POST", "HEAD", "PUT", "DELETE", "OPTIONS", "BREW"] {
        for (target, allowed) in [
            ("/", "GET"),
            ("/pair", "GET, POST"),
            ("/service", "GET"),
            ("/index.html", "GET"),
            ("/session", "POST"),
        ] {
            let body = "Content-Length: 4\r\n";
            let asked = request(addr, method, target, body) + "abcd";
            let answer = say(addr, asked.as_bytes()).await;
            if method == "POST" && allowed.contains(method) {
                // It was read, and is no body of the contract.
                assert_eq!(answer.status, 400, "{target}");
                continue;
            }
            assert_eq!(answer.status, 405, "{method} {target}");
            assert_eq!(answer.header("allow"), Some(allowed));
        }
        let asked = request(addr, method, "/other", "");
        assert_eq!(say(addr, asked.as_bytes()).await.status, 404, "{method}");
    }
    assert_eq!(get(addr, "/session").await.status, 405);
}

#[tokio::test]
async fn without_a_build_only_the_socket_is_there() {
    let world = World::new().await;
    let addr = world.addr();
    for target in ["/", "/pair", "/index.html"] {
        assert_eq!(get(addr, target).await.status, 404, "{target}");
    }
    let plain = get(addr, "/service").await;
    assert_eq!(plain.status, 426);
    assert_eq!(plain.header("upgrade"), Some("websocket"));
    world.client("web").await;
}

#[tokio::test]
async fn the_socket_opens_at_its_route_and_where_it_always_did() {
    for world in [World::new().await, web().await] {
        let addr = world.addr();
        for (target, status) in [
            ("/service", 101),
            ("/", 101),
            ("/pair", if world.web.is_some() { 200 } else { 404 }),
            ("/other", 404),
        ] {
            let mut stream = TcpStream::connect(addr).await.expect("connected");
            let asked = request(addr, "GET", target, &upgrade("web"));
            stream.write_all(asked.as_bytes()).await.expect("sent");
            assert_eq!(head(&mut stream).await.status, status, "{target}");
        }
        let half = "Connection: Upgrade\r\nUpgrade: websocket\r\n";
        let asked = request(addr, "GET", "/service", half);
        assert_eq!(say(addr, asked.as_bytes()).await.status, 426);
    }
}

/// A client may send its first frames without waiting for the answer to its upgrade.
#[tokio::test]
async fn frames_that_come_with_the_upgrade_are_heard() {
    use client_contract::{CONTRACT_VERSION, Command, Hello};
    let world = World::new().await;
    let addr = world.addr();
    let hello = support::client::envelope(Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    }));
    let text = serde_json::to_string(&hello).expect("json");
    let mut bytes = request(addr, "GET", "/service", &upgrade("web")).into_bytes();
    // One whole text frame, masked with zeros.
    let length = u8::try_from(text.len()).expect("short");
    assert!(length < 126);
    bytes.extend([0x81, 0x80 | length, 0, 0, 0, 0]);
    bytes.extend(text.as_bytes());
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    stream.write_all(&bytes).await.expect("sent");
    assert_eq!(head(&mut stream).await.status, 101);
    soon(async {
        while world.connected() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn every_answer_carries_the_headers_that_guard_the_page() {
    let world = web().await;
    let addr = world.addr();
    let page = get(addr, "/").await;
    let policy = page.header("content-security-policy").expect("a policy");
    let rules: Vec<_> = policy.split("; ").collect();
    let socket = format!("connect-src 'self' ws://{addr}");
    for rule in [
        "default-src 'none'",
        "script-src 'self'",
        "style-src 'self'",
        "frame-ancestors 'none'",
        "base-uri 'none'",
        "form-action 'none'",
        &socket,
    ] {
        assert!(rules.contains(&rule), "{rule} is not in {policy}");
    }
    assert!(!policy.contains("unsafe") && !policy.contains('*'));

    let evil = "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n";
    let large = request(addr, "GET", "/", &format!("A: {}\r\n", "a".repeat(20_000)));
    let origin = format!("{}Origin: http://evil.example\r\n", upgrade("web"));
    let no_one = upgrade_with("Sec-WebSocket-Protocol: foldbots\r\n");
    let mut answers = vec![];
    for (asked, status) in [
        (request(addr, "GET", "/", ""), 200),
        (request(addr, "GET", "/none", ""), 404),
        (request(addr, "POST", "/", ""), 405),
        (request(addr, "GET", "/service", ""), 426),
        (request(addr, "GET", "/service", &origin), 403),
        (request(addr, "GET", "/service", &no_one), 401),
        (evil.to_owned(), 403),
        (large, 431),
        ("\x16\x03\x01 hello\r\n\r\n".to_owned(), 400),
    ] {
        let answer = say(addr, asked.as_bytes()).await;
        assert_eq!(answer.status, status, "{asked:?}");
        answers.push(answer);
    }
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    let asked = request(addr, "GET", "/service", &upgrade("web"));
    stream.write_all(asked.as_bytes()).await.expect("sent");
    answers.push(head(&mut stream).await);
    for answer in answers {
        let policy = answer.header("content-security-policy");
        assert!(policy.is_some_and(|p| p.contains("frame-ancestors 'none'")));
        assert_eq!(answer.header("referrer-policy"), Some("no-referrer"));
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
        // The name a stranger called is not repeated to it.
        assert!(!policy.is_some_and(|p| p.contains("evil")));
    }
}

#[tokio::test]
async fn a_name_that_is_not_the_loopbacks_gets_no_file() {
    let world = web().await;
    let port = world.addr().port();
    let ask = async |hosts: &str| {
        let asked = format!("GET / HTTP/1.1\r\n{hosts}\r\n");
        say(world.addr(), asked.as_bytes()).await.status
    };
    assert_eq!(ask(&format!("Host: localhost:{port}\r\n")).await, 200);
    for hosts in [
        String::new(),
        format!("Host: evil.example:{port}\r\n"),
        format!("Host: localhost:{port}\r\nHost: localhost:{port}\r\n"),
    ] {
        assert_eq!(ask(&hosts).await, 403, "{hosts:?}");
    }
}

/// The page has the origin of the name and the port the browser called. The same two in `Host` say
/// that it came from the service.
#[tokio::test]
async fn a_page_the_service_served_may_connect_and_no_other_of_the_machine() {
    let world = web().await;
    let port = world.addr().port();
    let other = port ^ 1;
    let cookie = Browser::let_in(world.addr(), &world.socket(), "browser")
        .await
        .cookie;
    let own = format!("Sec-WebSocket-Protocol: {}\r\n", protocols("browser"));
    let ask = async |host: &str, origin: &str| {
        let more = format!(
            "{}Origin: {origin}\r\nCookie: {cookie}\r\n",
            upgrade_with(&own)
        );
        let asked = format!("GET /service HTTP/1.1\r\nHost: {host}\r\n{more}\r\n");
        let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
        stream.write_all(asked.as_bytes()).await.expect("sent");
        head(&mut stream).await.status
    };
    for name in ["127.0.0.1", "localhost", "[::1]"] {
        let host = format!("{name}:{port}");
        assert_eq!(ask(&host, &format!("http://{host}")).await, 101, "{host}");
        for origin in [
            format!("https://{host}"),
            format!("http://{name}:{other}"),
            format!("http://{name}"),
            format!("http://{host}/"),
            format!("http://{host}.evil.example"),
            "http://evil.example".to_owned(),
            "null".to_owned(),
            host.clone(),
        ] {
            assert_eq!(ask(&host, &origin).await, 403, "{host}, {origin}");
        }
    }
    // The same address under another of its names is another page's.
    let (called, page) = (
        format!("localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    );
    assert_eq!(ask(&called, &page).await, 403);
    let evil = format!("evil.example:{port}");
    assert_eq!(ask(&evil, &format!("http://{evil}")).await, 403);
}

#[tokio::test]
async fn a_service_that_serves_no_page_knows_none_of_its_own() {
    let world = World::new().await;
    let own = format!("http://{}", world.addr());
    let refused = knock(world.addr(), "web", &format!("Origin: {own}\r\n")).await;
    assert_eq!(refused.0, 403);
}

/// A download that is under way holds no stop up.
#[tokio::test]
async fn a_stop_does_not_wait_for_a_file_on_its_way() {
    let mut world = web().await;
    let addr = world.addr();
    let mut deaf = TcpStream::connect(addr).await.expect("connected");
    let asked = request(addr, "GET", "/big.bin", "");
    deaf.write_all(asked.as_bytes()).await.expect("sent");
    assert_eq!(head(&mut deaf).await.status, 200);
    let mut client: Client = world.client("web").await;
    let began = std::time::Instant::now();
    world.stop().await;
    let took = began.elapsed();
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    assert_eq!(client.closed().await, Some((1001, "goingAway".into())));
    let gone = TcpStream::connect(addr)
        .await
        .expect_err("it still listens");
    assert_eq!(gone.kind(), ErrorKind::ConnectionRefused);
}

/// A client that has nothing more to say may end its side at once, as `curl` over a pipe and many
/// simple programs do. It is still reading.
#[tokio::test]
async fn a_client_that_ended_its_side_after_asking_still_gets_the_file() {
    let world = web().await;
    let addr = world.addr();
    for (target, status, length) in [
        ("/big.bin", 200, big().len()),
        ("/index.html", 200, 0),
        ("/none", 404, 0),
    ] {
        let mut stream = TcpStream::connect(addr).await.expect("connected");
        let asked = request(addr, "GET", target, "");
        stream.write_all(asked.as_bytes()).await.expect("sent");
        stream.shutdown().await.expect("its side ended");
        let mut bytes = vec![];
        let read = soon(stream.read_to_end(&mut bytes)).await;
        assert!(read.is_ok(), "{target}: {read:?}");
        let answer = Answered::read(&bytes);
        assert_eq!(answer.status, status, "{target}");
        assert!(answer.body.len() >= length, "{target} was cut");
    }
}

/// One that ended its side in the middle of its request asked for nothing, and is not waited for.
#[tokio::test]
async fn half_a_request_and_then_an_end_is_given_up_at_once() {
    let world = web().await;
    for half in [&b""[..], b"GET / HTTP/1.1\r\nHost: "] {
        let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
        stream.write_all(half).await.expect("sent");
        stream.shutdown().await.expect("its side ended");
        let began = std::time::Instant::now();
        let mut bytes = vec![];
        soon(stream.read_to_end(&mut bytes)).await.ok();
        assert!(!bytes.starts_with(b"HTTP/1.1 200"));
        let took = began.elapsed();
        let bound = Timing::default().request_within;
        assert!(took < bound, "given up after {took:?}");
    }
}
