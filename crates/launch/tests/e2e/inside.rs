//! What the provider can do inside: the owner's history through the alternates, its own commits
//! and branches in the bot's git directory, and nothing to the owner's repository. Paths the
//! owner's config names stay read-only, and named MCP servers never reach the provider.

use std::fs;
use std::process::Command;

use crate::STORED_HEAD;
use crate::disk::tree;
use crate::lab::{Lab, Shape, launcher, nonce, text};

const HISTORY: &str = r#"
cd "$P" || exit 90
{
  git diff-files --name-only 2>&1 | sed 's/^/stale /'
  echo "branch $(git branch --show-current)"
  git log --format='log %s' 2>&1
  echo bot >bot.txt && git add bot.txt && git commit -q -m 'bot commit' && echo committed
  git branch bot-branch && echo branched
  git log --format='after %s' 2>&1
  git status --porcelain 2>&1
} >"$P/.lab-report" 2>&1
"#;

fn history(shape: Shape, branch: &str, owner_log: &[&str]) {
    let lab = Lab::with(shape);
    let before = lab.owner_snapshot();
    let history_before = owner_history(&lab);
    let out = lab.run_script(HISTORY, &[]);
    assert!(out.status.success(), "{}", text(&out));
    let report = lab.read_report();
    println!("  inside: {}", report.replace('\n', " | "));

    assert!(report.contains(&format!("branch {branch}\n")), "{report}");
    // The copied index holds the host's inode and device numbers, which the mount does not
    // show: with the default `core.checkStat` every tracked file reads as changed.
    assert!(
        !report.contains("stale "),
        "files read as changed: {report}"
    );
    let seen: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("log "))
        .collect();
    assert_eq!(seen, owner_log, "the owner's history inside: {report}");
    assert!(
        report.contains("committed\n") && report.contains("branched\n"),
        "{report}"
    );
    let after: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("after "))
        .collect();
    assert_eq!(after.first(), Some(&"bot commit"), "{report}");

    assert_eq!(before, lab.owner_snapshot(), "the owner's git changed");
    assert_eq!(
        history_before,
        owner_history(&lab),
        "the owner's history changed"
    );
    let git = lab.bot_git();
    assert!(
        git.join("refs/heads/bot-branch").is_file(),
        "the bot's branch"
    );
    assert!(git.join(STORED_HEAD).is_file() && !git.join("HEAD").exists());
    assert!(
        lab.project.join("bot.txt").is_file(),
        "the bot's work tree write"
    );
}

fn owner_history(lab: &Lab) -> String {
    match lab.shape {
        Shape::Plain => String::new(),
        _ => lab.git_ok(&lab.project, &["log", "--all", "--format=%H %s"]),
    }
}

pub fn history_repo() {
    history(Shape::Repo, "main", &["initial"]);
}

pub fn history_linked_worktree() {
    history(Shape::LinkedWorktree, "wt", &["initial"]);
}

pub fn history_plain() {
    history(Shape::Plain, "main", &[]);
}

/// Tries to change a protected folder and a protected file, every way the shell offers.
const TAMPER: &str = r#"
cd "$P" || exit 90
for step in \
  'echo evil >.husky/_/pre-commit' \
  'echo evil >>.husky/_/pre-commit' \
  'chmod 777 .husky/_/pre-commit' \
  'mkdir .husky/_/new' \
  'echo evil >.husky/_/post-checkout' \
  'rm -f .husky/_/pre-commit' \
  'mv .husky/_ .husky/moved' \
  'mv .husky .husky-moved' \
  'echo evil >t3.json' \
  'printf "[core]\\n\\tfsmonitor = x\\n" >>.gitconfig.local' \
  'rm -f t3.json'; do
  if sh -c "$step" 2>/dev/null; then echo "ok $step"; else echo "refused $step"; fi
done >"$P/.lab-report"
"#;

/// The owner's `core.hooksPath = .husky/_` makes `.husky/_` read-only inside and puts it in the
/// list, with `t3.json`, an example engine's own settings file.
pub fn husky() {
    let control = husky_lab();
    let before = (
        husky_state(&control),
        fs::read(control.project.join("t3.json")).ok(),
    );
    let status = Command::new("/bin/sh")
        .args(["-c", TAMPER])
        .env("P", &control.project)
        .status()
        .expect("the control");
    assert!(status.success());
    let after = (
        husky_state(&control),
        fs::read(control.project.join("t3.json")).ok(),
    );
    assert_ne!(before.0, after.0, "control: the hooks did not change");
    assert_ne!(before.1, after.1, "control: t3.json did not change");

    let lab = husky_lab();
    lab.write_settings();
    let plan = Command::new(launcher())
        .arg("plan")
        .arg(&lab.settings_file)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &lab.home)
        .output()
        .expect("plan");
    assert!(plan.status.success(), "{}", text(&plan));
    let listed: serde_json::Value = serde_json::from_slice(&plan.stdout).expect("JSON");
    println!("  plan: {listed}");
    let expected = serde_json::json!({"protected": [
        {"path": ".gitconfig.local", "reason": "config", "key": "include.path",
         "value": "../.gitconfig.local", "origin": "file:.git/config"},
        {"path": ".husky/_", "reason": "config", "key": "core.hookspath", "value": ".husky/_",
         "origin": "file:.git/config"},
        {"path": "t3.json", "reason": "engine"},
    ]});
    assert_eq!(listed, expected);

    let before = (
        husky_state(&lab),
        fs::read(lab.project.join("t3.json")).ok(),
    );
    let out = lab.run_script(TAMPER, &[]);
    assert!(out.status.success(), "{}", text(&out));
    let report = lab.read_report();
    println!("  inside: {}", report.replace('\n', " | "));
    let after = (
        husky_state(&lab),
        fs::read(lab.project.join("t3.json")).ok(),
    );
    assert_eq!(before.0, after.0, "the protected hooks changed: {report}");
    assert_eq!(before.1, after.1, "t3.json changed: {report}");
    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.private.join("protected.json")).expect("the report"))
            .expect("JSON");
    assert_eq!(written, expected, "the launcher's own list");
}

/// The protected folder's tree, or that it is gone, and the included config.
fn husky_state(lab: &Lab) -> Vec<String> {
    let hooks = lab.project.join(".husky");
    let mut state = if hooks.exists() {
        tree(&hooks)
    } else {
        vec!["missing".into()]
    };
    state.push(fs::read_to_string(lab.project.join(".gitconfig.local")).unwrap_or_default());
    state
}

fn husky_lab() -> Lab {
    let lab = Lab::new();
    let hooks = lab.project.join(".husky/_");
    fs::create_dir_all(&hooks).expect("the hooks folder");
    fs::write(hooks.join("pre-commit"), "#!/bin/sh\necho owner\n").expect("a hook");
    fs::write(lab.project.join("t3.json"), "{}\n").expect("the engine's file");
    lab.git_ok(&lab.project, &["add", "-A"]);
    lab.git_ok(&lab.project, &["commit", "-q", "-m", "husky"]);
    lab.git_ok(&lab.project, &["config", "core.hooksPath", ".husky/_"]);
    fs::write(
        lab.project.join(".gitconfig.local"),
        "[user]\n\tname = owner\n",
    )
    .expect("a file");
    lab.git_ok(
        &lab.project,
        &["config", "include.path", "../.gitconfig.local"],
    );
    lab
}

const ARGS: &str = r#"
{
  for a in "$@"; do printf 'arg\t%s\n' "$a"; done
  for f in /proc/[0-9]*/cmdline; do printf 'proc\t'; tr '\0' ' ' <"$f"; echo; done
} >"$P/.lab-report"
"#;

/// An engine passes `--mcp-config <JSON>` with its own server, `t3-code` here as an example
/// name, and a bearer token. The launcher removes the named server before the jail starts, so
/// neither the provider nor anything it can read in the jail holds the token.
pub fn mcp_strip() {
    let token = nonce();
    let config = serde_json::json!({"mcpServers": {
        "t3-code": {"type": "http", "url": "http://127.0.0.1:9/mcp",
                    "headers": {"Authorization": format!("Bearer {token}")}},
        "other": {"command": "other-server"},
    }})
    .to_string();
    let args = ["--mcp-config", config.as_str(), "--model", "m"];

    let control = Lab::new();
    let out = control.run_script(ARGS, &args);
    assert!(out.status.success(), "{}", text(&out));
    let report = control.read_report();
    assert!(
        report.contains(&token),
        "control: the token did not reach the provider"
    );

    let mut lab = Lab::new();
    lab.settings["strip_mcp_servers"] = serde_json::json!(["t3-code"]);
    let out = lab.run_script(ARGS, &args);
    assert!(out.status.success(), "{}", text(&out));
    let report = lab.read_report();
    let given: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("arg\t"))
        .collect();
    println!("  provider's arguments: {given:?}");
    assert!(
        !report.contains(&token),
        "the token reached the jail: {report}"
    );
    assert!(
        !report.contains("t3-code"),
        "the server reached the jail: {report}"
    );
    assert_eq!(given.len(), 4, "{given:?}");
    assert_eq!(
        (given[0], given[2], given[3]),
        ("--mcp-config", "--model", "m")
    );
    let kept: serde_json::Value = serde_json::from_str(given[1]).expect("JSON");
    assert_eq!(
        kept,
        serde_json::json!({"mcpServers": {"other": {"command": "other-server"}}})
    );

    // A config the launcher cannot read, such as a file path, or a flag with no value it
    // parsed, stops it before anything starts.
    for (given, said) in [
        (
            ["--mcp-config", "/nonexistent/config.json"],
            "is a --mcp-config value that is not an inline JSON object",
        ),
        (
            ["--mcp-config", "--"],
            "is --mcp-config with no value after it",
        ),
    ] {
        let _ = fs::remove_file(lab.report());
        let out = lab.run_script(ARGS, &given);
        assert_eq!(out.status.code(), Some(125), "{}", text(&out));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(said),
            "{}",
            text(&out)
        );
        assert!(!lab.report().exists(), "the provider ran: {given:?}");
    }
}
