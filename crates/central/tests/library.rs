//! `central::run`: the service inside another program, with an engine of that program's own.
//!
//! Each test runs itself again as that program, so that the signals, the standard output and the
//! exit status are a process's own.

mod support;

use central::engine::{Body, Delivery, Engine, EngineError, Report};
use central::{Reports, Setup};
use client_contract::*;
use rustix::process::Signal;
use serde_json::json;
use std::process::ExitCode;
use std::time::Duration;
use support::client::*;
use support::process::{Install, Process, typed};
use support::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

const CONFIG: &str = "FOLDBOTS_TEST_CONFIG";
/// The owner's command the program is to run, when it is not to serve.
const COMMAND: &str = "FOLDBOTS_TEST_COMMAND";

/// Writes what it is told back, and says at the start who it serves and what its section holds.
struct Echo(Reports);

impl Engine for Echo {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        let Body::Message {
            channel,
            message,
            text,
        } = delivery.body
        else {
            return Ok(());
        };
        let key = key(&message.0);
        let wrote = Report::Wrote {
            channel,
            message: key.clone(),
            offset: 0,
            text: format!("echo: {text}").into(),
        };
        for report in [wrote, Report::Finished { message: key }] {
            let taken = self.0.report(&delivery.bot, report).await;
            taken.map_err(|_| EngineError)?;
        }
        Ok(())
    }
}

/// The other program: what its section says decides how its engine starts.
fn other_program(config: std::ffi::OsString) -> ExitCode {
    let command = std::env::var(COMMAND).unwrap_or_default();
    let mut args = vec!["/opt/bin/other".into()];
    args.extend(command.split_whitespace().map(Into::into));
    args.extend(["--config".into(), config]);
    central::run(args, async |setup: Setup| {
        let section = setup.section.into_value();
        let names: Vec<_> = setup.bots.iter().map(|b| b.name.to_string()).collect();
        eprintln!("prepared for {names:?} with {section}");
        match section["start"].as_str() {
            Some("never") => std::future::pending().await,
            Some("now") => {}
            _ => return Err("the section says no `start`"),
        }
        Ok(|reports: Reports| {
            let first = reports.clone();
            tokio::spawn(async move {
                let bots: Vec<_> = first.bots().map(|(bot, _)| bot.clone()).collect();
                for bot in bots {
                    let working = Report::Activity(BotActivity::Working);
                    first.report(&bot, working).await.ok();
                }
            });
            Echo(reports)
        })
    })
}

fn install(section: serde_json::Value) -> Install {
    let install = Install::new();
    let config = json!({
        "store": install.store(),
        "listen": "127.0.0.1:0",
        "space": "Casa",
        "machine": "torre",
        "bots": [{
            "id": "lia", "name": "Lia", "role": "Helps",
            "look": { "shape": "cat", "color": "mint", "eyes": "round", "mouth": "smile",
                      "cheek": "freckles", "temperament": "curious" },
        }],
        "engine": section,
    });
    install.write_config(&config.to_string(), 0o600);
    install
}

fn spawn(install: &Install) -> Child {
    spawn_with(install, "")
}

fn spawn_with(install: &Install, command: &str) -> Child {
    program(install, command).spawn().expect("it starts")
}

fn program(install: &Install, command: &str) -> Command {
    let own = std::env::current_exe().expect("this test");
    let mut program = Command::new(own);
    program
        .args([
            "--exact",
            "another_program_runs_the_service_with_its_own_engine",
        ])
        .args(["--nocapture", "--quiet"])
        .env_clear()
        .env(CONFIG, install.config())
        .env(COMMAND, command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    program
}

/// The program once it listens. The test's own harness writes before it.
async fn serving(install: &Install) -> Process {
    listening(spawn(install)).await
}

async fn listening(mut child: Child) -> Process {
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let addr = loop {
        let line = soon(lines.next_line()).await.expect("read");
        let line = line.expect("it ended before it listened");
        if let Some((_, addr)) = line.split_once("listening on ws://") {
            break addr.parse().expect("an address");
        }
    };
    let addr = Some(addr);
    Process { child, addr }
}

/// Everything it said on the standard error, and its status, once it ended.
async fn ended(mut child: Child) -> (Option<i32>, String) {
    let mut said = String::new();
    let mut stderr = child.stderr.take().expect("piped");
    soon(stderr.read_to_string(&mut said)).await.expect("read");
    let status = soon(child.wait()).await.expect("ended");
    (status.code(), said)
}

#[test]
fn another_program_runs_the_service_with_its_own_engine() {
    if let Some(config) = std::env::var_os(CONFIG) {
        let code = other_program(config);
        let status = if code == ExitCode::SUCCESS { 0 } else { 1 };
        std::process::exit(status);
    }
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    runtime.block_on(async {
        let install = install(json!({ "start": "now", "more": [1, null] }));
        let service = serving(&install).await;
        let addr = service.addr();
        let mut client = install.let_in(&service, "web").await.client(addr).await;
        while client.state().await.bots[0].activity != BotActivity::Working {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let channel = client.state().await.channels[0].channel_id.clone();
        client.ask(post(&channel.0, "hello")).await;
        let ended_as = client.event(|e| matches!(e, Event::MessageFinished(_)).then_some(()));
        ended_as.await;
        let page = client.page(&channel.0, None).await;
        let said = page.messages.last().expect("an answer");
        assert_eq!(said.text.as_str(), "echo: hello");
        service.signal(Signal::TERM);
        let (status, said) = ended(service.child).await;
        assert_eq!(status, Some(0), "{said}");
        let prepared = r#"prepared for ["Lia"] with {"more":[1,null],"start":"now"}"#;
        let in_order = prepared.replace(
            r#"{"more":[1,null],"start":"now"}"#,
            r#"{"start":"now","more":[1,null]}"#,
        );
        assert!(
            said.contains(prepared) || said.contains(&in_order),
            "{said}"
        );
    });
}

/// The app names `foldbots-central` to the owner, whichever program serves it.
#[tokio::test]
async fn the_command_the_app_shows_finds_the_service_of_another_program() {
    let install = install(json!({ "start": "now" }));
    let home = tempfile::tempdir().expect("a home");
    let mut program = program(&install, "");
    program.env("HOME", home.path());
    let service = listening(program.spawn().expect("it starts")).await;
    let phone = install.let_in(&service, "phone").await;
    let found = typed(home.path(), &["devices"]).await;
    let said = String::from_utf8_lossy(&found.stdout).into_owned();
    assert!(said.contains(&phone.id.0), "{said}");
}

#[test]
fn arguments_the_program_does_not_know_end_it_with_the_status_2() {
    let cases: [&[&str]; 8] = [
        &[],
        &["other"],
        &["other", "--config"],
        &["other", "--port", "/a"],
        &["other", "--config", "/a", "--lab"],
        // `pair` alone is a whole command, which would look for a service of whoever runs this test.
        &["other", "pair", "now"],
        &["other", "remove", "--config", "/a"],
        &["other", "devices", "--lab", "--config", "/a"],
    ];
    for args in cases {
        let given = args.iter().map(std::ffi::OsString::from);
        let status = central::run(given, async |_| {
            Err::<fn(Reports) -> Echo, _>("it was prepared")
        });
        assert_eq!(status, ExitCode::from(2), "{args:?}");
    }
}

#[tokio::test]
async fn an_engine_that_refuses_its_section_stops_the_program_before_the_store() {
    for section in [json!({}), json!(null)] {
        let install = install(section);
        let (status, said) = ended(spawn(&install)).await;
        assert_eq!(status, Some(1), "{said}");
        let why = "foldbots-central: the section says no `start`";
        assert!(said.contains(why), "{said}");
        let folder = install.store().parent().expect("a folder").to_owned();
        assert!(!folder.exists(), "it touched the store first");
    }
}

#[tokio::test]
async fn a_forgotten_list_is_refused_with_no_word_of_a_flag_the_program_does_not_have() {
    let install = install(json!({ "start": "now" }));
    let config = std::fs::read_to_string(install.config()).expect("the file");
    let mut service = install.start(&[]).await;
    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());
    let mut config: serde_json::Value = serde_json::from_str(&config).expect("json");
    config.as_object_mut().expect("json").remove("bots");
    install.write_config(&config.to_string(), 0o600);
    let (status, said) = ended(spawn(&install)).await;
    assert_eq!(status, Some(1), "{said}");
    assert!(said.contains("put the list back"), "{said}");
    assert!(!said.contains("--lab"), "{said}");
}

#[tokio::test]
async fn a_program_whose_engine_is_never_prepared_stops_when_told() {
    let install = install(json!({ "start": "never" }));
    let mut child = spawn(&install);
    let mut stderr = BufReader::new(child.stderr.take().expect("piped")).lines();
    let line = soon(stderr.next_line())
        .await
        .expect("read")
        .expect("a line");
    assert!(line.contains("prepared for"), "{line}");
    let service = Process { child, addr: None };
    service.signal(Signal::INT);
    let mut child = service.child;
    assert_eq!(soon(child.wait()).await.expect("ended").code(), Some(0));
    let folder = install.store().parent().expect("a folder").to_owned();
    assert!(!folder.exists(), "it opened the store");
}

/// What the program printed when it ran `command` to its end, and its complaint.
async fn asked(install: &Install, command: &str) -> (Option<i32>, String, String) {
    let mut child = spawn_with(install, command);
    let mut stdout = child.stdout.take().expect("piped");
    let mut printed = String::new();
    soon(stdout.read_to_string(&mut printed))
        .await
        .expect("read");
    let (status, complaint) = ended(child).await;
    (status, printed, complaint)
}

#[tokio::test]
async fn another_program_has_the_owners_commands_and_they_name_it() {
    let install = install(json!({ "start": "now" }));
    let (status, _, complaint) = asked(&install, "devices").await;
    assert_eq!(status, Some(1), "{complaint}");
    let first = format!(
        "Start it first: other --config '{}'",
        install.config().display()
    );
    assert!(complaint.contains(&first), "{complaint}");
    assert!(
        complaint.starts_with("other: no service answers"),
        "{complaint}"
    );

    let mut service = serving(&install).await;
    let (status, printed, complaint) = asked(&install, "devices").await;
    assert_eq!(status, Some(0), "{complaint}");
    assert!(
        printed.contains("Let one in with: other pair\n"),
        "{printed}"
    );
    assert!(!complaint.contains("prepared for"), "{complaint}");
    let (status, _, complaint) = asked(&install, "remove nobody").await;
    assert_eq!(status, Some(1), "{complaint}");
    assert!(
        complaint.contains("See them with: other devices"),
        "{complaint}"
    );

    // Its link opens the door, and is never shown here.
    let mut pair = spawn_with(&install, "pair");
    let mut lines = BufReader::new(pair.stdout.take().expect("piped")).lines();
    let link = loop {
        let line = soon(lines.next_line())
            .await
            .expect("read")
            .expect("a link");
        if let Some((_, link)) = line.split_once("On this computer:   ") {
            break link.to_owned();
        }
    };
    let at = format!("http://{}/pair#", service.addr());
    assert!(link.starts_with(&at), "the link is of another place");
    pair.kill().await.expect("killed");

    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());
}
