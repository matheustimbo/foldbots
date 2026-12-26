//! A build as Flutter makes it: larger than what stays in memory, with files compressed beforehand, no
//! hash in a name, WebAssembly, and a manifest.

use crate::support;

use central::{Limits, Timing};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::time::Duration;
use support::http::*;
use support::process::{Install, Process};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const PAGE: &str = r#"<html><meta name="foldbots-service" content="" /><link rel="manifest" href="manifest.json" /></html>"#;

fn sum(bytes: &[u8]) -> String {
    let sum = Sha256::digest(bytes);
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The name of a compressed form of a file that holds `bytes`.
fn form(name: &str, bytes: &[u8], ending: &str) -> String {
    format!("{name}.{}.{ending}", &sum(bytes)[..16])
}

/// A service of which only the page stays in memory, once `files` are in the folder of the page too.
async fn serving(files: &[(&str, &[u8])]) -> (World, PathBuf) {
    let limits = Limits {
        web_held: 0,
        ..Limits::default()
    };
    let mut world = World::with_web(limits, Timing::default()).await;
    world.stop().await;
    let web = world.web.clone().expect("a folder");
    for (name, bytes) in files {
        write(&web.join(name), bytes);
    }
    world.start().await;
    (world, web)
}

fn write(path: &std::path::Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(path, bytes).expect("written");
    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).expect("chmod");
}

async fn asks(world: &World, target: &str, more: &str) -> Answered {
    let addr = world.addr();
    say(addr, request(addr, "GET", target, more).as_bytes()).await
}

#[tokio::test]
async fn a_build_that_is_not_held_is_served_whole() {
    let exact = vec![7; 2 * (64 << 10)];
    let files: [(&str, &[u8]); 5] = [
        ("canvaskit/chromium/engine.wasm", b"\0asm"),
        ("main.dart.mjs", b"let a;"),
        ("assets/a.ttf", b"font"),
        ("empty.txt", b""),
        ("exact.bin", &exact),
    ];
    let (world, _) = serving(&files).await;
    for (target, kind, bytes) in [
        ("/big.bin", "application/octet-stream", &big()[..]),
        ("/exact.bin", "application/octet-stream", &exact),
        (
            "/canvaskit/chromium/engine.wasm",
            "application/wasm",
            b"\0asm",
        ),
        (
            "/main.dart.mjs",
            "text/javascript; charset=utf-8",
            b"let a;",
        ),
        ("/assets/a.ttf", "font/ttf", b"font"),
        ("/empty.txt", "text/plain; charset=utf-8", b""),
    ] {
        let file = asks(&world, target, "").await;
        assert_eq!(file.status, 200, "{target}");
        assert_eq!(file.header("content-type"), Some(kind), "{target}");
        assert_eq!(file.header("cache-control"), Some("no-cache"), "{target}");
        let length = bytes.len().to_string();
        assert_eq!(file.header("content-length"), Some(&length[..]), "{target}");
        assert!(file.body == bytes, "{target} changed on its way");
    }
}

#[tokio::test]
async fn a_file_that_is_not_the_one_of_the_start_is_not_served() {
    let names = [
        "a.js",
        "written.js",
        "linked.js",
        "gone.js",
        "open.js",
        "in/b.js",
        "back.js",
    ];
    let files = names.map(|name| (name, &b"let a = 1;"[..]));
    let (world, web) = serving(&files).await;
    let above = web.parent().expect("a folder");
    let replace = |name: &str| {
        write(&above.join("new"), b"let b = 2;");
        fs::rename(above.join("new"), web.join(name)).expect("replaced");
    };
    replace("a.js");
    fs::write(web.join("written.js"), "let b = 2;").expect("written");
    // Another content of the same size, and the time of its change put back.
    let back = web.join("back.js");
    let before = fs::metadata(&back).and_then(|found| found.modified());
    fs::write(&back, "let b = 2;").expect("written");
    let file = fs::File::options().write(true).open(&back).expect("there");
    file.set_modified(before.expect("a time"))
        .expect("put back");
    fs::remove_file(web.join("linked.js")).expect("removed");
    symlink(above.join("secret.txt"), web.join("linked.js")).expect("link");
    fs::remove_file(web.join("gone.js")).expect("removed");
    fs::set_permissions(web.join("open.js"), fs::Permissions::from_mode(0o666)).expect("chmod");
    // The same file, behind a link.
    fs::rename(web.join("in"), above.join("in")).expect("moved");
    symlink(above.join("in"), web.join("in")).expect("link");
    for name in names {
        let answer = asks(&world, &format!("/{name}"), "").await;
        assert_eq!(answer.status, 503, "{name}");
        assert_eq!(answer.header("cache-control"), Some("no-store"), "{name}");
        assert_eq!(answer.header("etag"), None, "{name}");
        let said = String::from_utf8(answer.body).expect("text");
        assert!(said.contains("start the service again"), "{name}: {said}");
    }
    // One of many pieces and of the same size is refused before its first, and not cut on its way.
    fs::write(web.join("big.bin"), vec![b'x'; big().len()]).expect("written");
    assert_eq!(asks(&world, "/big.bin", "").await.status, 503);
    // What did not change is served, and so is the page, by a folder of another name too.
    fs::rename(&web, above.join("moved")).expect("moved");
    assert_eq!(
        asks(&world, "/assets/index-8lZb2NOX.js", "").await.status,
        200
    );
    assert_eq!(asks(&world, "/", "").await.status, 200);
}

/// Nobody gets a whole file that is a part of one build and a part of the next.
#[tokio::test]
async fn a_file_that_changes_on_its_way_ends_before_its_last_byte() {
    let (world, web) = serving(&[]).await;
    let mut slow = TcpStream::connect(world.addr()).await.expect("connected");
    let asked = request(world.addr(), "GET", "/big.bin", "");
    slow.write_all(asked.as_bytes()).await.expect("sent");
    assert_eq!(head(&mut slow).await.status, 200);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(web.join("big.bin"))
        .expect("there");
    std::io::Write::write_all(&mut file, b"another").expect("written");
    let mut got = vec![];
    let ends = async {
        // macOS may lose the reset of a connection, and then says it at the next byte that is sent.
        while tokio::time::timeout(Duration::from_secs(2), slow.read_to_end(&mut got))
            .await
            .is_err()
        {
            slow.write_all(b"x").await.ok();
        }
    };
    soon(ends).await;
    assert!(got.len() < big().len(), "all {} bytes came", got.len());
}

#[tokio::test]
async fn a_file_goes_in_the_smallest_form_that_the_client_takes() {
    let (plain, other) = (&b"let a = 1;"[..], &b"let b = 2;"[..]);
    let br = form("app.js", plain, "br");
    let gz = form("app.js", plain, "gz");
    let stale = form("app.js", other, "br");
    let of_page = form("index.html", PAGE.as_bytes(), "br");
    let (world, _) = serving(&[
        ("app.js", plain),
        ("other.js", other),
        (&br, b"small"),
        (&gz, b"smaller"),
        (&stale, b"of an earlier build"),
        ("index.html", PAGE.as_bytes()),
        (&of_page, b"without the service"),
    ])
    .await;
    let hash = sum(plain);
    for (accepts, coding, bytes) in [
        ("", None, plain),
        (
            "Accept-Encoding: gzip, deflate, br, zstd\r\n",
            Some("br"),
            b"small",
        ),
        ("Accept-Encoding: GZIP\r\n", Some("gzip"), b"smaller"),
        (
            "Accept-Encoding: br;q=0, gzip;q=0.5\r\n",
            Some("gzip"),
            b"smaller",
        ),
        ("Accept-Encoding: br; q=0.000, gzip; Q=0\r\n", None, plain),
        (
            "Accept-Encoding: gzip\r\nAccept-Encoding: br\r\n",
            Some("br"),
            b"small",
        ),
        ("Accept-Encoding: brotli, identity\r\n", None, plain),
        ("Accept-Encoding: \r\n", None, plain),
    ] {
        let file = asks(&world, "/app.js", accepts).await;
        assert_eq!((file.status, &file.body[..]), (200, bytes), "{accepts}");
        assert_eq!(file.header("content-encoding"), coding, "{accepts}");
        assert_eq!(file.header("vary"), Some("accept-encoding"), "{accepts}");
        let kind = file.header("content-type");
        assert_eq!(kind, Some("text/javascript; charset=utf-8"), "{accepts}");
        let more = coding.map_or(String::new(), |coding| format!("-{coding}"));
        assert_eq!(file.header("etag"), Some(&format!("\"{hash}{more}\"")[..]));
    }
    // One with no such form, and the page, which the service writes in, go as they are.
    let takes = "Accept-Encoding: br\r\n";
    for target in ["/other.js", "/"] {
        let file = asks(&world, target, takes).await;
        assert_eq!(file.status, 200, "{target}");
        assert_eq!(file.header("content-encoding"), None, "{target}");
        assert_eq!(file.header("vary"), None, "{target}");
    }
    assert_eq!(asks(&world, &format!("/{br}"), "").await.status, 404);
}

#[tokio::test]
async fn what_a_client_has_already_is_not_sent_again() {
    let plain = &b"let a = 1;"[..];
    let gz = form("app.js", plain, "gz");
    let (mut world, web) = serving(&[("app.js", plain), (&gz, b"small")]).await;
    let tag = format!("\"{}\"", sum(plain));
    let coded = format!("\"{}-gzip\"", sum(plain));
    let asked = |tag: &str, more: &str| format!("If-None-Match: {tag}\r\n{more}");
    let takes = "Accept-Encoding: gzip\r\n";
    for (more, status) in [
        (asked(&tag, ""), 304),
        (asked(&format!("W/{tag}"), ""), 304),
        (asked(&format!("\"a\", {tag}"), ""), 304),
        (asked("*", ""), 304),
        (asked(&coded, takes), 304),
        // Another form is other bytes.
        (asked(&tag, takes), 200),
        (asked(&coded, ""), 200),
        (asked("\"a\"", ""), 200),
        (asked(tag.trim_matches('"'), ""), 200),
    ] {
        let answer = asks(&world, "/app.js", &more).await;
        assert_eq!(answer.status, status, "{more}");
        if status == 304 {
            assert!(answer.body.is_empty() && answer.header("content-type").is_none());
            assert!(answer.header("etag").is_some());
            assert_eq!(answer.header("cache-control"), Some("no-cache"));
            assert_eq!(answer.header("vary"), Some("accept-encoding"));
            assert!(answer.header("content-security-policy").is_some());
        }
    }
    // The page is never kept, so there is nothing to ask about.
    let page = asks(&world, "/", &asked("*", "")).await;
    assert_eq!((page.status, page.header("etag")), (200, None));

    // The next version: a client hears at once that what it has is old, and keeps what did not change.
    world.stop().await;
    write(&web.join("app.js"), b"let a = 3;");
    write(&web.join("same.js"), plain);
    world.start().await;
    let new = asks(&world, "/app.js", &asked(&tag, "")).await;
    assert_eq!((new.status, &new.body[..]), (200, &b"let a = 3;"[..]));
    assert_eq!(asks(&world, "/same.js", &asked(&tag, "")).await.status, 304);
}

#[tokio::test]
async fn the_policy_lets_the_page_do_what_its_build_needs_and_no_more() {
    let policy = async |files: &[(&str, &[u8])]| {
        let (world, _) = serving(files).await;
        let page = asks(&world, "/", "").await;
        let policy = page.header("content-security-policy").expect("a policy");
        policy.replace(&world.addr().to_string(), "HOST")
    };
    let usual = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; \
                 img-src 'self'; connect-src 'self' ws://HOST; base-uri 'none'; form-action 'none'; \
                 frame-ancestors 'none'";
    assert_eq!(policy(&[]).await, usual);
    // An engine in WebAssembly draws its own letters: the browser loads no font for the page.
    let wasm = usual
        .replace("script-src 'self'", "script-src 'self' 'wasm-unsafe-eval'")
        .replace(" font-src 'self';", "");
    assert_eq!(policy(&[("a/b.wasm", b"\0asm")]).await, wasm);
    let manifest = usual.replace("ws://HOST;", "ws://HOST; manifest-src 'self';");
    assert_eq!(policy(&[("index.html", PAGE.as_bytes())]).await, manifest);
}

/// Flutter puts styles of its own in the page. They go by a nonce, and no one can know the next.
#[tokio::test]
async fn a_page_with_a_place_for_a_nonce_gets_a_new_one_each_time() {
    let page =
        r#"<meta name="foldbots-service" content="" /><meta name="foldbots-nonce" content="" />"#;
    let (world, _) = serving(&[("index.html", page.as_bytes())]).await;
    let mut seen = vec![];
    for target in ["/", "/pair", "/index.html"] {
        let answer = asks(&world, target, "").await;
        let policy = answer.header("content-security-policy").expect("a policy");
        let (_, rest) = policy
            .split_once("style-src 'self' 'nonce-")
            .expect("a nonce");
        let (nonce, rest) = rest.split_once("' ").expect("its end");
        // The hash of nothing: an empty style is let in too.
        let empty = "'sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=';";
        assert!(rest.starts_with(empty), "{policy}");
        assert!(nonce.len() >= 22, "{nonce}");
        let filled = page
            .replacen(r#"content="""#, r#"content="/service""#, 1)
            .replace(r#"content="""#, &format!(r#"content="{nonce}""#));
        assert_eq!(answer.body, filled.as_bytes(), "{target}");
        assert_eq!(answer.header("cache-control"), Some("no-store"));
        seen.push(nonce.to_owned());
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 3, "one came twice");
    let script = asks(&world, "/assets/index-8lZb2NOX.js", "").await;
    let policy = script.header("content-security-policy").expect("a policy");
    assert!(!policy.contains("nonce"), "{policy}");
}

/// The owner reads why a file is not served: one that changed waits for a start of the service, and one that
/// cannot be opened now does not. Each is told once, however often it is asked for.
#[tokio::test]
async fn a_file_that_cannot_be_opened_now_is_not_called_changed() {
    let install = Install::new();
    let above = install.config().parent().expect("a folder").to_owned();
    let web = fs::canonicalize(above).expect("there").join("web");
    fs::create_dir(&web).expect("made");
    fs::set_permissions(&web, fs::Permissions::from_mode(0o755)).expect("chmod");
    for name in ["index.html", "a.js", "b.js", "large.bin"] {
        write(&web.join(name), b"let a = 1;");
    }
    // More than what stays in memory.
    let large = fs::File::options().write(true).open(web.join("large.bin"));
    large.expect("there").set_len(16 << 20).expect("made large");
    let config = serde_json::json!({
        "store": install.store(),
        "listen": "127.0.0.1:0",
        "space": "Casa",
        "machine": "torre",
        "web": web,
    });
    install.write_config(&config.to_string(), 0o600);

    let mut few = tokio::process::Command::new("/bin/sh");
    few.args(["-c", r#"ulimit -n 64 && exec "$0" --config "$1""#])
        .arg(env!("CARGO_BIN_EXE_foldbots-central"))
        .arg(install.config())
        .env_clear()
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut service = Process::listening(few).await;
    let addr = service.addr();
    let asks = async |name: &str| say(addr, request(addr, "GET", name, "").as_bytes()).await;
    assert_eq!(asks("/a.js").await.status, 200);

    // Each takes one of what the service may open, until there is one left, which the next request takes.
    let mut idle = vec![];
    let refused = loop {
        assert!(idle.len() < 64, "every file was opened");
        idle.push(TcpStream::connect(addr).await.expect("connected"));
        let answer = asks("/a.js").await;
        if answer.status != 200 {
            break answer;
        }
    };
    assert_eq!(refused.status, 503);
    let said = String::from_utf8(refused.body).expect("text");
    assert!(said.contains("cannot be opened now"), "{said}");
    // A connection from before can end only now, and leave one more to take.
    loop {
        let status = asks("/b.js").await.status;
        if status != 200 {
            assert_eq!(status, 503);
            break;
        }
        assert!(idle.len() < 64, "every file was opened");
        idle.push(TcpStream::connect(addr).await.expect("connected"));
    }
    drop(idle);
    soon(async {
        while asks("/a.js").await.status != 200 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;

    for name in ["a.js", "b.js"] {
        fs::write(web.join(name), "let b = 2;").expect("written");
        assert_eq!(asks(&format!("/{name}")).await.status, 503);
    }
    service.signal(rustix::process::Signal::TERM);
    let mut told = String::new();
    let mut stderr = service.child.stderr.take().expect("piped");
    soon(stderr.read_to_string(&mut told)).await.expect("read");
    assert_eq!(told.matches("cannot be opened now").count(), 1, "{told}");
    assert_eq!(told.matches("start the service again").count(), 1, "{told}");
}
