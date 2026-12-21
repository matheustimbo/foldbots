//! The gate's rules, through a real exit socket: no valid policy refuses everything, a missing
//! target looks like a forbidden one, and authorizations are single-use.

mod support;

use std::time::Duration;

use broker::{Asked, AuthorizeError, Launch, Operation, PolicyError, Reason, ThreadView, Verdict};
use node::BotId;
use serde_json::json;
use support::{Client, Lab, project, strict_policy, thread};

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
        Some(Verdict::Refused(Reason::NoPolicy))
    );
}

/// A read is checked again once the engine has the thread's content: a project revoked while it
/// was fetched keeps that content from the bot.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_is_checked_again_when_the_content_arrives() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let socket = lab.exit_socket("green");
    let hold = lab.engine.hold_next_fetch();
    let read = tokio::spawn(async move {
        Client::new(&socket)
            .tool("thread_read", json!({ "threadId": "t-green" }))
            .await
    });
    support::within("the engine answers", hold.answered)
        .await
        .expect("answered");
    let mut policy = strict_policy(2, 2);
    policy["bots"]["green"]["projects"]["p-green"] = json!(["launch"]);
    lab.write_policy(&policy.to_string());
    lab.broker.reload().expect("reload");
    hold.release.send(()).expect("release");
    let read = read.await.expect("task");
    assert_eq!(read.allowed(), None, "{read:?}");
    assert!(!read.body.contains(&support::canary("t-green")));
}

/// Starts an unfiltered listing by green, lets `change` run while the engine holds its first
/// project, then lets it finish. Returns the answer and the last verdict.
async fn list_all_while(lab: &mut Lab, change: impl FnOnce(&Lab)) -> (Option<String>, Verdict) {
    let socket = lab.exit_socket("green");
    let hold = lab.engine.hold_next_listing();
    let all =
        tokio::spawn(async move { Client::new(&socket).tool("thread_list", json!({})).await });
    support::within("the engine answers", hold.answered)
        .await
        .expect("answered");
    change(lab);
    hold.release.send(()).expect("release");
    let all = all.await.expect("task").allowed();
    let verdict = lab.broker.decisions().last().map(|d| d.verdict);
    (all, verdict.expect("logged"))
}

/// Green reads p-common, listed first, and p-green. The policy as it is after `edit`.
fn green_reads_after(edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> String {
    let mut policy = strict_policy(2, 2);
    edit(
        policy["bots"]["green"]["projects"]
            .as_object_mut()
            .expect("projects"),
    );
    policy.to_string()
}

/// A project revoked while an unfiltered listing waits on another is not asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_asks_the_engine_only_for_projects_still_readable() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let (all, verdict) = list_all_while(&mut lab, |lab| {
        lab.write_policy(&green_reads_after(|projects| {
            projects.remove("p-green");
        }));
        lab.broker.reload().expect("reload");
    })
    .await;
    let all = all.expect("allowed");
    assert!(
        all.contains("t-common") && !all.contains("t-green"),
        "{all}"
    );
    assert_eq!(verdict, Verdict::Allowed);
    assert_eq!(lab.engine.listed(), [project("p-common")]);
}

/// An unfiltered listing left with nothing it may read, whether the bot lost every project or
/// the broker lost its policy, is refused like any other, and the engine is asked for nothing
/// more. A bot with one readable project and a bot with two get the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_left_with_nothing_readable_is_refused() {
    for (readable, failed_reload) in [(2, false), (2, true), (1, false), (1, true)] {
        let mut start = strict_policy(1, 2);
        if readable == 1 {
            start["bots"]["green"]["projects"]["p-green"] = json!(["launch"]);
        }
        let mut lab = Lab::new(&start);
        let (all, verdict) = list_all_while(&mut lab, |lab| {
            if failed_reload {
                lab.write_policy("{");
            } else {
                lab.write_policy(&green_reads_after(|projects| {
                    projects.insert("p-common".into(), json!(["launch"]));
                    projects.insert("p-green".into(), json!(["launch"]));
                }));
            }
            let _ = lab.broker.reload();
        })
        .await;
        let case = format!("{readable} readable, failed reload {failed_reload}");
        assert_eq!(all, None, "{case}");
        let reason = if failed_reload {
            Reason::NoPolicy
        } else {
            Reason::OutOfScope
        };
        assert_eq!(verdict, Verdict::Refused(reason), "{case}");
        assert_eq!(lab.engine.listed(), [project("p-common")], "{case}");
    }
}

/// A bot that reads no project is refused every listing and read, as one that lost every
/// project during a listing is, and the engine is asked for nothing: a project it may only
/// launch in is not listed, and a thread it names is not looked up.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_reads_nothing_lists_and_reads_nothing() {
    let mut policy = strict_policy(1, 2);
    policy["bots"]["green"]["projects"] = json!({ "p-green": ["launch"] });
    let mut lab = Lab::new(&policy);
    lab.engine.add_thread(ThreadView {
        id: thread("t-green"),
        project: project("p-green"),
        title: "Green".into(),
        messages: Vec::new(),
    });
    let bot = Client::new(&lab.exit_socket("green"));
    assert_eq!(bot.tool("thread_list", json!({})).await.allowed(), None);
    let read = json!({ "threadId": "t-green" });
    assert_eq!(bot.tool("thread_read", read).await.allowed(), None);
    assert!(lab.engine.listed().is_empty());
    assert!(lab.engine.looked_up().is_empty());
    let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
    assert_eq!(verdicts, [Verdict::Refused(Reason::OutOfScope); 2]);
}
