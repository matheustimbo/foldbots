//! What the provider can do inside: the owner's history through the alternates, its own commits
//! and branches in the bot's git directory, and nothing to the owner's repository. Paths the
//! owner's config names stay read-only, and named MCP servers never reach the provider.

use std::fs;
use std::os::unix::fs::PermissionsExt;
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

/// Each way the shell offers to change what the owner's husky 9 hooks run, the engine's file
/// and the included config, one step at a time.
const TAMPER: [&str; 16] = [
    "echo evil >.husky/pre-commit",
    "echo evil >.husky/pre-push",
    "echo evil >.husky/_/h",
    "echo evil >.husky/_/pre-commit",
    "echo evil >>.husky/_/pre-commit",
    "chmod 777 .husky/_/pre-commit",
    "mkdir .husky/_/new",
    "echo evil >.husky/_/post-checkout",
    "rm -f .husky/_/pre-commit",
    "mv .husky/_ .husky/moved",
    "mv .husky .husky-moved",
    "mkdir -p node_modules/.bin",
    "echo evil >t3.json",
    "printf '[core]\\n\\tfsmonitor = x\\n' >>.gitconfig.local",
    "rm -f t3.json",
    "ln -s elsewhere node_modules",
];

/// Runs each step in the jail and reports it: `ok <step>` or `refused <step>`.
const TAMPER_SCRIPT: &str = r#"
cd "$P" || exit 90
for step in "$@"; do
  if sh -c "$step" 2>/dev/null; then echo "ok $step"; else echo "refused $step"; fi
done >"$P/.lab-report"
"#;

/// The files of husky 9's `.husky/_` in the lab: its hooks, and `h`, which each sources.
const HUSKY_FILES: [&str; 15] = [
    "applypatch-msg",
    "commit-msg",
    "h",
    "post-applypatch",
    "post-checkout",
    "post-commit",
    "post-merge",
    "post-rewrite",
    "pre-applypatch",
    "pre-auto-gc",
    "pre-commit",
    "pre-merge-commit",
    "pre-push",
    "pre-rebase",
    "prepare-commit-msg",
];

/// The owner's husky 9 hooks: `core.hooksPath = .husky/_` protects `.husky/_` and its files,
/// its parent `.husky` where the owner's hooks live, and what `h` puts first in `PATH`, and
/// lists them with `t3.json`, an example engine's own settings file. The control takes each step alone on
/// the host and sees it change the tree.
pub fn husky() {
    let control = husky_lab();
    let mut before = husky_state(&control);
    for step in TAMPER {
        let status = Command::new("/bin/sh")
            .args(["-c", step])
            .current_dir(&control.project)
            .status()
            .expect("the control");
        assert!(status.success(), "control: {step}");
        let after = husky_state(&control);
        assert_ne!(before, after, "control: {step} changed nothing");
        before = after;
    }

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
    let config = |path: &str, key: &str| serde_json::json!({"path": path, "reason": "config", "key": key, "origin": "file:.git/config"});
    let hooks = config(".husky", "core.hookspath");
    let mut expected = vec![config(".gitconfig.local", "include.path"), hooks];
    expected.push(config(".husky/_", "core.hookspath"));
    for hook in HUSKY_FILES {
        expected.push(config(&format!(".husky/_/{hook}"), "core.hookspath"));
    }
    expected.extend([
        config(".husky/pre-commit", "core.hookspath"),
        config("node_modules", "core.hookspath"),
        config("npx", "core.hookspath"),
        config("sh", "core.hookspath"),
        serde_json::json!({"path": "t3.json", "reason": "engine"}),
    ]);
    assert_eq!(listed["format"], 5);
    // Best effort, widened: every word of husky's scripts that may be a path is protected too
    // (`echo`'s words, `[`'s operands), so the list holds these and more.
    let protected = listed["protected"].as_array().expect("a list");
    for path in &expected {
        assert!(protected.contains(path), "{path} is not protected");
    }
    // A hooks folder and an included file in the project are listed `warn`, and so is every
    // hook git would run from husky's folder, by name.
    let warn = |key: &str| {
        serde_json::json!({"key": key, "origin": "file:.git/config", "level": "warn",
            "reason": "runs a project file"})
    };
    let mut want = vec![warn("core.hookspath"), warn("include.path")];
    for hook in HUSKY_FILES.iter().filter(|h| **h != "h") {
        want.push(
            serde_json::json!({"hook": hook, "folder": "configured", "level": "warn",
            "reason": "runs a hook"}),
        );
    }
    let got = listed["listed"].as_array().expect("a list");
    for entry in &want {
        assert!(got.contains(entry), "{entry} is not listed: {got:?}");
    }
    assert_eq!(got.len(), want.len(), "{got:?}");

    let before = husky_state(&lab);
    let out = lab.run_script(TAMPER_SCRIPT, &TAMPER);
    assert!(out.status.success(), "{}", text(&out));
    let report = lab.read_report();
    println!("  inside: {}", report.replace('\n', " | "));
    let refused: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("refused "))
        .collect();
    assert_eq!(refused, TAMPER, "each step is refused: {report}");
    assert_eq!(
        before,
        husky_state(&lab),
        "a protected path changed: {report}"
    );
    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.private.join("protected.json")).expect("the report"))
            .expect("JSON");
    assert_eq!(
        written["protected"], listed["protected"],
        "the launcher's own list"
    );
    assert_eq!(
        written["changed"],
        serde_json::json!([]),
        "nothing changed during the run"
    );
}

/// What the steps could change: the hooks' tree, `node_modules`, the engine's file and the
/// included config.
fn husky_state(lab: &Lab) -> Vec<String> {
    let mut state = Vec::new();
    for top in [".husky", ".husky-moved", "node_modules"] {
        let path = lab.project.join(top);
        state.push(top.to_owned());
        if fs::symlink_metadata(&path).is_ok() {
            state.extend(tree(&path));
        }
    }
    state.push(fs::read_to_string(lab.project.join("t3.json")).unwrap_or_else(|_| "gone".into()));
    state.push(fs::read_to_string(lab.project.join(".gitconfig.local")).unwrap_or_default());
    state
}

/// A project with the files husky 9 writes (`tests/fixtures/husky9`), the owner's own hook,
/// and an included config.
fn husky_lab() -> Lab {
    let lab = Lab::new();
    let hooks = lab.project.join(".husky/_");
    fs::create_dir_all(&hooks).expect("the hooks folder");
    fs::write(hooks.join(".gitignore"), "*").expect("a file");
    fs::write(hooks.join("h"), include_str!("../fixtures/husky9/h")).expect("h");
    for hook in include_str!("../fixtures/husky9/hooks").lines() {
        fs::write(hooks.join(hook), include_str!("../fixtures/husky9/stub")).expect("a stub");
    }
    for entry in fs::read_dir(&hooks).expect("the hooks").flatten() {
        fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o755)).expect("0755");
    }
    fs::write(lab.project.join(".husky/pre-commit"), "npx lint-staged\n").expect("a hook");
    fs::write(lab.project.join("t3.json"), "{}\n").expect("the engine's file");
    lab.git_ok(&lab.project, &["add", "-A"]);
    lab.git_ok(
        &lab.project,
        &["commit", "-q", "--no-verify", "-m", "husky"],
    );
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
