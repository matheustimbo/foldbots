//! The git tools through a real exit: the rule per bot, the owner's grants, and the waiting
//! requests, against a git port that records every effect.

mod support;

use std::time::Duration;

use broker::{
    Asked, BranchName, CommitId, Detail, GitAction, GitError, Import, Operation, ProjectId,
    Publish, Reason, RemoteName, Verdict,
};
use node::BotId;
use serde_json::{Value, json};
use support::{Client, FakeGit, Lab, commit};

const HOUR: Duration = Duration::from_secs(3600);

fn policy(git: Option<Value>) -> Value {
    let mut green = json!({ "launch_budget": 0, "projects": { "p-green": ["read"] } });
    if let Some(git) = git {
        green["git"] = git;
    }
    json!({ "format": 1, "revision": 1, "bots": {
        "green": green,
        "blue": { "launch_budget": 0, "projects": { "p-green": ["read"] } },
    } })
}

fn project() -> ProjectId {
    ProjectId::parse("p-green").expect("id")
}

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).expect("branch")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Approve,
    ApprovePush,
    OwnBranches,
}

impl Mode {
    fn rule(self) -> Value {
        match self {
            Mode::Approve => json!({ "mode": "approve" }),
            Mode::ApprovePush => json!({ "mode": "approve_push" }),
            Mode::OwnBranches => json!({ "mode": "own_branches", "remotes": ["origin"] }),
        }
    }
}

/// One request a bot can make, as tool arguments and as the action a grant names.
#[derive(Clone, Copy, Debug)]
enum Ask {
    Import,
    ImportForced,
    /// A branch under the bot's prefix, on a remote its rule names.
    PublishOwn,
    /// A branch outside the bot's prefix.
    PublishOther,
    /// A branch under the prefix, on a remote the rule does not name.
    PublishOwnElsewhere,
    PublishOwnForced,
}

impl Ask {
    const ALL: [Ask; 6] = [
        Ask::Import,
        Ask::ImportForced,
        Ask::PublishOwn,
        Ask::PublishOther,
        Ask::PublishOwnElsewhere,
        Ask::PublishOwnForced,
    ];

    fn tool(self) -> &'static str {
        match self {
            Ask::Import | Ask::ImportForced => "git_import",
            _ => "git_publish",
        }
    }

    fn target(self) -> &'static str {
        match self {
            Ask::PublishOther => "main",
            _ => "foldbots/green/work",
        }
    }

    fn remote(self) -> &'static str {
        match self {
            Ask::PublishOwnElsewhere => "upstream",
            _ => "origin",
        }
    }

    fn forced(self) -> bool {
        matches!(self, Ask::ImportForced | Ask::PublishOwnForced)
    }

    fn args(self, authorization: Option<&str>) -> Value {
        let mut args = json!({ "projectId": "p-green", "branch": "work", "force": self.forced() });
        if self.tool() == "git_publish" {
            args["remote"] = json!(self.remote());
            args["target"] = json!(self.target());
        }
        if let Some(id) = authorization {
            args["authorization"] = json!(id);
        }
        args
    }

    fn action(self, commit: CommitId) -> GitAction {
        match self.tool() {
            "git_import" => GitAction::Import(Import {
                branch: branch("work"),
                commit,
                force: self.forced(),
            }),
            _ => GitAction::Publish(Publish {
                branch: branch("work"),
                commit,
                remote: RemoteName::parse(self.remote()).expect("remote"),
                target: branch(self.target()),
                force: self.forced(),
            }),
        }
    }

    /// Whether `mode` lets it through with no grant.
    fn free_under(self, mode: Mode) -> bool {
        match (mode, self) {
            (Mode::Approve, _) => false,
            (Mode::ApprovePush, ask) => matches!(ask, Ask::Import),
            (Mode::OwnBranches, ask) => matches!(ask, Ask::Import | Ask::PublishOwn),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Grant {
    Absent,
    /// For exactly this request.
    Present,
    /// For the same request with another commit.
    OtherCommit,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Done,
    Waits,
    Refused,
}

fn effects(git: &FakeGit) -> usize {
    git.imports().len() + git.publishes().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rule_table_holds_for_every_mode_request_and_grant() {
    let mut rows = Vec::new();
    for mode in [Mode::Approve, Mode::ApprovePush, Mode::OwnBranches] {
        for ask in Ask::ALL {
            for grant in [Grant::Absent, Grant::Present, Grant::OtherCommit] {
                let mut lab = Lab::new(&policy(Some(mode.rule())));
                let bot = Client::new(&lab.exit_socket("green"));
                let green = BotId::new("green");
                let id = match grant {
                    Grant::Absent => None,
                    Grant::Present => Some(ask.action(commit(FakeGit::TIP))),
                    Grant::OtherCommit => Some(ask.action(commit('2'))),
                }
                .map(|action| {
                    lab.broker
                        .authorize_git(&green, project(), action, HOUR)
                        .expect("authorize")
                });
                let answer = bot
                    .tool(ask.tool(), ask.args(id.as_ref().map(|id| id.as_str())))
                    .await;
                let outcome = match answer.allowed() {
                    None => Outcome::Refused,
                    Some(text) if text.contains("awaiting_owner") => Outcome::Waits,
                    Some(_) => Outcome::Done,
                };
                let expected = match grant {
                    Grant::Present => Outcome::Done,
                    Grant::OtherCommit => Outcome::Refused,
                    Grant::Absent if ask.free_under(mode) => Outcome::Done,
                    Grant::Absent => Outcome::Waits,
                };
                let done = effects(&lab.git);
                let waiting = lab.broker.pending();
                let consistent = (outcome == Outcome::Done) == (done == 1)
                    && done <= 1
                    && (outcome == Outcome::Waits) == (waiting.len() == 1)
                    && waiting
                        .iter()
                        .all(|w| w.action == ask.action(commit(FakeGit::TIP)) && w.bot == green);
                rows.push(format!(
                    "{mode:?} {ask:?} {grant:?}: {outcome:?} (expected {expected:?}, effects \
                     {done}, waiting {})",
                    waiting.len()
                ));
                assert!(
                    outcome == expected && consistent,
                    "{}",
                    rows.last().expect("row")
                );
            }
        }
    }
    assert_eq!(rows.len(), 3 * 6 * 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_is_spent_once_and_binds_bot_target_and_force() {
    let mut lab = Lab::new(&policy(None));
    let green = Client::new(&lab.exit_socket("green"));
    let blue = Client::new(&lab.exit_socket("blue"));
    let action = Ask::PublishOwn.action(commit(FakeGit::TIP));
    let id = lab
        .broker
        .authorize_git(&BotId::new("green"), project(), action, HOUR)
        .expect("authorize");
    let with = |ask: Ask| ask.args(Some(id.as_str()));
    // Another bot, another target, another remote, or force: refused, and the grant stays.
    assert_eq!(
        blue.tool("git_publish", with(Ask::PublishOwn))
            .await
            .allowed(),
        None
    );
    for ask in [
        Ask::PublishOther,
        Ask::PublishOwnElsewhere,
        Ask::PublishOwnForced,
    ] {
        assert_eq!(
            green.tool("git_publish", with(ask)).await.allowed(),
            None,
            "{ask:?}"
        );
    }
    assert!(lab.git.publishes().is_empty());
    assert!(
        green
            .tool("git_publish", with(Ask::PublishOwn))
            .await
            .allowed()
            .is_some()
    );
    assert_eq!(
        green
            .tool("git_publish", with(Ask::PublishOwn))
            .await
            .allowed(),
        None
    );
    assert_eq!(lab.git.publishes().len(), 1);
    let refusals = lab
        .broker
        .decisions()
        .iter()
        .filter(|d| d.verdict == Verdict::Refused(Reason::Authorization))
        .count();
    assert_eq!(refusals, 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_for_one_commit_never_publishes_another() {
    let mut lab = Lab::new(&policy(None));
    let bot = Client::new(&lab.exit_socket("green"));
    let id = lab
        .broker
        .authorize_git(
            &BotId::new("green"),
            project(),
            Ask::PublishOwn.action(commit(FakeGit::TIP)),
            HOUR,
        )
        .expect("authorize");
    // The imported branch moved to another commit after the owner looked.
    lab.git.set_imported("work", Some(commit('3')));
    let answer = bot
        .tool("git_publish", Ask::PublishOwn.args(Some(id.as_str())))
        .await;
    assert_eq!(answer.allowed(), None);
    assert!(lab.git.publishes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_request_is_kept_once_bounded_and_answered_by_a_grant() {
    let mut lab = Lab::new(&policy(None));
    let bot = Client::new(&lab.exit_socket("green"));
    for _ in 0..3 {
        let answer = bot.tool("git_import", Ask::Import.args(None)).await;
        let text = answer.allowed().expect("an answer, not a refusal");
        let shown: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            shown,
            json!({ "status": "awaiting_owner", "commit": commit(FakeGit::TIP) })
        );
    }
    let waiting = lab.broker.pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].project, project());
    assert!(lab.git.imports().is_empty());
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Pending)
    );

    lab.broker
        .authorize_git(
            &BotId::new("green"),
            project(),
            waiting[0].action.clone(),
            HOUR,
        )
        .expect("authorize");
    assert!(lab.broker.pending().is_empty(), "the owner answered it");

    // Each new commit is a new request; the oldest go first.
    for n in 0..broker::MAX_PENDING_PER_BOT + 4 {
        let id = format!("{:040x}", n + 1);
        lab.git.set_tip("work", CommitId::parse(&id).expect("id"));
        bot.tool("git_import", Ask::Import.args(None)).await;
    }
    let waiting = lab.broker.pending();
    assert_eq!(waiting.len(), broker::MAX_PENDING_PER_BOT);
    let newest = Ask::Import.action(CommitId::parse(&format!("{:040x}", 20)).expect("id"));
    assert_eq!(waiting.last().map(|w| &w.action), Some(&newest));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_that_takes_the_project_away_voids_grants_and_waiting_requests() {
    let mut lab = Lab::new(&policy(None));
    let bot = Client::new(&lab.exit_socket("green"));
    bot.tool("git_import", Ask::Import.args(None)).await;
    let id = lab
        .broker
        .authorize_git(
            &BotId::new("green"),
            project(),
            Ask::PublishOwn.action(commit(FakeGit::TIP)),
            HOUR,
        )
        .expect("authorize");
    assert_eq!(lab.broker.pending().len(), 1);
    let mut revoked = policy(None);
    revoked["revision"] = json!(2);
    revoked["bots"]["green"]["projects"] = json!({});
    lab.write_policy(&revoked.to_string());
    lab.broker.reload().expect("reload");
    assert!(lab.broker.pending().is_empty());
    let mut restored = policy(None);
    restored["revision"] = json!(3);
    lab.write_policy(&restored.to_string());
    lab.broker.reload().expect("reload");
    let answer = bot
        .tool("git_publish", Ask::PublishOwn.args(Some(id.as_str())))
        .await;
    assert_eq!(answer.allowed(), None);
    assert!(lab.git.publishes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_remote_and_the_import_say_reaches_the_log_and_not_the_bot() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    let imported = bot.tool("git_import", Ask::Import.args(None)).await;
    let text = imported.allowed().expect("imported");
    assert!(!text.contains(".husky"), "{text}");
    let published = bot.tool("git_publish", Ask::PublishOwn.args(None)).await;
    let text = published.allowed().expect("published");
    assert!(!text.contains("REMOTE-CANARY"), "{text}");
    lab.git.reject_pushes();
    let rejected = bot.tool("git_publish", Ask::PublishOwn.args(None)).await;
    assert_eq!(rejected.allowed(), None);
    assert!(!rejected.body.contains("REMOTE-CANARY"));

    let decisions = lab.broker.decisions();
    let git: Vec<_> = decisions
        .iter()
        .filter(|d| {
            matches!(
                d.asked,
                Asked::Tool(Operation::ImportBranch | Operation::PublishBranch)
            )
        })
        .map(|d| (d.verdict, d.detail.clone()))
        .collect();
    let said = Some(Detail::Remote {
        said: "REMOTE-CANARY says hello".into(),
    });
    assert_eq!(
        git,
        [
            (
                Verdict::Allowed,
                Some(Detail::Imported {
                    touched_protected: vec![".husky/pre-commit".into()]
                })
            ),
            (Verdict::Allowed, said.clone()),
            (Verdict::Refused(Reason::RemoteRejected), said),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_action_the_port_could_not_finish_is_logged_as_unknown() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    lab.git.fail();
    assert_eq!(
        bot.tool("git_import", Ask::Import.args(None))
            .await
            .allowed(),
        None
    );
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Unknown(Reason::Git(GitError::Failed)))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_publish_of_a_branch_never_imported_is_refused() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    lab.git.set_imported("work", None);
    assert_eq!(
        bot.tool("git_publish", Ask::PublishOwn.args(None))
            .await
            .allowed(),
        None
    );
    assert!(lab.git.publishes().is_empty());
    assert!(lab.broker.pending().is_empty());
    assert_eq!(
        lab.broker.decisions().last().map(|d| d.verdict),
        Some(Verdict::Refused(Reason::Git(GitError::NoBranch)))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn names_outside_the_grammar_are_refused_before_the_port() {
    let mut lab = Lab::new(&policy(Some(Mode::OwnBranches.rule())));
    let bot = Client::new(&lab.exit_socket("green"));
    for (key, bad) in [
        ("branch", "../../heads/main"),
        ("branch", "x.lock"),
        ("branch", "a\u{1}b"),
        ("branch", "a..b"),
        ("target", "main@{1}"),
        ("target", "-f"),
        ("remote", "--receive-pack=x"),
        ("remote", "https://example.invalid/x"),
    ] {
        let mut args = Ask::PublishOwn.args(None);
        args[key] = json!(bad);
        assert_eq!(
            bot.tool("git_publish", args).await.allowed(),
            None,
            "{key} {bad:?}"
        );
    }
    assert_eq!(lab.git.calls(), 0);
}
