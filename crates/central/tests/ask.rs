//! The commands of the program that ask a running service: `pair`, `devices` and `remove`, as the
//! owner runs them. And what no output of any of it may hold: a code or a token.

mod support;

use client_contract::*;
use rustix::process::Signal;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use support::device::*;
use support::http::get;
use support::process::Install;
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
        let mut child = install
            .command(&["pair"])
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
        include_str!("../src/schema/001.sql"),
        include_str!("../src/schema/002.sql"),
        include_str!("../src/schema/003.sql"),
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
    assert_eq!(version(), 6);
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
    // At the bound it starts.
    install.write_config(&config_of(&store(room)), 0o600);
    assert!(install.start(&[]).await.addr.is_some());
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
/// and without it. With that line in another place the service says what the page says it does.
#[tokio::test]
async fn the_settings_of_the_install_page_start_the_service() {
    let page = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/install.md");
    let page = std::fs::read_to_string(page).expect("the page");
    let blocks: Vec<_> = page
        .split("```json\n")
        .skip(1)
        .map(|after| after.split("```").next().expect("its end"))
        .collect();
    let [settings, line, with_line] = blocks[..] else {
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
    for (settings, has_address) in [(settings, false), (with_line, true)] {
        let install = laid(settings);
        let service = install.start(&[]).await;
        assert_eq!(get(service.addr(), "/").await.status, 200);
        let pairing = Pairing::start(&install).await;
        assert!(!pairing.printed.contains("serves no page"));
        let is_outside = pairing.printed.contains("On another device:");
        assert_eq!(is_outside, has_address);
    }
}
