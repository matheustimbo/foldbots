//! The `foldbots-central` program: its configuration, its signals, the scripts of the lab's
//! bots, and a client in another language.

use crate::support;

use client_contract::*;
use rustix::process::Signal;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::process::Stdio;
use std::time::Duration;
use support::client::*;
use support::process::Install;
use support::*;

fn config(install: &Install, change: impl FnOnce(&mut Value)) -> String {
    let mut config = json!({
        "store": install.store(),
        "listen": "127.0.0.1:0",
        "space": "Casa",
        "machine": "torre",
    });
    change(&mut config);
    config.to_string()
}

#[tokio::test]
async fn a_configuration_that_is_not_safe_and_whole_stops_the_program() {
    let install = Install::new();
    let changed = |change: &dyn Fn(&mut Value)| config(&install, |c| change(c));
    let cases: [(&str, String, u32, &str); 9] = [
        (
            "open to others",
            changed(&|_| {}),
            0o640,
            "open to other users",
        ),
        (
            "an unknown field",
            changed(&|c| c["orgins"] = json!([])),
            0o600,
            "unknown field",
        ),
        (
            "a relative store",
            changed(&|c| c["store"] = json!("central.db")),
            0o600,
            "absolute",
        ),
        (
            "every interface",
            changed(&|c| c["listen"] = json!("0.0.0.0:0")),
            0o600,
            "not a loopback address",
        ),
        (
            "origins, which are gone",
            changed(&|c| c["origins"] = json!(["http://127.0.0.1:5173"])),
            0o600,
            "central.json: take `origins` out of it. No page of another origin may connect any more, \
             only the one the service serves from the folder that `web` names",
        ),
        (
            "a missing field",
            changed(&|c| drop(c.as_object_mut().expect("json").remove("machine"))),
            0o600,
            "missing field",
        ),
        (
            "a long name",
            changed(&|c| c["space"] = json!("x".repeat(61))),
            0o600,
            "",
        ),
        (
            "a web app that is not there",
            changed(&|c| c["web"] = json!("/no-such-folder/dist")),
            0o600,
            "/no-such-folder: No such file",
        ),
        ("not JSON", "store = 1".into(), 0o600, ""),
    ];
    for (name, text, mode, why) in cases {
        install.write_config(&text, mode);
        let (ok, said) = install.refused(&[]).await;
        assert!(!ok, "{name} was taken");
        assert!(said.contains(why), "{name}: {said}");
        let folder = install.store().parent().expect("a folder").to_owned();
        assert!(!folder.exists(), "{name}: it touched the store first");
    }
    install.write_config(&config(&install, |_| {}), 0o600);
    let link = install.config().with_extension("link");
    symlink(install.config(), &link).expect("linked");
    let status = process::command(&link, &[]).status();
    assert!(!soon(status).await.expect("ended").success());
    for args in [
        &["--port", "1"][..],
        &["--lab-kill-at", "3"],
        &["--lab", "x"],
        &["--lab-link-life", "3"],
        &["--lab", "--lab-link-life", "soon"],
        // The lab shortens the life of a link, and gives none more than the owner's five minutes.
        &["--lab", "--lab-link-life", "0"],
        &["--lab", "--lab-link-life", "301"],
        &["--lab-tasks", "20"],
        &["--lab", "--lab-tasks", "0"],
    ] {
        let (ok, said) = install.refused(args).await;
        assert!(!ok && said.contains("usage:"), "{args:?}: {said}");
        let lab = "[--lab [--lab-kill-at <step>] [--lab-link-life <seconds, 1 to 300>] [--lab-tasks <milliseconds>]]";
        assert!(said.contains(lab), "{args:?}: {said}");
    }
}

#[tokio::test]
async fn without_the_lab_the_space_is_empty_and_one_process_holds_it() {
    let install = Install::new();
    let mut first = install.start(&[]).await;
    let web = install.let_in(&first, "web").await;
    let mut client = web.client(first.addr()).await;
    let state = client.state().await;
    assert_eq!(state.space.name.as_str(), "Casa");
    assert!(state.bots.is_empty() && state.channels.is_empty());

    let (ok, said) = install.refused(&[]).await;
    assert!(!ok && said.contains("another process"), "{said}");

    first.signal(Signal::TERM);
    assert_eq!(client.closed().await, Some((1001, "goingAway".into())));
    assert!(soon(first.child.wait()).await.expect("ended").success());
    let again = install.start(&[]).await;
    let mut client = web.client(again.addr()).await;
    assert_eq!(client.state().await.owner, state.owner);
}

#[tokio::test]
async fn the_folder_of_the_configuration_is_served() {
    let install = Install::new();
    let above = install.config().parent().expect("a folder").to_owned();
    let web = std::fs::canonicalize(above).expect("there").join("web");
    std::fs::create_dir(&web).expect("made");
    std::fs::write(web.join("index.html"), "<p>").expect("written");
    let shut = |path: &std::path::Path, mode| {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
        std::fs::set_permissions(path, mode).expect("chmod");
    };
    shut(&web.join("index.html"), 0o644);
    install.write_config(&config(&install, |c| c["web"] = json!(web)), 0o600);
    shut(&web, 0o775);
    let (ok, said) = install.refused(&[]).await;
    assert!(!ok && said.contains("written by other users"), "{said}");
    shut(&web, 0o755);
    let service = install.start(&[]).await;
    let page = support::http::get(service.addr(), "/").await;
    assert_eq!((page.status, &page.body[..]), (200, &b"<p>"[..]));
}

/// Told to stop at any moment of its start, it stops: it does not serve on, deaf, until someone kills it and
/// its control socket stays behind.
#[tokio::test]
async fn a_stop_early_in_the_start_is_heard_and_leaves_no_socket() {
    let mut heard = 0;
    for after in (0..60).map(|n| Duration::from_micros(n * 500)) {
        let install = Install::new();
        let mut command = install.command(&[]);
        let mut child = command.stdout(Stdio::null()).spawn().expect("it starts");
        tokio::time::sleep(after).await;
        let pid = rustix::process::Pid::from_raw(child.id().expect("it runs") as i32);
        rustix::process::kill_process(pid.expect("a pid"), Signal::TERM).expect("signalled");
        // Before it hears signals, one ends it as it ends any program. It holds nothing yet.
        heard += usize::from(soon(child.wait()).await.expect("ended").success());
        let socket = install.store().with_file_name("control.sock");
        assert!(!socket.exists(), "told after {after:?}, it left its socket");
    }
    println!("{heard} of 60 heard it");
}

/// The instant that no timing hits for sure: the kernel already hands the signal to the program's handler, and
/// the handler does not know yet what to do with it. The program is stopped there, and the signal sent.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_stop_in_the_instant_the_handler_is_set_is_heard() {
    for signal in [Signal::TERM, Signal::INT] {
        let install = Install::new();
        let held = tokio::time::timeout(HANG, at_its_handler(&install, signal)).await;
        let mut child = held.unwrap_or_else(|_| {
            panic!("the program's first thread set no handler of {signal:?} within {HANG:?}")
        });
        let ended = tokio::time::timeout(Duration::from_secs(20), child.wait()).await;
        let status = ended.unwrap_or_else(|_| panic!("{signal:?} was lost: it serves on"));
        assert!(status.expect("ended").success(), "{signal:?}");
        let socket = install.store().with_file_name("control.sock");
        assert!(!socket.exists(), "{signal:?}: it left its socket");
    }
}

/// Starts the program, stops it as it comes back from setting its handler of `signal`, sends it that signal, and
/// lets it go. The calls of `ptrace` must all come from one thread, as those of a test of tokio's do.
#[cfg(target_os = "linux")]
async fn at_its_handler(install: &Install, signal: Signal) -> tokio::process::Child {
    use nix::errno::Errno;
    use nix::libc;
    use nix::sys::ptrace::{self, Options};
    use nix::sys::wait::{WaitPidFlag, WaitStatus, waitpid};
    use tokio::io::AsyncWriteExt;

    // The shell waits for a line, so that it is held before the program is there.
    let mut child = tokio::process::Command::new("/bin/sh")
        .args(["-c", "read -r _ && exec \"$0\" --config \"$1\""])
        .arg(env!("CARGO_BIN_EXE_foldbots-central"))
        .arg(install.config())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("it starts");
    let pid = nix::unistd::Pid::from_raw(child.id().expect("it runs") as i32);
    let options = Options::PTRACE_O_TRACESYSGOOD | Options::PTRACE_O_EXITKILL;
    match ptrace::seize(pid, options) {
        Err(why @ (Errno::EPERM | Errno::ENOSYS)) => {
            let scope = std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope");
            let scope = scope.unwrap_or_else(|_| "not there".into());
            panic!(
                "this test needs ptrace on its own child: {why}. kernel.yama.ptrace_scope is {}. With 2: sudo \
                 sysctl kernel.yama.ptrace_scope=1. With 3 the same, and only after a restart without what sets \
                 it to 3. In a container: docker run --cap-add=SYS_PTRACE, or a seccomp profile that allows ptrace",
                scope.trim()
            )
        }
        seized => seized.expect("traced"),
    }
    // It never blocks, so whoever waits for this can give up.
    let stops = async || loop {
        match waitpid(pid, Some(WaitPidFlag::WNOHANG)).expect("it stops") {
            WaitStatus::StillAlive => tokio::time::sleep(Duration::from_millis(1)).await,
            stopped => return stopped,
        }
    };
    ptrace::interrupt(pid).expect("interrupted");
    stops().await;
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(b"\n").await.expect("written");

    // The shell sets handlers too. Those of the program come after it is there.
    let (mut is_program, mut sets) = (false, false);
    let mut its_own = None;
    loop {
        ptrace::syscall(pid, its_own.take()).expect("it goes on");
        match stops().await {
            WaitStatus::PtraceSyscall(_) => {}
            ended @ (WaitStatus::Exited(..) | WaitStatus::Signaled(..)) => {
                panic!("it ended before it set a handler of {signal:?}: {ended:?}")
            }
            // A signal of its own, as that of a crash, goes on to it.
            WaitStatus::Stopped(_, signal) => {
                its_own = Some(signal);
                continue;
            }
            _ => continue,
        }
        if sets {
            break;
        }
        // The number of the call, and its arguments.
        let call = std::fs::read_to_string(format!("/proc/{pid}/syscall")).expect("read");
        let mut words = call.split_whitespace();
        let number: i64 = words.next().and_then(|n| n.parse().ok()).expect("a number");
        let args: Vec<&str> = words.collect();
        is_program |= number == libc::SYS_execve;
        // One with no new handler only asks for the one there is. The next stop is as this call ends.
        sets = is_program
            && number == libc::SYS_rt_sigaction
            && args[0] == format!("{:#x}", signal.as_raw())
            && args[1] != "0x0";
    }
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(pid.as_raw()).expect("a pid"),
        signal,
    )
    .expect("signalled");
    ptrace::detach(pid, None).expect("let go");
    child
}

/// The locks this process holds on a file through SQLite, as the kernel lists them for each open
/// descriptor of it. `/proc/locks` lists the whole machine's in several reads, and a lock that comes
/// or goes elsewhere between two of them hides a line of this file's or shows it twice.
fn own_locks(path: &std::path::Path) -> usize {
    use std::os::unix::fs::MetadataExt;
    let is = |meta: std::fs::Metadata| (meta.dev(), meta.ino());
    let file = is(std::fs::metadata(path).expect("the file"));
    let open = std::fs::read_dir("/proc/self/fd").expect("the kernel's list");
    open.map(|entry| entry.expect("a descriptor"))
        // One that another test closed meanwhile is not this file's, which stays open.
        .filter(|entry| std::fs::metadata(entry.path()).is_ok_and(|meta| is(meta) == file))
        .map(|entry| {
            let info = std::path::Path::new("/proc/self/fdinfo").join(entry.file_name());
            let info = std::fs::read_to_string(info).expect("the descriptor's locks");
            let locks = info.lines().filter(|line| line.starts_with("lock:"));
            locks.filter(|line| line.contains(" POSIX ")).count()
        })
        .sum()
}

#[tokio::test]
async fn a_second_open_in_one_process_lets_no_third_from_another_in() {
    let install = Install::new();
    let store = install.store();
    let held = central::Store::open(&store, central::Clock::system()).expect("a new store");
    let locks = own_locks(&store);
    assert!(locks > 0, "SQLite holds no lock");
    for _ in 0..2 {
        let second = central::Store::open(&store, central::Clock::system());
        assert!(matches!(second, Err(central::StoreError::InUse(_))));
    }
    // SQLite's own are still there, for a program that knows no other.
    assert_eq!(own_locks(&store), locks, "the second open let them go");
    let (ok, said) = install.refused(&[]).await;
    assert!(!ok && said.contains("another process"), "{said}");
    drop(held);
    let service = install.start(&[]).await;
    service.addr();
}

#[tokio::test]
async fn a_full_space_is_said_once_and_the_program_serves_on() {
    let install = Install::new();
    // An empty store takes some 340 kB of it.
    let small = config(&install, |c| c["storedBytes"] = json!(400_000));
    install.write_config(&small, 0o600);
    let mut child = install
        .command(&["--lab", "--lab-kill-at", "18446744073709551615"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    let mut line = String::new();
    let stdout = child.stdout.take().expect("piped");
    soon(BufReader::new(stdout).read_line(&mut line))
        .await
        .expect("read");
    let addr = line.trim_end().strip_prefix("listening on ws://");
    let addr = addr.expect("it listens").parse().expect("an address");
    let socket = install.store().with_file_name("control.sock");
    let web = support::device::let_in(addr, &socket, "web").await;
    let mut client = web.client(addr).await;
    client.state().await;
    let mut failures = 0;
    for _ in 0..20 {
        client.ask(post("ch_bento", "long")).await;
        client.ask(post("ch_bento", "hello")).await;
        let state = client.state().await;
        assert_eq!(state.bots.len(), 3);
        failures = state.channels[0].unread;
    }
    assert!(failures > 0, "the bot never wrote");
    let pid = rustix::process::Pid::from_raw(child.id().expect("it runs") as i32);
    rustix::process::kill_process(pid.expect("a pid"), Signal::TERM).expect("signalled");
    let mut said = String::new();
    let mut stderr = child.stderr.take().expect("piped");
    soon(stderr.read_to_string(&mut said)).await.expect("read");
    assert!(soon(child.wait()).await.expect("ended").success(), "{said}");
    assert_eq!(said.matches("the space is full").count(), 1, "{said}");
}

async fn ended(client: &mut Client) -> (MessageId, bool) {
    let end = client.event(|e| match e {
        Event::MessageFinished(f) => Some((f.message_id.clone(), true)),
        Event::MessageFailed(f) => Some((f.message_id.clone(), false)),
        _ => None,
    });
    end.await
}

#[tokio::test]
async fn a_link_of_the_lab_lasts_as_long_as_the_test_says() {
    let install = Install::new();
    let service = install.start(&["--lab", "--lab-link-life", "2"]).await;
    let web = install.let_in(&service, "web").await;
    let mut client = web.client(service.addr()).await;
    let Reply::DeviceLinkMade(made) = client.ask(Command::MakeDeviceLink).await else {
        panic!("no link");
    };
    let ending = client.event(|e| match e {
        Event::DeviceLinkEnded(e) => Some((e.link_id.clone(), e.ending.clone())),
        _ => None,
    });
    let ending = soon(ending).await;
    assert_eq!(ending, (made.link_id, DeviceLinkEnding::Expired));
}

#[tokio::test]
async fn the_labs_bots_reply_ask_fail_flood_and_go_silent() {
    let install = Install::new();
    // The kill step is never reached: it only takes the pauses out of the scripts.
    let args = ["--lab", "--lab-kill-at", "18446744073709551615"];
    let service = install.start(&args).await;
    let web = install.let_in(&service, "web").await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    assert_eq!(state.bots.len(), 3);
    client.page("ch_bento", None).await;
    let last = |client: &Client| {
        let page = client.held.channels["ch_bento"].page.as_ref();
        page.expect("a page").last().expect("a message").clone()
    };

    client.ask(post("ch_bento", "Good morning 🌍")).await;
    let (id, whole) = ended(&mut client).await;
    let said = last(&client);
    assert!(whole && said.id == id.0);
    assert!(said.text.starts_with("You said: Good morning 🌍."));

    client.ask(post("ch_bento", "fail please")).await;
    assert!(!ended(&mut client).await.1);

    for (word, answers) in [
        ("ask", "You said no."),
        ("question", "You left it"),
        ("wonder How many tries?", "You left it"),
    ] {
        client.ask(post("ch_bento", word)).await;
        let opened = client.event(|e| match e {
            Event::BotRequestOpened(o) => Some(o.request.request_id.clone()),
            _ => None,
        });
        let request = opened.await;
        let refusals = client.read_request(&request).await.request.refusals;
        let refusal = match refusals[0] {
            Refusal::Deny => RequestReply::Deny,
            _ => RequestReply::Dismiss,
        };
        assert_eq!(client.ask(answer(&request, refusal)).await, ACCEPTED);
        assert!(ended(&mut client).await.1);
        assert!(last(&client).text.starts_with(answers));
    }

    client.ask(post("ch_bento", "long")).await;
    let mut parts = 0;
    let mut length = 0;
    while length < 35_200 {
        assert!(ended(&mut client).await.1);
        let page = client.held.channels["ch_bento"].page.as_ref();
        let ended = page.expect("a page").iter().rev();
        let part = ended.into_iter().find(|m| m.state != MessageState::Writing);
        length += part.expect("a part").text.chars().count();
        parts += 1;
    }
    assert_eq!((parts, length), (3, 35_200));

    client.ask(post("ch_bento", "silent")).await;
    let writing = client.event(|e| match e {
        Event::MessageAppended(a) => Some(a.message_id.clone()),
        _ => None,
    });
    let silent = writing.await;
    client.state().await;
    let page = client.page("ch_bento", None).await;
    let message = page.messages.last().expect("a message");
    assert_eq!(
        (&message.message_id, &message.state),
        (&silent, &MessageState::Writing)
    );

    // A flood in one channel, and a reply in another meanwhile.
    client.ask(post("ch_bento", "flood")).await;
    client.ask(post("ch_lola", "hello")).await;
    let (first, whole) = ended(&mut client).await;
    let lolas = client.page("ch_lola", None).await;
    let lolas = lolas.messages.last().expect("a message");
    assert!(whole && lolas.message_id == first, "the flood held Lola up");
}

/// `scripts/central.sh` builds SQLite so. With the count, the stores of all the tests wait for one lock.
#[test]
#[ignore = "needs the flags of the script: run it with `mise run central`"]
fn the_stores_of_the_tests_share_no_count_of_their_memory() {
    let sql = rusqlite::Connection::open_in_memory().expect("a store");
    let is_so = "SELECT sqlite_compileoption_used('DEFAULT_MEMSTATUS=0')";
    let is_so: bool = sql.query_row(is_so, [], |r| r.get(0)).expect("told");
    assert!(
        is_so,
        "SQLite was built without the LIBSQLITE3_FLAGS of scripts/central.sh"
    );
}

/// The end-to-end run of a client in another language: `client.mjs`, over the contract's
/// TypeScript package.
#[tokio::test]
#[ignore = "needs Node: run it with `mise run central`"]
async fn a_client_in_another_language_runs_end_to_end() {
    let install = Install::new();
    install.write_config(&config(&install, |_| {}), 0o600);
    let service = install.start(&["--lab"]).await;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/client.mjs");
    let run = node()
        .arg(script)
        .arg(format!("ws://{}/", service.addr()))
        .arg(install.store().with_file_name("control.sock"))
        .output();
    let out = tokio::time::timeout(Duration::from_secs(60), run)
        .await
        .expect("in time")
        .expect("node runs");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{error}");
    let said = String::from_utf8_lossy(&out.stdout);
    print!("{said}");
    let summary: Value = serde_json::from_str(said.lines().last().expect("a line")).expect("json");
    assert_eq!(summary["passed"], 12, "{said}");
}
