//! The real broker with the real ferry behind it, each with every default, imports a commit: the
//! broker's deadline for a git call leaves the ferry the time its own limits ask for.

mod support;

use std::collections::HashMap;
use std::time::Duration;

use broker::{Detail, Timing, Verdict};
use gitferry::{Ferry, Limits, Settings};
use support::Lab;
use support::wired::import;

#[tokio::test(flavor = "multi_thread")]
async fn the_real_broker_and_the_real_ferry_with_every_default_import_a_commit() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let settings = Settings {
        limits: Limits::DEFAULT,
        ..lab.settings()
    };
    let broker = lab.wired(r#"{"mode":"approve_push"}"#, settings, Timing::default());
    let decision = import(&broker, "work").await;
    assert_eq!(decision.verdict, Verdict::Allowed, "{decision:?}");
    assert!(matches!(decision.detail, Some(Detail::Imported { .. })));
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

#[test]
fn a_call_deadline_too_short_for_the_owners_side_is_refused() {
    let lab = Lab::new();
    let settings = Settings {
        limits: Limits::DEFAULT,
        ..lab.settings()
    };
    let short =
        Limits::DEFAULT.owner_time + gitferry::limits::CHECKS_MARGIN - Duration::from_millis(1);
    assert!(Ferry::new(settings.clone(), HashMap::new(), short).is_err());
    let enough = short + Duration::from_millis(1);
    assert!(Ferry::new(settings, HashMap::new(), enough).is_ok());
}

#[test]
fn a_protected_path_that_climbs_is_refused_when_the_port_is_built() {
    let lab = Lab::new();
    let place = |protected: &str| {
        let place = gitferry::Place {
            bot_git_dir: lab.bot.clone(),
            owner_git_dir: lab.owner_git.clone(),
            protected: vec![".husky".into(), protected.into()],
            push_env: Vec::new(),
        };
        let site = broker::ProjectId::parse("site").expect("project");
        HashMap::from([((node::BotId::new("green"), site), place)])
    };
    let deadline = Duration::from_secs(120);
    for climbing in ["x/../y", "..", "a\\..\\b"] {
        let built = Ferry::new(lab.settings(), place(climbing), deadline);
        assert!(
            matches!(&built, Err(gitferry::Unfit::Climbs { path }) if path == climbing),
            "{climbing:?}"
        );
    }
    for plain in ["./.husky", ".github//workflows/", "a..b"] {
        assert!(
            Ferry::new(lab.settings(), place(plain), deadline).is_ok(),
            "{plain:?}"
        );
    }
}
