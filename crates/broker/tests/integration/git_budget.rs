//! The git rule's budget per bot, the report a publish waits on, the deadline the port gets, and
//! what the owner's log shows, through a real exit.

use crate::support;

use std::time::Duration;

use broker::{Detail, GitError, Reason, Verdict};
use node::BotId;
use serde_json::json;
use support::git_rules::*;
use support::{Client, FakeGit, Lab, commit};

/// One row of the budget and report table: what the port says, and what the bot gets.
#[derive(Clone, Copy, Debug)]
enum Seen {
    /// The bot's namespace is full, and the branch is a new one.
    FullNewBranch,
    /// The bot's namespace is full, and the branch is already there.
    FullSameBranch,
    /// The bot's free imports already brought their day's bytes.
    BytesSpent,
    /// The publish brings a protected change the owner's branches lack.
    Unseen,
}

#[tokio::test(flavor = "multi_thread")]
async fn the_budget_and_the_report_hold_for_every_mode() {
    let mut rows = Vec::new();
    for mode in [Mode::Approve, Mode::ApprovePush, Mode::OwnBranches] {
        for seen in [
            Seen::FullNewBranch,
            Seen::FullSameBranch,
            Seen::BytesSpent,
            Seen::Unseen,
        ] {
            let mut rule = mode.rule();
            if mode != Mode::Approve {
                rule["max_refs"] = json!(2);
                rule["free_import_bytes_per_day"] = json!(100);
            }
            let mut lab = Lab::new(&policy(Some(rule)));
            let bot = Client::new(&lab.exit_socket("green"));
            let ask = match seen {
                Seen::Unseen => Ask::PublishOwn,
                _ => Ask::Import,
            };
            match seen {
                Seen::FullNewBranch => {
                    lab.git.set_refs(2);
                    lab.git.set_imported("work", None);
                }
                Seen::FullSameBranch => {
                    lab.git.set_refs(2);
                    lab.git.set_imported("work", Some(commit('0')));
                }
                Seen::BytesSpent => {
                    lab.git.set_bytes(100);
                    lab.git.set_tip("other", commit('2'));
                    let mut args = Ask::Import.args(None);
                    args["branch"] = json!("other");
                    let first = bot.tool("git_import", args).await;
                    assert_eq!(
                        first.allowed().is_some_and(|a| a.contains("\"imported\"")),
                        mode != Mode::Approve,
                        "{mode:?}: the first import spends the day's bytes"
                    );
                }
                Seen::Unseen => lab.git.set_unseen(&[".gitattributes"]),
            }
            let before = effects(&lab.git);
            let answer = bot.tool(ask.tool(), ask.args(None)).await;
            let outcome = match answer.allowed() {
                None => Outcome::Refused,
                Some(text) if text.contains("awaiting_owner") => Outcome::Waits,
                Some(_) => Outcome::Done,
            };
            let expected = match (mode, seen) {
                (Mode::Approve, _) | (Mode::ApprovePush, Seen::Unseen) => Outcome::Waits,
                (_, Seen::FullSameBranch) => Outcome::Done,
                _ => Outcome::Waits,
            };
            let done = effects(&lab.git) - before;
            rows.push(format!(
                "{mode:?} {seen:?}: {outcome:?} (expected {expected:?}, effects {done})"
            ));
            assert!(
                outcome == expected && (done == 1) == (outcome == Outcome::Done),
                "{}",
                rows.last().expect("row")
            );
            if let (Mode::OwnBranches, Seen::Unseen) = (mode, seen) {
                assert_eq!(
                    lab.broker.decisions().last().map(|d| d.detail.clone()),
                    Some(Some(Detail::Unseen {
                        touched_protected: vec![".gitattributes".into()]
                    })),
                    "the owner sees why it waits"
                );
            }
        }
    }
    assert_eq!(rows.len(), 3 * 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_free_import_waits_once_the_namespace_or_the_bytes_are_spent_and_a_grant_still_goes() {
    let mut rule = Mode::ApprovePush.rule();
    rule["free_import_bytes_per_day"] = json!(10);
    let mut lab = Lab::new(&policy(Some(rule)));
    let bot = Client::new(&lab.exit_socket("green"));
    lab.git.set_bytes(6);
    let imported = |answer: support::Answer| {
        answer
            .allowed()
            .is_some_and(|text| text.contains("\"imported\""))
    };
    assert!(imported(
        bot.tool("git_import", Ask::Import.args(None)).await
    ));
    assert!(
        imported(bot.tool("git_import", Ask::Import.args(None)).await),
        "6 of 10 bytes spent"
    );
    assert!(
        !imported(bot.tool("git_import", Ask::Import.args(None)).await),
        "12 of 10 bytes spent: it waits"
    );
    let id = lab
        .broker
        .authorize_git(
            &BotId::new("green"),
            project(),
            Ask::Import.action(commit(FakeGit::TIP)),
            HOUR,
        )
        .expect("authorize");
    assert!(imported(
        bot.tool("git_import", Ask::Import.args(Some(id.as_str())))
            .await
    ));
    assert!(
        !imported(bot.tool("git_import", Ask::Import.args(None)).await),
        "a granted import is not free, and does not refill the budget"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_publish_just_outside_the_prefix_waits() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    for target in [
        "foldbots/greenhouse/work",
        "foldbots/green",
        "foldbots/green-1/x",
    ] {
        let mut args = Ask::PublishOwn.args(None);
        args["target"] = json!(target);
        let answer = bot.tool("git_publish", args).await;
        assert!(
            answer
                .allowed()
                .is_some_and(|a| a.contains("awaiting_owner")),
            "{target}"
        );
    }
    assert!(lab.git.publishes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owners_log_shows_no_hidden_character_and_stays_bounded() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    let long = "p".repeat(40_000);
    let many: Vec<String> = (0..500).map(|i| format!("dir/{i}")).collect();
    let mut touched: Vec<&str> = vec!["a\u{1b}[2Jb\nc", "x\u{202e}y", long.as_str()];
    touched.extend(many.iter().map(String::as_str));
    lab.git
        .set_words(&touched, "ok\u{1b}]0;t\u{7}\u{202e}\u{2066}");
    bot.tool("git_import", Ask::Import.args(None)).await;
    bot.tool("git_publish", Ask::PublishOwn.args(None)).await;
    let details: Vec<Detail> = lab
        .broker
        .decisions()
        .into_iter()
        .filter_map(|d| d.detail)
        .collect();
    let [
        Detail::Imported { touched_protected },
        Detail::Remote { said },
    ] = details.as_slice()
    else {
        panic!("{details:?}");
    };
    assert_eq!(touched_protected[0], "a?[2Jb?c");
    assert_eq!(touched_protected[1], "x?y");
    assert_eq!(
        touched_protected[2].chars().count(),
        broker::git::MAX_REPORTED_PATH
    );
    let total: usize = touched_protected.iter().map(|p| p.chars().count()).sum();
    assert!(total <= broker::git::MAX_REPORTED_CHARS, "{total}");
    assert!(touched_protected.len() <= broker::git::MAX_REPORTED_PATHS);
    assert_eq!(said, "ok?]0;t???");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_port_gets_the_calls_deadline_and_its_answer_within_the_grace_counts() {
    let timing = broker::Timing {
        git_deadline: Duration::from_millis(300),
        ..broker::Timing::default()
    };
    let mut lab = Lab::with_timing(&policy(Some(Mode::OwnBranches.rule())), timing);
    let bot = Client::new(&lab.exit_socket("green"));
    lab.git.imports_take(Duration::from_millis(1500));
    let asked = std::time::Instant::now();
    let answer = bot.tool("git_import", Ask::Import.args(None)).await;
    assert!(
        answer.allowed().is_some_and(|a| a.contains("\"imported\"")),
        "an answer past the deadline but within the grace is the port's real outcome"
    );
    let given = lab.git.last_deadline().expect("a deadline");
    let call = Duration::from_millis(300);
    assert!(
        given >= asked + call && given < asked + call + Duration::from_secs(1),
        "{:?}",
        given.duration_since(asked)
    );
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Allowed)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deadline_the_port_met_before_any_change_is_a_refusal() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    lab.git.fail_with(GitError::Deadline);
    assert_eq!(
        bot.tool("git_import", Ask::Import.args(None))
            .await
            .allowed(),
        None
    );
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::Git(GitError::Deadline)))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_used_answers_the_request_waiting_for_it() {
    let mut lab = Lab::new(&policy(None));
    let bot = Client::new(&lab.exit_socket("green"));
    let action = Ask::Import.action(commit(FakeGit::TIP));
    let id = lab
        .broker
        .authorize_git(&BotId::new("green"), project(), action, HOUR)
        .expect("authorize");
    // The bot asks again without the grant before it uses it: the request waits again.
    bot.tool("git_import", Ask::Import.args(None)).await;
    assert_eq!(lab.broker.pending().len(), 1);
    bot.tool("git_import", Ask::Import.args(Some(id.as_str())))
        .await
        .allowed()
        .expect("imported");
    assert!(lab.broker.pending().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_git_too_old_is_its_own_outcome_not_a_missing_place() {
    for error in [GitError::OldGit, GitError::Unavailable] {
        let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
        let bot = Client::new(&lab.exit_socket("green"));
        lab.git.fail_with(error);
        assert_eq!(
            bot.tool("git_import", Ask::Import.args(None))
                .await
                .allowed(),
            None
        );
        assert_eq!(
            lab.broker.decisions().last().map(|d| d.verdict),
            Some(Verdict::Refused(Reason::Git(error)))
        );
    }
}
