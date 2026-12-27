//! What the service says and does as a process: its start-up report, and the policy reloaded on
//! SIGHUP. The test runs its own binary again as the service, with a lab engine inside.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;

use broker::{EngineError, EngineVersion};
use rustix::process::Signal;
use serde_json::json;
use support::process::*;
use support::*;

/// The program of a registration no start of this lab made.
const ELSEWHERE: &str = "/srv/old-run/gone/provider";

#[test]
fn the_service_names_what_it_cannot_prove_and_judges_the_policy_on_sighup() {
    if let Some(path) = std::env::var_os(CONFIG) {
        let engine = LabEngine::default();
        engine
            .registered
            .lock()
            .unwrap()
            .insert("gone".into(), ELSEWHERE.into());
        let refused = service::config::Refusal {
            bot: "b".into(),
            reason: "its work tree is gone".into(),
        };
        let code = service::run(&PathBuf::from(path), |_, _, _, _| async move {
            Ok((engine, vec![refused]))
        });
        std::process::exit(i32::from(code != ExitCode::SUCCESS));
    }

    let lab = Lab::new();
    lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let (mut service, lines) = Service::of(
        &lab,
        "report::the_service_names_what_it_cannot_prove_and_judges_the_policy_on_sighup",
    );
    let start = until(&lines, "ready");
    assert!(
        start
            .iter()
            .any(|l| l.contains("bot gone:") && l.contains("cannot") && l.contains(ELSEWHERE)),
        "{start:#?}"
    );
    // One that only the engine's section refuses does not run, and stops no other.
    let says = |text: &str| start.iter().any(|l| l.contains(text));
    assert!(says("bot b: refused: its work tree is gone"), "{start:#?}");
    assert!(
        says("bot a: serving at") && !says("bot b: serving"),
        "{start:#?}"
    );

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let reads = || {
        let args = json!({"threadId": "t-p-a"});
        let answer = runtime.block_on(tool(&lab.socket("a"), "thread_read", args));
        text(&answer).contains("secret of p-a")
    };
    assert!(reads(), "the control");
    let policy = lab.root.join("policy.json");
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o666)).unwrap();
    service.signal(Signal::HUP);
    until(&lines, "policy reload failed");
    assert!(!reads(), "answered on a policy others may write");

    lab.policy(2, &["a"]);
    service.signal(Signal::HUP);
    until(&lines, "policy revision 2 loaded");
    assert!(reads(), "after a good reload");

    service.signal(Signal::TERM);
    until(&lines, "stopped");
    assert!(service.0.wait().unwrap().success());
}

/// With the `app` section a node with no bot stays up, takes a reload and stops when told. Without
/// it, it ends at once.
#[test]
fn a_node_with_no_bot_stays_up_only_when_it_may_be_given_one() {
    const NAME: &str = "report::a_node_with_no_bot_stays_up_only_when_it_may_be_given_one";
    if let Some(path) = std::env::var_os(CONFIG) {
        let code = service::run(&PathBuf::from(path), |engine, _, _, _| async move {
            let version = match engine.as_str() {
                Some("incompatible") => Some(Ok(EngineVersion::Incompatible {
                    version: "0.0.1".into(),
                    why: "it is too old".into(),
                })),
                Some("silent") => Some(Err(EngineError)),
                _ => None,
            };
            let engine = LabEngine {
                version,
                ..LabEngine::default()
            };
            Ok((engine, Vec::new()))
        });
        std::process::exit(i32::from(code != ExitCode::SUCCESS));
    }

    let lab = Lab::new();
    let mut file = lab.file(Vec::new(), "http://127.0.0.1:9");
    lab.config(&file);
    let (mut service, lines) = Service::of(&lab, NAME);
    until(&lines, "no bot runs");
    assert_eq!(service.0.wait().unwrap().code(), Some(1));

    private(&lab.root.join("fb"));
    std::fs::create_dir_all(lab.root.join("owner")).unwrap();
    let mut launch = lab.bot("mould")["launch"].clone();
    for field in ["project", "private", "state"] {
        launch.as_object_mut().unwrap().remove(field);
    }
    file["app"] = json!({
        "home": lab.root.join("fb"),
        "models": {"strongest": "one", "fastest": "two"},
        "bot": {"provider": "claude-code", "launch": launch},
    });
    lab.config(&file);
    let (mut service, lines) = Service::of(&lab, NAME);
    let start = until(&lines, "ready");
    let waits = "foldbots-node: no bot runs: waiting for one from the app";
    assert!(start.iter().any(|l| l == waits), "{start:#?}");
    lab.policy(2, &["a"]);
    service.signal(Signal::HUP);
    until(&lines, "policy revision 2 loaded");
    assert!(service.0.try_wait().unwrap().is_none());
    service.signal(Signal::TERM);
    until(&lines, "stopped");
    assert!(service.0.wait().unwrap().success());

    // Where no bot can start before the node does again, it waits for none.
    for (engine, says) in [
        ("incompatible", "it is too old"),
        ("silent", "cannot be read"),
    ] {
        file["engine"] = json!(engine);
        lab.config(&file);
        let (service, lines) = Service::of(&lab, NAME);
        let start = until(&lines, "ready");
        let line = start.iter().find(|l| l.contains("no bot runs"));
        let line = line.unwrap_or_else(|| panic!("{start:#?}"));
        assert!(line.contains(says) && !line.contains("waiting"), "{line}");
        drop(service);
    }
}
