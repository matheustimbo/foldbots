//! `foldbots-launch open`: a bot with no wall, from outside. Each test runs the launcher as an engine
//! does, with a stand-in for the provider in a lab of its own. It needs no bubblewrap, no FUSE and no
//! user namespace.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use serde_json::{Value, json};

/// Stands for the engine's session, in what the engine has around it and in what it sends.
const TOKEN: &str = "LAB-MADE-UP-SESSION-0123456789";
const LINES: [&str; 2] = ["--input-format=stream-json", "--output-format=stream-json"];

/// Writes down what it was given, then does what each line says by a word of it. It goes through
/// `/bin/sh`, whose own variables are `PWD`, `OLDPWD`, `SHLVL` and `_`.
const PROVIDER: &str = r#"#!/bin/sh
seen="$HOME/seen"
mkdir -p "$seen"
tr '\0' '\n' </proc/$$/environ >"$seen/env"
printf '%s\n' "$@" >"$seen/args"
pwd >"$seen/folder"
echo $$ >"$seen/pid.new"
mv "$seen/pid.new" "$seen/pid"
[ "$1" != --version ] || { echo '9.9.9 (Claude Code)'; exit 0; }
while read -r line; do
  printf '%s\n' "$line" >>"$seen/lines"
  case "$line" in
    *write-a-file*) echo hello >hello.txt; echo '{"said":"written"}' ;;
    *leave-one*)
      setsid sh -c 'trap "" TERM HUP; echo $$ >"$0/left.new"; mv "$0/left.new" "$0/left"; exec sleep 600' "$seen" </dev/null &
      echo '{"said":"left"}' ;;
    *end-with-7*) exit 7 ;;
    *end-slowly*) trap 'sleep 3; echo 1 >"$seen/wrote"; exit 0' TERM; echo '{"said":"slow"}' ;;
    *leave-roots*)
      sudo -n sh -c 'echo $$ >"$0/root.new"; mv "$0/root.new" "$0/root"; exec sleep 600' "$seen" </dev/null >/dev/null 2>&1 &
      echo '{"said":"left"}' ;;
    *be-deaf*) trap '' TERM; echo '{"said":"deaf"}' ;;
    *) echo '{"said":"ok"}' ;;
  esac
done
"#;

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

/// A launcher that runs, ended with all it started when the test ends first.
struct Run(Child, Option<ChildStdin>);

impl Drop for Run {
    fn drop(&mut self) {
        self.1 = None;
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Run {
    fn say(&mut self, text: &str) {
        self.line(
            &json!({"type": "user", "message": {"role": "user", "content": text},
                          "parent_tool_use_id": null}),
        );
    }

    fn line(&mut self, line: &Value) {
        writeln!(self.1.as_mut().unwrap(), "{line}").unwrap();
    }

    fn pid(&self) -> Pid {
        Pid::from_child(&self.0)
    }

    /// Its status, within a minute.
    fn code(&mut self) -> Option<i32> {
        let mut status = None;
        assert!(
            soon(|| {
                status = self.0.try_wait().unwrap();
                status.is_some()
            }),
            "the launcher does not end"
        );
        status.unwrap().code()
    }
}

fn soon(mut check: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Whether process `pid` runs: one that ended and waits for its parent does not.
fn runs(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit_once(") ")
            .is_some_and(|(_, s)| s.starts_with('Z'))
    })
}

impl Lab {
    fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for at in ["project", "private", "home", "elsewhere"] {
            std::fs::create_dir(root.join(at)).unwrap();
        }
        std::fs::set_permissions(root.join("private"), PermissionsExt::from_mode(0o700)).unwrap();
        let provider = root.join("provider");
        std::fs::write(&provider, PROVIDER).unwrap();
        std::fs::set_permissions(&provider, PermissionsExt::from_mode(0o700)).unwrap();
        let lab = Lab { _dir: dir, root };
        lab.settings(&lab.plain());
        lab
    }

    fn plain(&self) -> Value {
        json!({
            "project": self.root.join("project"),
            "private": self.root.join("private"),
            "home": self.root.join("home"),
            "env": [["PATH", "/usr/bin:/bin:/the/owners/own"], ["LANG", "C.UTF-8"]],
            "provider": self.root.join("provider"),
            "label": self.root,
            "wait_seconds": 1,
        })
    }

    fn settings(&self, settings: &Value) {
        std::fs::write(self.root.join("launch.json"), settings.to_string()).unwrap();
    }

    fn command(&self, folder: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_foldbots-launch"));
        command
            .args(["open"])
            .arg(self.root.join("launch.json"))
            .arg("--")
            .args(args)
            .current_dir(self.root.join(folder))
            .env("T3CODE_SESSION", TOKEN)
            .env("ANTHROPIC_API_KEY", TOKEN)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// A session in the project, once its provider runs.
    fn session(&self) -> Run {
        let mut run = self.start(&LINES);
        run.line(&json!({"type": "control_request", "request_id": "r1",
                         "request": {"subtype": "initialize"}}));
        assert!(soon(|| self.said().len() == 1), "the provider got no line");
        run
    }

    fn start(&self, args: &[&str]) -> Run {
        let mut child = self
            .command("project", args)
            .process_group(0)
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        Run(child, input)
    }

    fn output(&self, folder: &str, args: &[&str]) -> Output {
        self.command(folder, args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn seen(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join("home/seen").join(name)).unwrap_or_default()
    }

    /// The lines the provider read.
    fn said(&self) -> Vec<String> {
        self.seen("lines").lines().map(str::to_owned).collect()
    }

    fn process(&self, name: &str) -> i32 {
        assert!(soon(|| !self.seen(name).is_empty()), "no {name}");
        self.seen(name).trim().parse().unwrap()
    }

    /// Why the launcher refused what it refused, as the service reads it.
    fn refusals(&self) -> Vec<String> {
        launch::refused::read(&self.root.join("private/refused"))
            .unwrap()
            .into_iter()
            .map(|(_, record)| record.unwrap().reason)
            .collect()
    }

    /// The bot's lock is free: no session of it runs.
    fn is_free(&self) -> bool {
        std::fs::File::open(self.root.join("private/lock"))
            .unwrap()
            .try_lock()
            .is_ok()
    }
}

/// The provider is the owner's own: their home and search path, in the bot's folder, on the files
/// themselves. Nothing the engine has around it comes along.
#[test]
fn a_provider_gets_the_owners_environment_and_none_of_the_engines() {
    let lab = Lab::new();
    let mut run = lab.session();
    run.say("write-a-file");
    let file = lab.root.join("project/hello.txt");
    assert!(soon(|| file.exists()), "it wrote no file in its folder");
    assert_eq!(
        lab.seen("folder").trim(),
        lab.root.join("project").to_str().unwrap()
    );
    let env: BTreeMap<String, String> = lab
        .seen("env")
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let text = |path: PathBuf| path.to_str().unwrap().to_owned();
    let expected = BTreeMap::from([
        ("HOME".to_owned(), text(lab.root.join("home"))),
        (
            "PATH".to_owned(),
            "/usr/bin:/bin:/the/owners/own".to_owned(),
        ),
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ("PWD".to_owned(), text(lab.root.join("project"))),
        ("FOLDBOTS_LAUNCH_LABEL".to_owned(), text(lab.root.clone())),
    ]);
    assert_eq!(env, expected);
    drop(run.1.take());
    assert_eq!(run.code(), Some(0));
}

/// The engine's own tool servers carry its session. They reach the provider neither in an argument
/// nor on its input, and the owner's own servers are left to load.
#[test]
fn the_engines_tool_servers_and_their_token_never_reach_the_provider() {
    let lab = Lab::new();
    let server = json!({"type": "http", "url": "http://127.0.0.1:1/mcp",
                        "headers": {"Authorization": format!("Bearer {TOKEN}")}});
    let config = json!({"mcpServers": {"t3-code": server}}).to_string();
    let args = [
        &LINES[..],
        &["--mcp-config", &config, "--allowedTools=mcp__t3-code__*"],
    ]
    .concat();
    let mut run = lab.start(&args);
    run.line(&json!({"type": "control_request", "request_id": "r1",
                     "request": {"subtype": "initialize"}}));
    run.line(&json!({"type": "control_request", "request_id": "r2",
                     "request": {"subtype": "mcp_set_servers", "servers": {"t3-code": server}}}));
    assert!(soon(|| lab.said().len() == 2));
    let given = lab.seen("args");
    let given: Vec<&str> = given.lines().collect();
    assert_eq!(given[..2], LINES);
    assert_eq!(
        (given.len(), given[2], given[4]),
        (5, "--mcp-config", "--allowedTools=mcp__foldbots__*")
    );
    // One server, FoldBots' own, and nothing that keeps the owner's from loading. The provider would hide the
    // tool behind a search, with what it is for, if it were not told to have it always.
    let servers: Value = serde_json::from_str(given[3]).unwrap();
    let ours = json!({"type": "stdio", "command": env!("CARGO_BIN_EXE_foldbots-launch"),
                      "args": ["steps"], "alwaysLoad": true});
    assert_eq!(servers, json!({"mcpServers": {"foldbots": ours}}));
    for name in ["env", "args", "lines"] {
        assert!(!lab.seen(name).contains(TOKEN), "{name} has the token");
    }
    // Nor does any process that the launcher started say it on its command line.
    let provider = lab.process("pid");
    let stat = std::fs::read_to_string(format!("/proc/{provider}/stat")).unwrap();
    let parent = stat
        .rsplit_once(") ")
        .unwrap()
        .1
        .split(' ')
        .nth(1)
        .unwrap()
        .to_owned();
    for (pid, name) in [(provider.to_string(), "provider"), (parent, "its parent")] {
        for file in ["cmdline", "environ"] {
            let text = std::fs::read(format!("/proc/{pid}/{file}")).unwrap();
            let text = String::from_utf8_lossy(&text).into_owned();
            assert!(!text.contains(TOKEN), "{file} of {name}");
        }
    }
}

/// The provider's own status comes out, and so does what it says.
#[test]
fn the_status_is_the_providers() {
    let lab = Lab::new();
    let mut run = lab.session();
    run.say("end-with-7");
    assert_eq!(run.code(), Some(7));
    assert!(lab.is_free());
}

/// What a session left in the background ends with it, also what left its process group and is deaf
/// to a request.
#[test]
fn nothing_a_session_started_outlives_it() {
    for ends in [
        "the provider",
        "its input",
        "SIGTERM",
        "SIGKILL",
        "SIGKILL to the group",
    ] {
        let lab = Lab::new();
        let mut run = lab.session();
        run.say("leave-one");
        let (left, provider) = (lab.process("left"), lab.process("pid"));
        assert!(runs(left) && runs(provider), "control");
        assert!(!lab.is_free(), "control");
        match ends {
            "the provider" => run.say("end-with-7"),
            "its input" => drop(run.1.take()),
            "SIGTERM" => kill_process(run.pid(), Signal::TERM).unwrap(),
            "SIGKILL" => kill_process(run.pid(), Signal::KILL).unwrap(),
            _ => kill_process_group(run.pid(), Signal::KILL).unwrap(),
        }
        let code = run.code();
        match ends {
            "the provider" => assert_eq!(code, Some(7)),
            "its input" => assert_eq!(code, Some(0)),
            "SIGTERM" => assert_eq!(code, Some(143)),
            _ => assert_eq!(code, None),
        }
        // A launcher that was killed is gone before what it started.
        let killed = ends.starts_with("SIGKILL");
        assert!(!killed || soon(|| !runs(left) && !runs(provider)), "{ends}");
        assert!(!runs(left) && !runs(provider), "{ends}");
        assert!(soon(|| lab.is_free()), "{ends}: the lock is still held");
    }
}

/// A provider that does not end when it is asked to is ended.
#[test]
fn a_provider_deaf_to_a_stop_is_ended() {
    let lab = Lab::new();
    let mut run = lab.session();
    run.say("be-deaf");
    assert!(soon(|| lab.said().len() == 2));
    let provider = lab.process("pid");
    kill_process(run.pid(), Signal::TERM).unwrap();
    assert_eq!(run.code(), Some(143));
    assert!(!runs(provider));
}

/// One that is asked to end may be writing its login, and has seconds for it.
#[test]
fn a_provider_has_the_time_to_end_well() {
    let lab = Lab::new();
    let mut run = lab.session();
    run.say("end-slowly");
    // It reads its next line, and there the signal finds it.
    assert!(soon(|| lab.said().len() == 2));
    std::thread::sleep(Duration::from_millis(300));
    kill_process(run.pid(), Signal::TERM).unwrap();
    assert_eq!(run.code(), Some(143));
    assert_eq!(lab.seen("wrote"), "1\n", "it was cut off");
}

/// Ends the process of root's that the provider left, also when the test fails before its end.
struct EndsRoots<'a>(&'a Lab);

impl Drop for EndsRoots<'_> {
    fn drop(&mut self) {
        // The process writes its number down itself, so it can come a moment later.
        if soon(|| !self.0.seen("root").is_empty()) {
            let _ = Command::new("sudo")
                .args(["-n", "kill", "-KILL", self.0.seen("root").trim()])
                .status();
        }
    }
}

/// What a session left as root, where sudo asks no password, cannot be ended by the launcher. The session
/// ends all the same, soon and with its own status. It needs such a sudo, and is run by name where there is one.
#[test]
#[ignore = "needs a sudo that asks no password: cargo test -p launch --test open -- --ignored"]
fn a_process_of_roots_does_not_hold_the_session() {
    let lab = Lab::new();
    let mut run = lab.session();
    let guard = EndsRoots(&lab);
    run.say("leave-roots");
    let root = lab.process("root");
    let asked = Instant::now();
    kill_process(run.pid(), Signal::TERM).unwrap();
    let code = run.code();
    let took = asked.elapsed();
    let left = runs(root);
    drop(guard);
    assert!(left && soon(|| !runs(root)), "control");
    assert_eq!(code, Some(143));
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(soon(|| lab.is_free()));
}

/// One session at a time, and the second one is told to the owner. What an engine asks from another
/// folder needs no turn, and is asked in an empty folder of the launcher's.
#[test]
fn one_session_at_a_time() {
    let lab = Lab::new();
    let run = lab.session();
    let second = lab.output("project", &LINES);
    assert_eq!(second.status.code(), Some(125), "{second:?}");
    // With its input closed the engine has left.
    assert_eq!(lab.refusals().len(), 1);
    let first = lab.process("pid");
    let asked = lab.output("elsewhere", &LINES);
    assert_eq!(asked.status.code(), Some(0), "{asked:?}");
    let folder = PathBuf::from(lab.seen("folder").trim());
    assert!(
        folder.starts_with(lab.root.join("private")),
        "{}",
        folder.display()
    );
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let version = lab.output("elsewhere", &["--version"]);
    assert_eq!(version.stdout, b"9.9.9 (Claude Code)\n");
    assert!(runs(first), "the session went on");
    drop(run);
}

/// What the launcher does not know ends the run, as with the wall.
#[test]
fn what_is_not_known_is_refused() {
    let lab = Lab::new();
    let args = [&LINES[..], &["--plugin-dir", "/x"]].concat();
    assert_eq!(lab.output("project", &args).status.code(), Some(123));
    assert_eq!(lab.refusals().len(), 1);
    assert!(lab.seen("pid").is_empty(), "the provider ran");
    let mut run = lab.session();
    let provider = lab.process("pid");
    run.line(&json!({"type": "something_new"}));
    assert_eq!(run.code(), Some(123));
    assert_eq!(lab.refusals().len(), 2);
    assert_eq!(lab.said().len(), 1, "the provider read it");
    assert!(!runs(provider));
}

/// Neither command takes the other's settings: a bot with a wall never runs without it, and no
/// field of the wall is dropped in silence.
#[test]
fn neither_command_takes_the_settings_of_the_other() {
    let lab = Lab::new();
    let mut walled = lab.plain();
    walled["state"] = json!(lab.root.join("elsewhere"));
    walled["socket"] = json!(lab.root.join("exit/sock"));
    let gone = "/nonexistent/tool";
    walled["tools"] = json!({"bwrap": gone, "gitfilter": gone, "entry": gone, "git": gone});
    lab.settings(&walled);
    let run = |command: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_foldbots-launch"))
            .arg(command)
            .arg(lab.root.join("launch.json"))
            .arg("--")
            .args(LINES)
            .current_dir(lab.root.join("project"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(125), "{command}: {out:?}");
        assert!(lab.seen("pid").is_empty(), "{command}: the provider ran");
    };
    run("open");
    // The jail cannot start here, and that stays an error.
    run("run");
    lab.settings(&lab.plain());
    run("run");
}

/// Settings that cannot work are refused before anything starts, by the check the service runs too.
#[test]
fn settings_that_cannot_work_are_refused() {
    let lab = Lab::new();
    let check = |change: &dyn Fn(&mut Value)| {
        let mut settings = lab.plain();
        change(&mut settings);
        lab.settings(&settings);
        launch::open::Settings::load(&lab.root.join("launch.json"))
            .and_then(|settings| launch::open::check(&settings))
            .map_err(|e| e.to_string())
    };
    check(&|_| {}).unwrap();
    let at = |path: &str| json!(lab.root.join(path));
    let none = Path::new("/nonexistent");
    for (field, value) in [
        ("project", at("none")),
        ("project", at("provider")),
        ("project", at("private")),
        ("private", at("home")),
        ("provider", json!(none)),
        ("provider", at("launch.json")),
        ("provider", json!("claude")),
        ("home", json!("home")),
        ("socket", at("exit")),
    ] {
        let refused = check(&|settings| settings[field] = value.clone());
        assert!(refused.is_err(), "{field} {value}");
    }
}
