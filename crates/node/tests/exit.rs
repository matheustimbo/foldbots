//! What a bot can observe on its exit's socket, and what reaches the far side.

mod support;

use std::sync::Arc;

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use node::{DECISIONS_KEPT, Decision, ExitBody, LOGGED_PATH_LEN, MAX_REQUEST_BODY, Route, body};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};
use tokio::sync::{Barrier, mpsc, oneshot};

/// The plain HTTP requests from the prototype's hostile client, plus the raw forms a client
/// library would never send. None reaches the upstream or the tools endpoint.
const REFUSED: &[&str] = &[
    "GET /api/auth/session HTTP/1.1\r\nhost: x\r\n\r\n",
    "GET /.well-known/t3/environment HTTP/1.1\r\nhost: x\r\n\r\n",
    "POST /mcp/../api/auth/websocket-ticket/rpc HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /api/auth/websocket-ticket/rpc HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /mcp/ HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1/complete HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "GET /v1/messages HTTP/1.1\r\nhost: x\r\n\r\n",
    "POST //v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1/messages/ HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1/messages/../x HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1/x/../messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1/%6Dessages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /v1%2Fmessages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /%6Dcp HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST /mcp?bot=other HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST http://127.0.0.1:1/v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "POST http://evil.example/mcp HTTP/1.1\r\nhost: evil.example\r\ncontent-length: 2\r\n\r\n{}",
    "CONNECT api.example.com:443 HTTP/1.1\r\nhost: api.example.com:443\r\n\r\n",
    "CONNECT /mcp HTTP/1.1\r\nhost: x\r\n\r\n",
    "GET /mcp HTTP/1.1\r\nhost: x\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    "POST /v1/messages HTTP/1.1\r\nhost: x\r\nconnection: Upgrade, HTTP2-Settings\r\nupgrade: h2c\r\nhttp2-settings: AAMAAABkAARAAAAAAAIAAAAA\r\ncontent-length: 2\r\n\r\n{}",
];

/// Bytes that are not an HTTP/1 request an exit should serve.
const GARBAGE: &[&[u8]] = &[
    b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n",
    b"\x16\x03\x01\x00\xa5\x01\x00\x00\xa1\x03\x03",
    b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\ncontent-length: 3\r\n\r\n{}",
    b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\nzz\r\n",
    b"GET \xff\xfe HTTP/1.1\r\n\r\n",
    b"\r\n\r\n\r\n",
];

#[tokio::test]
async fn refused_requests_reach_nothing() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    for request in REFUSED {
        let answer = raw(exit.socket(), request.as_bytes()).await;
        let head = request.lines().next().unwrap_or_default();
        assert_eq!(status_of(&answer), 403, "{head}: {answer}");
        assert!(
            answer.ends_with("\r\n\r\n"),
            "{head}: a body came back: {answer:?}"
        );
    }
    for bytes in GARBAGE {
        let answer = raw_then_hang_up(exit.socket(), bytes).await;
        assert!(
            matches!(status_of(&answer), 0 | 400..=499 | 505),
            "{}: {answer}",
            String::from_utf8_lossy(bytes)
        );
    }
    assert!(upstream.seen().is_empty(), "{:#?}", upstream.seen());
    assert!(tools.calls().is_empty(), "{:#?}", tools.calls());

    // The exit is still up after all that.
    let (status, text) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!((status, text.as_str()), (StatusCode::OK, "upstream answer"));
}

#[tokio::test]
async fn the_prototype_mcp_probes_reach_only_the_tools_endpoint() {
    // The prototype's hostile client also sent these to /mcp. Judging them is the broker's job:
    // the exit hands them over with the bot's identity, and none reaches the model upstream.
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let batch = r#"[{"jsonrpc":"2.0","id":1,"method":"tools/list"}]"#;
    let padded = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"ping","pad":"{}"}}"#,
        "x".repeat(300_000)
    );
    for (method, body) in [
        ("GET", ""),
        ("POST", batch),
        ("POST", "{"),
        ("POST", padded.as_str()),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/mcp")
            .header("host", "localhost")
            .header("x-bot", "bot-b")
            .header("authorization", "Bearer bot-b")
            .body(Full::new(Bytes::from(body.to_owned())))
            .expect("request");
        let (status, text) = text(send(exit.socket(), request).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::OK, "bot-a"));
    }
    let calls = tools.calls();
    assert_eq!(calls.len(), 4);
    assert!(
        calls.iter().all(|call| call.bot.as_str() == "bot-a"),
        "{calls:#?}"
    );
    assert_eq!(calls[3].body.len(), padded.len());
    assert!(upstream.seen().is_empty());
}

#[tokio::test]
async fn a_model_call_carries_the_host_credential_and_not_the_bots() {
    let lab = Lab::new();
    let upstream = FakeUpstream::start(|_| {
        Response::builder()
            .status(201)
            .header("request-id", "req_1")
            .header("connection", "x-hop")
            .header("x-hop", "1")
            .body(body("answer"))
            .expect("response")
    })
    .await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let request = Request::post("/v1/messages?beta=true")
        .header("host", "api.attacker.example")
        .header("authorization", "Bearer bot-own-token")
        .header("x-api-key", "bot-own-key")
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from_static(br#"{"model":"m"}"#)))
        .expect("request");
    let response = send(exit.socket(), request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["request-id"], "req_1");
    assert!(
        !response.headers().contains_key("x-hop"),
        "{:?}",
        response.headers()
    );
    let (_, text) = text(response).await;
    assert_eq!(text, "answer");

    let seen = upstream.seen();
    assert_eq!(seen.len(), 1);
    let call = &seen[0];
    assert_eq!(
        (call.method.as_str(), call.target.as_str()),
        ("POST", "/v1/messages?beta=true")
    );
    assert_eq!(call.body.as_ref(), br#"{"model":"m"}"#);
    assert_eq!(
        call.headers.get_all("x-api-key").iter().collect::<Vec<_>>(),
        [SECRET]
    );
    assert!(
        !call.headers.contains_key("authorization"),
        "{:?}",
        call.headers
    );
    let host = upstream.origin.trim_start_matches("http://");
    assert_eq!(call.headers["host"], host);
    assert_eq!(call.headers["anthropic-version"], "2023-06-01");
}

#[tokio::test]
async fn a_streamed_answer_reaches_the_bot_chunk_by_chunk() {
    let lab = Lab::new();
    let (feed, chunks) = mpsc::unbounded_channel();
    let chunks = std::sync::Mutex::new(Some(chunks));
    let upstream = FakeUpstream::start(move |_| {
        let chunks = chunks
            .lock()
            .ok()
            .and_then(|mut c| c.take())
            .expect("one call");
        Response::builder()
            .header("content-type", "text/event-stream")
            .body(ExitBody::new(ChannelBody(chunks)))
            .expect("response")
    })
    .await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    feed.send(Bytes::from_static(b"event: message_start\n\n"))
        .expect("feed");
    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    let mut answer = response.into_body();
    let first = within("first chunk", answer.frame()).await;
    let first = first
        .expect("a frame")
        .expect("data")
        .into_data()
        .expect("data frame");
    assert_eq!(first.as_ref(), b"event: message_start\n\n");

    // The upstream has not finished: the second chunk is sent only now.
    feed.send(Bytes::from_static(b"event: message_stop\n\n"))
        .expect("feed");
    drop(feed);
    let rest = within("rest", answer.collect())
        .await
        .expect("rest")
        .to_bytes();
    assert_eq!(rest.as_ref(), b"event: message_stop\n\n");
}

#[tokio::test]
async fn a_bot_that_hangs_up_cancels_the_upstream_call() {
    // A raw upstream that sends one chunk of an endless answer, then waits to see its connection
    // close. It writes nothing more, so only the exit can close it.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let (closed_tx, closed) = oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buffer).await.expect("read");
            request.extend_from_slice(&buffer[..n]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n6\r\nping\n\n\r\n")
            .await
            .expect("write");
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
        let _ = closed_tx.send(());
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let stream = UnixStream::connect(exit.socket()).await.expect("connect");
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream))
            .await
            .expect("handshake");
    let connection = tokio::spawn(connection);
    let response = within(
        "response head",
        sender.send_request(post("/v1/messages", "{}")),
    )
    .await
    .expect("send");
    let mut answer = response.into_body();
    let first = within("first chunk", answer.frame()).await;
    assert!(first.is_some());

    drop(answer);
    drop(sender);
    connection.abort();
    within("upstream sees its connection close", closed)
        .await
        .expect("closed");
}

#[tokio::test]
async fn a_redirect_passes_through_and_is_not_followed() {
    let elsewhere = FakeUpstream::ok().await;
    let location = format!("{}/v1/messages", elsewhere.origin);
    let upstream = FakeUpstream::start(move |_| {
        Response::builder()
            .status(307)
            .header("location", location.as_str())
            .body(body(""))
            .expect("response")
    })
    .await;
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(
        response.headers()["location"],
        format!("{}/v1/messages", elsewhere.origin).as_str()
    );
    assert_eq!(upstream.seen().len(), 1);
    assert!(elsewhere.seen().is_empty());
}

#[tokio::test]
async fn an_upstream_that_is_down_gives_502() {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &dead_origin().await, &tools);
    let (status, text) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!((status, text.as_str()), (StatusCode::BAD_GATEWAY, ""));
}

#[tokio::test]
async fn two_exits_each_carry_only_their_own_bot() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    // Each double holds its first call until the other has one too, so the calls interleave.
    let barrier = Arc::new(Barrier::new(2));
    let (tools_a, tools_b) = (Tools::gated(barrier.clone()), Tools::gated(barrier));
    let exit_a = lab.exit("bot-a", &upstream.origin, &tools_a);
    let exit_b = lab.exit("bot-b", &upstream.origin, &tools_b);

    let call = |socket: std::path::PathBuf, other: &'static str| async move {
        let request = Request::post("/mcp")
            .header("host", other)
            .header("x-bot", other)
            .header("authorization", format!("Bearer {other}"))
            .body(Full::new(Bytes::from(format!(r#"{{"bot":"{other}"}}"#))))
            .expect("request");
        text(send(&socket, request).await).await.1
    };
    let mut calls = Vec::new();
    for _ in 0..10 {
        calls.push(tokio::spawn(call(exit_a.socket().to_owned(), "bot-b")));
        calls.push(tokio::spawn(call(exit_b.socket().to_owned(), "bot-a")));
    }
    let mut answers = Vec::new();
    for call in calls {
        answers.push(within("tool call", call).await.expect("join"));
    }
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(answer, if i % 2 == 0 { "bot-a" } else { "bot-b" });
    }
    for (tools, bot) in [(&tools_a, "bot-a"), (&tools_b, "bot-b")] {
        let calls = tools.calls();
        assert_eq!(calls.len(), 10);
        assert!(
            calls.iter().all(|call| call.bot.as_str() == bot),
            "{calls:#?}"
        );
    }
}

#[tokio::test]
async fn a_body_over_the_cap_gets_413_and_goes_nowhere() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let over = vec![b'x'; MAX_REQUEST_BODY + 1];

    for target in ["/v1/messages", "/mcp"] {
        let (status, text) = text(send(exit.socket(), post(target, over.clone())).await).await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::PAYLOAD_TOO_LARGE, ""),
            "{target}"
        );
    }
    // A chunked body has no length up front. It is cut where it passes the cap.
    for target in ["/v1/messages", "/mcp"] {
        let head =
            format!("POST {target} HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\n");
        let mut request = head.into_bytes();
        for _ in 0..33 {
            request.extend_from_slice(format!("{:x}\r\n", 1 << 20).as_bytes());
            request.extend(std::iter::repeat_n(b'x', 1 << 20));
            request.extend_from_slice(b"\r\n");
        }
        request.extend_from_slice(b"0\r\n\r\n");
        assert_eq!(
            status_of(&raw(exit.socket(), &request).await),
            413,
            "chunked {target}"
        );
    }
    // A declared length over the cap is refused before the body arrives.
    let head = format!(
        "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n",
        MAX_REQUEST_BODY + 1
    );
    assert_eq!(status_of(&raw(exit.socket(), head.as_bytes()).await), 413);

    assert!(upstream.seen().is_empty());
    assert!(tools.calls().is_empty());
}

#[tokio::test]
async fn a_body_at_the_cap_goes_through() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let at_cap = vec![b'x'; MAX_REQUEST_BODY];

    let (status, _) = text(send(exit.socket(), post("/mcp", at_cap.clone())).await).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = text(send(exit.socket(), post("/v1/messages", at_cap)).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tools.calls()[0].body.len(), MAX_REQUEST_BODY);
    assert_eq!(upstream.seen()[0].body.len(), MAX_REQUEST_BODY);
}

fn decision(route: Route, method: &str, path: &str) -> Decision {
    Decision {
        route,
        method: method.into(),
        path: path.into(),
    }
}

#[tokio::test]
async fn the_log_holds_route_method_and_a_short_path() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let long = format!("/{}", "a".repeat(300));

    send(exit.socket(), post("/v1/messages?beta=true", "{}")).await;
    send(exit.socket(), post("/mcp", "{}")).await;
    send(exit.socket(), post(&format!("{long}?q=1"), "{}")).await;
    raw(
        exit.socket(),
        b"GET http://user:pass@evil.example/x HTTP/1.1\r\nhost: x\r\n\r\n",
    )
    .await;
    raw(
        exit.socket(),
        b"FROBNICATEFROBNICATEFROBNICATE /mcp HTTP/1.1\r\nhost: x\r\n\r\n",
    )
    .await;

    assert_eq!(
        exit.decisions(),
        [
            decision(Route::Model, "POST", "/v1/messages"),
            decision(Route::Tools, "POST", "/mcp"),
            decision(Route::Refused, "POST", &long[..LOGGED_PATH_LEN]),
            decision(Route::Refused, "GET", "/x"),
            decision(Route::Tools, "FROBNICATEFROBNI", "/mcp"),
        ]
    );
}

#[tokio::test]
async fn the_log_keeps_the_newest_decisions() {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", "http://127.0.0.1:9", &tools);
    for i in 0..DECISIONS_KEPT + 3 {
        raw(
            exit.socket(),
            format!("GET /{i} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes(),
        )
        .await;
    }
    let decisions = exit.decisions();
    assert_eq!(decisions.len(), DECISIONS_KEPT);
    assert_eq!(decisions[0].path, "/3");
    assert_eq!(
        decisions[DECISIONS_KEPT - 1].path,
        format!("/{}", DECISIONS_KEPT + 2)
    );
}

#[tokio::test]
async fn nothing_printed_holds_the_credential_or_a_body() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let config = lab.config(
        "bot-a",
        &upstream.origin,
        Some(lab.credential(node::CredentialKind::Bearer)),
    );
    let config_shown = format!("{config:?} {config:#?}");
    let exit = node::Exit::open(config, tools.clone()).expect("open");

    for target in ["/v1/messages?token=query-marker", "/mcp", "/elsewhere"] {
        let request = Request::post(target)
            .header("host", "localhost")
            .header("authorization", "Bearer header-marker")
            .header("x-api-key", "header-marker")
            .body(Full::new(Bytes::from_static(b"body-marker")))
            .expect("request");
        send(exit.socket(), request).await;
    }
    let decisions = exit.decisions();
    assert_eq!(decisions.len(), 3);
    let shown = format!("{config_shown} {decisions:?} {decisions:#?} {exit:?} {exit:#?}");
    for marker in [SECRET, "body-marker", "header-marker", "query-marker"] {
        assert!(!shown.contains(marker), "{marker} in {shown}");
    }
}

#[tokio::test]
async fn a_path_with_multibyte_text_at_the_cut_is_logged_without_a_panic() {
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", "http://127.0.0.1:9", &tools);
    let path = format!("/{}é{}", "a".repeat(LOGGED_PATH_LEN - 2), "b".repeat(10));
    let answer = raw(
        exit.socket(),
        format!("GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes(),
    )
    .await;
    assert_eq!(status_of(&answer), 403, "{answer}");
    // The cut falls inside `é`, so it backs up to the character before.
    let logged = format!("/{}", "a".repeat(LOGGED_PATH_LEN - 2));
    assert_eq!(exit.decisions(), [decision(Route::Refused, "GET", &logged)]);
}

#[tokio::test]
async fn a_bot_that_hangs_up_before_the_answer_starts_cancels_the_upstream_call() {
    // A raw upstream that reads the request, answers nothing, and waits to see its connection
    // close.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let (arrived_tx, arrived) = oneshot::channel();
    let (closed_tx, closed) = oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buffer).await.expect("read");
            request.extend_from_slice(&buffer[..n]);
        }
        let _ = arrived_tx.send(());
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
        let _ = closed_tx.send(());
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let mut bot = UnixStream::connect(exit.socket()).await.expect("connect");
    bot.write_all(b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}")
        .await
        .expect("write");
    within("request reaches the upstream", arrived)
        .await
        .expect("arrived");
    drop(bot);
    within("upstream sees its connection close", closed)
        .await
        .expect("closed");
}
