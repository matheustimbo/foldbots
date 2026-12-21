//! The owner's config read before and after a run: a value the launcher cannot prove inert stops
//! the start only when the settings ask, and what the config names or reports by the end of a run
//! that it did not at the start is reported as changed.

use std::fs;
use std::time::Duration;

use crate::lab::{Lab, finish, text, wait_for_file};

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;
const MARK: &str = r#"touch "$P/.lab-ran""#;

fn reported_lab(refuse: bool) -> Lab {
    let mut lab = Lab::new();
    lab.git_ok(&lab.project, &["config", "alias.x", "!./run $LAB_UNKNOWN"]);
    lab.settings["refuse_reported"] = serde_json::json!(refuse);
    lab
}

/// `refuse_reported` stops the start, after the report is written; without it the provider
/// runs. Either way the report names the value by key and origin.
pub fn reported_values_stop_the_start_only_when_asked() {
    let control = reported_lab(false);
    let out = control.run(&["-c", MARK]);
    assert!(out.status.success(), "control: {}", text(&out));
    assert!(
        control.project.join(".lab-ran").exists(),
        "control: the provider ran"
    );

    let lab = reported_lab(true);
    let out = lab.run(&["-c", MARK]);
    println!("  launcher: {}", out.status);
    assert_eq!(out.status.code(), Some(125), "{}", text(&out));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("refuse_reported is set"), "{stderr}");
    assert!(!lab.project.join(".lab-ran").exists(), "the provider ran");
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.private.join("protected.json")).expect("the report"))
            .expect("JSON");
    assert_eq!(
        report["reported"],
        serde_json::json!([{"key": "alias.x", "origin": "file:.git/config",
            "reason": "runs a shell line"}])
    );
    assert!(!report.to_string().contains("LAB_UNKNOWN"), "{report}");
}

/// The owner adds settings while the bot runs: the report after the run names the paths one
/// adds as changed while the bot could write them, and both new values as changed and reported,
/// with a reported value whose bytes change while its key and origin stay; the run's status is
/// the provider's.
pub fn a_config_changed_during_the_run_is_reported() {
    let lab = Lab::new();
    lab.git_ok(&lab.project, &["config", "alias.same", "!true $A"]);
    let mut child = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    lab.git_ok(&lab.project, &["config", "core.pager", "./new-pager"]);
    lab.git_ok(&lab.project, &["config", "alias.later", "!eval ./later"]);
    lab.git_ok(&lab.project, &["config", "alias.same", "!true $B"]);
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.private.join("protected.json")).expect("the report"))
            .expect("JSON");
    println!("  changed: {}", report["changed"]);
    // The alias's words are protected too, a best effort: each word that may be a path.
    let config = |path: &str, key: &str| {
        serde_json::json!({"path": path, "reason": "config",
        "key": key, "origin": "file:.git/config"})
    };
    assert_eq!(
        report["changed"],
        serde_json::json!([
            config("eval", "alias.later"),
            config("later", "alias.later"),
            config("new-pager", "core.pager")
        ])
    );
    assert_eq!(
        report["changed_reported"],
        serde_json::json!([
            {"key": "alias.later", "origin": "file:.git/config",
                "reason": "program not on the inert list"},
            {"key": "alias.same", "origin": "file:.git/config", "reason": "runs a shell line"},
            {"key": "core.pager", "origin": "file:.git/config", "reason": "runs a project file"}
        ])
    );
    let listed = report["protected"].to_string();
    assert!(
        !listed.contains("new-pager"),
        "the run's own list: {listed}"
    );
}
