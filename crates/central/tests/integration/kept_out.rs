//! Who is kept out: whoever could reach the port and has no credential of the owner's, one test for
//! each. Only the page and the files of the app are for anyone.
//!
//! A bot in its jail does not even reach the port: `crates/jail/tests/probe` shows that
//! (`tcp-loopback`). The credential is what stops it if it ever does.

use crate::support;

use central::{Limits, Timing};
use client_contract::{EntryRefusal, SUBPROTOCOL};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use support::client::protocols;
use support::device::*;
use support::http::*;
use support::*;

/// A service with the page of the app, and one device of the owner's: a browser.
async fn owners() -> (World, Browser) {
    let limits = Limits {
        hello_within: HANG,
        ..Limits::default()
    };
    let world = World::with_web(limits, Timing::default()).await;
    let browser = Browser::let_in(world.addr(), &world.socket(), "browser").await;
    (world, browser)
}

fn bearer(token: &str) -> String {
    format!("Authorization: Bearer {token}\r\n")
}

fn no_one() -> (u16, Option<EntryRefusal>) {
    (401, Some(EntryRefusal::NotPaired))
}

/// Tailscale brings it to the loopback, with whatever `Host` it wrote, and with names of its own.
#[tokio::test]
async fn another_device_of_the_tailnet() {
    let (world, _) = owners().await;
    let addr = world.addr();
    let named = format!(
        "GET /service HTTP/1.1\r\nHost: torre.tail1234.ts.net\r\n{}\r\n",
        upgrade("theirs")
    );
    assert_eq!(say(addr, named.as_bytes()).await.status, 403);
    let forged = "Tailscale-User-Login: owner@example.com\r\nX-Forwarded-For: 127.0.0.1\r\n";
    assert_eq!(knock(addr, "theirs", forged).await, no_one());
    let wrong = bearer(&"T".repeat(43));
    assert_eq!(knock(addr, "theirs", &wrong).await, no_one());
    let guess = pair(addr, "WWWWWWWWWWWWWWWWWWWWWW", "theirs").await;
    assert_refused(&guess, 404, EntryRefusal::LinkUnknown);
    // What it does get holds nothing of the space.
    let page = get(addr, "/").await;
    assert_eq!(page.status, 200);
    let page = String::from_utf8_lossy(&page.body).into_owned();
    for secret in ["Lume", "Bento", "HEIC", "torre"] {
        assert!(!page.contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn another_account_of_the_computer() {
    let (world, _) = owners().await;
    assert_eq!(knock(world.addr(), "theirs", "").await, no_one());
    let store = world.path();
    for (path, mode) in [
        (store.parent().expect("a folder").to_owned(), 0o700),
        (store, 0o600),
        (world.socket(), 0o600),
    ] {
        let found = std::fs::metadata(&path).expect("there").permissions();
        assert_eq!(found.mode() & 0o777, mode, "{}", path.display());
    }
}

/// It has the owner's own browser: the cookie comes with what it asks, and it may know the key.
#[tokio::test]
async fn a_page_of_another_origin() {
    let (world, browser) = owners().await;
    let addr = world.addr();
    let (_call, code) = Call::pair(&world.socket()).await;
    let port = addr.port();
    for origin in [
        "http://evil.example".to_owned(),
        "null".to_owned(),
        // Another program of this computer, a server of the app included.
        format!("http://127.0.0.1:{}", port ^ 1),
        format!("http://localhost:{port}"),
        format!("https://127.0.0.1:{port}"),
        "http://127.0.0.1:5173".to_owned(),
    ] {
        let theirs = format!("Origin: {origin}\r\nCookie: {}\r\n", browser.cookie);
        assert_eq!(knock(addr, "browser", &theirs).await.0, 403, "{origin}");
        let session = session(addr, "browser", &theirs).await;
        assert_eq!(session.status, 403, "{origin}");
        assert_eq!(session.header("set-cookie"), None);
        let pair = post(addr, "/pair", &theirs, &pair_body(&code, "theirs")).await;
        assert_eq!(pair.status, 403, "{origin}");
        assert_eq!(pair.header("access-control-allow-origin"), None);
    }
    // No browser sends two. The service's own among them helps no one.
    let own = format!("http://{addr}");
    for (one, two) in [
        (&own[..], &own[..]),
        (&own, "http://evil.example"),
        ("http://evil.example", &own),
    ] {
        let cookie = &browser.cookie;
        let both = format!("Origin: {one}\r\nOrigin: {two}\r\nCookie: {cookie}\r\n");
        let why = format!("{one}, {two}");
        assert_eq!(knock(addr, "browser", &both).await.0, 403, "{why}");
        let session = session(addr, "browser", &both).await;
        assert_eq!(session.status, 403, "{why}");
        let pair = post(addr, "/pair", &both, &pair_body(&code, "theirs")).await;
        assert_eq!(pair.status, 403, "{why}");
    }
    // The link is as good as before, and so is the browser.
    paired(&pair(addr, &code, "phone").await, "phone");
    assert_eq!(knock(addr, "browser", &browser.headers()).await.0, 101);
}

/// The app in a frame, for a click on what the owner does not see. `web-central` tries it in a browser.
#[tokio::test]
async fn a_page_that_frames_the_app() {
    let (world, _) = owners().await;
    for target in ["/", "/pair", "/index.html"] {
        let page = get(world.addr(), target).await;
        let policy = page.header("content-security-policy").expect("a policy");
        assert!(
            policy
                .split("; ")
                .any(|rule| rule == "frame-ancestors 'none'"),
            "{target}: {policy}"
        );
    }
}

#[tokio::test]
async fn someone_who_finds_the_link_later() {
    let (mut world, _) = owners().await;
    let addr = world.addr();
    let (_used, used) = Call::pair(&world.socket()).await;
    paired(&pair(addr, &used, "phone").await, "phone");
    let late = pair(addr, &used, "theirs").await;
    assert_refused(&late, 410, EntryRefusal::LinkUsed);
    let (_call, old) = Call::pair(&world.socket()).await;
    world.pass(Duration::from_secs(5 * 60));
    let late = pair(addr, &old, "theirs").await;
    assert_refused(&late, 410, EntryRefusal::LinkExpired);
    world.stop().await;
    world.start().await;
    for code in [&used, &old] {
        let late = pair(world.addr(), code, "theirs").await;
        assert_refused(&late, 404, EntryRefusal::LinkUnknown);
        // A code is no credential either.
        assert_eq!(knock(world.addr(), "theirs", &bearer(code)).await, no_one());
    }
}

/// Every byte of the copy, tried as a credential. The key it was given for is known to the thief.
#[tokio::test]
async fn someone_with_a_stolen_copy_of_the_store() {
    let (mut world, browser) = owners().await;
    let phone = world.let_in("phone").await;
    world.stop().await;
    let folder = world.path().parent().expect("a folder").to_owned();
    let mut stolen = vec![];
    for file in std::fs::read_dir(folder).expect("listed") {
        stolen.extend(std::fs::read(file.expect("a file").path()).expect("read"));
    }
    for secret in [phone.token.as_str(), browser.token()] {
        let holds = |bytes: &[u8]| stolen.windows(bytes.len()).any(|at| at == bytes);
        assert!(!holds(secret.as_bytes()), "the store holds a token");
    }
    let sql = rusqlite::Connection::open(world.path()).expect("the copy");
    let hash: Vec<u8> = sql
        .query_row("SELECT token FROM devices WHERE name = 'phone'", [], |r| {
            r.get(0)
        })
        .expect("a hash");
    drop(sql);
    world.start().await;
    use base64::Engine;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    for tried in [engine.encode(&hash), hex] {
        let answer = knock(world.addr(), "phone", &bearer(&tried)).await;
        assert_eq!(answer, no_one());
    }
    let own = bearer(&phone.token);
    assert_eq!(knock(world.addr(), "phone", &own).await.0, 101);
}

/// Funnel turned on by mistake. Its header is refused as such, whatever comes with it: `outside.rs` tries
/// the rest.
#[tokio::test]
async fn the_public_internet() {
    let (world, _) = owners().await;
    let funnel = "Tailscale-Funnel-Request: ?1\r\n";
    assert_eq!(knock(world.addr(), "theirs", funnel).await, (403, None));
}

// ---------- what the credential is ----------

/// The first thing a stranger hears is that it is one: not whether it speaks the contract, nor whether
/// there is room.
#[tokio::test]
async fn whoever_has_no_credential_hears_401_before_anything_else() {
    let (world, browser) = owners().await;
    let addr = world.addr();
    let phone = world.let_in("phone").await;
    let page = format!("Origin: http://{addr}\r\n");
    let cookie = format!("Cookie: {}\r\n", browser.cookie);
    let wrong = format!("Cookie: foldbots-{}={}\r\n", addr.port(), "T".repeat(43));
    for (why, key, more) in [
        ("nothing", "browser", String::new()),
        ("a page with nothing", "browser", page.clone()),
        ("a wrong token", "phone", bearer(&"T".repeat(43))),
        ("a token that is no token", "phone", bearer("é")),
        ("a wrong cookie", "browser", page.clone() + &wrong),
        ("a cookie without its key", "other", page.clone() + &cookie),
        ("a token without its key", "other", bearer(&phone.token)),
        ("a cookie of no page", "browser", cookie.clone()),
        (
            "a token in a page",
            "phone",
            page.clone() + &bearer(&phone.token),
        ),
    ] {
        assert_eq!(knock(addr, key, &more).await, no_one(), "{why}");
        // Nor does it matter what it speaks.
        let odd = "Sec-WebSocket-Protocol: something else\r\n";
        for spoken in ["", odd] {
            let answer = knock_with(addr, spoken, &more).await;
            assert_eq!(answer, no_one(), "{why}, {spoken:?}");
        }
    }
    // One with its credential and no key brings half of it.
    let half = format!("Sec-WebSocket-Protocol: {SUBPROTOCOL}\r\n");
    let own = bearer(&phone.token);
    assert_eq!(knock_with(addr, &half, &own).await, no_one());
    // Only a device that proved itself hears that it does not speak the contract.
    let key = protocols("phone").replace(&format!("{SUBPROTOCOL}, "), "");
    let unnamed = format!("Sec-WebSocket-Protocol: {key}\r\n");
    assert_eq!(knock_with(addr, &unnamed, &own).await, (400, None));
    assert_eq!(knock(addr, "phone", &own).await.0, 101);
    assert_eq!(knock(addr, "browser", &(page + &cookie)).await.0, 101);
}

/// Every place could be a stranger's before.
#[tokio::test]
async fn strangers_take_no_place_of_a_device() {
    let limits = Limits {
        connections: 1,
        refusals: 1,
        ..Limits::default()
    };
    let mut world = World::alone(seed(), limits, Timing::default()).await;
    let laptop = world.let_in("laptop").await;
    for round in 0..200 {
        let answer = knock(world.addr(), &format!("stranger-{round}"), "").await;
        assert_eq!(answer, no_one());
    }
    let mut client = laptop.client(world.addr()).await;
    client.state().await;
    assert_eq!(world.connected(), 1);
    // With no place left it hears the same.
    assert_eq!(knock(world.addr(), "stranger", "").await, no_one());
    let told = order(&world.socket(), json!({ "order": "devices" })).await;
    let listed = told["devices"].as_array().expect("a list").len();
    assert_eq!(listed, 1);
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM clients"), 1);
}
