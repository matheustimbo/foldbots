//! A node with no wall, whole: the service, the program it registers with a lab engine, the launcher that
//! program starts, and a stand-in for the provider. It needs no bubblewrap, no FUSE and no user namespace, so
//! it runs wherever `cargo test` does.
//!
//! This binary is also the launcher (`run`, `open` and what they start) and, with a configuration named
//! in its environment, the service.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "support/mod.rs"]
mod support;

use std::io::{BufRead, BufReader, Lines, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use service::Node;
use support::app::App;
use support::process::{CONFIG, Service, until};
use support::*;

/// Stands for the engine's session, in what the engine has around it and in what it sends.
const TOKEN: &str = "LAB-MADE-UP-SESSION-0123456789";
const HANG_ON: Duration = Duration::from_secs(30);

/// Writes down what it was given, and does what each line says by a word of it.
const PROVIDER: &str = r#"#!/bin/sh
tr '\0' '\n' </proc/$$/environ >seen-env
printf '%s\n' "$@" >seen-args
while read -r line; do
  case "$line" in
    *initialize*) ;;
    *leave-one*) setsid sh -c 'trap "" TERM HUP; exec sleep 600' </dev/null >/dev/null 2>&1 & echo left ;;
    *) echo hello >hello.txt; echo "I am in $(pwd)" ;;
  esac
done
"#;

type Test = (&'static str, fn());

const TESTS: &[Test] = &[
    ("a_bot_works_and_its_stop_leaves_nothing", a_bot_works),
    ("a_bot_from_the_app_works_too", a_bot_from_the_app),
    (
        "a_bot_starts_again_when_a_hidden_file_links_to_its_folder",
        a_linked_folder,
    ),
    (
        "a_bot_that_has_its_folder_waits_for_no_look",
        a_look_that_fails,
    ),
    ("a_jail_that_cannot_start_stays_an_error", a_broken_jail),
    ("the_service_says_that_it_has_no_wall", the_service_says),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some("run" | "open" | "keep" | "inner") = args.first().map(String::as_str) {
        launch::cli::main()
    }
    if let Some(path) = std::env::var_os(CONFIG) {
        return service::run(Path::new(&path), |_, _, _, _| async {
            Ok((LabEngine::default(), Vec::new()))
        });
    }
    let filters: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let chosen = TESTS.iter().filter(|(name, _)| {
        filters.is_empty() || filters.iter().any(|f| name.contains(f.as_str()))
    });
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in chosen {
        if args.iter().any(|a| a == "--list") {
            println!("{name}: test");
            continue;
        }
        let ok = std::panic::catch_unwind(test).is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        *(if ok { &mut passed } else { &mut failed }) += 1;
    }
    let result = if failed == 0 { "ok" } else { "FAILED" };
    println!("test result: {result}. {passed} passed; {failed} failed");
    ExitCode::from(u8::from(failed > 0))
}

fn program(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

/// `file` with no wall, its launcher this binary and its provider the stand-in.
fn open(lab: &Lab, file: &mut Value) {
    walled(lab, file);
    file["wall"] = json!("none");
    file.as_object_mut().unwrap().remove("upstream");
    let bots = file["bots"].as_array().unwrap().len();
    for number in 0..=bots {
        let bot = match number {
            0 if file.get("app").is_none() => continue,
            0 => &mut file["app"]["bot"],
            _ => &mut file["bots"][number - 1],
        };
        let launch = bot["launch"].as_object_mut().unwrap();
        launch.remove("tools");
        launch.insert("home".into(), json!(lab.root));
        launch.insert(
            "env".into(),
            json!([["PATH", "/usr/bin:/bin:/the/owners/own"]]),
        );
    }
}

/// `file` with a wall, its launcher this binary and its provider the stand-in.
fn walled(lab: &Lab, file: &mut Value) {
    let programs = lab.root.join("programs");
    private(&programs);
    let (launcher, provider) = (programs.join("launcher"), programs.join("claude"));
    std::fs::copy(std::env::current_exe().unwrap(), &launcher).unwrap();
    std::fs::set_permissions(&launcher, PermissionsExt::from_mode(0o700)).unwrap();
    program(&provider, PROVIDER);
    file["launcher"] = json!(launcher);
    let label = json!(lab.root);
    for bot in file["bots"].as_array_mut().unwrap() {
        bot["launch"]["provider"] = json!(provider);
        bot["launch"]["label"] = label.clone();
    }
    if let Some(app) = file.get_mut("app") {
        app["bot"]["launch"]["provider"] = json!(provider);
        app["bot"]["launch"]["label"] = label;
    }
}

/// A session as an engine starts one: in the bot's folder, with its own secrets around it and its tool server
/// among the arguments.
struct Session {
    child: Child,
    input: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.input = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn of(program: &Path, folder: &Path) -> Session {
        let servers = json!({"mcpServers": {"engine-tools": {"type": "http", "url": "http://127.0.0.1:1/mcp",
            "headers": {"Authorization": format!("Bearer {TOKEN}")}}}});
        let mut child = Command::new(program)
            .args(["--output-format", "stream-json", "--verbose"])
            .args(["--input-format", "stream-json", "--mcp-config"])
            .arg(servers.to_string())
            .current_dir(folder)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ENGINE_SESSION", TOKEN)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut session = Session {
            input: child.stdin.take(),
            child,
            lines,
        };
        // What an engine sends first. The stand-in says nothing to it.
        session.send(&json!({"type": "control_request", "request_id": "1",
                             "request": {"subtype": "initialize"}}));
        session
    }

    fn send(&mut self, line: &Value) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn say(&mut self, text: &str) -> String {
        self.send(&json!({"type": "user", "parent_tool_use_id": null,
                          "message": {"role": "user", "content": text}}));
        self.lines.next().expect("an answer").unwrap()
    }

    fn signal(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.child), signal).unwrap();
    }
}

/// The processes that run with this lab's label, by the environment each was started with.
fn labelled(lab: &Lab) -> Vec<i32> {
    let mark = format!("{}={}", launch::settings::LABEL_ENV, lab.root.display());
    let all = std::fs::read_dir("/proc").unwrap().flatten();
    let numbers = all.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    numbers
        .filter(|pid| {
            let env = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
            env.split(|b| *b == 0).any(|pair| pair == mark.as_bytes()) && runs(*pid)
        })
        .collect()
}

/// A bot whose program is `program` works in `folder` as the owner would, and nothing of it outlives a stop, or a
/// kill, of what the engine started.
fn works(lab: &Lab, program: &Path, folder: &Path) {
    for signal in [Signal::TERM, Signal::KILL] {
        let mut session = Session::of(program, folder);
        assert_eq!(session.say("hi"), format!("I am in {}", folder.display()));
        assert_eq!(
            std::fs::read_to_string(folder.join("hello.txt")).unwrap(),
            "hello\n"
        );
        assert_eq!(session.say("leave-one"), "left");
        // A process shows no environment for the moment in which it becomes another program.
        assert!(within(HANG_ON, || labelled(lab).len() >= 3), "the control");
        session.signal(signal);
        assert!(
            within(HANG_ON, || labelled(lab).is_empty()),
            "{signal:?}: {:?}",
            labelled(lab)
        );
    }
    let env = std::fs::read_to_string(folder.join("seen-env")).unwrap();
    let args = std::fs::read_to_string(folder.join("seen-args")).unwrap();
    for (what, text) in [("environment", &env), ("arguments", &args)] {
        assert!(
            !text.contains(TOKEN),
            "the engine's session is in the {what}"
        );
        assert!(
            !text.contains("lab-key"),
            "a key of FoldBots' is in the {what}"
        );
    }
    let mut names: Vec<&str> = env
        .lines()
        .filter_map(|l| Some(l.split_once('=')?.0))
        .collect();
    names.sort_unstable();
    names.dedup();
    // The shell that is the stand-in adds these three.
    names.retain(|name| !["OLDPWD", "SHLVL", "_"].contains(name));
    assert_eq!(names, ["FOLDBOTS_LAUNCH_LABEL", "HOME", "PATH", "PWD"]);
    assert!(
        env.contains(&format!("HOME={}\n", lab.root.display())),
        "{env}"
    );
    assert!(
        env.contains("PATH=/usr/bin:/bin:/the/owners/own\n"),
        "{env}"
    );
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn a_bot_works() {
    let lab = Lab::new();
    let mut file = lab.file(vec![lab.bot("a")], "http://127.0.0.1:9");
    open(&lab, &mut file);
    let engine = LabEngine::default();
    let node = runtime()
        .block_on(Node::start(lab.config(&file), engine.clone()))
        .unwrap();
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    assert!(
        node.warnings().iter().any(|w| w.contains("no wall")),
        "{:?}",
        node.warnings()
    );
    assert!(
        !lab.socket("a").exists(),
        "an exit, with no wall to need one"
    );
    works(&lab, &engine.registered()["a"], &lab.root.join("a-project"));
}

fn a_bot_from_the_app() {
    let mut app = App::new(&[]);
    let mut file = app.file.clone();
    open(&app.lab, &mut file);
    app.file = file;
    let engine = LabEngine::default();
    let runtime = runtime();
    let folder = app.folder("site");
    let places = app.places("m");
    let mut node = runtime.block_on(app.start(&engine));
    let made = runtime.block_on(node.make(app.ask_in("m", &folder)));
    made.expect("the bot is made");
    runtime.block_on(node.keep("m", 1)).expect("and kept");
    works(&app.lab, &engine.registered()["m"], &folder);
    runtime.block_on(node.stop("m", 1)).expect("it is stopped");
    assert!(!engine.registered().contains_key("m"), "and can be started");
    runtime
        .block_on(node.forget("m", 1))
        .expect("it is forgotten");
    assert!(!engine.registered().contains_key("m") && !places.exists());
    assert!(folder.join("hello.txt").exists(), "what it made stays");
}

/// Tools that a bot runs in its folder leave links to it in the owner's hidden files: mise and pnpm do. A
/// bot with no wall could write there anyway, so they do not keep it from its own folder. A folder that is
/// new to a bot stays refused, with a wall or without.
fn a_linked_folder() {
    let mut app = App::new(&[]);
    let mut file = app.file.clone();
    open(&app.lab, &mut file);
    app.file = file;
    let engine = LabEngine::default();
    let runtime = runtime();
    let (kept, held, other) = (app.folder("kept"), app.folder("held"), app.folder("other"));
    app.kept("k", &kept);
    // Asked for, and not kept yet: its folder is still new to it.
    app.kept("h", &held);
    app.write("h", &app.text("h", &held, "asksToSend", &json!("held")));
    let tool = app.lab.root.join(".local/state/tool");
    std::fs::create_dir_all(&tool).unwrap();
    for (name, to) in [("kept", &kept), ("held", &held), ("other", &other)] {
        std::os::unix::fs::symlink(to, tool.join(name)).unwrap();
    }
    let mut node = runtime.block_on(app.start(&engine));
    let refused: Vec<&str> = node.refused().iter().map(|no| no.bot.as_str()).collect();
    assert_eq!(refused, ["h"]);
    assert!(node.refused()[0].reason.contains("a hidden file"));
    works(&app.lab, &engine.registered()["k"], &kept);
    let made = runtime.block_on(node.make(app.ask_in("m", &other)));
    let no = made.expect_err("a folder that is new to a bot").to_string();
    assert!(no.contains("a hidden file"), "{no}");
}

/// Where the hidden files lead is never known: the bot that goes to another folder waits for it, and the one
/// that has its folder, which comes after it, does not.
fn a_look_that_fails() {
    let mut app = App::new(&[]);
    let mut file = app.file.clone();
    open(&app.lab, &mut file);
    app.file = file;
    std::fs::create_dir_all(app.lab.root.join(".local/state")).unwrap();
    let (before, after) = (app.folder("before"), app.folder("after"));
    let was = json!({"changing": {"before": {"generation": 1, "folder": before, "made": false,
                                             "publishes": "asksToSend"}}});
    let mut changing: Value =
        serde_json::from_str(&app.text("b", &after, "asksToSend", &was)).unwrap();
    changing["now"]["generation"] = json!(2);
    app.kept("b", &before);
    app.write("b", &changing.to_string());
    app.kept("k", &app.folder("kept"));
    let mut config = app.config();
    config.app.as_mut().unwrap().looks.entries = 0;
    let engine = LabEngine::default();
    let node = runtime().block_on(Node::start(config, engine.clone()));
    let node = node.unwrap();
    let up: Vec<String> = engine.registered().keys().cloned().collect();
    assert_eq!(up, ["k"], "{:?}", node.refused());
    // It waits, and is not refused.
    assert!(node.refused().is_empty(), "{:?}", node.refused());
}

/// The same node with a wall that cannot be built here or anywhere: its tools do nothing.
fn a_broken_jail() {
    let lab = Lab::new();
    let mut file = lab.file(vec![lab.bot("a")], "http://127.0.0.1:9");
    walled(&lab, &mut file);
    let nothing = lab.root.join("programs/nothing");
    program(&nothing, "#!/bin/sh\nexit 1\n");
    for tool in ["bwrap", "gitfilter", "entry", "fusermount"] {
        file["bots"][0]["launch"]["tools"][tool] = json!(nothing);
    }
    let folder = lab.root.join("a-project");
    lab.repository(&folder);
    let engine = LabEngine::default();
    let node = runtime()
        .block_on(Node::start(lab.config(&file), engine.clone()))
        .unwrap();
    // Refused by the service's own check, or by the launcher when the engine starts it: never run.
    if let Some(program) = engine.registered().get("a") {
        let mut session = Session::of(program, &folder);
        drop(session.input.take());
        assert!(!session.child.wait().unwrap().success());
    } else {
        assert!(!node.refused().is_empty());
    }
    assert!(!folder.join("seen-args").exists(), "the provider ran");
}

fn the_service_says() {
    let lab = Lab::new();
    let mut file = lab.file(vec![lab.bot("a")], "http://127.0.0.1:9");
    open(&lab, &mut file);
    drop(lab.config(&file));
    let (service, lines) = Service::of(&lab, "the_service_says_that_it_has_no_wall");
    let said = until(&lines, "ready").join("\n");
    assert!(said.contains("warning: this node has no wall"), "{said}");
    assert!(said.contains("bot a: runs with no wall"), "{said}");
    service.signal(Signal::TERM);
    until(&lines, "stopped");
}
