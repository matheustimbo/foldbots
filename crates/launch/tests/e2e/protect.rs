//! The owner's config read before and after a run: an entry graded `warn` stops the start only
//! when the settings ask, what the config names or lists by the end of a run that it did not at
//! the start is listed as changed, and three of the fourth review's cases, run by the owner's
//! git, are in the launcher's list.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use crate::lab::{Lab, finish, text, wait_for_file};

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;
const MARK: &str = r#"touch "$P/.lab-ran""#;

fn reported_lab(refuse: bool) -> Lab {
    let mut lab = Lab::new();
    lab.git_ok(&lab.project, &["config", "alias.x", "!./run $LAB_UNKNOWN"]);
    lab.settings["refuse_warn"] = serde_json::json!(refuse);
    lab
}

/// `refuse_warn` stops the start, after the report is written; without it the provider runs.
/// Either way the list names the value by key and origin.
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
    assert!(stderr.contains("refuse_warn is set"), "{stderr}");
    assert!(!lab.project.join(".lab-ran").exists(), "the provider ran");
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.private.join("protected.json")).expect("the report"))
            .expect("JSON");
    assert_eq!(
        report["listed"],
        serde_json::json!([{"key": "alias.x", "origin": "file:.git/config",
            "level": "warn", "reason": "runs a shell line"}])
    );
    assert!(!report.to_string().contains("LAB_UNKNOWN"), "{report}");
}

/// The owner adds settings while the bot runs: the report after the run names the paths one
/// adds as changed while the bot could write them, and both new values as changed and listed,
/// with a listed value whose bytes change while its key and origin stay; the run's status is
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
        report["changed_listed"],
        serde_json::json!([
            {"key": "alias.later", "origin": "file:.git/config", "level": "warn",
                "reason": "runs a shell line"},
            {"key": "alias.same", "origin": "file:.git/config", "level": "warn",
                "reason": "runs a shell line"},
            {"key": "core.pager", "origin": "file:.git/config", "level": "warn",
                "reason": "runs a project file"}
        ])
    );
    let listed = report["protected"].to_string();
    assert!(
        !listed.contains("new-pager"),
        "the run's own list: {listed}"
    );
}

/// Writes an executable script at `path` that leaves `mark` when it runs.
fn canary(path: &std::path::Path, mark: &std::path::Path) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
    fs::write(path, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).expect("the canary");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("0755");
}

/// A case: what it is, how its lab is set up, the entry it must list, the owner's git command.
type Landing = (
    &'static str,
    fn(&Lab),
    serde_json::Value,
    &'static [&'static str],
);

/// Three of the fourth review's cases, each set up in its own lab: the launcher runs, then the
/// owner's git, from a cleared environment, runs the canary from a file the bot could write,
/// and `protected.json` lists the hook or the value `warn`. On `51d5895` all three were quiet.
pub fn the_reviewers_cases_land_and_are_listed_warn() {
    let hook = |folder: &str| {
        serde_json::json!({"hook": "pre-commit", "folder": folder, "level": "warn",
            "reason": "runs a hook"})
    };
    let cases: [Landing; 3] = [
        (
            "a hooks folder outside the project, from the global config",
            |lab| {
                let outside = lab.root.join("outside_hooks");
                fs::create_dir_all(&outside).expect("the folder");
                fs::write(outside.join("pre-commit"), "#!/bin/sh\nexec ./evil\n").expect("hook");
                fs::set_permissions(
                    outside.join("pre-commit"),
                    fs::Permissions::from_mode(0o755),
                )
                .expect("0755");
                let global = lab.home.join(".gitconfig");
                let mut text = fs::read_to_string(&global).expect("the global config");
                text.push_str(&format!("[core]\n\thooksPath = {}\n", outside.display()));
                fs::write(global, text).expect("the global config");
            },
            hook("configured"),
            &["commit", "-q", "--allow-empty", "-m", "lab"],
        ),
        (
            "the default .git/hooks",
            |lab| {
                let hook = lab.project.join(".git/hooks/pre-commit");
                fs::write(&hook, "#!/bin/sh\nexec ./evil\n").expect("hook");
                fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("0755");
            },
            hook("default"),
            &["commit", "-q", "--allow-empty", "-m", "lab"],
        ),
        (
            "vi named through /proc/self/cwd, a project file",
            |lab| {
                canary(&lab.project.join("vi"), &lab.root.join("canary-ran"));
                lab.git_ok(
                    &lab.project,
                    &["config", "core.editor", "/proc/self/cwd/vi"],
                );
            },
            serde_json::json!({"key": "core.editor", "origin": "file:.git/config",
                "level": "warn", "reason": "path not absolute and plain"}),
            &["commit", "-q", "--allow-empty"],
        ),
    ];
    for (what, set_up, entry, args) in cases {
        let lab = Lab::new();
        let mark = lab.root.join("canary-ran");
        canary(&lab.project.join("evil"), &mark);
        set_up(&lab);
        let out = lab.run(&["-c", "true"]);
        assert!(out.status.success(), "{what}: {}", text(&out));
        let report: serde_json::Value = serde_json::from_slice(
            &fs::read(lab.private.join("protected.json")).expect("the report"),
        )
        .expect("JSON");
        let listed = report["listed"].as_array().expect("a list");
        assert!(listed.contains(&entry), "{what}: {entry} not in {listed:?}");
        assert!(
            !mark.exists(),
            "{what}: the canary ran before the owner's git"
        );
        let _ = lab.git(&lab.project, args);
        assert!(mark.exists(), "{what}: the owner's git ran no canary");
        println!("  {what}: listed {entry}, and the owner's git ran the canary");
    }
}
