//! The commands of the program that ask a running service: `pair`, `devices` and `remove`, as the
//! owner runs them. And what no output of any of it may hold: a code or a token.

use crate::support;

use client_contract::*;
use rustix::process::Signal;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use support::device::*;
use support::http::get;
use support::process::{Install, Process, command, typed, typing};
use support::proxy::*;
use support::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdout};

fn socket(install: &Install) -> PathBuf {
    install.store().with_file_name("control.sock")
}

/// Runs a command of the program to its end.
async fn run(install: &Install, args: &[&str]) -> Output {
    soon(install.command(args).output()).await.expect("it runs")
}

/// The same for an owner whose home folder is `home`.
async fn run_at(home: &Path, install: &Install, args: &[&str]) -> Output {
    let mut command = install.command(args);
    command.env("HOME", home);
    soon(command.output()).await.expect("it runs")
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn complaint(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `foldbots-central pair`, which waits for a device.
struct Pairing {
    child: Child,
    stdout: BufReader<ChildStdout>,
    /// What it printed so far.
    printed: String,
}

impl Pairing {
    async fn start(install: &Install) -> Self {
        Self::by(install.command(&["pair"])).await
    }

    async fn by(mut command: tokio::process::Command) -> Self {
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it starts");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        let mut pairing = Self {
            child,
            stdout,
            printed: String::new(),
        };
        while !pairing.printed.contains("Waiting...") {
            let read = soon(pairing.stdout.read_line(&mut pairing.printed)).await;
            assert!(read.expect("read") > 0, "it ended before it waited");
        }
        pairing
    }

    fn link(&self) -> &str {
        let words = self.printed.split_whitespace();
        let mut links = words.filter(|word| word.starts_with("http://"));
        let link = links.next().expect("a link");
        assert!(links.next().is_none(), "two links");
        link
    }

    fn code(&self) -> String {
        self.link().split_once("/pair#").expect("a code").1.into()
    }

    /// Whether it succeeded, what it printed, and its complaint.
    async fn ended(mut self) -> (bool, String, String) {
        soon(self.stdout.read_to_string(&mut self.printed))
            .await
            .expect("read");
        let mut complaint = String::new();
        let stderr = self.child.stderr.as_mut().expect("piped");
        soon(stderr.read_to_string(&mut complaint))
            .await
            .expect("read");
        let status = soon(self.child.wait()).await.expect("ended");
        (status.success(), self.printed, complaint)
    }
}

#[tokio::test]
async fn the_owner_lets_a_device_in_sees_it_and_removes_it() {
    let install = Install::new();
    let service = install.start(&[]).await;
    let addr = service.addr();
    let none = run(&install, &["devices"]).await;
    assert!(none.status.success());
    assert!(said(&none).starts_with("No device is authorised yet."));

    let pairing = Pairing::start(&install).await;
    assert!(pairing.link().starts_with(&format!("http://{addr}/pair#")));
    assert!(pairing.printed.contains("within 5 minutes"));
    // Without `web` a browser gets a 404 at the link, and the owner would wait for nothing.
    assert!(pairing.printed.contains("serves no page"));
    let hostile = "phone\u{1b}[2J";
    let body = json!({ "code": pairing.code(), "name": hostile, "key": key_of("phone") });
    let answer = post(addr, "/pair", "", &body.to_string()).await;
    let phone = paired(&answer, "phone");
    let (ok, printed, complaint) = pairing.ended().await;
    assert!(ok, "{complaint}");
    // A device cannot write to the terminal by its name.
    let named = format!(
        "Authorised: phone[2J. If this was not you: foldbots-central remove {}",
        phone.id.0
    );
    assert!(printed.contains(&named), "its last line is another");

    let listed = said(&run(&install, &["devices"]).await);
    assert!(listed.starts_with("phone[2J\n"), "{listed}");
    for part in [&phone.id.0, "on this computer", "under no other device"] {
        assert!(listed.contains(part), "{part}: {listed}");
    }

    let removed = run(&install, &["remove", &phone.id.0]).await;
    assert_eq!(said(&removed), "Removed: phone[2J\n");
    let again = run(&install, &["remove", &phone.id.0]).await;
    assert!(again.status.success());
    assert_eq!(said(&again), "It was removed before.\n");
    let unknown = run(&install, &["remove", "client_none"]).await;
    assert_eq!(unknown.status.code(), Some(1));
    assert!(complaint_is(&unknown, "no device has this id"));
    let all = run(&install, &["remove", "--all"]).await;
    assert_eq!(said(&all), "There was no device.\n");
}

/// Starts the service for an owner whose home folder is `home`.
async fn start_at(home: &Path, install: &Install) -> Process {
    let mut command = install.command(&[]);
    command.env("HOME", home);
    Process::listening(command).await
}

fn a_home() -> tempfile::TempDir {
    tempfile::tempdir().expect("a home")
}

fn running(home: &Path) -> PathBuf {
    home.join(".local/state/foldbots/running")
}

/// The configurations in the list, as its links lead to them.
fn listed(home: &Path) -> Vec<PathBuf> {
    let links = std::fs::read_dir(running(home)).expect("a list");
    let lead = |entry: std::io::Result<std::fs::DirEntry>| {
        std::fs::read_link(entry.expect("an entry").path()).expect("a link")
    };
    links.map(lead).collect()
}

fn mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).expect("chmod");
}

/// The path with no link in it.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).expect("it is there")
}

/// The one line that says which service a command found.
fn asks(config: &Path) -> String {
    let store = real(&config.with_file_name("store"));
    format!(
        "foldbots-central: asking the service started with '{}', whose store is in '{}'\n",
        real(config).display(),
        store.display()
    )
}

/// How a command names a service it asks the owner to choose: by what reaches it, whatever its file says now.
fn choice(order: &str, install: &Install) -> String {
    let config = install.config();
    let folder = real(config.parent().expect("a folder"));
    format!(
        "\n  foldbots-central {order} --store '{}'\n    started with '{}'",
        folder.join("store").display(),
        folder.join("central.json").display()
    )
}

/// Runs `command` until it listens and then stops it: what it said on the standard error.
async fn said_by_a_service(mut command: tokio::process::Command) -> String {
    let mut service = Process::listening({
        command.stderr(Stdio::piped());
        command
    })
    .await;
    service.addr();
    let mut stderr = service.child.stderr.take().expect("piped");
    end(service, Signal::TERM).await;
    let mut told = String::new();
    soon(stderr.read_to_string(&mut told)).await.expect("read");
    told
}

fn nobody_runs(output: &Output) {
    assert_eq!(output.status.code(), Some(1));
    complaint_is(
        output,
        "no running service was found. Start it first: foldbots-central --config",
    );
    complaint_is(output, "--store <the folder of its store>");
}

async fn end(mut service: Process, signal: Signal) {
    service.signal(signal);
    soon(service.child.wait()).await.expect("ended");
}

#[tokio::test]
async fn a_command_finds_the_running_service_by_itself() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    nobody_runs(&typed(home, &["pair"]).await);

    let service = start_at(home, &install).await;
    let found = typed(home, &["devices"]).await;
    assert!(said(&found).starts_with("No device is authorised yet."));
    let addr = service.addr();
    let phone = install.let_in(&service, "phone").await;
    let removed = typed(home, &["remove", &phone.id.0]).await;
    assert_eq!(said(&removed), "Removed: phone\n");
    assert!(phone.refused(addr).await.is_some());

    // One that stops leaves nothing. One that was killed does, and is not taken for one that runs.
    end(service, Signal::TERM).await;
    let left = || listed(home).len();
    assert_eq!(left(), 0);
    nobody_runs(&typed(home, &["pair"]).await);
    end(start_at(home, &install).await, Signal::KILL).await;
    assert_eq!(left(), 1);
    nobody_runs(&typed(home, &["pair"]).await);
    let _service = start_at(home, &install).await;
    assert_eq!(left(), 1);
    assert!(typed(home, &["devices"]).await.status.success());
}

/// The owner says which, by a line to copy.
#[tokio::test]
async fn a_command_with_two_services_to_choose_from_asks_which() {
    let (one, two, home) = (Install::new(), Install::new(), a_home());
    let home = home.path();
    let _one = start_at(home, &one).await;
    let second = start_at(home, &two).await;
    let which = typed(home, &["remove", "--all"]).await;
    assert_eq!(which.status.code(), Some(1));
    for install in [&one, &two] {
        complaint_is(&which, &choice("remove --all", install));
    }
    assert!(!complaint(&which).contains("--config"));
    // Named, it is that one, and no other is asked.
    let named = run(&two, &["devices"]).await;
    assert!(named.status.success());
    end(second, Signal::KILL).await;
    assert!(typed(home, &["devices"]).await.status.success());
}

/// The list says which service it led to, on the standard error: what reads the output reads the answer alone.
#[tokio::test]
async fn a_command_that_found_its_service_says_which() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    // Given by a link that may lead elsewhere later. The list keeps where it led.
    let config = install.config();
    let link = home.join("current");
    let folder = config.parent().expect("a folder");
    std::os::unix::fs::symlink(folder, &link).expect("a link");
    let mut started = command(&link.join("central.json"), &[]);
    started.env("HOME", home);
    let service = Process::listening(started).await;
    let addr = service.addr();
    assert_eq!(listed(home), [real(&config)]);

    let pairing = Pairing::by(typing(home, &["pair"])).await;
    let body = pair_body(&pairing.code(), "phone");
    assert_eq!(post(addr, "/pair", "", &body).await.status, 200);
    let (ok, _, told) = pairing.ended().await;
    assert!(ok);
    assert_eq!(told, asks(&config));
    let devices = typed(home, &["devices"]).await;
    assert_eq!(complaint(&devices), asks(&config));
    assert!(said(&devices).starts_with("phone\n"));
    let removed = typed(home, &["remove", "--all"]).await;
    assert_eq!(complaint(&removed), asks(&config));
    assert_eq!(said(&removed), "Removed: phone\n");
    // Named by the owner, there is nothing to say.
    assert_eq!(complaint(&run(&install, &["devices"]).await), "");
}

/// A service goes on with the configuration it started with, whatever became of the file since. A lost phone
/// would else stay in, and the owner be told that the devices are gone.
#[tokio::test]
async fn a_service_whose_configuration_changed_since_is_still_one_of_two() {
    let (main, test, home) = (Install::new(), Install::new(), a_home());
    let home = home.path();
    let service = start_at(home, &main).await;
    let phone = main.let_in(&service, "phone").await;
    let other = start_at(home, &test).await;
    let laptop = test.let_in(&other, "laptop").await;
    let good = std::fs::read_to_string(main.config()).expect("the file");
    let elsewhere = config_of(&main.store().with_file_name("next/central.db"));
    let changes: [(&str, &dyn Fn()); 4] = [
        ("open to others", &|| mode(&main.config(), 0o644)),
        ("half written", &|| {
            main.write_config(&good[..good.len() / 2], 0o600)
        }),
        ("another store", &|| main.write_config(&elsewhere, 0o600)),
        ("gone", &|| {
            std::fs::remove_file(main.config()).expect("removed")
        }),
    ];
    for (changed, change) in changes {
        change();
        let which = typed(home, &["remove", "--all"]).await;
        assert_eq!(which.status.code(), Some(1), "{changed}");
        for install in [&main, &test] {
            complaint_is(&which, &choice("remove --all", install));
        }
        // Named by the file, it is said to run, and never to be started: a second one would have no device.
        let named = run_at(home, &main, &["remove", "--all"]).await;
        assert_eq!(named.status.code(), Some(1), "{changed}");
        complaint_is(&named, &choice("remove --all", &main));
        assert!(!complaint(&named).contains("Start it"), "{changed}");
        assert_eq!(phone.refused(service.addr()).await, None, "{changed}");
        assert_eq!(laptop.refused(other.addr()).await, None, "{changed}");
    }
    // The line it gives reaches it.
    let folder = main.store().parent().expect("a folder").to_owned();
    let folder = folder.to_str().expect("text");
    let removed = typed(home, &["remove", "--all", "--store", folder]).await;
    assert_eq!(said(&removed), "Removed: phone\n");
    // Alone, it is found all the same.
    end(other, Signal::KILL).await;
    let removed = typed(home, &["remove", "--all"]).await;
    assert_eq!(said(&removed), "There was no device.\n");
}

/// The file leads to the second, and the lost phone is in the first.
#[tokio::test]
async fn a_file_that_two_services_were_started_with_names_neither() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let first = start_at(home, &install).await;
    let phone = install.let_in(&first, "phone").await;
    let next = install.store().with_file_name("next");
    install.write_config(&config_of(&next.join("central.db")), 0o600);
    let second = start_at(home, &install).await;
    let next = choice("remove --all", &install).replace("/store'", "/store/next'");
    for which in [
        run_at(home, &install, &["remove", "--all"]).await,
        typed(home, &["remove", "--all"]).await,
    ] {
        assert_eq!(which.status.code(), Some(1));
        complaint_is(&which, &choice("remove --all", &install));
        complaint_is(&which, &next);
    }
    assert_eq!(phone.refused(first.addr()).await, None);
    end(first, Signal::TERM).await;
    let named = run_at(home, &install, &["remove", "--all"]).await;
    assert_eq!(said(&named), "There was no device.\n");
    end(second, Signal::TERM).await;
    let gone = typed(home, &["remove", "--all", "--store", "/nowhere"]).await;
    assert_eq!(gone.status.code(), Some(1));
    complaint_is(&gone, "no service answers at /nowhere/control.sock");
}

/// Starts a service, changes the store that its file names, and starts another with the same file.
async fn two_of_one_file(home: &Path, install: &Install) -> (Process, Process) {
    let first = start_at(home, install).await;
    let next = install.store().with_file_name("next/central.db");
    install.write_config(&config_of(&next), 0o600);
    (first, start_at(home, install).await)
}

/// The list may name the service the owner means, and this command would never know.
#[tokio::test]
async fn a_file_is_not_enough_beside_a_list_that_cannot_be_read() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let (_first, _second) = two_of_one_file(home, &install).await;
    mode(&running(home), 0o755);
    let named = run_at(home, &install, &["remove", "--all"]).await;
    assert_eq!(named.status.code(), Some(1));
    complaint_is(&named, "is open to other users");
    complaint_is(&named, "`--store <folder>`");
    // Which needs no list.
    let folder = install.store().parent().expect("a folder").to_owned();
    let by_store = ["devices", "--store", folder.to_str().expect("text")];
    assert!(typed(home, &by_store).await.status.success());
}

#[tokio::test]
async fn a_killed_service_does_not_keep_a_file_from_naming_the_one_that_runs() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let (first, second) = two_of_one_file(home, &install).await;
    end(first, Signal::KILL).await;
    assert_eq!(listed(home).len(), 2);
    let next = install.store().with_file_name("next/control.sock");
    let_in(second.addr(), &next, "phone").await;
    let named = run_at(home, &install, &["devices"]).await;
    assert!(said(&named).starts_with("phone\n"), "{}", complaint(&named));
}

#[tokio::test]
async fn a_service_that_cannot_be_asked_keeps_its_file_from_naming_another() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let (_first, _second) = two_of_one_file(home, &install).await;
    mode(&socket(&install), 0o000);
    let named = run_at(home, &install, &["remove", "--all"]).await;
    assert_eq!(named.status.code(), Some(1));
    let why = "\n    could not be asked: the control socket: Permission denied";
    complaint_is(&named, &(choice("remove --all", &install) + why));
}

/// The owner copies the line into a shell.
#[tokio::test]
async fn a_line_to_copy_reaches_a_folder_whatever_its_name() {
    let (install, other, home) = (Install::new(), Install::new(), a_home());
    let home = home.path();
    // Short, and beside the usual one: its socket's path has to fit in an address wherever the
    // temporary folder is.
    let folder = install.config().with_file_name("a' \"$b;`c`");
    install.write_config(&config_of(&folder.join("central.db")), 0o600);
    let service = start_at(home, &install).await;
    let _other = start_at(home, &other).await;
    let_in(service.addr(), &folder.join("control.sock"), "phone").await;
    let which = complaint(&typed(home, &["devices"]).await);
    let mut lines = which.lines().map(str::trim_start);
    let line = lines.find(|line| line.starts_with("foldbots-central") && line.contains("$b;"));
    let line = line.expect("a line to copy");
    let mut shell = tokio::process::Command::new("/bin/sh");
    let program = Path::new(env!("CARGO_BIN_EXE_foldbots-central")).parent();
    shell.args(["-c", line]).env_clear().env("HOME", home);
    shell.env("PATH", program.expect("a folder"));
    let reached = soon(shell.output()).await.expect("it runs");
    assert!(
        said(&reached).starts_with("phone\n"),
        "{}",
        complaint(&reached)
    );
}

/// What the owner is to run against a stranger reaches the service the stranger is in.
#[tokio::test]
async fn the_way_to_undo_a_link_outlives_a_change_of_the_file() {
    let install = Install::new();
    let service = install.start(&[]).await;
    let pairing = Pairing::start(&install).await;
    let body = pair_body(&pairing.code(), "stranger");
    assert_eq!(post(service.addr(), "/pair", "", &body).await.status, 200);
    let (ok, printed, _) = pairing.ended().await;
    let (_, undo) = printed.split_once("If this was not you: ").expect("a way");
    assert!(ok);
    install.write_config("{", 0o600);
    let words: Vec<&str> = undo
        .split_whitespace()
        .map(|w| w.trim_matches('\''))
        .collect();
    assert_eq!(words[0], "foldbots-central");
    let removed = typed(Path::new("/nowhere"), &words[1..]).await;
    assert_eq!(said(&removed), "Removed: stranger\n");
}

/// Both have the same place in the list, and the one that stops takes away what it made alone.
#[tokio::test]
async fn a_service_whose_folder_moved_leaves_the_place_to_the_one_that_came_after() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let first = start_at(home, &install).await;
    let phone = install.let_in(&first, "phone").await;
    let folder = install.store().parent().expect("a folder").to_owned();
    let moved = folder.with_file_name("moved");
    std::fs::rename(&folder, &moved).expect("moved");
    let _second = start_at(home, &install).await;
    // The list leads to the second. The first is reached where it is now.
    let found = typed(home, &["devices"]).await;
    assert!(said(&found).starts_with("No device"));
    let by_store = ["devices", "--store", moved.to_str().expect("text")];
    let reached = typed(home, &by_store).await;
    assert!(said(&reached).contains(&phone.id.0));
    end(first, Signal::TERM).await;
    assert_eq!(listed(home), [real(&install.config())]);
    assert!(typed(home, &["devices"]).await.status.success());
}

/// A socket this user cannot call is no sign that no one is behind it.
#[tokio::test]
async fn an_error_on_calling_is_not_a_service_that_stopped() {
    let (main, test, home) = (Install::new(), Install::new(), a_home());
    let home = home.path();
    let service = start_at(home, &main).await;
    let other = start_at(home, &test).await;
    let laptop = test.let_in(&other, "laptop").await;
    mode(&socket(&main), 0o000);
    let which = typed(home, &["remove", "--all"]).await;
    assert_eq!(which.status.code(), Some(1));
    let why = "\n    could not be asked: the control socket: Permission denied";
    complaint_is(&which, &(choice("remove --all", &main) + why));
    complaint_is(&which, &choice("remove --all", &test));
    assert_eq!(laptop.refused(other.addr()).await, None);
    let named = run(&main, &["remove", "--all"]).await;
    assert_eq!(named.status.code(), Some(1));
    complaint_is(&named, "Permission denied");

    // Dead, it cannot be told from one that runs. The owner can, and hears how to take it off the list.
    end(service, Signal::KILL).await;
    let which = typed(home, &["devices"]).await;
    let complaint = complaint(&which);
    let (_, off) = complaint
        .split_once("take it off the list: rm '")
        .expect("a way");
    let (place, _) = off.split_once('\'').expect("a path");
    std::fs::remove_file(place).expect("removed");
    let found = typed(home, &["devices"]).await;
    assert!(said(&found).starts_with("laptop\n"));
}

/// Only what a service made there counts, and nothing else keeps that from being found.
#[tokio::test]
async fn what_is_no_link_of_a_service_is_passed_over_in_the_list() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let _service = start_at(home, &install).await;
    let list = running(home);
    let link = |name: &str| std::os::unix::fs::symlink(install.config(), list.join(name));
    // Many, for the order in which a folder is read is no one's choice.
    for n in 0..20 {
        link(&format!("not a name {n}")).expect("a link");
        std::fs::write(list.join(format!("L25vd2hlcmU{n:02}")), "").expect("a file");
    }
    // `store`, from where the command runs: the same service once more.
    link("c3RvcmU").expect("a link");
    let mut asked = typing(home, &["devices"]);
    asked.current_dir(install.config().parent().expect("a folder"));
    let found = soon(asked.output()).await.expect("it runs");
    assert!(found.status.success(), "{}", complaint(&found));
    assert_eq!(complaint(&found), asks(&install.config()));
}

#[tokio::test]
async fn a_command_that_cannot_say_which_service_it_found_goes_on() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let service = start_at(home, &install).await;
    install.let_in(&service, "phone").await;
    let full = || {
        std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .expect("there")
    };
    let mut asked = typing(home, &["remove", "--all"]);
    // Not `output()`, which takes the standard error for itself.
    let asked = asked.stdout(Stdio::piped()).stderr(full()).spawn();
    let removed = soon(asked.expect("it runs").wait_with_output())
        .await
        .expect("ended");
    assert_eq!(removed.status.code(), Some(0));
    assert_eq!(said(&removed), "Removed: phone\n");
    // Nor does a service end that cannot say why it is not in the list.
    let other = Install::new();
    let mut started = other.command(&[]);
    started.stderr(full());
    Process::listening(started).await.addr();
}

/// One that cannot be asked may be the one the owner means.
#[tokio::test]
async fn a_service_that_cannot_be_asked_is_named_beside_the_one_that_answers() {
    let (main, test, home) = (Install::new(), Install::new(), a_home());
    let home = home.path();
    let _main = start_at(home, &main).await;
    let other = start_at(home, &test).await;
    let laptop = test.let_in(&other, "laptop").await;
    let folder = main.store().parent().expect("a folder").to_owned();
    mode(&folder, 0o755);
    let of = |install: &Install| choice("remove --all", install);
    let why = format!(
        "\n    could not be asked: {} is open to other users",
        real(&folder).display()
    );
    let which = typed(home, &["remove", "--all"]).await;
    assert_eq!(which.status.code(), Some(1));
    complaint_is(&which, &(of(&main) + &why));
    complaint_is(&which, &of(&test));
    assert_eq!(laptop.refused(other.addr()).await, None);
    // The only one, it is no reason to say that none runs.
    end(other, Signal::KILL).await;
    let which = typed(home, &["remove", "--all"]).await;
    assert_eq!(which.status.code(), Some(1));
    complaint_is(&which, &(of(&main) + &why));
    mode(&folder, 0o700);
    assert!(typed(home, &["remove", "--all"]).await.status.success());
}

/// A store has one service at a time, so the list has one place for it.
#[tokio::test]
async fn a_service_takes_the_place_of_the_killed_one_whose_store_it_has() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    end(start_at(home, &install).await, Signal::KILL).await;
    let new = install.config().with_file_name("new.json");
    std::fs::copy(install.config(), &new).expect("copied");
    let mut started = command(&new, &[]);
    started.env("HOME", home).stderr(Stdio::piped());
    let mut service = Process::listening(started).await;
    assert_eq!(listed(home), [real(&new)]);
    let found = typed(home, &["devices"]).await;
    assert!(found.status.success());
    assert_eq!(complaint(&found), asks(&new));
    let mut stderr = service.child.stderr.take().expect("piped");
    end(service, Signal::KILL).await;
    let mut told = String::new();
    soon(stderr.read_to_string(&mut told)).await.expect("read");
    assert_eq!(told, "", "it could not take the place");
}

/// Nothing that became of its files makes it one that may run, and the owner hears what to do.
#[tokio::test]
async fn a_killed_service_is_no_error_whatever_became_of_its_files() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    end(start_at(home, &install).await, Signal::KILL).await;
    install.write_config("{", 0o600);
    nobody_runs(&typed(home, &["devices"]).await);
    std::fs::remove_file(install.config()).expect("removed");
    nobody_runs(&typed(home, &["devices"]).await);
    let folder = install.store().parent().expect("a folder").to_owned();
    mode(&folder, 0o755);
    nobody_runs(&typed(home, &["devices"]).await);
    std::fs::remove_dir_all(&folder).expect("removed");
    nobody_runs(&typed(home, &["devices"]).await);
    std::fs::write(&folder, "a file now").expect("written");
    nobody_runs(&typed(home, &["devices"]).await);
    assert_eq!(listed(home).len(), 1);
}

/// The next service with the same store can start as soon as this one let it go. Its place in the list is the
/// same one, and must not be taken away from it.
#[tokio::test]
async fn a_service_leaves_the_list_before_its_store_is_free() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    for _ in 0..5 {
        let mut service = start_at(home, &install).await;
        assert_eq!(listed(home).len(), 1);
        service.signal(Signal::TERM);
        // The socket goes a moment before the store is free.
        soon(async {
            while socket(&install).exists() {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert_eq!(listed(home), [] as [PathBuf; 0]);
        soon(service.child.wait()).await.expect("ended");
    }
}

/// The service and the terminal may have different ones, and would miss each other without a word.
#[tokio::test]
async fn the_list_is_at_one_place_whatever_the_state_folder_of_either_is() {
    let (install, home) = (Install::new(), a_home());
    let home = home.path();
    let mut started = install.command(&[]);
    started
        .env("HOME", home)
        .env("XDG_STATE_HOME", home.join("of-the-service"));
    let _service = Process::listening(started).await;
    assert_eq!(listed(home).len(), 1);
    assert!(!home.join("of-the-service").exists());
    let mut asked = typing(home, &["devices"]);
    asked.env("XDG_STATE_HOME", home.join("of-the-terminal"));
    let found = soon(asked.output()).await.expect("it runs");
    assert!(found.status.success(), "{}", complaint(&found));
}

/// From another folder it would be another list.
#[tokio::test]
async fn a_home_that_is_no_absolute_path_is_not_followed_and_the_service_says_so() {
    let (install, real_home) = (Install::new(), a_home());
    let at = real_home.path();
    for home in [None, Some("home")] {
        let mut started = install.command(&[]);
        started.current_dir(at);
        if let Some(home) = home {
            started.env("HOME", home);
        }
        let told = said_by_a_service(started).await;
        assert!(told.contains("/store'`: `HOME`"), "{told}");
        assert_eq!(told.lines().count(), 1, "{told}");
        assert_eq!(std::fs::read_dir(at).expect("a folder").count(), 0);
    }
    // One that is there, by the path from here.
    let _service = start_at(&at.join("home"), &install).await;
    let mut asked = typing(Path::new("home"), &["devices"]);
    asked.current_dir(at);
    nobody_runs(&soon(asked.output()).await.expect("it runs"));
}

/// Someone who can change the folder, or the way to it, could lead the owner to a service of theirs. The
/// service itself needs none of it, so it starts all the same, and says why it is not found.
#[tokio::test]
async fn a_list_that_others_could_change_is_neither_written_nor_read() {
    for (open, bits) in [("", 0o755), ("..", 0o775)] {
        let (install, home) = (Install::new(), a_home());
        let home = home.path();
        std::fs::create_dir_all(running(home)).expect("made");
        mode(&running(home), 0o700);
        mode(&running(home).join(open), bits);
        let mut started = install.command(&[]);
        started.env("HOME", home);
        let told = said_by_a_service(started).await;
        assert!(told.contains("give them `--store '"), "{told}");
        assert!(told.contains("chmod g"), "{told}");
        assert!(!told.contains("socket"), "it is no socket: {told}");

        let refused = typed(home, &["pair"]).await;
        assert_eq!(refused.status.code(), Some(1));
        complaint_is(&refused, "chmod g");
    }
    // Nothing is made on a way that is refused.
    let (install, home) = (Install::new(), a_home());
    mode(home.path(), 0o777);
    let mut started = install.command(&[]);
    started.env("HOME", home.path());
    let told = said_by_a_service(started).await;
    assert!(told.contains("chmod g-w,o-w"), "{told}");
    assert_eq!(std::fs::read_dir(home.path()).expect("a home").count(), 0);
}

fn complaint_is(output: &Output, part: &str) -> bool {
    let complaint = complaint(output);
    assert!(complaint.contains(part), "{complaint}");
    assert_eq!(said(output), "");
    true
}

#[tokio::test]
async fn a_command_said_wrong_or_to_no_service_says_so() {
    let install = Install::new();
    for wrong in [&["pair", "now"][..], &["remove"], &["devices", "--lab"]] {
        let wrong = run(&install, wrong).await;
        assert_eq!(wrong.status.code(), Some(2));
        assert!(complaint_is(&wrong, "foldbots-central pair --config"));
    }
    // Never started, and then killed with its socket left behind.
    let to_none = run(&install, &["pair"]).await;
    assert_eq!(to_none.status.code(), Some(1));
    assert!(complaint_is(&to_none, "no service answers at"));
    let mut service = install.start(&[]).await;
    service.signal(Signal::KILL);
    soon(service.child.wait()).await.expect("ended");
    assert!(socket(&install).exists());
    let to_none = run(&install, &["pair"]).await;
    assert!(complaint_is(&to_none, "no service answers at"));

    // The next one takes the place of that socket.
    let mut service = install.start(&[]).await;
    let pairing = Pairing::start(&install).await;
    service.signal(Signal::TERM);
    let (ok, _, complaint) = pairing.ended().await;
    assert!(!ok);
    assert!(complaint.contains("the service stopped"), "{complaint}");
    assert!(soon(service.child.wait()).await.expect("ended").success());
    assert!(!socket(&install).exists());
}

/// What lies at the socket's place and is no socket of this service is not touched.
#[tokio::test]
async fn a_service_that_cannot_have_its_control_socket_does_not_start() {
    let install = Install::new();
    let mut service = install.start(&[]).await;
    service.signal(Signal::TERM);
    soon(service.child.wait()).await.expect("ended");
    std::fs::write(socket(&install), "theirs").expect("written");
    let (ok, complaint) = install.refused(&[]).await;
    assert!(!ok && complaint.contains("control socket"), "{complaint}");
    let kept = std::fs::read_to_string(socket(&install)).expect("kept");
    assert_eq!(kept, "theirs");
}

/// The socket comes before the store's file, so a refusal leaves a store as an older build left it, and
/// applies nothing of a new list.
#[tokio::test]
async fn a_service_refused_its_control_socket_did_not_touch_the_store() {
    let install = Install::new();
    let store = install.store();
    let folder = store.parent().expect("a folder");
    let own = PermissionsExt::from_mode(0o700);
    std::fs::create_dir(folder).expect("made");
    std::fs::set_permissions(folder, own).expect("chmod");
    std::fs::write(socket(&install), "theirs").expect("written");
    let (ok, complaint) = install.refused(&[]).await;
    assert!(!ok && complaint.contains("control socket"), "{complaint}");
    assert!(!store.exists(), "it made a store");

    std::fs::remove_file(socket(&install)).expect("removed");
    let mut service = install.start(&[]).await;
    service.signal(Signal::TERM);
    soon(service.child.wait()).await.expect("ended");
    std::fs::write(socket(&install), "theirs").expect("written");
    let before = files(folder);
    let look = json!({ "shape": "cat", "color": "mint", "eyes": "round", "mouth": "smile",
                       "cheek": "freckles", "temperament": "curious" });
    let mut config: serde_json::Value = serde_json::from_str(&config_of(&store)).expect("json");
    config["bots"] = json!([{ "id": "lia", "name": "Lia", "role": "Helps", "look": look }]);
    install.write_config(&config.to_string(), 0o600);
    for lab in [&[][..], &["--lab"]] {
        let (ok, complaint) = install.refused(lab).await;
        assert!(!ok && complaint.contains("control socket"), "{complaint}");
        assert!(files(folder) == before, "it changed the store");
    }
}

/// The build before this one opens version 3, and no later one.
#[tokio::test]
async fn a_service_refused_its_control_socket_leaves_an_older_store_at_its_version() {
    let install = Install::new();
    let store = install.store();
    let folder = store.parent().expect("a folder");
    std::fs::create_dir(folder).expect("made");
    std::fs::set_permissions(folder, PermissionsExt::from_mode(0o700)).expect("chmod");
    let sql = rusqlite::Connection::open(&store).expect("made");
    for step in [
        "PRAGMA application_id = 0x46426374; PRAGMA user_version = 3",
        include_str!("../../src/schema/001.sql"),
        include_str!("../../src/schema/002.sql"),
        include_str!("../../src/schema/003.sql"),
    ] {
        sql.execute_batch(step).expect("a store of version 3");
    }
    drop(sql);
    std::fs::set_permissions(&store, PermissionsExt::from_mode(0o600)).expect("chmod");
    let version = || {
        let sql = rusqlite::Connection::open(&store).expect("the store");
        let version = sql.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0));
        version.expect("a version")
    };
    std::fs::write(socket(&install), "theirs").expect("written");
    let (ok, complaint) = install.refused(&[]).await;
    assert!(!ok && complaint.contains("control socket"), "{complaint}");
    assert_eq!(version(), 3);
    std::fs::remove_file(socket(&install)).expect("removed");
    let mut service = install.start(&[]).await;
    assert!(service.addr.is_some());
    service.signal(Signal::TERM);
    soon(service.child.wait()).await.expect("ended");
    assert!(version() > 3, "it opened, and is at {}", version());
}

/// Every refusal that comes once the socket is there takes it away, but for one of another service.
#[tokio::test]
async fn a_start_that_is_refused_later_leaves_no_socket() {
    let install = Install::new();
    let with = |port: u16, bots: serde_json::Value| {
        let mut config: serde_json::Value =
            serde_json::from_str(&config_of(&install.store())).expect("json");
        config["listen"] = json!(format!("127.0.0.1:{port}"));
        if !bots.is_null() {
            config["bots"] = bots;
        }
        install.write_config(&config.to_string(), 0o600);
    };
    let bot = |id: &str| {
        json!([{ "id": id, "name": "Lia", "role": "Helps",
                 "look": { "shape": "cat", "color": "mint", "eyes": "round", "mouth": "smile",
                           "cheek": "freckles", "temperament": "curious" } }])
    };
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = taken.local_addr().expect("an address").port();
    for (port, bots, why) in [
        (port, bot("lia"), "cannot listen"),
        (0, bot("LIA"), "only in its capitals"),
        (0, json!(null), "put the list back"),
    ] {
        with(port, bots);
        let (ok, complaint) = install.refused(&[]).await;
        assert!(!ok && complaint.contains(why), "{complaint}");
        assert!(!socket(&install).exists(), "{why}: it left its socket");
    }

    with(0, bot("lia"));
    let _service = install.start(&[]).await;
    let (ok, complaint) = install.refused(&[]).await;
    assert!(!ok && !complaint.contains("control socket"), "{complaint}");
    let listed = run(&install, &["devices"]).await;
    assert!(
        listed.status.success(),
        "the second took the first one's socket"
    );
}

/// `main` started with such a folder, so the refusal says what to do, and that is enough.
#[tokio::test]
async fn a_store_below_a_folder_open_to_others_is_refused_with_what_to_do() {
    let install = Install::new();
    let config = install.config();
    let open = std::fs::canonicalize(config.parent().expect("a folder"));
    // As the owner would paste it, a space and a quote must not cut the name.
    let open = open.expect("there").join("ana's own files");
    std::fs::create_dir(&open).expect("made");
    let mode = |mode| std::fs::set_permissions(&open, PermissionsExt::from_mode(mode));
    // As a umask of 002 makes it.
    mode(0o775).expect("chmod");
    let store = open.join("store/central.db");
    install.write_config(&config_of(&store), 0o600);
    let (ok, complaint) = install.refused(&[]).await;
    let (_, advice) = complaint.split_once("Close it to them: ").expect("advice");
    assert!(!ok && advice.starts_with("chmod g-w,o-w "), "{complaint}");
    let elsewhere = tempfile::tempdir().expect("a folder");
    let mut shell = std::process::Command::new("/bin/sh");
    let shell = shell.args(["-c", advice]).current_dir(elsewhere.path());
    assert!(shell.status().expect("a shell").success(), "{complaint}");
    assert!(install.start(&[]).await.addr.is_some());
}

#[tokio::test]
async fn a_store_at_too_long_a_path_is_refused_with_what_to_do() {
    let install = Install::new();
    let config = install.config();
    let folder = std::fs::canonicalize(config.parent().expect("a folder")).expect("there");
    let room = 107 - "/control.sock".len() - folder.as_os_str().len() - 1;
    let store = |length| folder.join("s".repeat(length)).join("central.db");
    install.write_config(&config_of(&store(room + 1)), 0o600);
    let (ok, complaint) = install.refused(&[]).await;
    let says = |part: &str| complaint.contains(part);
    assert!(!ok && says("107 bytes"), "{complaint}");
    assert!(says("shorter path") && says("`store`"), "{complaint}");
    // At the bound it starts, and is found, also when the configuration names it by a longer way.
    let longer = folder.join("l".repeat(200));
    std::os::unix::fs::symlink(&folder, &longer).expect("a link");
    let store = longer.join("s".repeat(room)).join("central.db");
    install.write_config(&config_of(&store), 0o600);
    let home = a_home();
    let service = start_at(home.path(), &install).await;
    service.addr();
    let named = run(&install, &["devices"]).await;
    let found = typed(home.path(), &["devices"]).await;
    assert!(named.status.success() && found.status.success());
}

fn config_of(store: &Path) -> String {
    json!({ "store": store, "listen": "127.0.0.1:0", "space": "Casa", "machine": "torre" })
        .to_string()
}

#[tokio::test]
async fn a_service_with_a_page_says_nothing_of_one_missing() {
    let install = Install::new();
    let web = std::fs::canonicalize(install.config().parent().expect("a folder"));
    let web = web.expect("there").join("web");
    std::fs::create_dir(&web).expect("made");
    std::fs::set_permissions(&web, PermissionsExt::from_mode(0o755)).expect("chmod");
    let page = web.join("index.html");
    std::fs::write(&page, r#"<meta name="foldbots-service" content="" />"#).expect("written");
    std::fs::set_permissions(&page, PermissionsExt::from_mode(0o644)).expect("chmod");
    let mut config: serde_json::Value =
        serde_json::from_str(&config_of(&install.store())).expect("json");
    config["web"] = json!(web);
    install.write_config(&config.to_string(), 0o600);
    let _service = install.start(&[]).await;
    let pairing = Pairing::start(&install).await;
    assert!(!pairing.printed.contains("serves no page"));
}

#[tokio::test]
async fn a_command_that_ends_takes_its_link_with_it() {
    let install = Install::new();
    let service = install.start(&[]).await;
    let addr = service.addr();
    // See `a_link_ends_with_the_command_that_asked_for_it`.
    let mut pause = std::time::Duration::from_millis(50);
    let late = async {
        loop {
            let mut pairing = Pairing::start(&install).await;
            let code = pairing.code();
            let pid = pairing.child.id().expect("it runs");
            let pid = rustix::process::Pid::from_raw(pid as i32).expect("a pid");
            rustix::process::kill_process(pid, Signal::TERM).expect("signalled");
            soon(pairing.child.wait()).await.expect("ended");
            tokio::time::sleep(pause).await;
            let answer = pair(addr, &code, "phone").await;
            if answer.status != 200 {
                return answer;
            }
            pause *= 2;
        }
    };
    let late = tokio::time::timeout(HANG, late).await;
    assert_refused(
        &late.expect("the link stays"),
        410,
        EntryRefusal::LinkExpired,
    );
}

// ---------- what no output holds ----------

/// Every file below `folder`, with what it holds.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let entry = entry.expect("an entry");
        let kind = entry.file_type().expect("a kind");
        if kind.is_dir() {
            found.extend(files(&entry.path()));
        } else if kind.is_file() {
            found.push((entry.path(), std::fs::read(entry.path()).expect("read")));
        }
    }
    found
}

fn times(text: &[u8], secret: &[u8]) -> usize {
    text.windows(secret.len()).filter(|w| *w == secret).count()
}

/// The bytes behind a text of base64url without padding.
fn bytes(text: &str) -> Vec<u8> {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let (mut bytes, mut held, mut bits) = (vec![], 0_u32, 0);
    for c in text.bytes() {
        let digit = DIGITS.iter().position(|d| *d == c).expect("base64url");
        held = (held << 6) | digit as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    bytes
}

#[tokio::test]
async fn no_code_and_no_token_is_in_any_output_but_the_lines_of_the_link() {
    let install = Install::new();
    let config = json!({
        "store": install.store(),
        "web": install.lay_web(),
        "listen": "127.0.0.1:0",
        "address": ADDRESS,
        "space": "Casa",
        "machine": "torre",
    });
    install.write_config(&config.to_string(), 0o600);
    let mut service = install
        .command(&["--lab"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    let mut stdout = BufReader::new(service.stdout.take().expect("piped"));
    let mut log = String::new();
    soon(stdout.read_line(&mut log)).await.expect("read");
    let addr = log.trim_end().strip_prefix("listening on ws://");
    let addr = addr.expect("it listens").parse().expect("an address");
    let proxy = Proxy::before(addr, Road::Serve).await;

    let mut secrets: Vec<(&str, String)> = vec![];
    let web = let_in(addr, &socket(&install), "web").await;
    secrets.push(("the token of the one that is in", web.token.clone()));
    let pairing = Pairing::start(&install).await;
    let code = pairing.code();
    secrets.push(("the command's code", code.clone()));
    // The code everywhere a client may put it by mistake, before its use and after.
    let misplaced = async |secret: &str| {
        let broken = format!("{{\"code\":\"{secret}\",\"key\":7");
        assert_eq!(post(addr, "/pair", "", &broken).await.status, 400);
        let named = json!({ "code": "x", "name": secret, "key": secret }).to_string();
        assert_eq!(post(addr, "/pair", "", &named).await.status, 400);
        assert_eq!(post(addr, "/session", "", &broken).await.status, 400);
        let header = format!("Authorization: {secret}\r\nCookie: {secret}\r\n");
        assert_eq!(session(addr, "nobody", &header).await.status, 401);
        let target = format!("/pair?{secret}");
        assert_eq!(post(addr, &target, "", "{}").await.status, 400);
        let mut call = Call::new(&socket(&install), json!({ "order": secret })).await;
        assert_eq!(call.told().await, None);
        assert_eq!(knock(addr, secret, &header).await.0, 401);
        // Nor does the one that is in.
        let mut client = web.client(addr).await;
        client
            .try_send(format!("{{\"commandId\":\"{secret}\""))
            .await
            .ok();
        client.closed().await;
    };
    misplaced(&code).await;
    let first = paired(&pair(addr, &code, "laptop").await, "laptop");
    let laptop = paired(&pair(addr, &code, "laptop").await, "laptop");
    secrets.push(("the token of a lost answer", first.token));
    secrets.push(("the token", laptop.token.clone()));
    misplaced(&code).await;
    misplaced(&laptop.token).await;

    let mut client = laptop.client(addr).await;
    let link = support::client::envelope(Command::MakeDeviceLink);
    let Reply::DeviceLinkMade(made) = client.ask_with(&link).await else {
        panic!("no link");
    };
    client.ask_with(&link).await;
    secrets.push(("a device's code", made.code.0.clone()));
    let page = format!("Origin: http://{addr}\r\n");
    let answer = post(addr, "/pair", &page, &pair_body(&made.code.0, "page")).await;
    let token = |cookie: &str| cookie.split_once('=').expect("a value").1.to_owned();
    let cookie = cookie_in(&answer).expect("a cookie");
    secrets.push(("the token in a cookie of this computer", token(&cookie)));

    let mut link = async |what| {
        let link = support::client::envelope(Command::MakeDeviceLink);
        let Reply::DeviceLinkMade(made) = client.ask_with(&link).await else {
            panic!("no link");
        };
        secrets.push((what, made.code.0.clone()));
        made.code.0
    };
    let for_browser = link("the code for a browser outside").await;
    let page = format!("Origin: {ADDRESS}\r\n");
    let answer = pair_at(proxy.addr, NAME, &page, &for_browser, "browser").await;
    let cookie = cookie_in(&answer).expect("a cookie");
    assert!(cookie.starts_with("__Host-"), "another cookie");
    let own = format!("{page}Cookie: {cookie}\r\n");
    let renewed = session_at(proxy.addr, NAME, "browser", &own).await;
    assert_eq!(cookie_in(&renewed), Some(cookie.clone()));
    for (more, status) in [(own, 101), (format!("Cookie: {cookie}\r\n"), 401)] {
        let knocked = knock_at(proxy.addr, NAME, "browser", &more).await;
        assert_eq!(knocked.0, status);
    }
    let for_phone = link("the code for a phone").await;
    let outside = token(&cookie);
    misplaced(&outside).await;
    secrets.push(("the token in the outside cookie", outside));
    let phone = paired(&pair(addr, &for_phone, "phone").await, "phone");
    secrets.push(("the phone's token", phone.token.clone()));
    assert_eq!(phone.refused(addr).await, None);

    // While the service runs its log of writes is there too.
    let mut held = files(install.store().parent().expect("a folder"));
    let mut outputs = vec![];
    for args in [
        &["devices"][..],
        &["remove", &phone.id.0],
        &["remove", "--all"],
    ] {
        let output = run(&install, args).await;
        assert!(output.status.success());
        outputs.push((args[0].to_owned(), [output.stdout, output.stderr].concat()));
    }
    let (ok, printed, complaint) = pairing.ended().await;
    assert!(ok, "{complaint}");
    let pid = rustix::process::Pid::from_raw(service.id().expect("it runs") as i32);
    rustix::process::kill_process(pid.expect("a pid"), Signal::TERM).expect("signalled");
    let mut errors = String::new();
    let mut stderr = service.stderr.take().expect("piped");
    soon(stderr.read_to_string(&mut errors))
        .await
        .expect("read");
    soon(stdout.read_to_string(&mut log)).await.expect("read");
    assert!(soon(service.wait()).await.expect("ended").success());
    held.extend(files(install.store().parent().expect("a folder")));

    // The search finds what is there.
    let store: Vec<u8> = held.iter().flat_map(|(_, bytes)| bytes.clone()).collect();
    assert!(times(&store, b"laptop") > 0 && times(&store, phone.id.0.as_bytes()) > 0);
    let names: Vec<_> = held
        .iter()
        .filter_map(|(path, _)| path.file_name())
        .collect();
    assert!(names.contains(&"central.db-wal".as_ref()), "{names:?}");
    let (lines, rest): (Vec<_>, Vec<_>) = printed.lines().partition(|line| line.contains(&code));
    let [here, there] = lines[..] else {
        panic!("{} lines have the code", lines.len());
    };
    assert!(here.starts_with("On this computer:   http://127.0.0.1:"));
    assert!(there.starts_with(&format!("On another device:  {ADDRESS}/pair#")));

    outputs.push(("the service's output".into(), log.into_bytes()));
    outputs.push(("the service's errors".into(), errors.into_bytes()));
    outputs.push(("the command's errors".into(), complaint.into_bytes()));
    let rest = rest.join("\n");
    outputs.push(("the command's other lines".into(), rest.into_bytes()));
    outputs.extend(
        held.into_iter()
            .map(|(path, bytes)| (path.display().to_string(), bytes)),
    );
    for (what, secret) in &secrets {
        for (place, text) in &outputs {
            assert_eq!(times(text, secret.as_bytes()), 0, "{what} is in {place}");
            assert_eq!(times(text, &bytes(secret)), 0, "{what}, raw, is in {place}");
        }
    }
    assert_eq!(secrets.len(), 10);
}

/// The owner's own steps: the address in the file, a start, `pair`, and the phone. The file is read by the
/// service alone, so what `pair` prints is what the service answers to.
#[tokio::test]
async fn the_link_of_the_command_opens_on_a_phone_and_on_this_computer() {
    let install = Install::new();
    let config = json!({
        "store": install.store(),
        "listen": "127.0.0.1:0",
        "address": ADDRESS,
        "space": "Casa",
        "machine": "torre",
    });
    install.write_config(&config.to_string(), 0o600);
    let service = install.start(&[]).await;
    let proxy = Proxy::before(service.addr(), Road::Serve).await;
    for (name, is_phone) in [("phone", true), ("laptop", false)] {
        let pairing = Pairing::start(&install).await;
        let own = format!("On this computer:   {}\n", pairing.link());
        assert!(pairing.printed.starts_with(&own), "another first line");
        let code = pairing.code();
        let other = format!("\nOn another device:  {ADDRESS}/pair#{code}\n");
        assert!(pairing.printed.contains(&other), "no link for a phone");
        let answer = match is_phone {
            true => pair_at(proxy.addr, NAME, "", &code, name).await,
            false => pair(service.addr(), &code, name).await,
        };
        paired(&answer, name);
        assert!(pairing.ended().await.0);
    }
    let listed = said(&run(&install, &["devices"]).await);
    let ways: Vec<_> = listed.lines().filter(|l| l.contains("added ")).collect();
    assert!(ways[0].contains("over the network"), "{listed}");
    assert!(ways[1].contains("on this computer"), "{listed}");
}

/// What `docs/install.md` tells the owner to write is what the service takes, with the line of the second part
/// or that of the update button, and without them. With the first of the two in another place the service says what the page says it does.
#[tokio::test]
async fn the_settings_of_the_install_page_start_the_service() {
    let page = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/install.md");
    let page = std::fs::read_to_string(page).expect("the page");
    let blocks: Vec<_> = page
        .split("```json\n")
        .skip(1)
        .map(|after| after.split("```").next().expect("its end"))
        .collect();
    let [settings, line, with_line, update] = blocks[..] else {
        panic!("{} blocks", blocks.len());
    };
    let first = settings.replacen("{\n", &format!("{{\n{line}"), 1);
    assert_eq!(with_line, first, "the line is right below the {{");
    let laid = |settings: &str| {
        let install = Install::new();
        install.lay_web();
        let folder = install.config().parent().expect("a folder").to_owned();
        let settings = settings
            .replace("/home/ana/.foldbots", folder.to_str().expect("text"))
            // Free, whatever else runs here.
            .replace("127.0.0.1:4780", "127.0.0.1:0");
        install.write_config(&settings, 0o600);
        install
    };
    let last = settings.replace("\n}", &format!("\n{line}}}"));
    let after = format!("{settings}{line}");
    for (wrong, why) in [
        (last, "expected `,` or `}`"),
        (after, "trailing characters"),
    ] {
        let (ok, said) = laid(&wrong).refused(&[]).await;
        assert!(!ok && said.contains(&format!("{why} at line ")), "{said}");
        assert!(page.contains(&format!("`` {why} ``")) || page.contains(&format!("`{why}`")));
    }
    let with_update = settings.replacen("{\n", &format!("{{\n{update}"), 1);
    for (settings, has_address) in [(settings, false), (with_line, true), (&with_update, false)] {
        let install = laid(settings);
        let service = install.start(&[]).await;
        assert_eq!(get(service.addr(), "/").await.status, 200);
        let pairing = Pairing::start(&install).await;
        assert!(!pairing.printed.contains("serves no page"));
        let is_outside = pairing.printed.contains("On another device:");
        assert_eq!(is_outside, has_address);
    }
}
