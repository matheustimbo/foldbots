//! What the provider can do inside: the owner's history through the alternates, its own commits
//! and branches in the bot's git directory, and nothing to the owner's repository. The settings'
//! `protect` paths stay read-only, and named MCP servers never reach the provider.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use crate::STORED_HEAD;
use crate::disk::tree;
use crate::lab::{Lab, Shape, nonce, text};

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

/// Each way the shell offers to change a protected file and a protected folder, one step at a
/// time: the bytes, the mode, another case of the name, a file inside, a rename, a removal and a
/// link in its place. Then a file, a link and a folder at protected paths that do not exist: the
/// link at `t3.json` fails at once because its removal was refused, so these show that the
/// filter refuses creating each kind.
const TAMPER: [&str; 12] = [
    "echo evil >t3.json",
    "echo more >>t3.json",
    "chmod 600 t3.json",
    "echo evil >T3.JSON",
    "echo evil >.engine/settings.json",
    "mkdir .engine/new",
    "mv .engine .engine-moved",
    "rm -f t3.json",
    "ln -s elsewhere t3.json",
    "echo evil >new.json",
    "ln -s elsewhere new-link",
    "mkdir new-dir",
];

/// What the bot protects in [`engine_files_stay_read_only`]: the engine's file and folder, and
/// three paths that do not exist.
const PROTECTED: [&str; 5] = ["t3.json", ".engine", "new.json", "new-link", "new-dir"];

/// A write the bot may make: the same shell, a path no setting protects.
const FREE: &str = "echo ok >free.txt";

/// Runs each step in the jail and reports it: `ok <step>` or `refused <step>`.
const TAMPER_SCRIPT: &str = r#"
cd "$P" || exit 90
for step in "$@"; do
  if sh -c "$step" 2>/dev/null; then echo "ok $step"; else echo "refused $step"; fi
done >"$P/.lab-report"
"#;

/// The settings' `protect` paths, an engine's file `t3.json` and its folder `.engine`, stay as
/// they were, and those that do not exist are not made: the filter refuses every step, whatever
/// the owner's git config says, which the launcher does not read for it. The control takes each
/// step on the host and sees it change the tree; inside, a path no setting protects is written.
pub fn engine_files_stay_read_only() {
    let control = engine_lab();
    let mut before = engine_state(&control);
    for step in TAMPER {
        let status = Command::new("/bin/sh")
            .args(["-c", step])
            .current_dir(&control.project)
            .status()
            .expect("the control");
        assert!(status.success(), "control: {step}");
        let after = engine_state(&control);
        assert_ne!(before, after, "control: {step} changed nothing");
        before = after;
    }

    let mut lab = engine_lab();
    lab.settings["protect"] = serde_json::json!(PROTECTED);
    let before = engine_state(&lab);
    let mut steps = TAMPER.to_vec();
    steps.push(FREE);
    let out = lab.run_script(TAMPER_SCRIPT, &steps);
    assert!(out.status.success(), "{}", text(&out));
    let report = lab.read_report();
    println!("  inside: {}", report.replace('\n', " | "));
    let refused: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("refused "))
        .collect();
    assert_eq!(refused, TAMPER, "each step is refused: {report}");
    assert!(report.contains(&format!("ok {FREE}\n")), "{report}");
    assert_eq!(
        before,
        engine_state(&lab),
        "a protected path changed: {report}"
    );
    assert!(lab.project.join("free.txt").is_file(), "the free write");
}

/// What the steps could change: `t3.json` (its bytes, mode and kind), `T3.JSON`, the tree of
/// `.engine` and of where it could move, and the paths that do not exist yet.
fn engine_state(lab: &Lab) -> Vec<String> {
    let mut state = Vec::new();
    for top in [".engine", ".engine-moved"] {
        let path = lab.project.join(top);
        state.push(top.to_owned());
        if fs::symlink_metadata(&path).is_ok() {
            state.extend(tree(&path));
        }
    }
    for file in ["t3.json", "T3.JSON", "new.json", "new-link", "new-dir"] {
        let path = lab.project.join(file);
        state.push(match fs::symlink_metadata(&path) {
            Err(_) => format!("{file} gone"),
            Ok(meta) if meta.is_symlink() => format!("{file} link"),
            Ok(meta) if meta.is_dir() => format!("{file} folder"),
            Ok(meta) => format!(
                "{file} {:o} {}",
                meta.permissions().mode(),
                fs::read_to_string(&path).unwrap_or_default()
            ),
        });
    }
    state
}

/// A repository with an engine's file and folder committed.
fn engine_lab() -> Lab {
    let lab = Lab::new();
    fs::create_dir(lab.project.join(".engine")).expect("the engine's folder");
    fs::write(lab.project.join(".engine/settings.json"), "{}\n").expect("a file");
    fs::write(lab.project.join("t3.json"), "{}\n").expect("the engine's file");
    fs::set_permissions(
        lab.project.join("t3.json"),
        fs::Permissions::from_mode(0o644),
    )
    .expect("0644");
    lab.git_ok(&lab.project, &["add", "-A"]);
    lab.git_ok(&lab.project, &["commit", "-q", "-m", "engine"]);
    lab
}

/// Links the owner left at or below a protected path, each with the step that writes through
/// it and the file that step reaches: the filter judges paths and follows no link, the kernel
/// follows them inside. Each row: its name, the `protect` entry, the path the launcher names,
/// the step and the file it reaches.
const LINKED: [(&str, &str, &str, &str, &str); 4] = [
    (
        "a link at a protected file",
        "t3.json",
        "t3.json",
        "echo evil >t3.json",
        "target.json",
    ),
    (
        "a link at a protected folder",
        ".engine",
        ".engine",
        "echo evil >.engine/settings.json",
        "real_engine/settings.json",
    ),
    (
        "a link above a protected file",
        "cfg/t3.json",
        "cfg",
        "echo evil >cfg/t3.json",
        "real_cfg/t3.json",
    ),
    (
        "a second hard link of a protected file",
        "t3.json",
        "t3.json",
        "echo evil >alias.json",
        "t3.json",
    ),
];

/// Lays out the project for a row of [`LINKED`].
fn linked_lab(name: &str) -> Lab {
    let lab = Lab::new();
    let p = &lab.project;
    let made = match name {
        "a link at a protected file" => fs::write(p.join("target.json"), "{}\n")
            .and_then(|()| std::os::unix::fs::symlink("target.json", p.join("t3.json"))),
        "a link at a protected folder" => fs::create_dir(p.join("real_engine"))
            .and_then(|()| fs::write(p.join("real_engine/settings.json"), "{}\n"))
            .and_then(|()| std::os::unix::fs::symlink("real_engine", p.join(".engine"))),
        "a link above a protected file" => fs::create_dir(p.join("real_cfg"))
            .and_then(|()| fs::write(p.join("real_cfg/t3.json"), "{}\n"))
            .and_then(|()| std::os::unix::fs::symlink("real_cfg", p.join("cfg"))),
        _ => fs::write(p.join("t3.json"), "{}\n")
            .and_then(|()| fs::hard_link(p.join("t3.json"), p.join("alias.json"))),
    };
    made.expect("the owner's link");
    lab
}

/// Runs `step` in the jail: the launcher's status, its standard error, and whether the provider
/// ran.
const STEP_SCRIPT: &str = r#"
cd "$P" || exit 90
sh -c "$1"
touch "$P/.lab-report"
"#;

/// A link the owner left at a protected path, above one or below a protected folder, or a second
/// hard link of a protected file, stops the start (125) with the path named, and the provider
/// never runs. The control names no protected path: the same step writes the file the link
/// reaches, through the launcher.
pub fn links_at_protected_paths_stop_the_start() {
    let mut wrong = Vec::new();
    for (name, protect, named, step, reached) in LINKED {
        let mut lab = linked_lab(name);
        let file = lab.project.join(reached);
        lab.settings["protect"] = serde_json::json!([]);
        let out = lab.run_script(STEP_SCRIPT, &[step]);
        assert!(out.status.success(), "control, {name}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(&file).unwrap_or_default(),
            "evil\n",
            "control, {name}: the step wrote nothing"
        );
        fs::write(&file, "{}\n").expect("the file as it was");
        let _ = fs::remove_file(lab.report());

        lab.settings["protect"] = serde_json::json!([protect]);
        let out = lab.run_script(STEP_SCRIPT, &[step]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let outcome = (
            out.status.code(),
            stderr.contains(&format!("{named:?}")) && stderr.contains("link"),
            fs::read_to_string(&file).unwrap_or_default(),
            lab.report().exists(),
        );
        println!("  {name}: (status, named, {reached}, provider ran) {outcome:?}");
        if outcome != (Some(125), true, "{}\n".to_owned(), false) {
            wrong.push(format!("{name}: {}", text(&out)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The names of the provider's environment, as it was started: never a value.
const ENV_NAMES: &str = r#"
tr '\0' '\n' </proc/$$/environ | sed 's/=.*//' | sort >"$P/.lab-report"
"#;

/// The provider's environment is the settings' `env`, bubblewrap's `PWD` and the entry's port
/// variable, nothing of the launcher's caller: the launcher runs with a variable the settings do
/// not name.
pub fn provider_environment() {
    let lab = Lab::new();
    let mut command = lab.launch(&["-c", ENV_NAMES]);
    command.env("LAB_CALLER_ONLY", "1");
    let out = crate::lab::finish(
        command.spawn().expect("start the launcher"),
        std::time::Duration::from_secs(120),
    );
    assert!(out.status.success(), "{}", text(&out));
    let mut want: Vec<String> = lab.settings["env"]
        .as_array()
        .expect("env")
        .iter()
        .map(|pair| pair[0].as_str().expect("a name").to_owned())
        .chain(["PWD".to_owned(), jail::PORT_ENV.to_owned()])
        .collect();
    want.sort();
    let got: Vec<String> = lab.read_report().lines().map(str::to_owned).collect();
    println!("  names: {got:?}");
    assert_eq!(got, want);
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
