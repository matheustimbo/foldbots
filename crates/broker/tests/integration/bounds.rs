//! The bounds: what one call may show, what one bot may hold of the engine and of the owner's
//! authorizations, and the timing a broker takes.

use crate::support;

use std::time::Duration;

use broker::gate::{MAX_LISTED, MAX_MESSAGE_TEXT, MAX_MESSAGES, MAX_SHOWN_TITLE};
use broker::{
    AuthorizeError, Launch, MAX_PENDING_AUTHORIZATIONS, Message, Reason, Role, ThreadView, Timing,
    Verdict,
};
use node::BotId;
use serde_json::{Value, json};
use support::{Client, Lab, project, strict_policy, thread};

fn own_launch(prompt: &str) -> Launch {
    Launch {
        project: project("p-green"),
        title: Some("Delegated".into()),
        prompt: prompt.into(),
    }
}

fn shown(text: Option<String>) -> Value {
    serde_json::from_str(&text.expect("allowed")).expect("json")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_shows_the_newest_messages_cut_to_their_bounds() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    let long = "é".repeat(MAX_MESSAGE_TEXT + 1);
    let messages = (0..MAX_MESSAGES + 5)
        .map(|i| Message {
            role: Role::User,
            text: format!("{i}:{long}"),
        })
        .collect();
    lab.engine.add_thread(ThreadView {
        id: thread("t-long"),
        project: project("p-green"),
        title: "é".repeat(MAX_SHOWN_TITLE + 1),
        messages,
    });
    let bot = Client::new(&lab.exit_socket("green"));
    let read = shown(
        bot.tool("thread_read", json!({ "threadId": "t-long" }))
            .await
            .allowed(),
    );
    let messages = read["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), MAX_MESSAGES);
    let first = messages[0]["text"].as_str().expect("text");
    assert!(
        first.starts_with("5:"),
        "the newest are kept: {}",
        &first[..4]
    );
    assert!(
        messages
            .iter()
            .all(|m| m["text"].as_str().map(|t| t.chars().count()) == Some(MAX_MESSAGE_TEXT))
    );
    assert_eq!(
        read["title"].as_str().map(|t| t.chars().count()),
        Some(MAX_SHOWN_TITLE)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listing_shows_at_most_its_bound_with_titles_cut() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    for (i, p) in (0..MAX_LISTED + 1)
        .map(|i| (i, "p-green"))
        .chain([(0, "p-common")])
    {
        lab.engine.add_thread(ThreadView {
            id: thread(&format!("many-{p}-{i}")),
            project: project(p),
            title: "é".repeat(MAX_SHOWN_TITLE + 1),
            messages: Vec::new(),
        });
    }
    let bot = Client::new(&lab.exit_socket("green"));
    for args in [json!({ "projectId": "p-green" }), json!({})] {
        let listed = shown(bot.tool("thread_list", args.clone()).await.allowed());
        let threads = listed["threads"].as_array().expect("threads");
        assert_eq!(threads.len(), MAX_LISTED, "{args}");
        assert!(
            threads.iter().all(|t| {
                t["title"].as_str().map(|t| t.chars().count()) <= Some(MAX_SHOWN_TITLE)
            })
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pending_authorizations_are_bounded_and_expired_ones_make_room() {
    let lab = Lab::new(&strict_policy(1, 0));
    let green = BotId::new("green");
    let day = Duration::from_secs(86_400);
    let _short = lab
        .broker
        .authorize(&green, own_launch("short"), Duration::from_millis(1))
        .expect("authorize");
    for i in 1..MAX_PENDING_AUTHORIZATIONS {
        lab.broker
            .authorize(&green, own_launch(&format!("{i}")), day)
            .expect("authorize");
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    lab.broker
        .authorize(&green, own_launch("in the expired one's place"), day)
        .expect("an expired one makes room");
    assert_eq!(
        lab.broker.authorize(&green, own_launch("over"), day),
        Err(AuthorizeError::Full)
    );
}

/// A bot with as many engine calls running as it may have gets its next one refused at once, and
/// another bot is not slowed by it.
#[test]
fn a_bot_at_its_engine_bound_does_not_delay_another() {
    support::on_four_threads(other_bot_at_the_bound);
}

async fn other_bot_at_the_bound() {
    let mut lab = Lab::new(&strict_policy(1, 100));
    let held = lab.engine.hold_launches();
    let green = lab.exit_socket("green");
    let blue = Client::new(&lab.exit_socket("blue"));
    let busy: Vec<_> = (0..broker::MAX_ENGINE_CALLS_PER_BOT)
        .map(|_| {
            let green = green.clone();
            tokio::spawn(async move {
                Client::new(&green)
                    .tool(
                        "thread_launch",
                        json!({ "projectId": "p-green", "prompt": "x" }),
                    )
                    .await
            })
        })
        .collect();
    support::within("green fills its bound", async {
        while lab
            .engine
            .launching
            .load(std::sync::atomic::Ordering::SeqCst)
            < broker::MAX_ENGINE_CALLS_PER_BOT
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;

    let read = json!({ "threadId": "t-green" });
    let over = Client::new(&green).tool("thread_read", read.clone()).await;
    assert_eq!(over.allowed(), None);
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::Busy))
    );
    // Green's launches run until the test lets them go, so a blue that waits for one of them, for
    // however long, is not answered. A short pause of blue's own that waits for nobody is not seen:
    // on a loaded machine nothing tells it from the machine.
    let read_blue = blue.tool("thread_read", json!({ "threadId": "t-blue" }));
    let other = support::within("blue's answer while green is at its bound", read_blue).await;
    assert!(other.allowed().is_some(), "{other:?}");
    assert_eq!(
        lab.engine
            .launching
            .load(std::sync::atomic::Ordering::SeqCst),
        broker::MAX_ENGINE_CALLS_PER_BOT,
        "green's launches ended before blue was answered"
    );
    drop(held);
    for call in busy {
        assert!(call.await.expect("task").allowed().is_some());
    }
    let after = Client::new(&green).tool("thread_read", read).await;
    assert!(after.allowed().is_some(), "the bound frees as calls end");
}

#[test]
fn timing_outside_its_range_is_refused_at_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("policy.json");
    std::fs::write(&path, strict_policy(1, 1).to_string()).expect("write");
    let ok = broker::Timing::default();
    for (timing, field) in [
        (
            Timing {
                keep_alive: Duration::ZERO,
                ..ok
            },
            "keep_alive",
        ),
        (
            Timing {
                keep_alive: Duration::MAX,
                ..ok
            },
            "keep_alive",
        ),
        (
            Timing {
                call_deadline: Duration::ZERO,
                ..ok
            },
            "call_deadline",
        ),
        (
            Timing {
                call_deadline: Duration::MAX,
                ..ok
            },
            "call_deadline",
        ),
        (
            Timing {
                git_deadline: Duration::ZERO,
                ..ok
            },
            "git_deadline",
        ),
        (
            Timing {
                git_deadline: Duration::MAX,
                ..ok
            },
            "git_deadline",
        ),
    ] {
        let opened = broker::Broker::open(&path, support::FakeEngine::new(), timing);
        assert_eq!(opened.err().map(|e| e.field), Some(field), "{timing:?}");
    }
    let just_over = broker::MAX_WAIT + Duration::from_nanos(1);
    let just_under = broker::MIN_WAIT - Duration::from_nanos(1);
    for wait in [just_over, just_under, Duration::from_nanos(1)] {
        for (timing, field) in [
            (
                Timing {
                    keep_alive: wait,
                    ..ok
                },
                "keep_alive",
            ),
            (
                Timing {
                    call_deadline: wait,
                    ..ok
                },
                "call_deadline",
            ),
            (
                Timing {
                    git_deadline: wait,
                    ..ok
                },
                "git_deadline",
            ),
        ] {
            let opened = broker::Broker::open(&path, support::FakeEngine::new(), timing);
            assert_eq!(opened.err().map(|e| e.field), Some(field), "{timing:?}");
        }
    }
    for wait in [broker::MIN_WAIT, broker::MAX_WAIT] {
        let edge = Timing {
            call_deadline: wait,
            git_deadline: wait,
            keep_alive: wait,
        };
        assert!(
            broker::Broker::open(&path, support::FakeEngine::new(), edge).is_ok(),
            "{edge:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authorization_too_long_for_the_clock_or_with_no_time_is_refused() {
    let lab = Lab::new(&strict_policy(1, 0));
    let green = BotId::new("green");
    assert_eq!(
        lab.broker.authorize(&green, own_launch("x"), Duration::MAX),
        Err(AuthorizeError::TooLong)
    );
    assert_eq!(
        lab.broker
            .authorize(&green, own_launch("x"), Duration::ZERO),
        Err(AuthorizeError::NoTime)
    );
    assert!(
        lab.broker
            .authorize(&green, own_launch("x"), Duration::from_nanos(1))
            .is_ok()
    );
}

/// A launch for green as its exit would hand it to the broker, answered as JSON.
fn launch_request() -> http::Request<bytes::Bytes> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": "thread_launch",
                                   "arguments": { "projectId": "p-green", "prompt": "x" } } });
    http::Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("request")
}

fn busy_refusals(lab: &Lab) -> usize {
    lab.broker
        .decisions()
        .iter()
        .filter(|d| d.verdict == Verdict::Refused(Reason::Busy))
        .count()
}

/// The bound counts what the engine is doing, not the futures the broker holds: a call dropped
/// by a hang-up or by its deadline keeps its slot while the engine's work for it goes on.
#[tokio::test(flavor = "multi_thread")]
async fn work_that_outlives_a_dropped_call_keeps_its_slot() {
    use node::ToolsEndpoint;
    let timing = Timing {
        call_deadline: Duration::from_millis(40),
        keep_alive: Duration::from_secs(10),
        ..broker::Timing::default()
    };
    let lab = Lab::with_timing(&strict_policy(1, 1000), timing);
    lab.engine
        .set_launch(support::LaunchMode::Slow(Duration::from_secs(60)));
    lab.engine.set_linger(Duration::from_millis(500));
    let green = BotId::new("green");
    // Sixteen hang-ups, each once its launch is running or refused.
    for _ in 0..16 {
        let _ = tokio::time::timeout(
            Duration::from_millis(20),
            lab.broker.call(&green, launch_request()),
        )
        .await;
    }
    // Sixteen deadlines.
    for _ in 0..16 {
        lab.broker.call(&green, launch_request()).await;
    }
    let most = lab
        .engine
        .most_live
        .load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        most <= broker::MAX_ENGINE_CALLS_PER_BOT,
        "{most} launches' work at once"
    );
    assert!(busy_refusals(&lab) > 0, "the bound never held a call back");
}

/// How a call ends before its engine answers.
#[derive(Clone, Copy, Debug)]
enum Ending {
    HangUp,
    Deadline,
    Panic,
}

/// Calls that end by a hang-up, a deadline or a panic in the engine, more of them than the
/// bound, give their slots back: the next call is not refused as busy.
#[tokio::test(flavor = "multi_thread")]
async fn a_slot_comes_back_after_a_hang_up_a_deadline_and_a_panic() {
    use node::ToolsEndpoint;
    let green = BotId::new("green");
    for ending in [Ending::HangUp, Ending::Deadline, Ending::Panic] {
        // Only the calls that must meet their deadline have one they can meet.
        let timing = Timing {
            call_deadline: match ending {
                Ending::Deadline => Duration::from_millis(40),
                _ => broker::MAX_WAIT,
            },
            keep_alive: Duration::from_secs(10),
            ..broker::Timing::default()
        };
        let lab = Lab::with_timing(&strict_policy(1, 1000), timing);
        let mode = match ending {
            Ending::Panic => support::LaunchMode::Panic,
            _ => support::LaunchMode::Slow(Duration::from_secs(60)),
        };
        lab.engine.set_launch(mode);
        for _ in 0..=broker::MAX_ENGINE_CALLS_PER_BOT {
            let (broker, bot) = (lab.broker.clone(), green.clone());
            let call = tokio::spawn(async move { broker.call(&bot, launch_request()).await });
            match ending {
                Ending::HangUp => {
                    support::within("the launch runs", async {
                        while lab
                            .engine
                            .launching
                            .load(std::sync::atomic::Ordering::SeqCst)
                            == 0
                        {
                            tokio::time::sleep(Duration::from_millis(1)).await;
                        }
                    })
                    .await;
                    call.abort();
                    assert!(call.await.is_err_and(|e| e.is_cancelled()));
                }
                Ending::Deadline => assert!(call.await.is_ok()),
                Ending::Panic => assert!(call.await.is_err_and(|e| e.is_panic())),
            }
        }
        let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
        let last = &verdicts[verdicts.len() - broker::MAX_ENGINE_CALLS_PER_BOT - 1..];
        let reason = match ending {
            Ending::Deadline => Reason::Deadline,
            _ => Reason::Dropped,
        };
        assert!(
            last.iter().all(|v| *v == Verdict::Unknown(reason)),
            "{ending:?}: {last:?}"
        );
        lab.engine.set_launch(support::LaunchMode::Succeed);
        let answer = lab.broker.call(&green, launch_request()).await;
        assert_eq!(answer.status(), 200, "{ending:?}");
        assert_eq!(
            lab.broker.decisions().last().map(|d| d.verdict),
            Some(Verdict::Allowed),
            "{ending:?}: the slots came back"
        );
    }
}

/// A launch refused as busy spends nothing: not the bot's budget, not the authorization it
/// carried.
#[test]
fn a_launch_refused_as_busy_spends_nothing() {
    support::on_four_threads(busy_launch);
}

async fn busy_launch() {
    let budget = u32::try_from(broker::MAX_ENGINE_CALLS_PER_BOT + 1).expect("fits");
    let mut lab = Lab::new(&strict_policy(1, budget));
    let held = lab.engine.hold_launches();
    let socket = lab.exit_socket("green");
    let green = Client::new(&socket);
    let granted = own_launch("granted");
    let grant = lab
        .broker
        .authorize(
            &BotId::new("green"),
            granted.clone(),
            Duration::from_secs(60),
        )
        .expect("authorize");
    let with_grant = json!({ "projectId": "p-green", "title": granted.title,
                             "prompt": granted.prompt, "authorization": grant.as_str() });
    let plain = json!({ "projectId": "p-green", "prompt": "x" });
    let busy: Vec<_> = (0..broker::MAX_ENGINE_CALLS_PER_BOT)
        .map(|_| {
            let (socket, plain) = (socket.clone(), plain.clone());
            tokio::spawn(async move { Client::new(&socket).tool("thread_launch", plain).await })
        })
        .collect();
    support::within("green fills its bound", async {
        while lab
            .engine
            .launching
            .load(std::sync::atomic::Ordering::SeqCst)
            < broker::MAX_ENGINE_CALLS_PER_BOT
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    for args in [plain.clone(), with_grant.clone()] {
        assert_eq!(green.tool("thread_launch", args).await.allowed(), None);
        assert_eq!(
            lab.broker.decisions().last().map(|d| d.verdict),
            Some(Verdict::Refused(Reason::Busy))
        );
    }
    drop(held);
    for call in busy {
        assert!(call.await.expect("task").allowed().is_some());
    }
    lab.engine.set_launch(support::LaunchMode::Succeed);
    assert!(
        green
            .tool("thread_launch", plain.clone())
            .await
            .allowed()
            .is_some(),
        "the busy launch spent the last of the budget"
    );
    assert!(
        green
            .tool("thread_launch", with_grant)
            .await
            .allowed()
            .is_some(),
        "the busy launch spent the authorization"
    );
    assert_eq!(green.tool("thread_launch", plain).await.allowed(), None);
}
