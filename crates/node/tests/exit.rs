//! What a bot can observe on its exit's socket, and what reaches the far side.

mod support;

use std::sync::Arc;

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use node::{
    DECISIONS_KEPT, Decision, ExitBody, LOGGED_PATH_LEN, MAX_MODEL_BODY, MAX_TOOLS_BODY, Route,
    UpstreamAuth, body,
};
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
    "PUT /mcp HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}",
    "OPTIONS /mcp HTTP/1.1\r\nhost: x\r\n\r\n",
    "GET /mcp HTTP/1.1\r\nhost: x\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    "POST /v1/messages HTTP/1.1\r\nhost: x\r\nconnection: Upgrade, HTTP2-Settings\r\nupgrade: h2c\r\nhttp2-settings: AAMAAABkAARAAAAAAAIAAAAA\r\ncontent-length: 2\r\n\r\n{}",
];

/// What the exit does with a request it must not serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// One answer with this status, then the connection closes.
    Status(u16),
    /// The connection closes with no answer.
    Close,
}

/// Bytes that are not an HTTP/1 request an exit should serve, and what each gets.
const GARBAGE: &[(&[u8], Outcome)] = &[
    // hyper stops at an HTTP/2 preface and writes nothing.
    (b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n", Outcome::Close),
    (b"\x16\x03\x01\x00\xa5\x01\x00\x00\xa1\x03\x03", Outcome::Status(400)),
    (
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\ncontent-length: 3\r\n\r\n{}",
        Outcome::Status(400),
    ),
    (
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\nzz\r\n",
        Outcome::Status(400),
    ),
    (
        b"POST /v1/messages HTTP/1.0\r\ntransfer-encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        Outcome::Status(400),
    ),
    (b"GET \xff\xfe HTTP/1.1\r\n\r\n", Outcome::Status(400)),
    (b"\r\n\r\n\r\n", Outcome::Close),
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
    let mut wrong = Vec::new();
    for (bytes, expected) in GARBAGE {
        let answer = raw_then_hang_up(exit.socket(), bytes).await;
        let outcome = match status_of(&answer) {
            0 if answer.is_empty() => Outcome::Close,
            code => Outcome::Status(code),
        };
        if outcome != *expected {
            wrong.push(format!(
                "{}: {outcome:?}, expected {expected:?}: {answer:?}",
                String::from_utf8_lossy(bytes)
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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
    assert_eq!(shown(&call.headers, "x-api-key"), ["<host credential>"]);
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
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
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
    let connection = background(async move {
        let _ = connection.await;
    });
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
    drop(connection);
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

/// Each route's body cap: model calls carry images, tool calls are one small JSON message.
const CAPS: [(&str, usize); 2] = [("/v1/messages", MAX_MODEL_BODY), ("/mcp", MAX_TOOLS_BODY)];

#[tokio::test]
async fn a_body_over_its_routes_cap_gets_413_and_goes_nowhere() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    for (target, cap) in CAPS {
        let over = vec![b'x'; cap + 1];
        let (status, text) = text(send(exit.socket(), post(target, over)).await).await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::PAYLOAD_TOO_LARGE, ""),
            "{target}"
        );
    }
    // A chunked body has no length up front. It is cut where it passes the cap.
    for (target, cap) in CAPS {
        let head =
            format!("POST {target} HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\n");
        let mut request = head.into_bytes();
        for _ in 0..=cap >> 20 {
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
    for (target, cap) in CAPS {
        let head = format!(
            "POST {target} HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n",
            cap + 1
        );
        assert_eq!(
            status_of(&raw(exit.socket(), head.as_bytes()).await),
            413,
            "declared {target}"
        );
    }

    assert!(upstream.seen().is_empty());
    assert!(tools.calls().is_empty());
}

#[tokio::test]
async fn a_body_at_its_routes_cap_goes_through() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    for (target, cap) in CAPS {
        let (status, _) = text(send(exit.socket(), post(target, json_of_len(cap))).await).await;
        assert_eq!(status, StatusCode::OK, "{target}");
    }
    assert_eq!(upstream.seen()[0].body.len(), MAX_MODEL_BODY);
    assert_eq!(tools.calls()[0].body.len(), MAX_TOOLS_BODY);
}

fn decision(route: Route, method: &str, path: &str) -> Decision {
    Decision {
        route,
        method: method.into(),
        path: path.into(),
        refusal: None,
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
            decision(Route::Refused, "FROBNICATEFROBNI", "/mcp"),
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
        UpstreamAuth::HostCredential(lab.credential(node::CredentialKind::Bearer)),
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
    for (what, marker) in [
        ("the credential", SECRET),
        ("a body", "body-marker"),
        ("a header", "header-marker"),
        ("a query", "query-marker"),
    ] {
        assert!(!shown.contains(marker), "{what} is printed");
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
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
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

/// Writes `bytes` on one connection and returns everything the exit wrote back until it closed
/// the connection or gave `answers` final answers.
async fn exchange(exit: &node::Exit, bytes: &[u8], answers: usize) -> String {
    raw_answers(exit.socket(), bytes, answers).await
}

#[tokio::test]
async fn framing_tricks_reach_only_what_they_frame() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    // Transfer-Encoding and Content-Length together: the chunked framing wins, the length is
    // dropped, and the connection closes after the answer.
    let answer = exchange(
        &exit,
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 40\r\ntransfer-encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\nGET /api/auth/session HTTP/1.1\r\nhost: x\r\n\r\n",
        2,
    )
    .await;
    assert_eq!(answer.matches("HTTP/1.1 ").count(), 1, "{answer}");
    assert_eq!(status_of(&answer), 200, "{answer}");

    // A body that holds a second request is only a body: one that is not JSON, refused.
    let inner = "GET /api/auth/session HTTP/1.1\r\nhost: x\r\n\r\n";
    let answer = exchange(
        &exit,
        format!(
            "POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n{inner}",
            inner.len()
        )
        .as_bytes(),
        1,
    )
    .await;
    assert_eq!(answer.matches("HTTP/1.1 ").count(), 1, "{answer}");
    assert_eq!(status_of(&answer), 403, "{answer}");

    // Three requests pipelined on one connection are three requests, routed one by one.
    let answer = exchange(
        &exit,
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}\
GET /api/auth/session HTTP/1.1\r\nhost: x\r\n\r\n\
POST /mcp HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n[]",
        3,
    )
    .await;
    let statuses: Vec<&str> = answer
        .split("HTTP/1.1 ")
        .skip(1)
        .map(|rest| &rest[..3])
        .collect();
    assert_eq!(statuses, ["200", "403", "200"], "{answer}");

    // HTTP/1.0 is served and forwarded as HTTP/1.1.
    let answer = exchange(
        &exit,
        b"POST /v1/messages HTTP/1.0\r\ncontent-length: 11\r\n\r\n{\"top_k\":0}",
        2,
    )
    .await;
    assert!(answer.starts_with("HTTP/1.0 200 "), "{answer}");

    // `Expect: 100-continue` is answered by the exit and goes no further.
    let answer = exchange(
        &exit,
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\nexpect: 100-continue\r\ncontent-length: 11\r\n\r\n{\"top_p\":1}",
        1,
    )
    .await;
    assert!(
        answer.starts_with("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 "),
        "{answer}"
    );

    let bodies: Vec<String> = upstream
        .seen()
        .iter()
        .map(|seen| String::from_utf8_lossy(&seen.body).into_owned())
        .collect();
    assert_eq!(bodies, ["{}", "{}", r#"{"top_k":0}"#, r#"{"top_p":1}"#]);
    for seen in upstream.seen() {
        assert_eq!(
            (seen.method.as_str(), seen.target.as_str()),
            ("POST", "/v1/messages")
        );
        for name in ["transfer-encoding", "expect", "connection"] {
            assert!(!seen.headers.contains_key(name), "{name}: {seen:?}");
        }
        assert_eq!(
            seen.headers["content-length"],
            seen.body.len().to_string().as_str()
        );
    }
    let calls = tools.calls();
    assert_eq!(calls.len(), 1, "{calls:#?}");
    assert_eq!(calls[0].body.as_ref(), b"[]");
    assert_eq!(
        exit.decisions()
            .iter()
            .map(|decision| decision.route)
            .collect::<Vec<_>>(),
        [
            Route::Model,
            Route::Model,
            Route::Model,
            Route::Refused,
            Route::Tools,
            Route::Model,
            Route::Model,
        ]
    );
}

#[tokio::test]
async fn a_fragment_never_goes_upstream() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    // `http` drops everything from `#` on when it parses the target, so the route and the
    // upstream see the target without its fragment.
    for (target, routed) in [
        ("/v1/messages#x", "/v1/messages"),
        ("/v1/messages?beta=true#x?y", "/v1/messages?beta=true"),
        ("/v1/messages#/../../api/auth/session", "/v1/messages"),
        ("/mcp#x", "/mcp"),
    ] {
        let answer = exchange(
            &exit,
            format!("POST {target} HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{{}}")
                .as_bytes(),
            1,
        )
        .await;
        assert_eq!(status_of(&answer), 200, "{target}: {answer}");
        let last = upstream.seen().last().map(|seen| seen.target.clone());
        if routed != "/mcp" {
            assert_eq!(last.as_deref(), Some(routed), "{target}");
        }
    }
    assert_eq!(upstream.seen().len(), 3);
    assert_eq!(tools.calls()[0].target, "/mcp");
    assert!(
        upstream
            .seen()
            .iter()
            .all(|seen| !seen.target.contains('#')),
        "{:#?}",
        upstream.seen()
    );
}

#[tokio::test]
async fn the_query_reaches_the_upstream_with_some_characters_percent_encoded() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let request = |query: &[u8]| {
        let mut bytes = b"POST /v1/messages?".to_vec();
        bytes.extend_from_slice(query);
        bytes.extend_from_slice(b" HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}");
        bytes
    };

    // `Url` percent-encodes `'` and every byte above 0x7F in a query. What was already
    // percent-encoded, and the other characters hyper accepts, pass as sent.
    let answer = exchange(
        &exit,
        &request(b"a='b'&g=\xc3\xa9&h=%2F&i=%27&j=`{|}^\\"),
        1,
    )
    .await;
    assert_eq!(status_of(&answer), 200, "{answer}");
    assert_eq!(
        upstream.seen()[0].target,
        "/v1/messages?a=%27b%27&g=%C3%A9&h=%2F&i=%27&j=`{|}^\\"
    );
    // hyper refuses `"`, `<`, `>` and DEL in a target before any route.
    for query in [&b"c=\"d\""[..], b"e=<f>", b"x=\x7f"] {
        let answer = exchange(&exit, &request(query), 1).await;
        assert_eq!(
            status_of(&answer),
            400,
            "{}: {answer}",
            String::from_utf8_lossy(query)
        );
    }
    assert_eq!(upstream.seen().len(), 1);
}

#[tokio::test]
async fn an_upstream_that_resets_mid_answer_ends_only_that_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let _upstream = background(async move {
        // The first call gets one chunk, then a reset. The next gets a whole answer.
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n6\r\nping\n\n\r\n")
            .await
            .expect("write");
        stream.set_zero_linger().expect("linger");
        drop(stream);
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nfine!")
            .await
            .expect("write");
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    let mut answer = response.into_body();
    let first = within("first chunk", answer.frame())
        .await
        .expect("a frame")
        .expect("data");
    assert_eq!(first.into_data().expect("data").as_ref(), b"ping\n\n");
    let rest = within("the end of the answer", answer.collect()).await;
    assert!(rest.is_err(), "the cut answer ended cleanly: {rest:?}");

    let (status, text) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!((status, text.as_str()), (StatusCode::OK, "fine!"));
}

#[tokio::test]
async fn count_tokens_goes_upstream_with_the_host_credential() {
    let lab = Lab::new();
    let upstream = FakeUpstream::start(|_| Response::new(body(r#"{"input_tokens":3}"#))).await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let request = Request::post("/v1/messages/count_tokens?beta=true")
        .header("host", "localhost")
        .header("x-api-key", "bot-own-key")
        .body(Full::new(Bytes::from_static(br#"{"model":"m"}"#)))
        .expect("request");
    let (status, text) = text(send(exit.socket(), request).await).await;
    assert_eq!(
        (status, text.as_str()),
        (StatusCode::OK, r#"{"input_tokens":3}"#)
    );
    let seen = upstream.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].target.as_str()),
        ("POST", "/v1/messages/count_tokens?beta=true")
    );
    assert_eq!(shown(&seen[0].headers, "x-api-key"), ["<host credential>"]);
    assert_eq!(seen[0].body.as_ref(), br#"{"model":"m"}"#);
}

#[tokio::test]
async fn a_bearer_credential_reaches_the_upstream_as_authorization() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let config = lab.config(
        "bot-a",
        &upstream.origin,
        UpstreamAuth::HostCredential(lab.credential(node::CredentialKind::Bearer)),
    );
    let exit = node::Exit::open(config, tools.clone()).expect("open");

    let request = Request::post("/v1/messages")
        .header("host", "localhost")
        .header("authorization", "Bearer bot-own-token")
        .header("x-api-key", "bot-own-key")
        .body(Full::new(Bytes::from_static(b"{}")))
        .expect("request");
    let (status, _) = text(send(exit.socket(), request).await).await;
    assert_eq!(status, StatusCode::OK);
    let seen = upstream.seen();
    assert_eq!(
        shown(&seen[0].headers, "authorization"),
        ["Bearer <host credential>"]
    );
    assert!(
        !seen[0].headers.contains_key("x-api-key"),
        "{:?}",
        seen[0].headers.keys().collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn dropping_the_exit_ends_a_streaming_call_on_both_sides() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let (closed_tx, closed) = oneshot::channel();
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n6\r\nping\n\n\r\n")
            .await
            .expect("write");
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
        let _ = closed_tx.send(());
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    let mut answer = response.into_body();
    within("first chunk", answer.frame())
        .await
        .expect("a frame")
        .expect("data");

    drop(exit);
    let rest = within("the bot's connection ends", answer.collect()).await;
    assert!(rest.is_err(), "the cut answer ended cleanly: {rest:?}");
    within("upstream sees its connection close", closed)
        .await
        .expect("closed");
}

#[tokio::test]
async fn a_model_call_carries_only_allowed_headers_and_the_answer_no_credential() {
    let lab = Lab::new();
    // An upstream that echoes the credential headers it received, as a careless gateway might.
    let upstream = FakeUpstream::start(|seen| {
        let mut answer = Response::builder().header("request-id", "req_1");
        for name in ["authorization", "x-api-key"] {
            for value in seen.headers.get_all(name) {
                answer = answer.header(name, value);
            }
        }
        answer
            .header("authorization", "Bearer upstream-own")
            .body(body("answer"))
            .expect("response")
    })
    .await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let mut request = Request::post("/v1/messages")
        .header("host", "api.attacker.example")
        .header("x-forwarded-host", "attacker.example")
        .header("cookie", "session=stolen")
        .header("x-goog-api-key", "other-vendor")
        .header("x-gateway-route", "elsewhere")
        .header("authorization", "Bearer bot-own")
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .header("user-agent", "claude-cli/2.0")
        .header("x-app", "cli")
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "interleaved-thinking-2025-05-14")
        .header("anthropic-beta", " effort-2025-11-24 ")
        .header("anthropic-dangerous-direct-browser-access", "true")
        .header("x-stainless-retry-count", "0");
    request = request.header("accept-encoding", "identity");
    let request = request
        .body(Full::new(Bytes::from_static(b"{}")))
        .expect("request");
    let response = send(exit.socket(), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut answer: Vec<String> = response
        .headers()
        .keys()
        .map(|name| name.to_string())
        .collect();
    answer.sort();
    assert_eq!(answer, ["content-length", "date", "request-id"]);

    let seen = upstream.seen();
    let mut arrived: Vec<(String, String)> = seen[0]
        .headers
        .keys()
        .flat_map(|name| {
            shown(&seen[0].headers, name.as_str())
                .into_iter()
                .map(move |value| (name.to_string(), value))
        })
        .collect();
    arrived.sort();
    let host = upstream.origin.trim_start_matches("http://").to_owned();
    let expected: Vec<(String, String)> = [
        ("accept", "text/event-stream"),
        ("accept-encoding", "identity"),
        // Two headers become one value, the judged items in the order sent.
        (
            "anthropic-beta",
            "interleaved-thinking-2025-05-14,effort-2025-11-24",
        ),
        ("anthropic-version", "2023-06-01"),
        ("content-length", "2"),
        ("content-type", "application/json"),
        ("host", host.as_str()),
        ("user-agent", "claude-cli/2.0"),
        ("x-api-key", "<host credential>"),
        ("x-app", "cli"),
    ]
    .iter()
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect();
    assert_eq!(arrived, expected);
}

#[tokio::test]
async fn the_tools_endpoint_gets_only_allowed_headers() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let request = Request::post("/mcp")
        .header("host", "bot-b.example")
        .header("x-bot", "bot-b")
        .header("authorization", "Bearer bot-b")
        .header("cookie", "session=bot-b")
        .header("x-forwarded-for", "10.0.0.1")
        .header("x-custom", "1")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-session-id", "session-1")
        .header("mcp-protocol-version", "2025-06-18")
        .header("last-event-id", "41")
        .body(Full::new(Bytes::from_static(b"{}")))
        .expect("request");
    let (status, _) = text(send(exit.socket(), request).await).await;
    assert_eq!(status, StatusCode::OK);
    let calls = tools.calls();
    let mut names: Vec<(String, String)> = calls[0]
        .headers
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ("accept", "application/json, text/event-stream"),
            ("content-type", "application/json"),
            ("last-event-id", "41"),
            ("mcp-protocol-version", "2025-06-18"),
            ("mcp-session-id", "session-1"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
}

/// A tools endpoint that never answers. It says when a call reaches it, and when the call's
/// future is dropped.
#[derive(Clone)]
struct NeverAnswers {
    reached: Arc<std::sync::Mutex<Option<oneshot::Sender<()>>>>,
    dropped: Arc<std::sync::Mutex<Option<oneshot::Sender<()>>>>,
}

struct SaysWhenDropped(Option<oneshot::Sender<()>>);

impl Drop for SaysWhenDropped {
    fn drop(&mut self) {
        if let Some(tell) = self.0.take() {
            let _ = tell.send(());
        }
    }
}

fn take(slot: &std::sync::Mutex<Option<oneshot::Sender<()>>>) -> Option<oneshot::Sender<()>> {
    slot.lock().ok().and_then(|mut tell| tell.take())
}

impl node::ToolsEndpoint for NeverAnswers {
    async fn call(&self, _: &node::BotId, _: Request<Bytes>) -> Response<ExitBody> {
        let _guard = SaysWhenDropped(take(&self.dropped));
        if let Some(tell) = take(&self.reached) {
            let _ = tell.send(());
        }
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_bot_that_hangs_up_drops_the_tools_call() {
    let lab = Lab::new();
    let (tell_reached, reached) = oneshot::channel();
    let (tell_dropped, dropped) = oneshot::channel();
    let tools = NeverAnswers {
        reached: Arc::new(std::sync::Mutex::new(Some(tell_reached))),
        dropped: Arc::new(std::sync::Mutex::new(Some(tell_dropped))),
    };
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    let exit = node::Exit::open(config, tools).expect("open");

    let mut bot = UnixStream::connect(exit.socket()).await.expect("connect");
    within(
        "write",
        bot.write_all(b"POST /mcp HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}"),
    )
    .await
    .expect("write");
    // Hang up once the call is inside the endpoint.
    within("the call reaches the endpoint", reached)
        .await
        .expect("reached");
    drop(bot);
    within("the tools call is dropped", dropped)
        .await
        .expect("dropped");
}

#[tokio::test]
async fn a_compressed_answer_reaches_the_bot_as_the_upstream_sent_it() {
    // Not valid gzip on purpose: a client that tried to decompress it would fail the answer.
    const COMPRESSED: &[u8] = b"\x1f\x8b\x08\x00not really gzip";
    let lab = Lab::new();
    let upstream = FakeUpstream::start(|_| {
        Response::builder()
            .header("content-encoding", "gzip")
            .body(body(COMPRESSED))
            .expect("response")
    })
    .await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    // The bot asks for no encoding, so none may be asked for on its behalf.
    let response = send(exit.socket(), post("/v1/messages", "{}")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-encoding"], "gzip");
    let answer = within("answer", response.into_body().collect())
        .await
        .expect("answer")
        .to_bytes();
    assert_eq!(answer.as_ref(), COMPRESSED);
    let seen = upstream.seen();
    assert!(
        !seen[0].headers.contains_key("accept-encoding"),
        "{:?}",
        seen[0].headers.get("accept-encoding")
    );
}

#[tokio::test]
async fn trailers_from_the_upstream_never_reach_the_bot() {
    // The upstream names its trailers in the head and sends a credential among them.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let _upstream = background(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        read_head(&mut stream).await;
        let _ = stream
            .write_all(
                b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\
                  trailer: x-api-key, x-upstream-note\r\n\r\n\
                  5\r\nhello\r\n0\r\n\
                  x-api-key: echoed-credential\r\nx-upstream-note: kept-out\r\n\r\n",
            )
            .await;
        let mut rest = Vec::new();
        let _ = stream.read_to_end(&mut rest).await;
    });
    let lab = Lab::new();
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &origin, &tools);

    // The bot says it accepts trailers, and reads until the exit closes after the answer.
    let mut bot = UnixStream::connect(exit.socket()).await.expect("connect");
    bot.write_all(
        b"POST /v1/messages HTTP/1.1\r\nhost: x\r\nte: trailers\r\nconnection: close\r\n\
          content-length: 2\r\n\r\n{}",
    )
    .await
    .expect("write");
    let mut answer = Vec::new();
    within("the whole answer", bot.read_to_end(&mut answer))
        .await
        .expect("read");
    let answer = String::from_utf8_lossy(&answer);
    assert_eq!(status_of(&answer), 200, "{answer}");
    // The body ends with the last chunk and no trailer field after it.
    assert!(answer.ends_with("\r\n5\r\nhello\r\n0\r\n\r\n"), "{answer}");
    for value in ["echoed-credential", "kept-out"] {
        assert!(!answer.contains(value), "{value} reached the bot: {answer}");
    }
}
