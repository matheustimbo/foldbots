//! Listings: what an unfiltered listing shows when the policy changes under it or the engine
//! fails on some of its projects, and what a bot that reads nothing gets.

use crate::support;

use broker::{Reason, ThreadView, Verdict};
use serde_json::json;
use support::{Client, Lab, project, strict_policy, thread};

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

/// An unfiltered listing shows what the engine could list among the readable projects and omits
/// the ones it failed on, and the log says the answer was partial. A named project the engine
/// fails on is refused as before.
#[tokio::test(flavor = "multi_thread")]
async fn an_unfiltered_listing_omits_the_projects_the_engine_failed_on() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    lab.engine.fail_listing_of(project("p-green"));
    let bot = Client::new(&lab.exit_socket("green"));
    let all = bot.tool("thread_list", json!({})).await.allowed();
    let all = all.expect("allowed");
    assert!(
        all.contains("t-common") && !all.contains("t-green"),
        "{all}"
    );
    let named = json!({ "projectId": "p-green" });
    assert_eq!(bot.tool("thread_list", named).await.allowed(), None);
    let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Partial(Reason::EngineFailed),
            Verdict::Refused(Reason::EngineFailed)
        ]
    );
}

/// An unfiltered listing the engine fails on for every project is the usual refusal.
#[tokio::test(flavor = "multi_thread")]
async fn an_unfiltered_listing_the_engine_fails_on_entirely_is_refused() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    lab.engine.fail_listing_of(project("p-green"));
    lab.engine.fail_listing_of(project("p-common"));
    let bot = Client::new(&lab.exit_socket("green"));
    assert_eq!(bot.tool("thread_list", json!({})).await.allowed(), None);
    let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
    assert_eq!(verdicts, [Verdict::Refused(Reason::EngineFailed)]);
    assert_eq!(lab.engine.listed().len(), 2);
}

/// An unfiltered listing whose deadline passes on one project asks the engine for no other: no
/// time is left for them.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_past_its_deadline_asks_for_no_more_projects() {
    let timing = broker::Timing {
        call_deadline: std::time::Duration::from_millis(100),
        ..broker::Timing::default()
    };
    let mut lab = Lab::with_timing(&strict_policy(1, 2), timing);
    // Held and never released.
    let _hold = lab.engine.hold_next_listing();
    let bot = Client::new(&lab.exit_socket("green"));
    assert_eq!(bot.tool("thread_list", json!({})).await.allowed(), None);
    let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
    assert_eq!(verdicts, [Verdict::Refused(Reason::Deadline)]);
    assert_eq!(lab.engine.listed(), [project("p-common")]);
}
