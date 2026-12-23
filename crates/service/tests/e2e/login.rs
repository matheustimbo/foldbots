//! One bot on the owner's Claude Code login, a made-up one, beside a bot on the host's key: what
//! the model upstream gets of each, what the exit says to a token that is no longer the owner's,
//! and where the login's two tokens are to be found, on disk and in every process.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rustix::process::Signal;
use serde_json::Value;

use crate::client::model_call;
use crate::reach::{say, wait_for};
use crate::world::{Bot, Login, World, eventually, processes_naming};

const LAB_KEY: &str = "lab-key-not-a-credential";

/// `model-calls NAME`: calls the model with the token it was given, if any, then with others,
/// then again once the host says the login changed. Writes each status and what a refusal said to
/// `$HOME/NAME-report`, and never the token.
pub fn provider(name: &str) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let port = std::env::var(jail::PORT_ENV)
        .ok()
        .and_then(|p| p.parse().ok())
        .expect("the entry's port");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let given = std::env::var(claude_login::TOKEN_VARIABLE).ok();
    let bearer = |token: &str| ("authorization", format!("Bearer {token}"));
    let own: Vec<_> = given.iter().map(|token| bearer(token)).collect();
    let mut report = format!(
        "token {} key {}\n",
        given.is_some(),
        std::env::var_os("ANTHROPIC_API_KEY").is_some()
    );
    let mut call = |what: &str, headers: &[(&str, String)]| {
        let (status, body) = runtime.block_on(model_call(port, headers));
        let said: Value = serde_json::from_str(&body).unwrap_or_default();
        let said = said["error"]["message"].as_str().unwrap_or_default();
        report.push_str(&format!("{what} {status} {said}\n"));
    };
    call("own", &own);
    let mut with_key = own.clone();
    with_key.push(("x-api-key", "the-bots-own-key".into()));
    call("own-and-a-key", &with_key);
    call("another", &[bearer("sk-ant-oat01-another-account")]);
    call("none", &[]);
    say(&home.join(format!("{name}-up")), "");
    assert!(wait_for(&home.join(format!("{name}-renewed"))));
    call("after-renewal", &own);
    say(&home.join(format!("{name}-report")), &report);
}

/// Starts `bot`'s provider and waits for its first calls.
fn started(bot: &Bot, name: &str) -> std::process::Child {
    let out = |what: &str| fs::File::create(bot.lab.root.join(format!("{name}-{what}"))).unwrap();
    let child = bot
        .command(&["model-calls", name])
        .stdout(out("stdout"))
        .stderr(out("stderr"))
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("the registered program");
    let up = bot.lab.state.join(format!("{name}-up"));
    let ready = eventually(Duration::from_secs(60), || up.exists());
    assert!(ready, "{name} made no calls");
    child
}

/// Lets the provider go on, and returns its report.
fn finished(bot: &Bot, name: &str, mut child: std::process::Child) -> Vec<String> {
    say(&bot.lab.state.join(format!("{name}-renewed")), "");
    let status = child.wait().expect("the launcher");
    assert!(status.success(), "{name}: {status}");
    fs::read_to_string(bot.lab.state.join(format!("{name}-report")))
        .expect("a report")
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

fn files_with(at: &Path, token: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(at).into_iter().flatten().flatten() {
        let (path, kind) = (entry.path(), entry.file_type().unwrap());
        if kind.is_dir() {
            files_with(&path, token, found);
        } else if kind.is_file()
            && fs::read(&path)
                .is_ok_and(|bytes| bytes.windows(token.len()).any(|w| w == token.as_bytes()))
        {
            found.push(path.display().to_string());
        }
    }
}

/// Where either token of `login` is besides its file: in any file of the labs (settings, logs,
/// outputs, projects, states, git directories), and in what the engine got.
pub fn told_outside(world: &World, login: &Login) -> Vec<String> {
    let mut found = Vec::new();
    for token in [&login.access, &login.refresh] {
        files_with(&world.root, token, &mut found);
        for bot in &world.bots {
            files_with(&bot.lab.root, token, &mut found);
        }
        let engine = world.engine.all();
        assert!(!engine.is_empty());
        if engine.iter().any(|call| call.to_string().contains(token)) {
            found.push("the engine".into());
        }
    }
    let file = login.file().display().to_string();
    // The control: the search finds both in the login itself.
    assert_eq!(found.iter().filter(|f| **f == file).count(), 2);
    found.retain(|f| *f != file);
    found
}

/// The credentials of each call the upstream got from call `from` on.
fn credentials(world: &World, from: usize) -> Vec<String> {
    world.upstream.all()[from..]
        .iter()
        .map(|call| {
            call["headers"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|h| h[0] == "authorization" || h[0] == "x-api-key")
                .map(|h| format!("{}: {}", h[0].as_str().unwrap(), h[1].as_str().unwrap()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect()
}

pub fn one_bot_on_the_owners_login() {
    let mut world = World::on_login(["green", "blue"], None);
    let mut login = world.login.take().expect("a login");
    let first = login.access.clone();

    let green = started(&world.bots[0], "first");
    let holders: Vec<String> = processes_naming(&first)
        .into_iter()
        .map(|(pid, cmdline)| {
            assert!(!cmdline.contains(&first), "on the command line of {pid}");
            cmdline
        })
        .collect();
    println!("  the access token is in the environment of {holders:?}");
    assert!(!holders.is_empty(), "control: the provider holds it");
    assert_eq!(processes_naming(&login.refresh), []);
    assert_eq!(told_outside(&world, &login), [] as [String; 0]);
    let bearer = format!("authorization: Bearer {first}");
    assert_eq!(credentials(&world, 0), [bearer.clone(), bearer]);

    // The owner's Claude Code renews its login while the session runs.
    login.renew();
    let report = finished(&world.bots[0], "first", green);
    let not_current = node::LoginRefusal::NotCurrent.sentence();
    println!("  green's provider: {report:#?}");
    assert_eq!(
        report,
        [
            "token true key false".to_owned(),
            "own 200".into(),
            "own-and-a-key 200".into(),
            format!("another 401 {not_current}"),
            format!("none 401 {not_current}"),
            format!("after-renewal 401 {not_current}"),
        ]
    );

    let before = world.upstream.all().len();
    let green = started(&world.bots[0], "second");
    let report = finished(&world.bots[0], "second", green);
    assert_eq!(report[1], "own 200", "a new session after the renewal");
    let bearer = format!("authorization: Bearer {}", login.access);
    assert_eq!(credentials(&world, before), vec![bearer; 3]);

    let before = world.upstream.all().len();
    let blue = started(&world.bots[1], "third");
    let report = finished(&world.bots[1], "third", blue);
    assert_eq!(report[0], "token false key true");
    let key = format!("x-api-key: {LAB_KEY}");
    assert_eq!(credentials(&world, before), vec![key; 5]);

    let status = world.stop_service(Signal::TERM);
    assert!(status.success(), "the service: {status}");
    assert_eq!(told_outside(&world, &login), [] as [String; 0]);
}

/// Started with a hard core limit of 0 where the crash handler is a program, the service refuses
/// the bot on the login, says why, and serves the other as before there was a login. Each form of
/// the pattern is in the launcher's suite, which checks with the same function.
pub fn a_hard_core_limit_of_0_refuses_the_login_alone() {
    let pattern = fs::read("/proc/sys/kernel/core_pattern").expect("the pattern");
    if pattern.starts_with(b"@") {
        println!(
            "  skipped: this host's crash handler is on a socket, where no login's bot starts"
        );
        return;
    }
    let mut world = World::on_login(["green", "blue"], None);
    assert!(world.stop_service(Signal::TERM).success());
    let before = world.log().len();
    world.start_service_under(&["/usr/bin/prlimit", "--core=0:0"]);
    let log = world.log().split_off(before);
    let said: Vec<&str> = log.lines().filter(|l| l.contains(": refused: ")).collect();
    println!("  refused: {said:?}");
    assert!(log.contains("bot blue: serving at "), "{log}");
    if pattern.starts_with(b"|") {
        assert_eq!(said.len(), 1, "{log}");
        assert!(said[0].contains("bot green: refused: ") && said[0].contains("LimitCORE="));
    } else {
        assert_eq!(said, [] as [&str; 0], "a plain file");
    }
    assert!(world.stop_service(Signal::TERM).success());
}
