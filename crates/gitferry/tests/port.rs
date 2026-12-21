//! The crate behind the broker's port: places by bot and project, and the errors the broker sees.

mod support;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use broker::{BranchName, CommitId, Git, GitError, Import, ProjectId, Publish, RemoteName, Slot};
use gitferry::{Ferry, Place};
use node::BotId;
use support::Lab;

fn ferry(lab: &Lab) -> Ferry {
    let place = Place {
        bot_git_dir: lab.bot.clone(),
        owner_git_dir: lab.owner_git.clone(),
        protected: vec![".husky".into()],
        push_env: Vec::new(),
    };
    let places = HashMap::from([((BotId::new("green"), project("site")), place)]);
    Ferry::new(lab.settings(), places)
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn project(text: &str) -> ProjectId {
    ProjectId::parse(text).expect("project")
}

fn name(text: &str) -> BranchName {
    BranchName::parse(text).expect("branch")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_import_and_a_publish_through_the_port() {
    let lab = Lab::new();
    let made = lab.bot_commit("work", &[(".husky/pre-push", b"x\n")]);
    let ferry = ferry(&lab);
    let (bot, project) = (BotId::new("green"), project("site"));
    let commit = ferry
        .tip(&bot, &project, &name("work"), soon(), Slot::untracked())
        .await
        .expect("tip");
    assert_eq!(commit.as_str(), made);
    let import = Import {
        branch: name("work"),
        commit: commit.clone(),
        force: false,
    };
    let imported = ferry
        .import(&bot, &project, &import, soon(), Slot::untracked())
        .await
        .expect("import");
    assert_eq!(
        imported.touched_protected,
        vec![".husky/pre-push".to_owned()]
    );
    let held = ferry
        .imported(&bot, &project, &name("work"), soon(), Slot::untracked())
        .await;
    assert_eq!(held, Ok(Some(commit.clone())));
    let publish = |remote: &str| Publish {
        branch: name("work"),
        commit: commit.clone(),
        remote: RemoteName::parse(remote).expect("remote"),
        target: name("foldbots/green/work"),
        force: false,
    };
    let published = ferry
        .publish(
            &bot,
            &project,
            &publish("origin"),
            soon(),
            Slot::untracked(),
        )
        .await
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    let invented = ferry
        .publish(
            &bot,
            &project,
            &publish("upstream"),
            soon(),
            Slot::untracked(),
        )
        .await;
    assert_eq!(invented.map(|p| p.accepted), Err(GitError::NoRemote));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_or_project_with_no_place_is_unavailable() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let ferry = ferry(&lab);
    for (bot, wanted) in [("blue", "site"), ("green", "other")] {
        let tip = ferry
            .tip(
                &BotId::new(bot),
                &project(wanted),
                &name("work"),
                soon(),
                Slot::untracked(),
            )
            .await;
        assert_eq!(tip, Err(GitError::Unavailable), "{bot} {wanted}");
    }
    let refused = ferry
        .tip(
            &BotId::new("green"),
            &project("site"),
            &name("nothing"),
            soon(),
            Slot::untracked(),
        )
        .await;
    assert_eq!(refused, Err(GitError::NoBranch));
    let ghost = CommitId::parse(&"0".repeat(40)).expect("id");
    let import = Import {
        branch: name("work"),
        commit: ghost,
        force: false,
    };
    let failed = ferry
        .import(
            &BotId::new("green"),
            &project("site"),
            &import,
            soon(),
            Slot::untracked(),
        )
        .await;
    assert!(failed.is_err());
}
