//! The wire: the MCP subset a provider speaks, one refusal for the rest, keep-alives on a stream,
//! a deadline per call, and a log that keeps only the shape of each call.

use crate::support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use broker::wire::REFUSED;
use broker::{Asked, Operation, Reason, Timing, Verdict};
use bytes::Bytes;
use http::Request;
use http_body_util::{BodyExt, Full};
use serde_json::{Value, json};
use support::{BOTH, Client, HeldLaunches, JSON_ONLY, Lab, LaunchMode, strict_policy};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_can_initialize_list_and_call() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let bot = Client::new(&lab.exit_socket("green"));

    let init = bot
        .rpc(
            7,
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                                       "clientInfo": { "name": "t", "version": "0" } }),
        )
        .await;
    let init = init.message().expect("json");
    assert_eq!(init["id"], 7);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let told = init["result"]["instructions"].as_str().expect("words");
    assert!(told.contains("must be in your project folder"), "{told}");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let unknown = bot
        .rpc(8, "initialize", json!({ "protocolVersion": "1999-01-01" }))
        .await;
    assert_eq!(
        unknown.message().expect("json")["result"]["protocolVersion"],
        broker::wire::PROTOCOL_VERSIONS[0]
    );

    let initialized = bot
        .post(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string())
        .await;
    assert_eq!(initialized.status, 202);
    assert!(initialized.body.is_empty());

    let ping = bot.rpc(9, "ping", json!({})).await;
    assert_eq!(ping.message().expect("json")["result"], json!({}));

    let tools = bot.rpc(10, "tools/list", json!({})).await;
    let names: Vec<String> = tools.message().expect("json")["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|t| t["name"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        names,
        [
            "project_list",
            "thread_list",
            "thread_read",
            "thread_launch",
            "git_import",
            "git_publish",
            "task_steps"
        ]
    );

    let projects = bot
        .tool("project_list", json!({}))
        .await
        .allowed()
        .expect("allowed");
    let projects: Value = serde_json::from_str(&projects).expect("json");
    assert_eq!(
        projects,
        json!({ "projects": [
            { "id": "p-common", "access": ["read"] },
            { "id": "p-green", "access": ["read", "launch"] },
        ] })
    );
    let threads = bot
        .tool("thread_list", json!({}))
        .await
        .allowed()
        .expect("allowed");
    assert!(threads.contains("t-green") && threads.contains("t-common"));
    assert!(!threads.contains("t-blue"));
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_else_gets_one_refusal() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let socket = lab.exit_socket("green");
    let bot = Client::new(&socket);
    let refusals = [
        "{".to_owned(),
        "[]".into(),
        json!([{ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }]).to_string(),
        json!({ "jsonrpc": "1.0", "id": 1, "method": "tools/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": null, "method": "tools/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "tools/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "notifications/other" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 1, "result": {} }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 1.5, "method": "ping" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": "x".repeat(129), "method": "ping" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "extra": 1 }).to_string(),
        json!({ "jsonrpc": "2.0", "id": null, "method": "notifications/initialized" }).to_string(),
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","method":"tools/list"}"#.to_owned(),
    ];
    for body in refusals {
        let answer = bot.post(body.clone()).await;
        assert_eq!(
            (answer.status.as_u16(), answer.body.as_str()),
            (400, REFUSED),
            "{body}"
        );
    }

    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let wrong_type = Request::post("/mcp")
        .header("host", "localhost")
        .header("content-type", "text/plain")
        .body(Full::new(Bytes::from(ping.clone())))
        .expect("request");
    assert_eq!(bot.send(wrong_type).await.body, REFUSED);
    let two_types = Request::post("/mcp")
        .header("host", "localhost")
        .header("content-type", "application/json")
        .header("content-type", "text/plain")
        .body(Full::new(Bytes::from(ping.clone())))
        .expect("request");
    assert_eq!(bot.send(two_types).await.body, REFUSED);
    let old_version = Client {
        extra: vec![("mcp-protocol-version", "2024-11-05".into())],
        ..Client::new(&socket)
    };
    assert_eq!(old_version.post(ping.clone()).await.body, REFUSED);
    let known_version = Client {
        extra: vec![("mcp-protocol-version", "2025-06-18".into())],
        ..Client::new(&socket)
    };
    assert_eq!(known_version.post(ping).await.status, 200);

    for method in [http::Method::GET, http::Method::DELETE] {
        let request = Request::builder()
            .method(method.clone())
            .uri("/mcp")
            .header("host", "localhost")
            .body(Full::new(Bytes::new()))
            .expect("request");
        let answer = bot.send(request).await;
        assert_eq!(answer.status, 405, "{method}");
        assert!(answer.body.is_empty());
    }
}

#[test]
fn a_slow_call_streams_keep_alives_then_its_result() {
    support::on_a_paused_clock(a_slow_call);
}

async fn a_slow_call() {
    let timing = Timing {
        call_deadline: Duration::from_secs(5),
        keep_alive: Duration::from_millis(20),
        ..broker::Timing::default()
    };
    let mut lab = Lab::with_timing(&strict_policy(1, 2), timing);
    lab.engine
        .set_launch(LaunchMode::Slow(Duration::from_millis(150)));
    let bot = Client {
        accept: BOTH,
        ..Client::new(&lab.exit_socket("green"))
    };
    let answer = bot
        .tool(
            "thread_launch",
            json!({ "projectId": "p-green", "prompt": "x" }),
        )
        .await;
    assert_eq!(answer.content_type, "text/event-stream");
    assert!(
        answer.body.starts_with(": keep-alive\n\n"),
        "{:?}",
        answer.body
    );
    assert!(answer.body.ends_with("\n\n"));
    assert!(answer.allowed().is_some(), "{answer:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_past_its_deadline_is_refused_and_a_launch_stays_spent() {
    let timing = Timing {
        call_deadline: Duration::from_millis(50),
        keep_alive: Duration::from_secs(10),
        ..broker::Timing::default()
    };
    let mut lab = Lab::with_timing(&strict_policy(1, 1), timing);
    lab.engine
        .set_launch(LaunchMode::Slow(Duration::from_secs(60)));
    let bot = Client::new(&lab.exit_socket("green"));
    let launch = json!({ "projectId": "p-green", "prompt": "x" });
    let answer = bot.tool("thread_launch", launch.clone()).await;
    assert_eq!(answer.allowed(), None);
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Unknown(Reason::Deadline))
    );
    lab.engine.set_launch(LaunchMode::Fail);
    assert_eq!(bot.tool("thread_launch", launch).await.allowed(), None);
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::Budget))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_hangs_up_on_a_stream_drops_its_call_at_the_next_keep_alive() {
    let timing = Timing {
        call_deadline: Duration::from_secs(60),
        keep_alive: Duration::from_millis(20),
        ..broker::Timing::default()
    };
    let mut lab = Lab::with_timing(&strict_policy(1, 2), timing);
    lab.engine
        .set_launch(LaunchMode::Slow(Duration::from_secs(60)));
    let socket = lab.exit_socket("green");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": "thread_launch",
                                   "arguments": { "projectId": "p-green", "prompt": "x" } } })
    .to_string();
    let mut stream = UnixStream::connect(&socket).await.expect("connect");
    let request = format!(
        "POST /mcp HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\n\
         accept: {BOTH}\r\ncontent-length: {}\r\n\r\n{body}X",
        body.len()
    );
    // One byte past the request stays unread, so hyper sees the hang-up only when it writes: the
    // case the exit leaves to the endpoint.
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut head = [0u8; 64];
    let read = support::within("the stream starts", stream.read(&mut head))
        .await
        .expect("read");
    assert!(read > 0);
    drop(stream);
    support::within("the call is dropped", async {
        while lab.engine.abandoned.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(lab.engine.launches().is_empty());
    // The launch was sent and may have happened: the log says so, and its budget stays spent.
    assert_eq!(
        lab.broker.decisions().last().map(|d| (d.asked, d.verdict)),
        Some((
            Asked::Tool(Operation::LaunchThread),
            Verdict::Unknown(Reason::Dropped)
        ))
    );
    let bot = Client::new(&socket);
    let args = json!({ "projectId": "p-green", "prompt": "x" });
    lab.engine.set_launch(LaunchMode::Succeed);
    assert!(
        bot.tool("thread_launch", args.clone())
            .await
            .allowed()
            .is_some()
    );
    assert_eq!(
        bot.tool("thread_launch", args).await.allowed(),
        None,
        "one of two was spent"
    );
}

/// Sends a launch that the engine holds, answered as JSON, and hangs up once it runs there, with
/// `trailing` written after the request.
async fn hang_up_on_json(trailing: &str) -> (HeldLaunches, Lab) {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let held = lab.engine.hold_launches();
    let socket = lab.exit_socket("green");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": "thread_launch",
                                   "arguments": { "projectId": "p-green", "prompt": "x" } } })
    .to_string();
    let mut stream = UnixStream::connect(&socket).await.expect("connect");
    let request = format!(
        "POST /mcp HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\n\
         accept: {JSON_ONLY}\r\ncontent-length: {}\r\n\r\n{body}{trailing}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    // Sooner, the exit may see the hang-up before it reads the call, and then nothing is launched.
    support::within("the launch runs", async {
        while lab.engine.launching.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    drop(stream);
    (held, lab)
}

/// The launch's verdict, once it is logged.
async fn launch_verdict(lab: &Lab) -> Verdict {
    support::within("the launch is logged", async {
        loop {
            let logged = lab
                .broker
                .decisions()
                .iter()
                .find(|d| d.asked == Asked::Tool(Operation::LaunchThread))
                .map(|d| d.verdict);
            if let Some(verdict) = logged {
                return verdict;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
}

/// A bot that hangs up cleanly on a JSON answer: the exit sees the end of its input and drops
/// the call, so the launch is logged as one that may have happened, and never finishes.
#[tokio::test(flavor = "multi_thread")]
async fn a_clean_hang_up_on_a_json_answer_drops_the_launch() {
    // Held to the end: only the hang-up ends the launch.
    let (_held, lab) = hang_up_on_json("").await;
    assert_eq!(
        launch_verdict(&lab).await,
        Verdict::Unknown(Reason::Dropped)
    );
    assert_eq!(lab.engine.abandoned.load(Ordering::SeqCst), 1);
    assert!(lab.engine.launches().is_empty());
}

/// A bot that hangs up with bytes it sent still unread: the exit does not see the hang-up until
/// it writes, so the launch runs to its end and is logged as allowed.
#[tokio::test(flavor = "multi_thread")]
async fn a_hang_up_with_unread_bytes_on_a_json_answer_lets_the_launch_finish() {
    let (held, lab) = hang_up_on_json("X").await;
    // Time for an exit that does see the hang-up to drop the launch. The wait can only miss that
    // fault, never fail on a slow machine.
    tokio::time::sleep(Duration::from_millis(250)).await;
    drop(held);
    assert_eq!(launch_verdict(&lab).await, Verdict::Allowed);
    assert_eq!(lab.engine.launches().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_keeps_the_shape_of_each_call_and_nothing_the_bot_wrote() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let bot = Client::new(&lab.exit_socket("green"));
    let secret = "SECRET-PROMPT-TEXT";
    bot.rpc(1, "initialize", json!({})).await;
    bot.tool(
        "thread_launch",
        json!({ "projectId": "p-green", "prompt": secret }),
    )
    .await;
    bot.tool(
        "thread_launch",
        json!({ "projectId": "p-blue", "prompt": secret }),
    )
    .await;
    bot.tool(secret, json!({})).await;
    bot.tool("thread_read", json!({ "threadId": secret, "x": secret }))
        .await;
    let decisions = lab.broker.decisions();
    let shapes: Vec<_> = decisions.iter().map(|d| (d.asked, d.verdict)).collect();
    assert_eq!(
        shapes,
        [
            (Asked::Initialize, Verdict::Allowed),
            (Asked::Tool(Operation::LaunchThread), Verdict::Allowed),
            (
                Asked::Tool(Operation::LaunchThread),
                Verdict::Refused(Reason::OutOfScope)
            ),
            (Asked::UnknownTool, Verdict::Refused(Reason::NotATool)),
            (
                Asked::Tool(Operation::ReadThread),
                Verdict::Refused(Reason::BadArguments)
            ),
        ]
    );
    assert!(decisions.iter().all(|d| d.bot == node::BotId::new("green")));
    assert!(!format!("{decisions:?}").contains(secret));
}

#[tokio::test(flavor = "multi_thread")]
async fn arguments_past_their_bounds_are_refused_before_the_engine() {
    let mut lab = Lab::new(&strict_policy(1, 10));
    let bot = Client::new(&lab.exit_socket("green"));
    let launch = |prompt: String, title: Option<String>| {
        let mut args = json!({ "projectId": "p-green", "prompt": prompt });
        if let Some(title) = title {
            args["title"] = json!(title);
        }
        args
    };
    let max_prompt = "é".repeat(broker::tools::MAX_PROMPT);
    let max_title = "é".repeat(broker::tools::MAX_TITLE);
    for (args, fits) in [
        (launch(max_prompt.clone(), Some(max_title.clone())), true),
        (launch(format!("{max_prompt}x"), None), false),
        (launch(String::new(), None), false),
        (launch("x".into(), Some(format!("{max_title}x"))), false),
        (launch("x".into(), Some(String::new())), false),
        (
            json!({ "projectId": "p-green", "prompt": "x", "authorization": "a".repeat(65) }),
            false,
        ),
    ] {
        let allowed = bot.tool("thread_launch", args).await.allowed().is_some();
        assert_eq!(allowed, fits);
    }
    assert_eq!(lab.engine.launches().len(), 1);
}

/// A launch the owner authorized for `bot`, as the call's arguments.
fn authorized(lab: &Lab, bot: &str, project: &str, prompt: &str) -> Value {
    let launch = broker::Launch {
        project: support::project(project),
        title: None,
        prompt: prompt.into(),
    };
    let grant = lab
        .broker
        .authorize(&node::BotId::new(bot), launch, Duration::from_secs(60))
        .expect("authorize");
    json!({ "projectId": project, "prompt": prompt, "authorization": grant.as_str() })
}

/// Every refused tool call gets the same status, headers and bytes, whatever the reason, in the
/// framing the client asked for. A launch the engine failed or did not confirm in time reads as
/// a refusal too.
#[test]
fn every_refusal_reads_the_same_in_each_framing() {
    support::on_a_paused_clock(every_refusal);
}

async fn every_refusal() {
    for accept in [JSON_ONLY, BOTH] {
        let timing = Timing {
            call_deadline: Duration::from_millis(300),
            keep_alive: Duration::from_secs(10),
            ..broker::Timing::default()
        };
        let mut lab = Lab::with_timing(&strict_policy(1, 0), timing);
        let client = |lab: &mut Lab, bot| Client {
            accept,
            ..Client::new(&lab.exit_socket(bot))
        };
        let green = client(&mut lab, "green");
        let red = client(&mut lab, "red");
        let blue = client(&mut lab, "blue");
        let launch = json!({ "projectId": "p-green", "prompt": "x" });
        let refused = |reason| Verdict::Refused(reason);
        let mut refusals = vec![
            (
                refused(Reason::NotATool),
                green.tool("thread_send", json!({})).await,
            ),
            (
                refused(Reason::BadArguments),
                green.tool("thread_read", json!({})).await,
            ),
            (
                refused(Reason::OutOfScope),
                green
                    .tool("thread_read", json!({ "threadId": "t-blue" }))
                    .await,
            ),
            (
                refused(Reason::OutOfScope),
                green
                    .tool("thread_list", json!({ "projectId": "p-blue" }))
                    .await,
            ),
            (
                refused(Reason::Budget),
                green.tool("thread_launch", launch.clone()).await,
            ),
            (
                refused(Reason::Authorization),
                green
                    .tool(
                        "thread_launch",
                        json!({ "projectId": "p-green", "prompt": "x", "authorization": "no" }),
                    )
                    .await,
            ),
            (
                refused(Reason::UnknownBot),
                red.tool("project_list", json!({})).await,
            ),
        ];

        // Blue fills its engine slots; its next call is refused as busy.
        lab.engine
            .set_launch(LaunchMode::Slow(Duration::from_secs(60)));
        let fillers: Vec<_> = (0..broker::MAX_ENGINE_CALLS_PER_BOT)
            .map(|i| {
                let args = authorized(&lab, "blue", "p-blue", &format!("filler {i}"));
                let socket = blue.socket.clone();
                tokio::spawn(async move { Client::new(&socket).tool("thread_launch", args).await })
            })
            .collect();
        support::within("blue fills its bound", async {
            while lab.engine.launching.load(Ordering::SeqCst) < broker::MAX_ENGINE_CALLS_PER_BOT {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        refusals.push((
            refused(Reason::Busy),
            blue.tool("thread_read", json!({ "threadId": "t-blue" }))
                .await,
        ));
        let late = authorized(&lab, "green", "p-green", "late");
        refusals.push((
            Verdict::Unknown(Reason::Deadline),
            green.tool("thread_launch", late).await,
        ));
        lab.engine.set_launch(LaunchMode::Fail);
        let failing = authorized(&lab, "green", "p-green", "failing");
        refusals.push((
            Verdict::Unknown(Reason::EngineFailed),
            green.tool("thread_launch", failing).await,
        ));
        for filler in fillers {
            assert_eq!(filler.await.expect("task").allowed(), None);
        }

        lab.write_policy("{");
        assert!(lab.broker.reload().is_err());
        refusals.push((
            refused(Reason::NoPolicy),
            green.tool("project_list", json!({})).await,
        ));

        let first = &refusals[0].1;
        assert_eq!(first.allowed(), None);
        for (verdict, answer) in &refusals {
            assert_eq!(
                (answer.status, &answer.headers, &answer.body),
                (first.status, &first.headers, &first.body),
                "{verdict:?} with accept {accept}"
            );
        }
        let streamed = first.content_type == "text/event-stream";
        assert_eq!(streamed, accept == BOTH, "{accept}: {first:?}");
        // The log names each reason. Blue's fillers end at their deadline, logged among these.
        let fillers = node::BotId::new("blue");
        let logged: Vec<_> = lab
            .broker
            .decisions()
            .iter()
            .filter(|d| !(d.bot == fillers && d.verdict == Verdict::Unknown(Reason::Deadline)))
            .map(|d| d.verdict)
            .collect();
        let expected: Vec<_> = refusals.iter().map(|(verdict, _)| *verdict).collect();
        assert_eq!(logged, expected);
    }
}

/// The broker bounds a message itself, for a caller that is not the exit.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_over_the_tools_bound_is_refused_without_the_exit() {
    use node::ToolsEndpoint;
    let lab = Lab::new(&strict_policy(1, 2));
    let call = |body: Vec<u8>| {
        Request::post("/mcp")
            .header("content-type", "application/json")
            .body(Bytes::from(body))
            .expect("request")
    };
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let mut padded = ping.clone().into_bytes();
    padded.resize(node::MAX_TOOLS_BODY, b' ');
    let green = node::BotId::new("green");
    let fits = lab.broker.call(&green, call(padded.clone())).await;
    assert_eq!(fits.status(), 200);
    padded.push(b' ');
    let over = lab.broker.call(&green, call(padded)).await;
    assert_eq!(over.status(), 400);
    let body = over.into_body().collect().await.expect("body").to_bytes();
    assert_eq!(body, REFUSED.as_bytes());
}
