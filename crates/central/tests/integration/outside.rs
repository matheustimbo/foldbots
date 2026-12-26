//! The service called by the name it has outside this computer, with a proxy before it that does what
//! `tailscale serve` does: what each name opens, what each refusal stops, and what the credential is.

use crate::support;

use central::{Address, Limits, Timing};
use client_contract::*;
use serde_json::json;
use std::time::Duration;
use support::device::*;
use support::http::*;
use support::proxy::*;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};

const FORBIDDEN: (u16, Option<EntryRefusal>) = (403, None);
const NO_ONE: (u16, Option<EntryRefusal>) = (401, Some(EntryRefusal::NotPaired));
const IN: (u16, Option<EntryRefusal>) = (101, None);

fn limits() -> Limits {
    Limits {
        hello_within: HANG,
        ..Limits::default()
    }
}

/// A service with the page of the app and this outside address, and the proxy before it.
async fn at(address: Option<&str>, limits: Limits, timing: Timing) -> (World, Proxy) {
    let mut world = World::with_web(limits, timing).await;
    world.stop().await;
    world.address = address.map(|address| address.parse().expect("an address"));
    world.start().await;
    let proxy = Proxy::before(world.addr(), Road::Serve).await;
    (world, proxy)
}

async fn outside() -> (World, Proxy) {
    at(Some(ADDRESS), limits(), Timing::default()).await
}

async fn list(world: &World) -> Vec<Device> {
    let told = order(&world.socket(), json!({ "order": "devices" })).await;
    serde_json::from_value(told["devices"].clone()).expect("devices")
}

// ---------- the names: each row of the table, from both sides of the proxy ----------

/// Row 1. A loopback name is this computer's own. Tailscale passes on the `Host` its caller wrote, so
/// another device can claim one: then the proxy's header gives it away.
#[tokio::test]
async fn a_loopback_name_is_answered_when_no_proxy_passed_it_on_and_never_when_one_did() {
    for address in [Some(ADDRESS), None] {
        let (world, proxy) = at(address, limits(), Timing::default()).await;
        let port = world.addr().port();
        let browser = Browser::let_in(world.addr(), &world.socket(), "browser").await;
        for (host, port) in [
            (format!("127.0.0.1:{port}"), port),
            (format!("localhost:{port}"), port),
            (format!("[::1]:{port}"), port),
            ("127.0.0.1".to_owned(), 80),
            ("localhost:1".to_owned(), 1),
        ] {
            let page = format!("Origin: http://{host}\r\n");
            let owners = format!("{page}Cookie: foldbots-{port}={}\r\n", browser.token());
            assert_eq!(knock_at(world.addr(), &host, "browser", &owners).await, IN);
            // The owner's own credential does not help who came through the proxy.
            let through = knock_at(proxy.addr, &host, "browser", &owners).await;
            assert_eq!(through, FORBIDDEN, "{host}");
            for target in ["/", "/pair", "/assets/index-8lZb2NOX.js", "/none"] {
                let asked = called(&host, "GET", target, "", "");
                assert_eq!(say(proxy.addr, asked.as_bytes()).await.status, 403);
            }
            let session = session_at(proxy.addr, &host, "browser", &owners).await;
            assert_eq!(session.status, 403);
            assert_eq!(session.header("set-cookie"), None);
        }
    }
}

/// Row 2. The host of `address`, as a browser writes it or with its port, and by no other port.
#[tokio::test]
async fn the_outside_name_is_answered_when_it_is_configured() {
    let [plain, with_443, with_8443] = ["", ":443", ":8443"].map(|port| format!("{NAME}{port}"));
    for (address, hosts, not_its_own) in [
        (ADDRESS, vec![&plain, &with_443], vec![&with_8443]),
        (
            "https://machine.example-tailnet.ts.net:8443",
            vec![&with_8443],
            vec![&plain, &with_443],
        ),
    ] {
        let (world, proxy) = at(Some(address), limits(), Timing::default()).await;
        let page = format!("Origin: {address}\r\n");
        for (round, host) in hosts.iter().enumerate() {
            for to in [proxy.addr, world.addr()] {
                let page = say(to, called(host, "GET", "/pair", "", "").as_bytes()).await;
                assert_eq!(page.status, 200, "{host}");
                assert_eq!(knock_at(to, host, "phone", "").await, NO_ONE, "{host}");
            }
            let (_call, code) = Call::pair(&world.socket()).await;
            let name = format!("phone-{round}");
            let paired = pair_at(proxy.addr, host, &page, &code, &name).await;
            assert_eq!(paired.status, 200, "{host}");
            let cookie = cookie_in(&paired).expect("a cookie");
            let own = format!("{page}Cookie: {cookie}\r\n");
            assert_eq!(knock_at(proxy.addr, host, &name, &own).await, IN, "{host}");
        }
        for host in not_its_own {
            for to in [proxy.addr, world.addr()] {
                let page = say(to, called(host, "GET", "/pair", "", "").as_bytes()).await;
                assert_eq!(page.status, 403, "{host} for {address}");
            }
        }
    }
}

/// Row 2, when it is not configured: a proxy before a service that was not told of it opens nothing.
#[tokio::test]
async fn the_outside_name_is_nothing_when_it_is_not_configured() {
    let (world, proxy) = at(None, limits(), Timing::default()).await;
    let (_call, code) = Call::pair(&world.socket()).await;
    let page = format!("Origin: {ADDRESS}\r\n");
    for to in [proxy.addr, world.addr()] {
        for target in ["/", "/pair", "/service"] {
            let answer = say(to, called(NAME, "GET", target, "", "").as_bytes()).await;
            assert_eq!(answer.status, 403, "{target}");
        }
        for more in ["", &page] {
            let paired = pair_at(to, NAME, more, &code, "phone").await;
            assert_eq!(paired.status, 403);
        }
    }
    assert_eq!(list(&world).await.len(), 1, "someone was let in");
}

/// Row 3. No other name, from neither side.
#[tokio::test]
async fn no_other_name_is_ever_answered() {
    let (world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let port = world.addr().port();
    for host in [
        // What else reaches this computer on a tailnet.
        "machine".to_owned(),
        format!("machine:{port}"),
        "100.64.0.1".to_owned(),
        format!("100.64.0.1:{port}"),
        "[fd7a:115c:a1e0::1]".to_owned(),
        "other.example-tailnet.ts.net".to_owned(),
        "example-tailnet.ts.net".to_owned(),
        // Near the right one.
        format!("{NAME}:80"),
        format!("{NAME}:8443"),
        format!("{NAME}:{port}"),
        format!("{NAME}:0443"),
        format!("{NAME}:"),
        format!("{NAME}."),
        format!("a.{NAME}"),
        format!("{NAME}.evil.example"),
        "Machine.example-tailnet.ts.net".to_owned(),
        ADDRESS.to_owned(),
        "192.168.0.10".to_owned(),
        "evil.example".to_owned(),
    ] {
        for to in [proxy.addr, world.addr()] {
            let known = knock_at(to, &host, "phone", &phone.headers()).await;
            assert_eq!(known, FORBIDDEN, "{host}");
            let page = say(to, called(&host, "GET", "/", "", "").as_bytes()).await;
            assert_eq!(page.status, 403, "{host}");
            let policy = page.header("content-security-policy").expect("a policy");
            assert!(!policy.contains("ss://"), "{policy}");
        }
    }
    // Two names are none.
    let two = format!("Host: 127.0.0.1:{port}\r\n");
    let two = say(world.addr(), called(NAME, "GET", "/", &two, "").as_bytes()).await;
    assert_eq!(two.status, 403);
}

/// The third column: the `Origin` a page must send, on each name.
#[tokio::test]
async fn a_page_connects_from_the_address_exactly_and_from_no_other_of_the_tailnet() {
    let (world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let port = world.addr().port();
    let (_call, code) = Call::pair(&world.socket()).await;
    let cookie = format!("Cookie: {}\r\n", phone.cookie);
    for origin in [
        "https://other.example-tailnet.ts.net".to_owned(),
        format!("http://{NAME}"),
        format!("https://{NAME}:443"),
        format!("https://{NAME}:8443"),
        format!("https://{NAME}/"),
        format!("https://{NAME}.evil.example"),
        "https://machine".to_owned(),
        NAME.to_owned(),
        "null".to_owned(),
        String::new(),
        format!("http://127.0.0.1:{port}"),
        format!("{ADDRESS}\r\nOrigin: {ADDRESS}"),
    ] {
        let page = format!("Origin: {origin}\r\n{cookie}");
        for to in [proxy.addr, world.addr()] {
            let knocked = knock_at(to, NAME, "phone", &page).await;
            assert_eq!(knocked, FORBIDDEN, "{origin}");
            let session = session_at(to, NAME, "phone", &page).await;
            assert_eq!(session.status, 403, "{origin}");
            assert_eq!(session.header("set-cookie"), None);
            let paired = pair_at(to, NAME, &page, &code, "theirs").await;
            assert_eq!(paired.status, 403, "{origin}");
        }
    }
    // The page of the outside name is no page of the loopback's.
    let host = format!("127.0.0.1:{port}");
    let page = format!("Origin: {ADDRESS}\r\n{cookie}");
    assert_eq!(knock_at(world.addr(), &host, "phone", &page).await.0, 403);
    // The link is as good as before, and so is the phone.
    let own = phone.headers();
    assert_eq!(knock_at(proxy.addr, NAME, "phone", &own).await, IN);
    let own = format!("Origin: {ADDRESS}\r\n");
    let paired = pair_at(proxy.addr, NAME, &own, &code, "tablet").await;
    assert_eq!(paired.status, 200);
}

/// A service with no page of its own has none by the outside name either.
#[tokio::test]
async fn without_a_page_only_an_app_connects_by_the_outside_name() {
    let mut world = World::alone(seed(), limits(), Timing::default()).await;
    world.stop().await;
    world.address = Some(ADDRESS.parse().expect("an address"));
    world.start().await;
    let proxy = Proxy::before(world.addr(), Road::Serve).await;
    let (_call, code) = Call::pair(&world.socket()).await;
    let page = format!("Origin: {ADDRESS}\r\n");
    let refused = pair_at(proxy.addr, NAME, &page, &code, "page").await;
    assert_eq!(refused.status, 403);
    let app = paired(&pair_at(proxy.addr, NAME, "", &code, "app").await, "app");
    let own = format!("Authorization: {}\r\n", app.bearer());
    assert_eq!(knock_at(proxy.addr, NAME, "app", &own).await, IN);
    // A token is of no use in a page, there as here.
    let (world, proxy) = outside().await;
    let (_call, code) = Call::pair(&world.socket()).await;
    let app = paired(&pair_at(proxy.addr, NAME, "", &code, "app").await, "app");
    let stolen = format!("{page}Authorization: {}\r\n", app.bearer());
    assert_eq!(knock_at(proxy.addr, NAME, "app", &stolen).await, NO_ONE);
}

// ---------- the refusals ----------

/// Funnel turned on by mistake: the whole internet at the door. It hears no before anything else, with a
/// right code and a right credential too.
#[tokio::test]
async fn whatever_came_through_funnel_is_refused_before_anything_else() {
    for address in [Some(ADDRESS), None] {
        let (world, proxy) = at(address, limits(), Timing::default()).await;
        let funnel = Proxy::before(world.addr(), Road::Funnel).await;
        let own = world.addr().to_string();
        let owners = match address {
            Some(_) => Phone::let_in(&world, &proxy, "owner").await.headers(),
            None => Browser::let_in(world.addr(), &world.socket(), "owner")
                .await
                .headers(),
        };
        let (_call, code) = Call::pair(&world.socket()).await;
        let mut said = vec![];
        for host in [NAME, &own] {
            assert_eq!(
                knock_at(funnel.addr, host, "owner", &owners).await,
                FORBIDDEN
            );
            for (method, target) in [
                ("GET", "/"),
                ("GET", "/pair"),
                ("GET", "/none"),
                ("PUT", "/session"),
            ] {
                let asked = called(host, method, target, &owners, "");
                said.push(say(funnel.addr, asked.as_bytes()).await);
            }
            said.push(session_at(funnel.addr, host, "owner", &owners).await);
            for page in [String::new(), format!("Origin: {ADDRESS}\r\n")] {
                said.push(pair_at(funnel.addr, host, &page, &code, "theirs").await);
            }
        }
        for answer in &said {
            assert_eq!(answer.status, 403);
            assert_eq!(answer.header("set-cookie"), None);
            // It is told the same whatever it asked: nothing of routes, codes or credentials.
            assert_eq!(answer.body, said[0].body);
        }
        // The code was not spent, nor counted as wrong.
        paired(&pair(world.addr(), &code, "phone").await, "phone");
    }
    // The header is what counts, not its value, nor who wrote it.
    let (world, _proxy) = outside().await;
    for value in ["?1", "?0", "", "no"] {
        let header = format!("Tailscale-Funnel-Request: {value}\r\n");
        let refused = knock_at(world.addr(), NAME, "phone", &header).await;
        assert_eq!(refused, FORBIDDEN, "{value:?}");
    }
}

/// Every header the proxy sets, written by a program of this computer that calls the port itself. None
/// lets anyone in, and none makes a name count that does not.
#[tokio::test]
async fn a_program_that_writes_the_proxys_headers_itself_gets_nothing() {
    let (world, proxy) = outside().await;
    let _owner = Phone::let_in(&world, &proxy, "phone").await;
    let addr = world.addr();
    let forged = format!(
        "X-Forwarded-Host: {NAME}\r\nX-Forwarded-Proto: https\r\nX-Forwarded-For: 100.64.0.7\r\n\
         Tailscale-User-Login: owner@example.com\r\nTailscale-User-Name: Owner\r\n"
    );
    let page = format!("{forged}Origin: {ADDRESS}\r\n");
    for more in [&forged, &page] {
        assert_eq!(knock_at(addr, NAME, "phone", more).await, NO_ONE);
        let session = session_at(addr, NAME, "phone", more).await;
        assert_eq!(session.status, 401);
        let paired = pair_at(addr, NAME, more, "WWWWWWWWWWWWWWWWWWWWWW", "theirs").await;
        assert_refused(&paired, 404, EntryRefusal::LinkUnknown);
        // On a loopback name the same headers make it worse.
        let refused = knock_at(addr, &addr.to_string(), "phone", more).await;
        assert_eq!(refused, FORBIDDEN);
        let refused = knock_at(addr, "evil.example", "phone", more).await;
        assert_eq!(refused, FORBIDDEN);
    }
    // Whatever the header holds: a proxy that names no host is a proxy.
    for value in ["", "127.0.0.1", "x"] {
        let header = format!("X-Forwarded-Host: {value}\r\n");
        let refused = knock_at(addr, &addr.to_string(), "phone", &header).await;
        assert_eq!(refused, FORBIDDEN, "{value:?}");
    }
}

/// Tailscale takes out what a caller wrote of these, so one that claims to be this computer does not hide
/// that it came through.
#[tokio::test]
async fn a_caller_cannot_take_the_proxys_headers_out_nor_write_its_own() {
    let (world, proxy) = outside().await;
    let own = world.addr().to_string();
    let forged = format!("X-Forwarded-Host: {own}\r\nConnection: X-Forwarded-Host\r\n");
    let answer = say(proxy.addr, called(&own, "GET", "/", &forged, "").as_bytes()).await;
    assert_eq!(answer.status, 403);
}

// ---------- the cookie and the policy ----------

#[tokio::test]
async fn the_cookie_of_the_outside_name_goes_over_tls_and_to_this_host_alone() {
    for (address, host, name) in [
        (ADDRESS, NAME.to_owned(), "__Host-foldbots-443"),
        (
            "https://machine.example-tailnet.ts.net:8443",
            format!("{NAME}:8443"),
            "__Host-foldbots-8443",
        ),
    ] {
        let (world, proxy) = at(Some(address), limits(), Timing::default()).await;
        let (_call, code) = Call::pair(&world.socket()).await;
        let page = format!("Origin: {address}\r\n");
        let paired = pair_at(proxy.addr, &host, &page, &code, "phone").await;
        let own = format!("{page}Cookie: {}\r\n", cookie_in(&paired).expect("one"));
        let renewed = session_at(proxy.addr, &host, "phone", &own).await;
        assert_eq!((paired.status, renewed.status), (200, 204));
        assert!(cookie_in(&paired) == cookie_in(&renewed), "another cookie");
        for answer in [&paired, &renewed] {
            let cookie = answer.header("set-cookie").expect("a cookie");
            let mut parts = cookie.split("; ");
            let (named, token) = parts.next().and_then(|p| p.split_once('=')).expect("one");
            assert_eq!((named, token.len()), (name, 43));
            // What the prefix asks: `Secure`, the path `/`, and no `Domain`.
            let rules: Vec<_> = parts.collect();
            let wanted = "Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=34560000";
            assert_eq!(rules.join("; "), wanted);
        }
        // Without the prefix any other server of the tailnet could have set it, and it counts for nothing.
        let bare = own.replace("__Host-", "");
        assert_eq!(knock_at(proxy.addr, &host, "phone", &bare).await, NO_ONE);
        let here = Browser::let_in(world.addr(), &world.socket(), "laptop").await;
        let port = world.addr().port();
        assert!(here.cookie.starts_with(&format!("foldbots-{port}=")));
    }
}

#[tokio::test]
async fn the_page_of_the_outside_name_may_open_its_own_socket_over_tls() {
    let (world, proxy) = outside().await;
    let own = world.addr().to_string();
    for (to, host, socket) in [
        (proxy.addr, NAME, format!("wss://{NAME}")),
        (world.addr(), &own, format!("ws://{own}")),
    ] {
        for target in ["/", "/pair", "/none"] {
            let page = say(to, called(host, "GET", target, "", "").as_bytes()).await;
            let policy = page.header("content-security-policy").expect("a policy");
            let rule = format!("connect-src 'self' {socket}");
            assert!(policy.split("; ").any(|r| r == rule), "{policy}");
            assert_eq!(policy.matches("://").count(), 1, "{policy}");
        }
    }
}

// ---------- what the credential is ----------

/// Safari clears what a page keeps, and not the cookie. There the cookie alone says who it is; on a
/// loopback name another program can have it, so it never does.
#[tokio::test]
async fn the_cookie_alone_counts_on_the_outside_name_and_never_on_a_loopback_name() {
    let (world, proxy) = outside().await;
    let addr = world.addr();
    let (own, port) = (addr.to_string(), addr.port());
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let laptop = Browser::let_in(world.addr(), &world.socket(), "laptop").await;

    let mut client = phone.connect(proxy.addr, "phone").await;
    let id = client.hello().await;
    let mut client = phone.connect(proxy.addr, "another-key").await;
    assert_eq!(client.hello().await, id, "another client");
    let own_page = phone.headers();
    let session = session_at(proxy.addr, NAME, "another-key", &own_page).await;
    assert_eq!(session.status, 204);
    // No cookie, and a wrong one, are still no one.
    let page = format!("Origin: {ADDRESS}\r\n");
    let wrong = format!("{page}Cookie: __Host-foldbots-443={}\r\n", "T".repeat(43));
    for more in [&page, &wrong] {
        assert_eq!(knock_at(proxy.addr, NAME, "phone", more).await, NO_ONE);
    }

    // The phone's own token, by a loopback name.
    let here = |token: &str| format!("Origin: http://{own}\r\nCookie: foldbots-{port}={token}\r\n");
    let stolen = here(phone.token());
    assert_eq!(knock_at(addr, &own, "another-key", &stolen).await, NO_ONE);
    let session = session_at(addr, &own, "another-key", &stolen).await;
    assert_eq!(session.status, 401);
    // The loopback's own cookie, without its key.
    let caught = here(laptop.token());
    assert_eq!(knock_at(addr, &own, "another-key", &caught).await, NO_ONE);
    assert_eq!(knock_at(addr, &own, "laptop", &caught).await, IN);
}

/// A cookie says who a page is, and only a page says where it comes from. Without that it is no one's, and no
/// app is given one.
#[tokio::test]
async fn by_the_outside_name_a_cookie_counts_only_beside_the_origin_of_its_page() {
    let (world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let alone = format!("Cookie: {}\r\n", phone.cookie);
    let as_app = format!("Authorization: Bearer {}\r\n", phone.token());
    for to in [proxy.addr, world.addr()] {
        assert_eq!(knock_at(to, NAME, "phone", &alone).await, NO_ONE);
        let session = session_at(to, NAME, "phone", &alone).await;
        assert_eq!((session.status, cookie_in(&session)), (401, None));
        assert_eq!(knock_at(to, NAME, "phone", &phone.headers()).await, IN);
        let session = session_at(to, NAME, "phone", &as_app).await;
        assert_eq!((session.status, cookie_in(&session)), (204, None));
    }
}

/// A browser gives the loopback cookie to every program with a page on this computer. Such a program can
/// call the service by the outside name itself, and must not get by there what it lacks here.
#[tokio::test]
async fn a_cookie_caught_on_the_loopback_opens_nothing_by_the_outside_name() {
    let (world, proxy) = outside().await;
    let laptop = Browser::let_in(world.addr(), &world.socket(), "laptop").await;
    let as_outside = format!(
        "Origin: {ADDRESS}\r\nCookie: __Host-foldbots-443={}\r\n",
        laptop.token()
    );
    let as_app = format!("Authorization: Bearer {}\r\n", laptop.token());
    for to in [world.addr(), proxy.addr] {
        for more in [&as_outside, &as_app] {
            assert_eq!(knock_at(to, NAME, "another-key", more).await, NO_ONE);
            let session = session_at(to, NAME, "another-key", more).await;
            assert_eq!(session.status, 401);
        }
    }
}

/// The rule goes with where the token was given last. A device whose answer was lost asks again, and one that
/// lost its credential comes back by a new link. Either may do so by the other name.
#[tokio::test]
async fn a_token_given_again_by_another_name_counts_as_one_of_that_name() {
    let (world, proxy) = outside().await;
    let addr = world.addr();
    let own = addr.to_string();
    let mut watcher = world.let_in("watcher").await.client(addr).await;
    let counts_alone = async |token: &str| {
        let more = format!("Authorization: Bearer {token}\r\n");
        knock_at(proxy.addr, NAME, "another-key", &more).await == IN
    };
    let (here, there) = ((addr, &*own), (proxy.addr, NAME));
    for (name, new_link, ways) in [
        ("one", false, [here, there]),
        ("two", false, [there, here]),
        ("three", true, [here, there]),
        ("four", true, [there, here]),
    ] {
        let (mut _call, mut code) = Call::pair(&world.socket()).await;
        for (round, (to, host)) in ways.into_iter().enumerate() {
            if new_link && round > 0 {
                (_call, code) = Call::pair(&world.socket()).await;
            }
            let again = paired(&pair_at(to, host, "", &code, name).await, name);
            let by_the_name = host == NAME;
            assert_eq!(counts_alone(&again.token).await, by_the_name, "{name}");
            let way = match by_the_name {
                true => DeviceWay::Network,
                false => DeviceWay::ThisComputer,
            };
            // The other devices hear of it too.
            soon(async {
                loop {
                    let told = |frame: &ServiceFrame| match frame {
                        ServiceFrame::Event(event) => match &event.event {
                            Event::DevicesChanged(changed) => Some(changed.devices.to_vec()),
                            _ => None,
                        },
                        ServiceFrame::Reply(_) => None,
                    };
                    let last = watcher.frames.iter().filter_map(told).next_back();
                    let is = |d: &&Device| d.client_id == again.id;
                    if last.is_some_and(|l| l.iter().find(is).is_some_and(|d| d.way == way)) {
                        return;
                    }
                    watcher.next().await.expect("connected");
                }
            })
            .await;
        }
    }
}

/// A credential just replaced is judged as it was while it was good: by the outside name its cookie is enough
/// when it was given there, and one of the loopback counts nowhere without its key.
#[tokio::test]
async fn a_cookie_just_replaced_is_to_be_asked_again_as_it_was_good() {
    let (world, proxy) = outside().await;
    let (addr, to) = (world.addr(), proxy.addr);
    let own = addr.to_string();
    let not_paired = |answer| assert_refused(&answer, 401, EntryRefusal::NotPaired);
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let laptop = Browser::let_in(addr, &world.socket(), "laptop").await;
    Phone::let_in(&world, &proxy, "phone").await;
    Browser::let_in(addr, &world.socket(), "laptop").await;

    for key in ["phone", "another"] {
        let answer = session_at(to, NAME, key, &phone.headers()).await;
        assert_eq!((answer.status, cookie_in(&answer)), (503, None), "{key}");
    }
    let bearer = |token: &str| format!("Authorization: Bearer {token}\r\n");
    let phones = bearer(phone.token());
    not_paired(session_at(addr, &own, "another", &phones).await);
    let laptops = bearer(laptop.token());
    assert_eq!(session_at(addr, &own, "laptop", &laptops).await.status, 503);
    not_paired(session_at(to, NAME, "another", &laptops).await);
}

/// What was so for a browser of this computer is so for one outside: a `/session` that waited while its
/// browser got a new credential is not told that it is out.
#[tokio::test]
async fn a_session_by_the_outside_name_that_waited_behind_a_pairing_is_told_to_ask_again() {
    let timing = Timing {
        tick: Duration::from_secs(3_600),
        ..Timing::default()
    };
    let (world, proxy) = at(Some(ADDRESS), limits(), timing).await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let (_call, code) = Call::pair(&world.socket()).await;
    list(&world).await;
    world.gate.freeze();
    let to = proxy.addr;
    let (asks, page) = (phone.headers(), phone.headers());
    let one = tokio::spawn(async move { pair_at(to, NAME, &asks, &code, "phone").await });
    until(|| world.gate.holds() && world.queued().1 == 0).await;
    let two = tokio::spawn(async move { session_at(to, NAME, "phone", &page).await });
    until(|| world.queued().1 == 1).await;
    world.gate.thaw();
    let new = cookie_in(&one.await.expect("answered")).expect("a cookie");
    let late = two.await.expect("answered");
    assert_eq!((late.status, cookie_in(&late)), (503, None));
    let page = format!("Origin: {ADDRESS}\r\nCookie: {new}\r\n");
    assert_eq!(session_at(to, NAME, "phone", &page).await.status, 204);
}

async fn until(holds: impl Fn() -> bool) {
    soon(async {
        while !holds() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

// ---------- the devices and the links ----------

#[tokio::test]
async fn the_list_says_which_way_each_device_came_in() {
    let (world, proxy) = outside().await;
    Phone::let_in(&world, &proxy, "phone").await;
    Browser::let_in(world.addr(), &world.socket(), "laptop").await;
    let ways: Vec<_> = list(&world)
        .await
        .into_iter()
        .map(|d| (d.name.as_str().to_owned(), d.way))
        .collect();
    assert_eq!(
        ways,
        [
            ("web".to_owned(), DeviceWay::ThisComputer),
            ("phone".to_owned(), DeviceWay::Network),
            ("laptop".to_owned(), DeviceWay::ThisComputer),
        ]
    );
}

#[tokio::test]
async fn a_link_says_where_another_device_opens_it() {
    for address in [Some(ADDRESS), None] {
        let (world, _proxy) = at(address, limits(), Timing::default()).await;
        let mut client = world.let_in("laptop").await.client(world.addr()).await;
        let made = client.ask(Command::MakeDeviceLink).await;
        let Reply::DeviceLinkMade(made) = made else {
            panic!("no link: {made:?}");
        };
        assert_eq!(made.address.as_ref().map(|a| a.as_str()), address);
        let mut call = Call::new(&world.socket(), json!({ "order": "pair" })).await;
        let told = call.told().await.expect("an answer");
        assert_eq!(told["address"].as_str(), address);
        assert_eq!(told["at"], format!("http://{}", world.addr()));
    }
}

/// A phone from its link to its removal, with the frames of the contract through the proxy.
#[tokio::test]
async fn a_phone_is_let_in_served_and_removed_through_the_proxy() {
    let (world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let mut client = phone.connect(proxy.addr, "phone").await;
    let id = client.hello().await;
    client.state().await;
    let mut other = phone.connect(proxy.addr, "phone").await;
    other.hello().await;
    let remove = json!({ "order": "remove", "clientId": id.0 });
    assert_eq!(order(&world.socket(), remove).await["told"], "removed");
    assert_removed(&mut client).await;
    assert_removed(&mut other).await;
    let gone = (401, Some(EntryRefusal::DeviceRemoved));
    let knocked = knock_at(proxy.addr, NAME, "phone", &phone.headers()).await;
    assert_eq!(knocked, gone);
    // With no key it hears the same, as it would have been in with none.
    let knocked = knock_at(proxy.addr, NAME, "another-key", &phone.headers()).await;
    assert_eq!(knocked, gone);
}

// ---------- a network's delays ----------

/// No half of a request gives its place back for being late, so whoever finds one was made way for.
fn patient() -> Timing {
    Timing {
        request_within: Duration::from_secs(3_600),
        ..Timing::default()
    }
}

async fn silent(world: &World, count: usize) -> Vec<TcpStream> {
    let mut silent = vec![];
    for _ in 0..count {
        silent.push(TcpStream::connect(world.addr()).await.expect("connected"));
    }
    silent
}

/// The head of a request to `/session`, whose body is still on its way.
async fn half_a_session(to: std::net::SocketAddr, host: &str, more: &str) -> (TcpStream, String) {
    let body = json!({ "key": key_of("phone") }).to_string();
    let whole = called(host, "POST", "/session", more, &body);
    let head = whole.strip_suffix(&*body).expect("its body is last");
    let mut stream = TcpStream::connect(to).await.expect("connected");
    stream.write_all(head.as_bytes()).await.expect("sent");
    (stream, body)
}

/// Takes every place that can be had, over and over.
async fn flood(world: &World) {
    for _ in 0..5 {
        let _strangers = silent(world, 8).await;
        // One that came later was answered, so the service took all of those in.
        assert_eq!(get(world.addr(), "/").await.status, 200);
    }
}

/// A file on its way to a client that does not read it yet.
async fn half_a_file(to: std::net::SocketAddr, cookie: &str) -> TcpStream {
    let socket = TcpSocket::new_v4().expect("a socket");
    socket.set_recv_buffer_size(16 << 10).expect("set");
    let mut file = socket.connect(to).await.expect("connected");
    // A browser asks for a file with its cookie and no `Origin`.
    let asked = called(
        NAME,
        "GET",
        "/big.bin",
        &format!("Cookie: {cookie}\r\n"),
        "",
    );
    file.write_all(asked.as_bytes()).await.expect("sent");
    assert_eq!(head(&mut file).await.status, 200);
    file
}

async fn whole(mut file: TcpStream) -> bool {
    let mut body = vec![];
    soon(file.read_to_end(&mut body)).await.is_ok() && body == big()
}

async fn take_out(world: &World, name: &str) {
    let devices = list(world).await;
    let device = devices.iter().find(|d| d.name.as_str() == name);
    let id = &device.expect("it is in").client_id;
    let remove = json!({ "order": "remove", "clientId": id.0 });
    assert_eq!(order(&world.socket(), remove).await["told"], "removed");
}

async fn rest(mut stream: TcpStream, body: &str) -> Option<u16> {
    stream.write_all(body.as_bytes()).await.ok()?;
    let mut answer = vec![];
    soon(stream.read_to_end(&mut answer)).await.ok()?;
    (!answer.is_empty()).then(|| Answered::read(&answer).status)
}

/// The places before a seat go to the newest, and any program of this computer can ask for all of them. An
/// authorised phone does not lose its own while its request is on the way, or its file.
#[tokio::test]
async fn a_phone_that_showed_its_cookie_is_not_pushed_out_by_strangers() {
    let few = Limits {
        handshakes: 8,
        ..limits()
    };
    let (world, proxy) = at(Some(ADDRESS), few, patient()).await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let laptop = Browser::let_in(world.addr(), &world.socket(), "laptop").await;
    let gone = Phone::let_in(&world, &proxy, "gone").await;
    take_out(&world, "gone").await;
    let page = format!("Origin: {ADDRESS}\r\n");
    let stranger = half_a_session(world.addr(), NAME, &page).await;
    let gone = half_a_session(world.addr(), NAME, &gone.headers()).await;
    // Whoever caught a loopback cookie has half a credential by this name too.
    let caught = format!("{page}Cookie: __Host-foldbots-443={}\r\n", laptop.token());
    let caught = half_a_session(world.addr(), NAME, &caught).await;
    // The outside name alone keeps a place: by a loopback name the cookie is half a credential.
    let own = world.addr().to_string();
    let here = half_a_session(world.addr(), &own, &laptop.headers()).await;
    let its = half_a_session(world.addr(), NAME, &phone.headers()).await;
    let file = half_a_file(world.addr(), &phone.cookie).await;

    flood(&world).await;
    for (who, half) in [("stranger", stranger), ("gone", gone), ("caught", caught)] {
        assert_eq!(rest(half.0, &half.1).await, None, "{who}");
    }
    assert_eq!(rest(here.0, &here.1).await, None);
    assert_eq!(rest(its.0, &its.1).await, Some(204));
    assert!(whole(file).await, "it was cut");
}

/// A cookie in the wrong hands takes the places of its own device, and leaves the owner's other phone its own.
#[tokio::test]
async fn one_device_cannot_keep_the_places_of_another() {
    let few = Limits {
        handshakes: 8,
        handshakes_kept: 4,
        handshakes_kept_per_device: 2,
        ..limits()
    };
    let (world, proxy) = at(Some(ADDRESS), few, patient()).await;
    let hostile = Phone::let_in(&world, &proxy, "hostile").await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let mut its = vec![];
    for _ in 0..6 {
        its.push(half_a_session(world.addr(), NAME, &hostile.headers()).await);
    }
    let owners = half_a_session(world.addr(), NAME, &phone.headers()).await;
    flood(&world).await;
    assert_eq!(rest(owners.0, &owners.1).await, Some(204));
    let mut answered = 0;
    for (stream, body) in its {
        answered += usize::from(rest(stream, &body).await == Some(204));
    }
    assert_eq!(answered, 2);
}

/// What a device had on its way when it was removed is the first to make way, and its places are another's.
#[tokio::test]
async fn a_removed_device_keeps_no_place_for_what_it_had_on_the_way() {
    let few = Limits {
        handshakes: 8,
        handshakes_kept: 4,
        handshakes_kept_per_device: 4,
        ..limits()
    };
    let (world, proxy) = at(Some(ADDRESS), few, patient()).await;
    let hostile = Phone::let_in(&world, &proxy, "hostile").await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let asks = half_a_session(world.addr(), NAME, &hostile.headers()).await;
    let mut files = vec![];
    for _ in 0..3 {
        files.push(half_a_file(world.addr(), &hostile.cookie).await);
    }
    flood(&world).await;
    take_out(&world, "hostile").await;
    flood(&world).await;
    let owners = half_a_file(world.addr(), &phone.cookie).await;
    flood(&world).await;
    assert!(whole(owners).await, "it was cut");
    assert_eq!(rest(asks.0, &asks.1).await, None);
    for file in files {
        assert!(!whole(file).await, "a removed device kept its place");
    }
}

/// It keeps its place, and not the door: some are always left to make way.
#[tokio::test]
async fn a_phone_cannot_keep_every_place() {
    for (handshakes, handshakes_kept) in [(4, 2), (4, 99), (1, 99)] {
        let few = Limits {
            handshakes,
            handshakes_kept,
            ..limits()
        };
        let (world, proxy) = at(Some(ADDRESS), few, patient()).await;
        let phone = Phone::let_in(&world, &proxy, "phone").await;
        let mut halves = vec![];
        for _ in 0..8 {
            halves.push(half_a_session(world.addr(), NAME, &phone.headers()).await);
        }
        let page = get(world.addr(), "/").await;
        assert_eq!(page.status, 200, "{handshakes}, {handshakes_kept}");
        let mut answered = 0;
        for (stream, body) in halves {
            answered += usize::from(rest(stream, &body).await == Some(204));
        }
        let kept = handshakes_kept.min(handshakes - 1);
        assert!(answered >= kept, "{answered} of {kept}");
        // Those that were answered gave their places back.
        for _ in 0..2 * handshakes {
            let whole = session_at(proxy.addr, NAME, "phone", &phone.headers()).await;
            assert_eq!(whole.status, 204);
        }
    }
}

/// A network can lose the second part of a request and send it again two seconds later.
#[tokio::test]
async fn a_request_whose_body_comes_two_seconds_late_is_answered() {
    let (world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    let (stream, body) = half_a_session(proxy.addr, NAME, &phone.headers()).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(rest(stream, &body).await, Some(204));
}

/// Past the limit the phone hears of a proxy that got no answer, which says nothing of the device: the page
/// tries again.
#[tokio::test]
async fn a_request_that_takes_too_long_to_arrive_says_nothing_of_the_device() {
    let (mut world, proxy) = outside().await;
    let phone = Phone::let_in(&world, &proxy, "phone").await;
    world.stop().await;
    world.timing.request_within = Duration::from_millis(300);
    world.start().await;
    let proxy = Proxy::before(world.addr(), Road::Serve).await;
    let (mut stream, _) = half_a_session(proxy.addr, NAME, &phone.headers()).await;
    assert_eq!(head(&mut stream).await.status, 502);
}

/// The app takes as long as the phone's line needs, though the proxy hands it on in steps.
#[tokio::test]
async fn a_phone_on_a_slow_line_gets_the_whole_file() {
    let timing = Timing {
        takes_within: Duration::from_secs(4),
        ..Timing::default()
    };
    let (world, _proxy) = at(Some(ADDRESS), limits(), timing).await;
    // Twice as long over the whole as it may pause.
    let rate = u32::try_from(big().len() / 8).expect("small");
    let slow = Proxy::slow(world.addr(), Road::Serve, Some(rate)).await;
    let began = std::time::Instant::now();
    let asked = called(NAME, "GET", "/big.bin", "", "");
    let file = say(slow.addr, asked.as_bytes()).await;
    assert!(file.body == big(), "{} bytes", file.body.len());
    assert!(began.elapsed() > Duration::from_secs(7));
}

// ---------- the setting ----------

#[test]
fn an_address_is_one_whole_name_over_https() {
    for good in [ADDRESS, "https://machine.example-tailnet.ts.net:8443"] {
        assert_eq!(good.parse::<Address>().expect("an address").as_str(), good);
    }
    let long = format!("https://{}.net", "a".repeat(300));
    for bad in [
        "",
        "machine.example-tailnet.ts.net",
        "http://machine.example-tailnet.ts.net",
        "https://machine.example-tailnet.ts.net/",
        "https://machine.example-tailnet.ts.net/pair",
        "https://machine.example-tailnet.ts.net:443",
        "https://machine.example-tailnet.ts.net:08443",
        "https://Machine.example-tailnet.ts.net",
        "https://machine.example-tailnet.ts.net.",
        "https://owner@machine.example-tailnet.ts.net",
        // Names the table never lets in, or that are this computer's own.
        "https://machine",
        "https://100.64.0.1",
        "https://[fd7a:115c:a1e0::1]",
        "https://localhost",
        "https://127.0.0.1:4100",
        &long,
    ] {
        assert!(bad.parse::<Address>().is_err(), "{bad:?}");
    }
}
