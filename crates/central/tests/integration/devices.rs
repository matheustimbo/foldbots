//! The owner's devices: a link lets one in, a list says who is in, the four commands of a device, and
//! what is left of a credential that was replaced or whose device left. Who never had one is in
//! `kept_out.rs`.

use crate::support;

use central::{Limits, SERVED_VERSION, Step, Timing};
use client_contract::bounds::DEVICES_MAX;
use client_contract::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use support::client::{ACCEPTED, ALREADY, Client, open_with, post as message, protocols, rejected};
use support::device::*;
use support::http::{Answered, request, say, try_say};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
/// A code of the right form that no link has.
const WRONG: &str = "WWWWWWWWWWWWWWWWWWWWWW";

async fn world(change: impl FnOnce(&mut Limits)) -> World {
    let mut limits = Limits {
        hello_within: HANG,
        ..Limits::default()
    };
    change(&mut limits);
    let timing = Timing {
        tick: Duration::from_millis(5),
        // On a busy machine a test goes on for minutes without a look at each client, and one that answers
        // no ping meanwhile is taken for gone.
        ping_after: HOUR,
        ..Timing::default()
    };
    World::alone(seed(), limits, timing).await
}

/// One whose service looks at nothing on its own, so what waits for a frozen core is what the test sent.
async fn still_world(change: impl FnOnce(&mut Limits)) -> World {
    let mut limits = Limits {
        hello_within: HANG,
        ..Limits::default()
    };
    change(&mut limits);
    let timing = Timing {
        tick: HOUR,
        // No test of this world is about a client that is slow, and on a busy machine each of them is.
        asks_within: HANG,
        request_within: HANG,
        close_hurried: HANG,
        ..Timing::default()
    };
    World::alone(seed(), limits, timing).await
}

/// Lets a device in, and comes back once the core has nothing left to do for its link. The end of one is
/// a job too, and a test that freezes the core right after would wait with that one in its way.
async fn let_in_and_settle(world: &World, name: &str) -> Machine {
    let (mut call, code) = Call::pair(&world.socket()).await;
    let device = paired(&pair(world.addr(), &code, name).await, name);
    assert_eq!(call.told().await.expect("used")["told"], "used");
    // The service queued that job before it said so, and this one behind it.
    listed(world).await;
    device
}

/// Waits until one job stands in the frozen core and `behind` wait for it.
async fn until_waiting(world: &World, behind: usize) {
    soon(async {
        while !(world.gate.holds() && world.queued().1 == behind) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

/// Waits until the core has nothing left to do.
async fn until_waiting_none(world: &World) {
    soon(async {
        while world.queued() != (0, 0) || world.connected() > 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

fn remove(id: &ClientId) -> Command {
    let client_id = id.clone();
    Command::RemoveDevice(RemoveDevice { client_id })
}

fn notice(id: &ClientId) -> Command {
    let client_id = id.clone();
    Command::NoticeDevice(NoticeDevice { client_id })
}

fn end(id: &DeviceLinkId) -> Command {
    let link_id = id.clone();
    Command::EndDeviceLink(EndDeviceLink { link_id })
}

fn removed(id: &ClientId) -> Reply {
    Reply::DevicesRemoved(DevicesRemoved {
        client_ids: list(vec![id.clone()]),
    })
}

async fn make(client: &mut Client) -> DeviceLinkMade {
    match client.ask(Command::MakeDeviceLink).await {
        Reply::DeviceLinkMade(made) => made,
        other => panic!("no link: {other:?}"),
    }
}

async fn devices(client: &mut Client) -> Vec<Device> {
    let state = client.state().await;
    state.devices.expect("a device is told of them").to_vec()
}

/// Who let each device in, by names.
fn authors(devices: &[Device]) -> Vec<(&str, Option<&str>)> {
    let name = |id: &ClientId| {
        let author = devices.iter().find(|d| d.client_id == *id);
        author.expect("the author is in the list").name.as_str()
    };
    let author = |d: &'_ Device| d.added_by.as_ref().map(name);
    devices
        .iter()
        .map(|d| (d.name.as_str(), author(d)))
        .collect()
}

/// Whether the device that let each in has left since.
fn orphans(devices: &[Device]) -> Vec<(&str, Option<bool>)> {
    devices
        .iter()
        .map(|d| (d.name.as_str(), d.author_removed))
        .collect()
}

/// `maker` lets a device in from its own connection.
async fn invite(world: &World, maker: &mut Client, name: &str) -> Machine {
    let link = make(maker).await;
    paired(&pair(world.addr(), &link.code.0, name).await, name)
}

async fn ending(client: &mut Client) -> (DeviceLinkId, DeviceLinkEnding) {
    let ended = |event: &Event| match event {
        Event::DeviceLinkEnded(e) => Some((e.link_id.clone(), e.ending.clone())),
        _ => None,
    };
    client.event(ended).await
}

/// Every link that ended while this connection was open.
async fn endings(client: &mut Client) -> Vec<(DeviceLinkId, DeviceLinkEnding)> {
    // What came before its reply was sent before it.
    client.state().await;
    let ended = client.frames.iter().filter_map(|frame| match frame {
        ServiceFrame::Event(e) => match &e.event {
            Event::DeviceLinkEnded(e) => Some((e.link_id.clone(), e.ending.clone())),
            _ => None,
        },
        ServiceFrame::Reply(_) => None,
    });
    ended.collect()
}

async fn changed(client: &mut Client) -> Vec<Device> {
    let devices = |event: &Event| match event {
        Event::DevicesChanged(e) => Some(e.devices.to_vec()),
        _ => None,
    };
    client.event(devices).await
}

async fn remove_by_command(world: &World, id: &ClientId) {
    let remove = json!({ "order": "remove", "clientId": id });
    let told = order(&world.socket(), remove).await;
    assert_eq!(told["told"], "removed");
}

/// The devices, by the computer's own command.
async fn listed(world: &World) -> Vec<Device> {
    let told = order(&world.socket(), json!({ "order": "devices" })).await;
    serde_json::from_value(told["devices"].clone()).expect("a list")
}

/// Waits until the service answers `refusal` to this device's `/session`.
async fn until_refused(world: &World, device: &Machine, refusal: EntryRefusal) {
    soon(async {
        while device.refused(world.addr()).await != Some(refusal.clone()) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

// ---------- getting in ----------

#[tokio::test]
async fn a_link_lets_one_device_in_and_the_device_is_the_client() {
    let world = world(|_| {}).await;
    let (mut call, code) = Call::pair(&world.socket()).await;
    let answer = pair(world.addr(), &code, "laptop").await;
    assert_eq!(answer.header("cache-control"), Some("no-store"));
    assert_eq!(answer.header("set-cookie"), None);
    let laptop = paired(&answer, "laptop");
    assert_eq!(laptop.token.len(), 43);
    let used = json!({ "told": "used", "clientId": laptop.id, "name": "laptop" });
    assert_eq!(call.told().await, Some(used));
    assert_eq!(call.told().await, None);

    let mut client = laptop.connect(world.addr()).await;
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    let Reply::Welcome(welcome) = client.ask(hello).await else {
        panic!("not welcomed");
    };
    assert_eq!(welcome.client_id, laptop.id);
    assert_eq!(welcome.contract_version, SERVED_VERSION);
    let now = timestamp(&world);
    let expected = Device {
        client_id: laptop.id.clone(),
        name: text("laptop"),
        added_at: now.clone(),
        last_seen_at: now,
        way: DeviceWay::ThisComputer,
        // It had no other to show a notice.
        noticed: true,
        added_by: None,
        author_removed: Some(false),
    };
    assert_eq!(devices(&mut client).await, [expected]);

    // Another device comes late.
    let late = pair(world.addr(), &code, "phone").await;
    assert_refused(&late, 410, EntryRefusal::LinkUsed);
    assert_eq!(devices(&mut client).await.len(), 1);
}

#[tokio::test]
async fn two_devices_race_for_one_link_and_one_gets_in() {
    let world = still_world(|l| l.links_per_minute = 100).await;
    // Both pass the door and wait for the core together.
    let (_call, code) = Call::pair(&world.socket()).await;
    world.gate.freeze();
    let addr = world.addr();
    let ask = |name: &'static str| {
        let code = code.clone();
        tokio::spawn(async move { pair(addr, &code, name).await })
    };
    let both = [ask("one"), ask("two")];
    until_waiting(&world, 1).await;
    world.gate.thaw();
    let mut answers = vec![];
    for one in both {
        answers.push(one.await.expect("answered"));
    }
    answers.sort_by_key(|a| a.status);
    assert_eq!(answers[0].status, 200);
    assert_refused(&answers[1], 410, EntryRefusal::LinkUsed);

    // And at any other moment.
    for round in 0..20 {
        let (_call, code) = Call::pair(&world.socket()).await;
        let names = [format!("a{round}"), format!("b{round}")];
        let (one, two) = tokio::join!(pair(addr, &code, &names[0]), pair(addr, &code, &names[1]));
        let mut both = [one.status, two.status];
        both.sort_unstable();
        assert_eq!(both, [200, 410], "round {round}");
    }
    assert_eq!(listed(&world).await.len(), 21);
}

#[tokio::test]
async fn a_device_that_lost_its_answer_asks_again_while_it_is_authorised() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let (mut call, code) = Call::pair(&world.socket()).await;
    // It sends the request and is gone.
    let body = pair_body(&code, "phone");
    let more = format!("Content-Length: {}\r\n", body.len());
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    let asked = request(addr, "POST", "/pair", &more) + &body;
    stream.write_all(asked.as_bytes()).await.expect("sent");
    assert_eq!(call.told().await.expect("used")["told"], "used");
    drop(stream);

    let first = paired(&pair(addr, &code, "phone").await, "phone");
    let second = paired(&pair(addr, &code, "phone").await, "phone");
    assert_eq!(first.id, second.id);
    // The new credential takes the place of the first.
    let stranger = (401, Some(EntryRefusal::NotPaired));
    assert_eq!(knock(addr, "phone", &opens(&first.token)).await, stranger);
    assert_eq!(second.refused(addr).await, None);
    let mut client = second.client(addr).await;
    assert_eq!(devices(&mut client).await.len(), 1);

    let other = pair(addr, &code, "tablet").await;
    assert_refused(&other, 410, EntryRefusal::LinkUsed);

    // Once it was removed, its own link does not let it in again.
    remove_by_command(&world, &first.id).await;
    let back = pair(addr, &code, "phone").await;
    assert_refused(&back, 410, EntryRefusal::LinkUsed);

    // Nor does a link whose time is over.
    let (_call, code) = Call::pair(&world.socket()).await;
    let phone = paired(&pair(addr, &code, "phone").await, "phone");
    assert_eq!(phone.id, first.id, "a client keeps its id");
    world.pass(5 * MINUTE);
    let late = pair(addr, &code, "phone").await;
    assert_refused(&late, 410, EntryRefusal::LinkUsed);
    assert_eq!(phone.refused(addr).await, None);
}

/// Removed and let in again by a new link, a device does not come in by the old one either.
#[tokio::test]
async fn an_old_link_stays_used_for_a_device_let_in_again_by_another() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let (_old, old) = Call::pair(&world.socket()).await;
    let phone = paired(&pair(addr, &old, "phone").await, "phone");
    remove_by_command(&world, &phone.id).await;
    let again = world.let_in("phone").await;
    assert_refused(
        &pair(addr, &old, "phone").await,
        410,
        EntryRefusal::LinkUsed,
    );
    assert_eq!(again.refused(addr).await, None);
}

#[tokio::test]
async fn a_link_lives_five_minutes_by_either_clock() {
    let life = 5 * MINUTE;
    let almost = life - Duration::from_millis(1);
    // Nobody looks at the links meanwhile: the door itself must see that the time is over.
    let world = still_world(|_| {}).await;
    let addr = world.addr();
    let expired = |answer: Answered| assert_refused(&answer, 410, EntryRefusal::LinkExpired);

    let (_call, code) = Call::pair(&world.socket()).await;
    world.pass(almost);
    paired(&pair(addr, &code, "in-time").await, "in-time");

    let (_call, code) = Call::pair(&world.socket()).await;
    world.pass(life);
    expired(pair(addr, &code, "late").await);

    // Someone sets the wall clock back: the link lives no longer for it.
    let (_call, code) = Call::pair(&world.socket()).await;
    world
        .set_by
        .fetch_sub(3_600_000, std::sync::atomic::Ordering::SeqCst);
    world.pass(almost);
    world.pass(Duration::from_millis(1));
    expired(pair(addr, &code, "late").await);

    // Or ahead, or the computer slept, for which the steady clock may stop.
    let (_call, code) = Call::pair(&world.socket()).await;
    world.set_ahead(life);
    expired(pair(addr, &code, "late").await);
    let (_call, code) = Call::pair(&world.socket()).await;
    world.set_ahead(almost);
    paired(&pair(addr, &code, "awake").await, "awake");
}

#[tokio::test]
async fn a_link_ends_with_the_service_and_the_devices_stay() {
    let mut world = world(|_| {}).await;
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(world.addr()).await;
    let link = make(&mut client).await;
    let state = client.state().await;
    assert_eq!(state.open_link_id, Some(link.link_id.clone()));
    world.stop().await;
    world.start().await;
    let mut client = laptop.client(world.addr()).await;
    assert_eq!(client.state().await.open_link_id, None);
    let late = pair(world.addr(), &link.code.0, "phone").await;
    assert_refused(&late, 404, EntryRefusal::LinkUnknown);
    assert_eq!(devices(&mut client).await.len(), 1);
}

/// Each secret is its own, and of the length and the letters the contract says.
#[tokio::test]
async fn no_two_codes_and_no_two_tokens_are_the_same() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let (mut codes, mut tokens) = (vec![], vec![]);
    for name in ["laptop", "phone"] {
        let (_call, code) = Call::pair(&world.socket()).await;
        // The second time for an answer that was lost.
        for _ in 0..2 {
            tokens.push(paired(&pair(addr, &code, name).await, name).token);
        }
        codes.push(code);
    }
    for (secrets, length) in [(codes, 22), (tokens, 43)] {
        let distinct: BTreeSet<&String> = secrets.iter().collect();
        // None is shown when this fails.
        assert!(distinct.len() == secrets.len(), "two are the same");
        let base64url = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let fits = |s: &String| s.len() == length && s.chars().all(base64url);
        assert!(secrets.iter().all(fits), "one of another form");
    }
}

// ---------- the door ----------

#[tokio::test]
async fn a_page_gets_a_cookie_no_script_reads_and_never_its_token() {
    let world = World::with_web(Limits::default(), Timing::default()).await;
    let addr = world.addr();
    let page = format!("Origin: http://{addr}\r\n");
    let (_call, code) = Call::pair(&world.socket()).await;
    let answer = post(addr, "/pair", &page, &pair_body(&code, "browser")).await;
    assert_eq!(answer.status, 200);
    let body = PairAnswer::from_text(&String::from_utf8_lossy(&answer.body)).expect("an answer");
    assert_eq!(body.token, None);
    let cookie = answer.header("set-cookie").expect("a cookie");
    let (pair, attributes) = cookie.split_once("; ").expect("attributes");
    assert_eq!(
        attributes,
        "Path=/; HttpOnly; SameSite=Strict; Max-Age=34560000"
    );
    let (name, token) = pair.split_once('=').expect("a value");
    assert_eq!(name, format!("foldbots-{}", addr.port()));
    assert_eq!(token.len(), 43);

    let cookies = format!("Cookie: theirs=1; {pair}\r\n");
    let renewed = session(addr, "browser", &(page.clone() + &cookies)).await;
    assert_eq!((renewed.status, &renewed.body[..]), (204, &b""[..]));
    assert_eq!(renewed.header("set-cookie"), Some(cookie));

    let bearer = format!("Authorization: Bearer {token}\r\n");
    for (why, name, more) in [
        ("no credential", "browser", page.clone()),
        ("another key", "other", page.clone() + &cookies),
        ("a cookie of no page", "browser", cookies.clone()),
        ("a token in a page", "browser", page.clone() + &bearer),
        (
            "a wrong token",
            "browser",
            format!("{page}Cookie: {name}={}\r\n", "T".repeat(43)),
        ),
        (
            "the cookie of another port",
            "browser",
            format!("{page}Cookie: foldbots-{}={token}\r\n", addr.port() ^ 1),
        ),
        (
            "a cookie with more behind its token",
            "browser",
            format!("{page}Cookie: {pair}x\r\n"),
        ),
        (
            "more behind the token",
            "browser",
            format!("Authorization: Bearer {token}x\r\n"),
        ),
    ] {
        let answer = session(addr, name, &more).await;
        assert_eq!(answer.status, 401, "{why}");
        assert_eq!(refusal(&answer), EntryRefusal::NotPaired, "{why}");
        assert_eq!(answer.header("set-cookie"), None, "{why}");
    }
    // Another service of this computer can set a second cookie of that name.
    let two = format!("{page}Cookie: {name}={}; {pair}\r\n", "T".repeat(43));
    assert_eq!(session(addr, "browser", &two).await.status, 204);

    // The same at the upgrade, whose refusals are in `kept_out.rs`.
    let own = [
        ("sec-websocket-protocol", &protocols("browser")[..]),
        ("origin", &format!("http://{addr}")),
        ("cookie", pair),
    ];
    let mut client = Client::over(open_with(addr, &own).await.expect("connected"));
    assert_eq!(client.hello().await, body.client_id);
}

#[tokio::test]
async fn the_door_refuses_in_the_contracts_order_and_words() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let good = pair_body(WRONG, "phone");
    for target in ["/pair", "/session"] {
        let evil = "Origin: http://evil.example\r\n";
        assert_eq!(post(addr, target, evil, &good).await.status, 403);
        let named = format!(
            "POST {target} HTTP/1.1\r\nHost: evil.example\r\nContent-Length: 2\r\n\r\n{{}}"
        );
        assert_eq!(say(addr, named.as_bytes()).await.status, 403);
        // Refused by what it says of itself: the body never comes.
        let long = request(addr, "POST", target, "Content-Length: 1025\r\n");
        assert_eq!(say(addr, long.as_bytes()).await.status, 413);
        let chunked = request(addr, "POST", target, "Transfer-Encoding: chunked\r\n")
            + &format!("401\r\n{}\r\n0\r\n\r\n", "x".repeat(0x401));
        assert_eq!(say(addr, chunked.as_bytes()).await.status, 413);
        let short = json!({ "code": "short", "name": "phone", "key": "short" }).to_string();
        for wrong in ["", "{", "[]", "{}", "\u{0}", &short] {
            let answer = post(addr, target, "", wrong).await;
            assert_refused(&answer, 400, EntryRefusal::Invalid);
        }
        for method in ["GET", "PUT", "DELETE", "OPTIONS", "HEAD"] {
            let asked = request(addr, method, target, "");
            let answer = say(addr, asked.as_bytes()).await;
            // This service has no page, so nothing of `/pair` but its `POST`.
            let wanted = if target == "/pair" { 404 } else { 405 };
            assert_eq!(answer.status, wanted, "{method} {target}");
        }
    }
    let blank = pair_body(WRONG, "x").replace("\"x\"", "\" \\u3000\"");
    assert_refused(
        &post(addr, "/pair", "", &blank).await,
        400,
        EntryRefusal::Invalid,
    );
    assert_refused(
        &pair(addr, WRONG, "phone").await,
        404,
        EntryRefusal::LinkUnknown,
    );
    let nobody = session(addr, "phone", "").await;
    assert_refused(&nobody, 401, EntryRefusal::NotPaired);
}

/// Only so many wait for the store, and only those the door took: a stranger takes no place of theirs.
#[tokio::test]
async fn a_full_door_says_so_and_still_judges_strangers() {
    let world = still_world(|l| l.entries = 2).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    let (_call, code) = Call::pair(&world.socket()).await;
    world.gate.freeze();
    let ask = || {
        let laptop = laptop.clone();
        tokio::spawn(async move { laptop.refused(addr).await })
    };
    let both = [ask(), ask()];
    until_waiting(&world, 1).await;
    let more = format!("Authorization: {}\r\n", laptop.bearer());
    assert_eq!(session(addr, "laptop", &more).await.status, 503);
    assert_eq!(pair(addr, &code, "phone").await.status, 503);
    assert_refused(
        &session(addr, "phone", "").await,
        401,
        EntryRefusal::NotPaired,
    );
    let wrong = pair(addr, WRONG, "phone").await;
    assert_refused(&wrong, 404, EntryRefusal::LinkUnknown);
    world.gate.thaw();
    for one in both {
        assert_eq!(one.await.expect("answered"), None);
    }
    paired(&pair(addr, &code, "phone").await, "phone");
}

/// The first half of a request to be let in. The rest never comes.
async fn half(addr: std::net::SocketAddr, target: &str) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    let half = request(addr, "POST", target, "Content-Length: 900\r\n") + "{";
    stream.write_all(half.as_bytes()).await.expect("sent");
    stream
}

/// Any program of this computer can send such halves, and open each again once it is closed.
#[tokio::test]
async fn halves_of_requests_keep_no_device_out() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let (_call, code) = Call::pair(&world.socket()).await;
    let mut attack = tokio::task::JoinSet::new();
    let begun = std::sync::Arc::new(tokio::sync::Barrier::new(65));
    for n in 0..64 {
        let begun = begun.clone();
        attack.spawn(async move {
            let target = ["/pair", "/session"][n % 2];
            let mut stream = half(addr, target).await;
            begun.wait().await;
            loop {
                // Until the service gives it up.
                tokio::io::copy(&mut stream, &mut tokio::io::sink())
                    .await
                    .ok();
                stream = half(addr, target).await;
            }
        });
    }
    soon(begun.wait()).await;
    for round in 0..200 {
        let more = format!("Authorization: {}\r\n", laptop.bearer());
        let answer = session(addr, "laptop", &more).await;
        assert_eq!(answer.status, 204, "round {round}");
    }
    paired(&pair(addr, &code, "phone").await, "phone");
    attack.shutdown().await;
}

/// They are bounded all the same: a connection that did not ask whole has one of the places of those
/// without a seat, and the one there longest makes way.
#[tokio::test]
async fn only_so_many_halves_of_requests_stand() {
    let limits = Limits {
        handshakes: 4,
        ..Limits::default()
    };
    let timing = Timing {
        request_within: HOUR,
        ..Timing::default()
    };
    let world = World::alone(seed(), limits, timing).await;
    let mut halves = vec![];
    for _ in 0..6 {
        halves.push(half(world.addr(), "/pair").await);
    }
    for stream in &mut halves[..2] {
        // Closed or reset, and never answered.
        let read = soon(stream.read_u8()).await;
        assert!(read.is_err());
    }
    for stream in &mut halves[2..] {
        let read = tokio::time::timeout(Duration::from_millis(50), stream.read_u8()).await;
        assert!(read.is_err(), "one that has a place was closed");
    }
}

/// A body that comes a byte at a time has no longer than any other request.
#[tokio::test]
async fn a_body_that_does_not_come_whole_is_given_up() {
    let timing = Timing {
        request_within: Duration::from_millis(300),
        ..Timing::default()
    };
    let world = World::alone(seed(), Limits::default(), timing).await;
    let mut stream = TcpStream::connect(world.addr()).await.expect("connected");
    let half = request(world.addr(), "POST", "/pair", "Content-Length: 900\r\n");
    stream.write_all(half.as_bytes()).await.expect("sent");
    let mut sent = 0;
    soon(async {
        while sent < 900 && stream.write_all(b" ").await.is_ok() {
            sent += 1;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(sent < 900, "it waited for the whole body");
}

/// The time to send a request is its client's. A service that is busy takes none of it: the device would be in
/// the list, and never hear its credential.
#[tokio::test]
async fn a_request_that_came_whole_waits_for_a_busy_service() {
    let request_within = Duration::from_millis(300);
    let timing = Timing {
        tick: HOUR,
        request_within,
        ..Timing::default()
    };
    let world = World::alone(seed(), Limits::default(), timing).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    let (_call, code) = Call::pair(&world.socket()).await;
    listed(&world).await;

    world.gate.freeze();
    let asks = tokio::spawn(async move { laptop.refused(addr).await });
    until_waiting(&world, 0).await;
    let pairs = tokio::spawn(async move { pair(addr, &code, "phone").await });
    until_waiting(&world, 1).await;
    tokio::time::sleep(4 * request_within).await;
    world.gate.thaw();
    assert_eq!(asks.await.expect("answered"), None);
    let phone = paired(&pairs.await.expect("answered"), "phone");
    phone.client(addr).await;
}

/// It waits for so long and no longer.
#[tokio::test]
async fn a_request_the_service_does_not_come_to_is_given_up() {
    let timing = Timing {
        tick: HOUR,
        answered_within: Duration::from_millis(300),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    let name = GUESTS[0];
    world.gate.freeze();
    let more = format!("Authorization: Bearer {}\r\n", token_of(name));
    let body = json!({ "key": key_of(name) }).to_string();
    let asked = posted(world.addr(), "/session", &more, &body);
    assert!(try_say(world.addr(), asked.as_bytes()).await.is_none());
    world.gate.thaw();
}

#[tokio::test]
async fn guessing_is_bounded_and_keeps_no_right_code_out() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let (_call, code) = Call::pair(&world.socket()).await;
    for _ in 0..10 {
        let wrong = pair(addr, WRONG, "guess").await;
        assert_refused(&wrong, 404, EntryRefusal::LinkUnknown);
    }
    for _ in 0..3 {
        let wrong = pair(addr, WRONG, "guess").await;
        assert_refused(&wrong, 429, EntryRefusal::TooManyAttempts);
    }
    paired(&pair(addr, &code, "phone").await, "phone");
    world.pass(MINUTE);
    let wrong = pair(addr, WRONG, "guess").await;
    assert_refused(&wrong, 404, EntryRefusal::LinkUnknown);
}

// ---------- links ----------

#[tokio::test]
async fn one_link_is_open_and_its_maker_hears_how_it_ended() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let mut ended = vec![];
    let phone = invite(&world, &mut client, "phone").await;
    // The list with the new device comes before the end of its link.
    assert_eq!(changed(&mut client).await.len(), 2);
    let used = DeviceLinkEnding::Used(UsedLink {
        client_id: phone.id.clone(),
    });
    let (first, how) = ending(&mut client).await;
    assert_eq!(how, used);
    ended.push((first, used));

    // A newer link takes the place of the open one, whoever makes either.
    let first = make(&mut client).await;
    let ends = first.ends_at.0.clone();
    assert_eq!(
        (ends.as_str(), &first.address),
        ("2026-12-21T07:50:00Z", &None)
    );
    let mut theirs = phone.client(addr).await;
    let second = make(&mut theirs).await;
    ended.push((first.link_id.clone(), DeviceLinkEnding::Replaced));
    let late = pair(addr, &first.code.0, "tablet").await;
    assert_refused(&late, 410, EntryRefusal::LinkExpired);
    let (mut call, code) = Call::pair(&world.socket()).await;
    ended.push((second.link_id.clone(), DeviceLinkEnding::Replaced));
    let third = make(&mut client).await;
    assert_eq!(call.told().await, Some(json!({ "told": "replaced" })));
    let late = pair(addr, &code, "tablet").await;
    assert_refused(&late, 410, EntryRefusal::LinkExpired);

    // Only its maker ends one.
    let not_found = rejected(CommandRejection::NotFound);
    assert_eq!(theirs.ask(end(&third.link_id)).await, not_found);
    assert_eq!(theirs.state().await.open_link_id, None);
    assert_eq!(client.ask(end(&third.link_id)).await, ACCEPTED);
    ended.push((third.link_id.clone(), DeviceLinkEnding::Cancelled));
    assert_eq!(client.ask(end(&third.link_id)).await, ALREADY);
    let unknown = DeviceLinkId("link_none".into());
    assert_eq!(client.ask(end(&unknown)).await, not_found);
    assert_eq!(endings(&mut client).await, ended);
    assert_eq!(endings(&mut theirs).await, ended[1..]);

    // Its time ends it, and the service says so by itself.
    let last = make(&mut client).await;
    world.pass(5 * MINUTE);
    let expired = (last.link_id, DeviceLinkEnding::Expired);
    assert_eq!(ending(&mut client).await, expired);
    assert_eq!(client.state().await.open_link_id, None);
}

#[tokio::test]
async fn a_resent_command_makes_no_second_link_and_tells_no_code() {
    let world = world(|_| {}).await;
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(world.addr()).await;
    let sent = support::client::envelope(Command::MakeDeviceLink);
    let Reply::DeviceLinkMade(made) = client.ask_with(&sent).await else {
        panic!("no link");
    };
    assert_eq!(client.ask_with(&sent).await, ALREADY);
    assert_eq!(client.state().await.open_link_id, Some(made.link_id));
}

#[tokio::test]
async fn each_maker_makes_ten_links_a_minute() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let mut phone = invite(&world, &mut client, "phone")
        .await
        .client(addr)
        .await;
    for _ in 0..9 {
        make(&mut client).await;
    }
    let last = client.state().await.open_link_id;
    let busy = rejected(CommandRejection::Busy);
    let eleventh = support::client::envelope(Command::MakeDeviceLink);
    assert_eq!(client.ask_with(&eleventh).await, busy);
    // The refusal cost it nothing, and binds no other.
    assert_eq!(client.state().await.open_link_id, last);
    make(&mut phone).await;
    // One was made to let the laptop in.
    for _ in 0..9 {
        Call::pair(&world.socket()).await;
    }
    let told = order(&world.socket(), json!({ "order": "pair" })).await;
    assert_eq!(told, json!({ "told": "tooManyLinks" }));
    world.pass(MINUTE);
    let again = client.ask_with(&eleventh).await;
    assert!(matches!(again, Reply::DeviceLinkMade(_)), "{again:?}");
}

#[tokio::test]
async fn a_space_takes_so_many_devices() {
    let world = world(|l| {
        l.devices = 3;
        l.links_per_minute = 100;
    })
    .await;
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(world.addr()).await;
    let phone = invite(&world, &mut client, "phone").await;
    invite(&world, &mut client, "tablet").await;
    let full = rejected(CommandRejection::TooManyDevices);
    assert_eq!(client.ask(Command::MakeDeviceLink).await, full);
    let told = order(&world.socket(), json!({ "order": "pair" })).await;
    assert_eq!(told, json!({ "told": "tooManyDevices" }));
    // One that left holds no place.
    assert_eq!(client.ask(remove(&phone.id)).await, removed(&phone.id));
    invite(&world, &mut client, "watch").await;
    assert_eq!(Limits::default().devices, DEVICES_MAX);
}

// ---------- the list ----------

#[tokio::test]
async fn a_new_device_has_a_notice_until_another_dismisses_it() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let phone = invite(&world, &mut client, "phone").await;
    let noticed =
        |devices: Vec<Device>| -> Vec<bool> { devices.iter().map(|d| d.noticed).collect() };
    assert_eq!(noticed(changed(&mut client).await), [true, false]);
    let mut theirs = phone.client(addr).await;
    let itself = theirs.ask(notice(&phone.id)).await;
    assert_eq!(itself, rejected(CommandRejection::Invalid));
    assert_eq!(client.ask(notice(&phone.id)).await, ACCEPTED);
    assert_eq!(noticed(changed(&mut theirs).await), [true, true]);
    assert_eq!(client.ask(notice(&phone.id)).await, ALREADY);
    let nobody = ClientId("client_none".into());
    let not_found = rejected(CommandRejection::NotFound);
    assert_eq!(client.ask(notice(&nobody)).await, not_found);
    assert_eq!(client.ask(remove(&nobody)).await, not_found);

    // Let in again, it has a new credential, and so a new notice. It keeps its author.
    let again = world.let_in("phone").await;
    assert_eq!(again.id, phone.id);
    let stranger = (401, Some(EntryRefusal::NotPaired));
    assert_eq!(knock(addr, "phone", &opens(&phone.token)).await, stranger);
    let devices = devices(&mut client).await;
    assert_eq!(
        authors(&devices),
        [("laptop", None), ("phone", Some("laptop"))]
    );
    assert_eq!(noticed(devices), [true, false]);
}

/// The owner's rule: a removal removes the device it names, and no other.
#[tokio::test]
async fn a_removal_takes_one_device_and_what_it_let_in_passes_to_its_author() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let phone = invite(&world, &mut client, "phone").await;
    let mut phones = phone.client(addr).await;
    let tablet = invite(&world, &mut phones, "tablet").await;
    let mut tablets = tablet.client(addr).await;
    let watch = invite(&world, &mut tablets, "watch").await;
    let link = make(&mut phones).await;

    assert_eq!(client.ask(remove(&phone.id)).await, removed(&phone.id));
    let after = devices(&mut client).await;
    let line = [
        ("laptop", None),
        ("tablet", Some("laptop")),
        ("watch", Some("tablet")),
    ];
    assert_eq!(authors(&after), line);
    // The one that left hears why, and nothing lets it in.
    assert_removed(&mut phones).await;
    assert_eq!(phone.refused(addr).await, Some(EntryRefusal::DeviceRemoved));
    let late = pair(addr, &link.code.0, "guest").await;
    assert_refused(&late, 410, EntryRefusal::LinkExpired);
    // The others are told of the list and of the link, and stay.
    let mut told = changed(&mut tablets).await;
    while told.len() != 3 {
        told = changed(&mut tablets).await;
    }
    assert_eq!(authors(&told), line);
    assert_eq!(
        ending(&mut tablets).await,
        (link.link_id, DeviceLinkEnding::Cancelled)
    );
    for device in [&laptop, &tablet, &watch] {
        assert_eq!(device.refused(addr).await, None, "{}", device.name);
    }
    assert_eq!(client.ask(remove(&phone.id)).await, ALREADY);

    // One may remove its own author, whose author was the computer's command.
    assert_eq!(tablets.ask(remove(&laptop.id)).await, removed(&laptop.id));
    let after = devices(&mut tablets).await;
    assert_eq!(
        authors(&after),
        [("tablet", None), ("watch", Some("tablet"))]
    );
    // And itself.
    let sent = support::client::envelope(remove(&tablet.id));
    tablets.send(&sent).await;
    assert_removed(&mut tablets).await;
    let mut last = watch.client(addr).await;
    assert_eq!(authors(&devices(&mut last).await), [("watch", None)]);
}

/// The list alone would say that the device it passed to had let it in.
#[tokio::test]
async fn every_device_hears_that_the_one_that_let_a_device_in_left() {
    let mut world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let phone = invite(&world, &mut client, "phone").await;
    let mut phones = phone.client(addr).await;
    let tablet = invite(&world, &mut phones, "tablet").await;
    let mut tablets = tablet.client(addr).await;
    let watch = invite(&world, &mut tablets, "watch").await;
    let nobody_left = [
        ("laptop", Some(false)),
        ("phone", Some(false)),
        ("tablet", Some(false)),
        ("watch", Some(false)),
    ];
    assert_eq!(orphans(&devices(&mut client).await), nobody_left);

    // By the app. The one that removed it and the others are told the same, by the event and by the state, and
    // so is one that speaks the version before.
    let mut older = watch.connect(addr).await;
    let hello = Command::Hello(Hello {
        contract_version: 4,
    });
    assert!(matches!(older.ask(hello).await, Reply::Welcome(_)));
    assert_eq!(client.ask(remove(&phone.id)).await, removed(&phone.id));
    let moved = [
        ("laptop", Some(false)),
        ("tablet", Some(true)),
        ("watch", Some(false)),
    ];
    for other in [&mut tablets, &mut older] {
        let mut told = soon(changed(other)).await;
        while told.len() != 3 {
            told = soon(changed(other)).await;
        }
        assert_eq!(orphans(&told), moved);
        assert_eq!(orphans(&devices(other).await), moved);
    }
    assert_eq!(orphans(&devices(&mut client).await), moved);

    // It is written down.
    world.stop().await;
    world.start().await;
    let addr = world.addr();
    let mut tablets = tablet.client(addr).await;
    assert_eq!(orphans(&devices(&mut tablets).await), moved);

    // By the computer's command, and the author's author: the tablet has none left.
    remove_by_command(&world, &laptop.id).await;
    let after = devices(&mut tablets).await;
    assert_eq!(
        authors(&after),
        [("tablet", None), ("watch", Some("tablet"))]
    );
    assert_eq!(
        orphans(&after),
        [("tablet", Some(true)), ("watch", Some(false))]
    );

    // The one that left comes back, let in by the watch. That does not make it the tablet's author again.
    let mut watches = watch.client(addr).await;
    let back = invite(&world, &mut watches, "phone").await;
    assert_eq!(back.id, phone.id);
    // And the tablet, let in again while the list has it, stays where it stood.
    invite(&world, &mut watches, "tablet").await;
    let after = devices(&mut watches).await;
    let line = [
        ("tablet", None),
        ("watch", Some("tablet")),
        ("phone", Some("watch")),
    ];
    assert_eq!(authors(&after), line);
    let line = [
        ("tablet", Some(true)),
        ("watch", Some(false)),
        ("phone", Some(false)),
    ];
    assert_eq!(orphans(&after), line);

    // One whose author had left is removed and let in by the command: its past is not said of it.
    assert_eq!(watches.ask(remove(&tablet.id)).await, removed(&tablet.id));
    world.let_in("tablet").await;
    let line = [
        ("watch", Some(true)),
        ("phone", Some(false)),
        ("tablet", Some(false)),
    ];
    assert_eq!(orphans(&devices(&mut watches).await), line);
}

/// Both are in the core's queue before it does either.
#[tokio::test]
async fn two_removals_at_once_leave_what_one_after_the_other_would() {
    let world = still_world(|_| {}).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    let mut laptops = laptop.client(addr).await;
    let phone = invite(&world, &mut laptops, "phone").await;
    let mut phones = phone.client(addr).await;
    let tablet = invite(&world, &mut phones, "tablet").await;
    let mut tablets = tablet.client(addr).await;
    let watch = invite(&world, &mut tablets, "watch").await;
    let mut watches = watch.client(addr).await;
    listed(&world).await;

    // The two in the middle of the line. Whichever goes first, the watch ends under the laptop.
    world.gate.freeze();
    let (one, other, ()) = tokio::join!(
        laptops.ask(remove(&phone.id)),
        watches.ask(remove(&tablet.id)),
        async {
            until_waiting(&world, 1).await;
            world.gate.thaw();
        }
    );
    assert_eq!((one, other), (removed(&phone.id), removed(&tablet.id)));
    let after = devices(&mut watches).await;
    assert_eq!(
        authors(&after),
        [("laptop", None), ("watch", Some("laptop"))]
    );
    assert_eq!(
        orphans(&after),
        [("laptop", Some(false)), ("watch", Some(true))]
    );

    // Each the other. The first one does it, and what the other had asked goes with it.
    world.gate.freeze();
    laptops
        .send(&support::client::envelope(remove(&watch.id)))
        .await;
    until_waiting(&world, 0).await;
    watches
        .send(&support::client::envelope(remove(&laptop.id)))
        .await;
    until_waiting(&world, 1).await;
    world.gate.thaw();
    assert_removed(&mut watches).await;
    assert_eq!(
        orphans(&devices(&mut laptops).await),
        [("laptop", Some(false))]
    );
}

/// The device that made the link is removed while another comes in by it.
#[tokio::test]
async fn a_removal_beside_an_entry_by_the_link_of_that_device_goes_before_it_or_after_it() {
    for removal_first in [true, false] {
        let world = still_world(|_| {}).await;
        let (addr, socket) = (world.addr(), world.socket());
        let_in_and_settle(&world, "laptop").await;
        let phone = let_in_and_settle(&world, "phone").await;
        let mut phones = phone.client(addr).await;
        let code = make(&mut phones).await.code.0;
        listed(&world).await;

        let one = json!({ "order": "remove", "clientId": phone.id });
        world.gate.freeze();
        let (told, entered, ()) = tokio::join!(
            async {
                if !removal_first {
                    until_waiting(&world, 0).await;
                }
                order(&socket, one).await
            },
            async {
                if removal_first {
                    until_waiting(&world, 0).await;
                }
                pair(addr, &code, "guest").await
            },
            async {
                until_waiting(&world, 1).await;
                world.gate.thaw();
            }
        );
        assert_eq!(told["told"], "removed");
        let after = listed(&world).await;
        if removal_first {
            assert_refused(&entered, 410, EntryRefusal::LinkExpired);
            assert_eq!(orphans(&after), [("laptop", Some(false))]);
        } else {
            assert_eq!(entered.status, 200);
            let line = [("laptop", Some(false)), ("guest", Some(true))];
            assert_eq!(orphans(&after), line);
        }
    }
}

#[tokio::test]
async fn a_device_removed_between_its_upgrade_and_its_hello_gets_nothing() {
    let world = world(|_| {}).await;
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.connect(world.addr()).await;
    let told = order(&world.socket(), json!({ "order": "removeAll" })).await;
    assert_eq!(told["devices"].as_array().expect("a list").len(), 1);
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    client.send(&support::client::envelope(hello)).await;
    assert_removed(&mut client).await;
    assert_eq!(client.frames, []);
}

/// A device that is removed may not stay for reading slowly.
#[tokio::test]
async fn a_removed_device_that_reads_nothing_is_cut() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let phone = invite(&world, &mut client, "phone").await;
    let _deaf = phone.client(addr).await;
    assert_eq!(world.connected(), 2);
    assert_eq!(client.ask(remove(&phone.id)).await, removed(&phone.id));
    let cut = async {
        while world.connected() > 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    // Hurried is 2 s, and the rest is for a machine that is busy.
    tokio::time::timeout(Duration::from_secs(20), cut)
        .await
        .expect("it stays");
}

/// Whatever the owner does and in whatever order, each author is in the list and no line of them loops.
#[tokio::test]
async fn no_order_of_links_and_removals_makes_a_loop_or_names_a_device_that_left() {
    let world = world(|l| l.links_per_minute = 10_000).await;
    let addr = world.addr();
    // A fixed run of numbers: the same steps every time.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let names = ["ana", "bia", "caio", "davi", "eva", "fabio", "gil"];
    let mut inside: Vec<Machine> = vec![];
    // Who let each in, until that one leaves.
    let mut let_in_by: BTreeMap<ClientId, Option<ClientId>> = BTreeMap::new();
    let mut left_alone: BTreeSet<ClientId> = BTreeSet::new();
    let (mut removals, mut returns, mut depth) = (0, 0, 0);
    for step in 0..250 {
        let name = names[below(names.len())];
        if inside.is_empty() {
            let first = world.let_in(name).await;
            left_alone.remove(&first.id);
            let_in_by.insert(first.id.clone(), None);
            inside.push(first);
        }
        let by = inside[below(inside.len())].clone();
        let mut maker = by.client(addr).await;
        if below(3) == 0 {
            let gone = inside.remove(below(inside.len()));
            if gone.id == by.id {
                maker
                    .send(&support::client::envelope(remove(&gone.id)))
                    .await;
                assert_removed(&mut maker).await;
            } else {
                assert_eq!(maker.ask(remove(&gone.id)).await, removed(&gone.id));
            }
            let_in_by.remove(&gone.id);
            for (device, by) in &mut let_in_by {
                if by.as_ref() == Some(&gone.id) {
                    *by = None;
                    left_alone.insert(device.clone());
                }
            }
            removals += 1;
        } else {
            let device = invite(&world, &mut maker, name).await;
            let again = inside.iter().any(|d| d.id == device.id);
            returns += usize::from(again);
            if !again {
                left_alone.remove(&device.id);
                let_in_by.insert(device.id.clone(), Some(by.id.clone()));
            }
            inside.retain(|d| d.id != device.id);
            inside.push(device);
        }
        let devices = listed(&world).await;
        let there: BTreeSet<&str> = devices.iter().map(|d| d.client_id.0.as_str()).collect();
        let expected: BTreeSet<&str> = inside.iter().map(|d| d.id.0.as_str()).collect();
        assert_eq!(there, expected, "step {step}");
        for device in &devices {
            let id = &device.client_id;
            let left = left_alone.contains(id);
            assert_eq!(device.author_removed, Some(left), "step {step}");
            if let Some(by) = &let_in_by[id] {
                assert_eq!(device.added_by.as_ref(), Some(by), "step {step}");
            }
            let (mut at, mut steps) = (device, 0);
            while let Some(by) = &at.added_by {
                let author = devices.iter().find(|d| d.client_id == *by);
                at = author.unwrap_or_else(|| panic!("step {step}: {by:?} left"));
                steps += 1;
                assert!(steps < devices.len(), "step {step}: a loop");
            }
            depth = depth.max(steps);
        }
    }
    println!("{removals} removals, {returns} returns, {depth} deep");
    assert!(removals > 50 && returns > 50 && depth >= 3);
}

/// The service remembers so many that left, to tell each why. The one that left first makes way.
#[tokio::test]
async fn only_so_many_devices_that_left_are_remembered() {
    let world = world(|l| l.gone_remembered = 2).await;
    let mut devices = vec![];
    for name in ["laptop", "phone", "tablet"] {
        devices.push(world.let_in(name).await);
    }
    for device in &devices {
        remove_by_command(&world, &device.id).await;
    }
    let mut told = vec![];
    for device in &devices {
        told.push(device.refused(world.addr()).await.expect("it left"));
    }
    let removed = EntryRefusal::DeviceRemoved;
    assert_eq!(told, [EntryRefusal::NotPaired, removed.clone(), removed]);
    assert_eq!(Limits::default().gone_remembered, 32);
}

/// The door took its credential, and the device left before the core had its turn.
#[tokio::test]
async fn a_device_that_leaves_while_its_session_waits_hears_why() {
    let world = still_world(|_| {}).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    // The removal is on the disk, and the door does not know yet.
    world.gate.freeze_at(Step::Committed);
    let (socket, id) = (world.socket(), laptop.id.clone());
    let one = json!({ "order": "remove", "clientId": id });
    let removal = tokio::spawn(async move { order(&socket, one).await });
    until_waiting(&world, 0).await;
    let asks = laptop.clone();
    let asked = tokio::spawn(async move { asks.refused(addr).await });
    until_waiting(&world, 1).await;
    world.gate.thaw();
    assert_eq!(removal.await.expect("answered")["told"], "removed");
    let told = asked.await.expect("answered");
    assert_eq!(told, Some(EntryRefusal::DeviceRemoved));

    // And one that is forgotten, by the service's own look, which here comes often.
    let world = self::world(|_| {}).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    world.gate.freeze_at(Step::Committed);
    world.pass(91 * DAY);
    soon(async {
        while !world.gate.holds() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let asked = tokio::spawn(async move { laptop.refused(addr).await });
    soon(async {
        // One lane is that of the looks. The other is the device's.
        while world.queued().0 < 2 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    world.gate.thaw();
    let told = asked.await.expect("answered");
    assert_eq!(told, Some(EntryRefusal::DeviceExpired));
}

// ---------- a credential that is gone ----------

fn away() -> support::client::Closed {
    Some((1001, "goingAway".into()))
}

fn opens(token: &str) -> String {
    format!("Authorization: Bearer {token}\r\n")
}

/// A device let in again gets a new credential. What the old one had open ends as it does at a stop of the
/// service, so that a tab of the same browser comes back by itself with the new one.
#[tokio::test]
async fn a_replaced_credential_opens_nothing_and_loses_what_it_had_open() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let mut early = laptop.connect(addr).await;
    let mut other = world.let_in("phone").await.client(addr).await;

    let again = world.let_in("laptop").await;
    assert_eq!(again.id, laptop.id, "it is the client it was");
    assert_eq!(client.closed().await, away());
    assert_eq!(early.closed().await, away());
    let (status, why) = knock(addr, "laptop", &opens(&laptop.token)).await;
    assert_eq!((status, why), (401, Some(EntryRefusal::NotPaired)));

    let mut back = again.client(addr).await;
    assert_eq!(devices(&mut back).await.len(), 2);
    // The other device was let be.
    other.state().await;
}

/// Its id is that of the client it was. That alone brings nothing of the old credential back.
#[tokio::test]
async fn a_removed_device_let_in_again_does_not_bring_its_old_credential_back() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    remove_by_command(&world, &laptop.id).await;
    assert_removed(&mut client).await;
    let knocks = async || knock(addr, "laptop", &opens(&laptop.token)).await;
    assert_eq!(knocks().await, (401, Some(EntryRefusal::DeviceRemoved)));
    // Who has the token and not its key is a stranger, and hears nothing of the device.
    let half = knock(addr, "other", &opens(&laptop.token)).await;
    assert_eq!(half, (401, Some(EntryRefusal::NotPaired)));

    let again = world.let_in("laptop").await;
    assert_eq!(again.id, laptop.id);
    assert_eq!(knocks().await, (401, Some(EntryRefusal::NotPaired)));
    again.client(addr).await;
}

/// The door cuts them first and tells the others after, so none of them hears who is still in.
#[tokio::test]
async fn a_removed_device_is_cut_before_anyone_hears_of_it() {
    let world = world(|limits| limits.links_per_minute = 20).await;
    let mut leaving = vec![];
    for name in &GUESTS[..20] {
        leaving.push(world.let_in(name).await.client(world.addr()).await);
    }
    // What each was told of the others before this is read and let go.
    for client in &mut leaving {
        client.state().await;
        client.frames.clear();
    }
    order(&world.socket(), json!({ "order": "removeAll" })).await;
    for client in &mut leaving {
        assert_removed(client).await;
        assert_eq!(client.frames, []);
    }
}

/// It does not have to say a word, nor to have said one.
#[tokio::test]
async fn a_removal_cuts_a_connection_that_did_not_say_hello() {
    let world = world(|_| {}).await;
    let laptop = world.let_in("laptop").await;
    let mut early = laptop.connect(world.addr()).await;
    remove_by_command(&world, &laptop.id).await;
    assert_removed(&mut early).await;
    assert_eq!(early.frames, []);
}

/// What it asked before the removal and the service did not come to yet is not done after it.
#[tokio::test]
async fn a_removal_drops_what_its_device_had_queued() {
    let world = still_world(|_| {}).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    let phone = let_in_and_settle(&world, "phone").await;
    let mut client = laptop.client(addr).await;
    let mut phones = phone.client(addr).await;
    let before = client.page("ch_bento", None).await.messages.len();
    phones.state().await;
    listed(&world).await;

    world.gate.freeze();
    let (socket, id) = (world.socket(), phone.id.clone());
    let one = json!({ "order": "remove", "clientId": id });
    let removal = tokio::spawn(async move { order(&socket, one).await });
    until_waiting(&world, 0).await;
    let greeted = phones.frames.len();
    for n in 0..3 {
        let post = message("ch_bento", &format!("late {n}"));
        phones.send(&support::client::envelope(post)).await;
    }
    phones
        .send(&support::client::envelope(Command::MakeDeviceLink))
        .await;
    until_waiting(&world, 4).await;
    world.gate.thaw();
    assert_eq!(removal.await.expect("answered")["told"], "removed");
    assert_removed(&mut phones).await;
    let answered = phones.frames[greeted..]
        .iter()
        .any(|frame| matches!(frame, ServiceFrame::Reply(_)));
    assert!(!answered, "a removed device was answered");
    assert_eq!(client.page("ch_bento", None).await.messages.len(), before);
    assert_eq!(client.state().await.open_link_id, None);
    until_waiting_none(&world).await;
    assert_eq!(world.connected(), 1);
}

/// The same of a connection that says `hello` behind the removal: the core does not know it yet, and cuts only
/// those it knows.
#[tokio::test]
async fn a_hello_behind_the_removal_of_its_device_opens_nothing() {
    let world = still_world(|_| {}).await;
    let addr = world.addr();
    let laptop = let_in_and_settle(&world, "laptop").await;
    let phone = let_in_and_settle(&world, "phone").await;
    let mut client = laptop.client(addr).await;
    let before = client.page("ch_bento", None).await.messages.len();
    let mut early = vec![];
    for _ in 0..8 {
        early.push(phone.connect(addr).await);
    }
    listed(&world).await;

    world.gate.freeze();
    let (socket, id) = (world.socket(), phone.id.clone());
    let one = json!({ "order": "remove", "clientId": id });
    let removal = tokio::spawn(async move { order(&socket, one).await });
    until_waiting(&world, 0).await;
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    for (n, phone) in early.iter_mut().enumerate() {
        phone.send(&support::client::envelope(hello.clone())).await;
        let post = message("ch_bento", &format!("late {n}"));
        phone.send(&support::client::envelope(post)).await;
    }
    until_waiting(&world, 16).await;
    world.gate.thaw();
    // The connections share this thread, so none of them cuts itself before the core did all of it.
    let began = std::time::Instant::now();
    while world.queued() != (0, 0) {
        assert!(began.elapsed() < HANG, "the core has not come to them");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(removal.await.expect("answered")["told"], "removed");
    for phone in &mut early {
        assert_removed(phone).await;
        assert_eq!(phone.frames, []);
    }
    assert_eq!(client.page("ch_bento", None).await.messages.len(), before);
}

/// Two tabs of one browser: one asks who it is while a link in the other gives the browser a new cookie. The
/// late answer must not put the old one back.
#[tokio::test]
async fn a_session_that_waited_behind_a_pairing_sets_no_old_cookie() {
    let limits = Limits {
        hello_within: HANG,
        ..Limits::default()
    };
    let timing = Timing {
        tick: HOUR,
        ..Timing::default()
    };
    let world = World::with_web(limits, timing).await;
    let addr = world.addr();
    let browser = Browser::let_in(world.addr(), &world.socket(), "browser").await;
    let (_call, code) = Call::pair(&world.socket()).await;
    listed(&world).await;

    world.gate.freeze();
    let page = browser.headers();
    let asks = page.clone();
    let one =
        tokio::spawn(async move { post(addr, "/pair", &asks, &pair_body(&code, "browser")).await });
    until_waiting(&world, 0).await;
    let two = tokio::spawn(async move { session(addr, "browser", &page).await });
    until_waiting(&world, 1).await;
    world.gate.thaw();
    let paired = one.await.expect("answered");
    assert_eq!(paired.status, 200);
    let late = two.await.expect("answered");
    assert_eq!(cookie_in(&late), None, "the old cookie comes back");
    // It is not one that lost its access either: the page asks again, with the cookie it has by then.
    assert_eq!(late.status, 503);
    let new = cookie_in(&paired).expect("a cookie");
    assert!(new != browser.cookie, "the same credential");
    let page = format!("Origin: http://{addr}\r\nCookie: {new}\r\n");
    let again = session(addr, "browser", &page).await;
    assert_eq!(again.status, 204);
    assert!(cookie_in(&again) == Some(new), "another cookie");
}

/// The question left the browser before the link in the other tab was used, and came after. The page would take
/// "never authorised" for its answer and stop, with the new cookie in the browser by then.
#[tokio::test]
async fn a_session_that_comes_with_the_cookie_just_replaced_is_to_be_asked_again() {
    let world = World::with_web(Limits::default(), Timing::default()).await;
    let addr = world.addr();
    let browser = Browser::let_in(addr, &world.socket(), "browser").await;
    let old = browser.headers();
    let asks = async |key: &str| {
        let answer = session(addr, key, &old).await;
        assert_eq!(cookie_in(&answer), None);
        answer
    };
    let (_call, code) = Call::pair(&world.socket()).await;
    let paired = post(addr, "/pair", &old, &pair_body(&code, "browser")).await;
    assert_eq!(paired.status, 200);

    assert_eq!(asks("browser").await.status, 503);
    // Only that says so, and only to who has both halves. The old credential opens nothing.
    assert_refused(&asks("other").await, 401, EntryRefusal::NotPaired);
    let guessed = old.replace(browser.token(), &token_of("stranger"));
    let answer = session(addr, "browser", &guessed).await;
    assert_refused(&answer, 401, EntryRefusal::NotPaired);
    let refused = (401, Some(EntryRefusal::NotPaired));
    assert_eq!(knock(addr, "browser", &old).await, refused);

    world.pass(Limits::default().replaced_for);
    assert_refused(&asks("browser").await, 401, EntryRefusal::NotPaired);
}

// ---------- unused devices ----------

#[tokio::test]
async fn a_device_unused_for_ninety_days_is_forgotten_and_what_it_let_in_stays() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let desktop = invite(&world, &mut client, "desktop").await;
    let mut desktops = desktop.client(addr).await;
    let reader = invite(&world, &mut desktops, "reader").await;
    drop(desktops);
    // The reader asks now and then, and the laptop says nothing but stays connected.
    for _ in 0..90 {
        world.pass(DAY);
        assert_eq!(reader.refused(addr).await, None);
    }
    // What was written down last may be an hour behind, so nobody goes before this.
    assert_eq!(desktop.refused(addr).await, None, "used on its last day");
    for _ in 0..90 {
        world.pass(DAY);
        assert_eq!(reader.refused(addr).await, None);
    }
    world.pass(HOUR);
    // To ask by the desktop itself would be to use it.
    soon(async {
        while listed(&world).await.len() > 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    let expired = desktop.refused(addr).await;
    assert_eq!(expired, Some(EntryRefusal::DeviceExpired));
    let after = devices(&mut client).await;
    assert_eq!(
        authors(&after),
        [("laptop", None), ("reader", Some("laptop"))]
    );
    let line = [("laptop", Some(false)), ("reader", Some(true))];
    assert_eq!(orphans(&after), line);
    assert_eq!(client.ask(remove(&desktop.id)).await, ALREADY);

    // It says so for a while, and then it is a stranger.
    world.pass(30 * DAY);
    until_refused(&world, &desktop, EntryRefusal::NotPaired).await;
    let not_found = rejected(CommandRejection::NotFound);
    assert_eq!(client.ask(remove(&desktop.id)).await, not_found);
    // Let in again it is the client it was.
    assert_eq!(world.let_in("desktop").await.id, desktop.id);
}

/// The time counts while the service runs, and no clock someone sets makes it pass.
#[tokio::test]
async fn a_clock_set_ahead_forgets_no_device() {
    let mut world = world(|_| {}).await;
    let laptop = world.let_in("laptop").await;
    world.set_ahead(400 * DAY);
    // The service looks every 5 ms here. Each `order` proves that its core had a turn.
    let looks = async |world: &World| {
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            assert_eq!(listed(world).await.len(), 1);
        }
    };
    looks(&world).await;
    world.stop().await;
    world.start().await;
    looks(&world).await;
    assert_eq!(laptop.refused(world.addr()).await, None);
}

#[tokio::test]
async fn last_seen_is_written_once_an_hour() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let seen = |devices: Vec<Device>| devices[0].last_seen_at.clone();
    let first = timestamp(&world);
    world.pass(HOUR - Duration::from_millis(1));
    assert_eq!(seen(devices(&mut client).await), first);
    world.pass(Duration::from_millis(1));
    let second = timestamp(&world);
    assert_eq!(laptop.refused(addr).await, None);
    assert_eq!(seen(changed(&mut client).await), second);
    world.pass(HOUR);
    assert_eq!(seen(devices(&mut client).await), timestamp(&world));
}

// ---------- the computer's own command ----------

#[tokio::test]
async fn the_control_socket_is_its_owners_alone_and_bounded() {
    use std::os::unix::fs::PermissionsExt;
    let mut world = world(|l| l.control_within = Duration::from_millis(300)).await;
    let socket = world.socket();
    let mode = std::fs::metadata(&socket).expect("there").permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
    let folder = std::fs::metadata(socket.parent().expect("a folder")).expect("there");
    assert_eq!(folder.permissions().mode() & 0o777, 0o700);

    // What is no order gets no answer, and neither does silence.
    let long = "x".repeat(5000) + "\n";
    for wrong in ["\n", "pair\n", "{\"order\":\"x\"}\n", &long, ""] {
        let mut call = Call::silent(&socket).await;
        call.say(wrong.as_bytes()).await;
        assert_eq!(
            call.told().await,
            None,
            "{:?}",
            &wrong[..wrong.len().min(30)]
        );
    }
    // Four say nothing yet, and have the time for it. A fifth is closed.
    world.stop().await;
    world.limits.control_within = HANG;
    world.start().await;
    let mut calls = vec![];
    for _ in 0..4 {
        calls.push(Call::silent(&socket).await);
    }
    let fifth = Call::new(&socket, json!({ "order": "devices" }))
        .await
        .told()
        .await;
    assert_eq!(fifth, None);
    drop(calls);
    soon(async {
        while Call::new(&socket, json!({ "order": "devices" }))
            .await
            .told()
            .await
            .is_none()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    world.stop().await;
    assert!(!socket.exists(), "the socket stays behind");
}

#[tokio::test]
async fn a_link_ends_with_the_command_that_asked_for_it() {
    let world = world(|l| l.links_per_minute = 1000).await;
    // Only a try of its code shows whether a link ended, and a try too early uses it up. Then the next
    // one gets more time.
    let mut pause = Duration::from_millis(20);
    let refused = async {
        loop {
            let (call, code) = Call::pair(&world.socket()).await;
            drop(call);
            tokio::time::sleep(pause).await;
            let answer = pair(world.addr(), &code, "phone").await;
            if answer.status != 200 {
                return answer;
            }
            pause *= 2;
        }
    };
    let late = tokio::time::timeout(HANG, refused).await;
    let late = late.expect("a link outlives its command");
    assert_refused(&late, 410, EntryRefusal::LinkExpired);
}

#[tokio::test]
async fn the_command_hears_when_its_links_time_is_over() {
    let world = world(|_| {}).await;
    let (mut call, _code) = Call::pair(&world.socket()).await;
    world.pass(5 * MINUTE);
    assert_eq!(call.told().await, Some(json!({ "told": "expired" })));
}

#[tokio::test]
async fn the_command_removes_one_device_or_all() {
    let world = world(|_| {}).await;
    let addr = world.addr();
    let laptop = world.let_in("laptop").await;
    let mut client = laptop.client(addr).await;
    let phone = invite(&world, &mut client, "phone").await;
    let one = json!({ "order": "remove", "clientId": laptop.id });
    let told = order(&world.socket(), one.clone()).await;
    assert_eq!(told["told"], "removed");
    assert_eq!(told["devices"][0]["name"], "laptop");
    assert_eq!(told["devices"].as_array().expect("a list").len(), 1);
    assert_removed(&mut client).await;
    assert_eq!(phone.refused(addr).await, None);
    let told = order(&world.socket(), one).await;
    assert_eq!(told, json!({ "told": "alreadyRemoved" }));
    let none = json!({ "order": "remove", "clientId": "client_none" });
    let told = order(&world.socket(), none).await;
    assert_eq!(told, json!({ "told": "notFound" }));
    world.let_in("tablet").await;
    let all = json!({ "order": "removeAll" });
    let told = order(&world.socket(), all.clone()).await;
    assert_eq!(told["devices"].as_array().expect("a list").len(), 2);
    assert_eq!(phone.refused(addr).await, Some(EntryRefusal::DeviceRemoved));
    let told = order(&world.socket(), all).await;
    assert_eq!(told, json!({ "told": "removed", "devices": [] }));
}
