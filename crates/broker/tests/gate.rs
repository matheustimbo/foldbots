//! The gate's rules, through a real exit socket: no valid policy refuses everything, a missing
//! target looks like a forbidden one, and authorizations are single-use.

mod support;

use std::time::Duration;

use broker::{Asked, AuthorizeError, Launch, Operation, PolicyError, Reason, Timing, Verdict};
use node::BotId;
use serde_json::json;
use support::{Client, Lab, project, strict_policy};

fn own_launch(prompt: &str) -> Launch {
    Launch {
        project: project("p-green"),
        title: Some("Delegated".into()),
        prompt: prompt.into(),
    }
}

fn in_common() -> Launch {
    Launch {
        project: project("p-common"),
        ..own_launch("in common")
    }
}

fn launch_call(launch: &Launch, authorization: &str) -> serde_json::Value {
    json!({
        "projectId": launch.project,
        "title": launch.title,
        "prompt": launch.prompt,
        "authorization": authorization,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forbidden_thread_and_a_missing_one_get_the_same_bytes_after_one_lookup_each() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let bot = Client::new(&lab.exit_socket("green"));
    let forbidden = bot
        .tool("thread_read", json!({ "threadId": "t-blue" }))
        .await;
    let missing = bot
        .tool("thread_read", json!({ "threadId": "t-nowhere" }))
        .await;
    assert_eq!(forbidden.status, missing.status);
    assert_eq!(forbidden.content_type, missing.content_type);
    assert_eq!(forbidden.body, missing.body);
    assert_eq!(
        lab.engine.looked_up(),
        [support::thread("t-blue"), support::thread("t-nowhere")]
    );
    assert!(lab.engine.fetched().is_empty(), "no content was fetched");
    // A listing of a forbidden project and of one the engine does not have are the same too,
    // and neither reaches the engine.
    let other = bot
        .tool("thread_list", json!({ "projectId": "p-blue" }))
        .await;
    let nowhere = bot
        .tool("thread_list", json!({ "projectId": "p-nowhere" }))
        .await;
    assert_eq!(other.body, nowhere.body);
    assert_eq!(other.body, forbidden.body);
    assert!(lab.engine.listed().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_valid_policy_every_tool_call_is_refused() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let bot = Client::new(&lab.exit_socket("green"));
    assert!(
        bot.tool("project_list", json!({}))
            .await
            .allowed()
            .is_some()
    );

    lab.write_policy("{ not json");
    assert!(matches!(lab.broker.reload(), Err(PolicyError::Invalid(_))));
    for (tool, args) in [
        ("project_list", json!({})),
        ("thread_list", json!({})),
        ("thread_read", json!({ "threadId": "t-green" })),
        (
            "thread_launch",
            json!({ "projectId": "p-green", "prompt": "x" }),
        ),
    ] {
        assert_eq!(bot.tool(tool, args).await.allowed(), None, "{tool}");
    }
    assert!(lab.engine.launches().is_empty());
    assert!(lab.engine.looked_up().is_empty());
    let refusals = lab
        .broker
        .decisions()
        .iter()
        .filter(|d| d.verdict == Verdict::Refused(Reason::NoPolicy))
        .count();
    assert_eq!(refusals, 4);

    // A valid file brings the bot back.
    lab.write_policy(&strict_policy(2, 2).to_string());
    assert_eq!(lab.broker.reload().ok(), Some(2));
    assert!(
        bot.tool("project_list", json!({}))
            .await
            .allowed()
            .is_some()
    );
}

/// Whether `bot` gets an answer to `project_list`, and the last verdict logged.
async fn lists(lab: &Lab, bot: &Client) -> (bool, Option<Verdict>) {
    let allowed = bot
        .tool("project_list", json!({}))
        .await
        .allowed()
        .is_some();
    (allowed, lab.broker.decisions().last().map(|d| d.verdict))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_revision_a_missing_file_and_a_changed_revision_leave_no_policy() {
    let mut lab = Lab::new(&strict_policy(5, 2));
    let bot = Client::new(&lab.exit_socket("green"));
    let refused = (false, Some(Verdict::Refused(Reason::NoPolicy)));
    assert_eq!(lists(&lab, &bot).await, (true, Some(Verdict::Allowed)));

    // An older revision on disk, read while the file is there.
    lab.write_policy(&strict_policy(4, 2).to_string());
    assert!(matches!(
        lab.broker.reload(),
        Err(PolicyError::Rollback {
            offered: 4,
            seen: 5
        })
    ));
    assert_eq!(lists(&lab, &bot).await, refused);

    // The same revision as before, back: the bot is back.
    lab.write_policy(&strict_policy(5, 2).to_string());
    assert_eq!(lab.broker.reload().ok(), Some(5));
    assert_eq!(lists(&lab, &bot).await, (true, Some(Verdict::Allowed)));

    // The same revision with other content: refused, so an edit cannot skip the revision.
    lab.write_policy(&strict_policy(5, 3).to_string());
    assert!(matches!(
        lab.broker.reload(),
        Err(PolicyError::SameRevision { revision: 5 })
    ));
    assert_eq!(lists(&lab, &bot).await, refused);

    std::fs::remove_file(lab.root.join("policy.json")).expect("remove");
    assert!(matches!(lab.broker.reload(), Err(PolicyError::Read(_))));
    assert_eq!(lists(&lab, &bot).await, refused);

    lab.write_policy(&strict_policy(6, 3).to_string());
    assert_eq!(lab.broker.reload().ok(), Some(6));
    assert_eq!(lists(&lab, &bot).await, (true, Some(Verdict::Allowed)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_the_policy_does_not_name_gets_nothing() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let stranger = Client::new(&lab.exit_socket("red"));
    assert_eq!(
        stranger.tool("project_list", json!({})).await.allowed(),
        None
    );
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::UnknownBot))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_does_not_refill_the_budget() {
    let mut lab = Lab::new(&strict_policy(1, 1));
    let bot = Client::new(&lab.exit_socket("green"));
    let launch = json!({ "projectId": "p-green", "prompt": "x" });
    assert!(
        bot.tool("thread_launch", launch.clone())
            .await
            .allowed()
            .is_some()
    );
    assert_eq!(
        bot.tool("thread_launch", launch.clone()).await.allowed(),
        None
    );
    lab.write_policy(&strict_policy(2, 1).to_string());
    lab.broker.reload().expect("reload");
    assert_eq!(bot.tool("thread_launch", launch).await.allowed(), None);
    assert_eq!(lab.engine.launches().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authorization_allows_one_launch_with_exactly_its_values() {
    // Budget 0: only an authorization can launch.
    let mut lab = Lab::new(&strict_policy(1, 0));
    let green = Client::new(&lab.exit_socket("green"));
    let blue = Client::new(&lab.exit_socket("blue"));
    let launch = own_launch("Build the report.");
    let id = lab
        .broker
        .authorize(
            &BotId::new("green"),
            launch.clone(),
            Duration::from_secs(60),
        )
        .expect("authorize");
    let id = id.as_str();

    // Another value, another target, or another bot: refused, and the grant stays.
    let mut other_value = launch.clone();
    other_value.prompt = "Delete everything.".into();
    let mut other_title = launch.clone();
    other_title.title = None;
    let other_target = Launch {
        project: project("p-common"),
        ..launch.clone()
    };
    // Blue reaches p-common too, so only the grant's bot stops it there.
    let common = lab
        .broker
        .authorize(&BotId::new("green"), in_common(), Duration::from_secs(60))
        .expect("authorize");
    assert_eq!(
        blue.tool("thread_launch", launch_call(&in_common(), common.as_str()))
            .await
            .allowed(),
        None
    );
    for (who, args) in [
        (&green, launch_call(&other_value, id)),
        (&green, launch_call(&other_title, id)),
        (&green, launch_call(&other_target, id)),
        (&blue, launch_call(&launch, id)),
        (&green, launch_call(&launch, "not-a-grant")),
    ] {
        assert_eq!(who.tool("thread_launch", args).await.allowed(), None);
    }
    assert!(lab.engine.launches().is_empty());

    // The exact one works once.
    let used = green.tool("thread_launch", launch_call(&launch, id)).await;
    assert!(used.allowed().is_some(), "{used:?}");
    let replay = green.tool("thread_launch", launch_call(&launch, id)).await;
    assert_eq!(replay.allowed(), None);
    assert_eq!(lab.engine.launches(), [(BotId::new("green"), launch)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_racing_uses_of_one_authorization_give_one_launch() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    lab.engine
        .set_launch(support::LaunchMode::Slow(Duration::from_millis(50)));
    let socket = lab.exit_socket("green");
    let launch = own_launch("once");
    let id = lab
        .broker
        .authorize(
            &BotId::new("green"),
            launch.clone(),
            Duration::from_secs(60),
        )
        .expect("authorize");
    let args = launch_call(&launch, id.as_str());
    let calls: Vec<_> = (0..6)
        .map(|_| {
            let (socket, args) = (socket.clone(), args.clone());
            tokio::spawn(async move { Client::new(&socket).tool("thread_launch", args).await })
        })
        .collect();
    let mut allowed = 0;
    for call in calls {
        allowed += usize::from(call.await.expect("task").allowed().is_some());
    }
    assert_eq!(allowed, 1);
    assert_eq!(lab.engine.launches().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_access_voids_pending_authorizations_for_that_project_for_good() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    let green = Client::new(&lab.exit_socket("green"));
    let in_green = own_launch("in green");
    let in_common = in_common();
    let green_bot = BotId::new("green");
    let day = Duration::from_secs(86_400);
    let voided = lab
        .broker
        .authorize(&green_bot, in_green.clone(), day)
        .expect("one");
    let kept = lab
        .broker
        .authorize(&green_bot, in_common.clone(), day)
        .expect("two");

    // Green loses p-green, keeps p-common.
    let mut policy = strict_policy(2, 0);
    policy["bots"]["green"]["projects"]
        .as_object_mut()
        .expect("projects")
        .remove("p-green");
    lab.write_policy(&policy.to_string());
    lab.broker.reload().expect("reload");
    // Then gets it back.
    lab.write_policy(&strict_policy(3, 0).to_string());
    lab.broker.reload().expect("reload");

    let first = green
        .tool("thread_launch", launch_call(&in_green, voided.as_str()))
        .await;
    assert_eq!(first.allowed(), None, "a voided grant stays void");
    let second = green
        .tool("thread_launch", launch_call(&in_common, kept.as_str()))
        .await;
    assert!(
        second.allowed().is_some(),
        "the other project's grant stays"
    );
    assert_eq!(lab.engine.launches(), [(green_bot, in_common)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authorization_expires_and_needs_access_to_be_made() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    let green = Client::new(&lab.exit_socket("green"));
    let launch = own_launch("late");
    let id = lab
        .broker
        .authorize(
            &BotId::new("green"),
            launch.clone(),
            Duration::from_millis(1),
        )
        .expect("authorize");
    tokio::time::sleep(Duration::from_millis(20)).await;
    let late = green
        .tool("thread_launch", launch_call(&launch, id.as_str()))
        .await;
    assert_eq!(late.allowed(), None);
    assert_eq!(
        lab.broker.decisions().last().map(|d| (d.asked, d.verdict)),
        Some((
            Asked::Tool(Operation::LaunchThread),
            Verdict::Refused(Reason::Authorization)
        ))
    );

    let mut elsewhere = own_launch("x");
    elsewhere.project = project("p-blue");
    assert_eq!(
        lab.broker
            .authorize(&BotId::new("green"), elsewhere, Duration::from_secs(60)),
        Err(AuthorizeError::NoAccess)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_open_only_to_launches_is_not_listed_or_read() {
    let mut policy = strict_policy(1, 2);
    policy["bots"]["green"]["projects"]["p-blue"] = json!(["launch"]);
    let mut lab = Lab::new(&policy);
    let bot = Client::new(&lab.exit_socket("green"));
    let all = bot
        .tool("thread_list", json!({}))
        .await
        .allowed()
        .expect("allowed");
    assert!(!all.contains("t-blue"), "{all}");
    for (tool, args) in [
        ("thread_list", json!({ "projectId": "p-blue" })),
        ("thread_read", json!({ "threadId": "t-blue" })),
    ] {
        assert_eq!(bot.tool(tool, args).await.allowed(), None, "{tool}");
    }
    assert!(!lab.engine.listed().contains(&project("p-blue")));
    let launched = bot
        .tool(
            "thread_launch",
            json!({ "projectId": "p-blue", "prompt": "x" }),
        )
        .await;
    assert!(launched.allowed().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_reload_voids_every_pending_authorization() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    let green = Client::new(&lab.exit_socket("green"));
    let launch = own_launch("after a bad file");
    let id = lab
        .broker
        .authorize(
            &BotId::new("green"),
            launch.clone(),
            Duration::from_secs(60),
        )
        .expect("authorize");
    lab.write_policy("{");
    assert!(lab.broker.reload().is_err());
    lab.write_policy(&strict_policy(2, 0).to_string());
    lab.broker.reload().expect("reload");
    let answer = green
        .tool("thread_launch", launch_call(&launch, id.as_str()))
        .await;
    assert_eq!(answer.allowed(), None);
    assert!(lab.engine.launches().is_empty());
}

/// An owner who revokes by emptying a project's access list revokes it: no reach, no pending
/// authorization, no listing.
#[tokio::test(flavor = "multi_thread")]
async fn emptying_a_projects_access_list_revokes_it() {
    let mut lab = Lab::new(&strict_policy(1, 0));
    let green = Client::new(&lab.exit_socket("green"));
    let green_bot = BotId::new("green");
    let launch = own_launch("before the revocation");
    let pending = lab
        .broker
        .authorize(&green_bot, launch.clone(), Duration::from_secs(60))
        .expect("authorize");

    let mut policy = strict_policy(2, 0);
    policy["bots"]["green"]["projects"]["p-green"] = json!([]);
    lab.write_policy(&policy.to_string());
    assert_eq!(lab.broker.reload().ok(), Some(2));

    let redeemed = green
        .tool("thread_launch", launch_call(&launch, pending.as_str()))
        .await;
    assert_eq!(
        redeemed.allowed(),
        None,
        "the pending authorization is void"
    );
    assert_eq!(
        lab.broker
            .authorize(&green_bot, launch.clone(), Duration::from_secs(60)),
        Err(AuthorizeError::NoAccess)
    );
    let projects = green
        .tool("project_list", json!({}))
        .await
        .allowed()
        .expect("allowed");
    assert!(!projects.contains("p-green"), "{projects}");
    assert!(lab.engine.launches().is_empty());
}

/// A listing is checked against the policy as it is when the engine answers: a project revoked,
/// or a reload that failed, while the engine worked keeps its threads from the bot.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_is_checked_again_when_the_engine_answers() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let socket = lab.exit_socket("green");

    // Green loses p-common, listed first, while the engine lists it.
    let hold = lab.engine.hold_next_listing();
    let all = tokio::spawn({
        let socket = socket.clone();
        async move { Client::new(&socket).tool("thread_list", json!({})).await }
    });
    support::within("the engine answers", hold.answered)
        .await
        .expect("answered");
    let mut policy = strict_policy(2, 2);
    policy["bots"]["green"]["projects"]
        .as_object_mut()
        .expect("projects")
        .remove("p-common");
    lab.write_policy(&policy.to_string());
    lab.broker.reload().expect("reload");
    hold.release.send(()).expect("release");
    let all = all.await.expect("task").allowed().expect("allowed");
    assert!(all.contains("t-green"), "{all}");
    assert!(!all.contains("t-common"), "{all}");

    // A reload fails while the engine lists p-green.
    let hold = lab.engine.hold_next_listing();
    let one = tokio::spawn({
        let socket = socket.clone();
        async move {
            Client::new(&socket)
                .tool("thread_list", json!({ "projectId": "p-green" }))
                .await
        }
    });
    support::within("the engine answers", hold.answered)
        .await
        .expect("answered");
    lab.write_policy("{");
    assert!(lab.broker.reload().is_err());
    hold.release.send(()).expect("release");
    let one = one.await.expect("task");
    assert_eq!(one.allowed(), None, "{one:?}");
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::OutOfScope))
    );
}

/// A bot with as many engine calls running as it may have gets its next one refused at once, and
/// another bot is not slowed by it.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_at_its_engine_bound_does_not_delay_another() {
    let mut lab = Lab::new(&strict_policy(1, 100));
    lab.engine
        .set_launch(support::LaunchMode::Slow(Duration::from_millis(800)));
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
    let started = std::time::Instant::now();
    let other = blue
        .tool("thread_read", json!({ "threadId": "t-blue" }))
        .await;
    assert!(other.allowed().is_some(), "{other:?}");
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "blue waited {:?}",
        started.elapsed()
    );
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
    ] {
        let opened = broker::Broker::open(&path, support::FakeEngine::new(), timing);
        assert_eq!(opened.err().map(|e| e.field), Some(field), "{timing:?}");
    }
    let longest = Timing {
        call_deadline: broker::MAX_WAIT,
        keep_alive: broker::MAX_WAIT,
    };
    assert!(broker::Broker::open(&path, support::FakeEngine::new(), longest).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authorization_too_long_for_the_clock_is_refused() {
    let lab = Lab::new(&strict_policy(1, 0));
    assert_eq!(
        lab.broker
            .authorize(&BotId::new("green"), own_launch("x"), Duration::MAX),
        Err(AuthorizeError::TooLong)
    );
}
