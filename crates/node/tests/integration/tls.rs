//! Model calls over TLS, against a loopback upstream whose authority the test makes, and what an
//! exit reads of the host's certificate store.

use crate::support;

use std::path::{Path, PathBuf};
use std::process::Command;

use http::StatusCode;
use node::{CredentialKind, Exit, ExitError, Upstream, UpstreamAuth};
use support::*;

/// Writes the authority's certificate where the exit can read it.
fn trust_file(lab: &Lab, ca: &TestCa) -> PathBuf {
    let path = lab.path("extra-root.pem");
    std::fs::write(&path, ca.pem()).expect("write root");
    path
}

fn open_tls(lab: &Lab, origin: &str, root: &Path, tools: &Tools) -> Exit {
    let auth = UpstreamAuth::HostCredential(lab.credential(CredentialKind::ApiKey));
    let upstream = Upstream::new(origin, auth)
        .expect("upstream")
        .with_extra_root(root);
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.upstream = upstream;
    Exit::open(config, tools.clone()).expect("open")
}

#[tokio::test]
async fn a_model_call_over_tls_arrives_with_the_host_credential() {
    let lab = Lab::new();
    let ca = TestCa::new("node test authority");
    let upstream = FakeUpstream::start_tls(ca.server(), |_| {
        http::Response::new(node::body("answer over tls"))
    })
    .await;
    let tools = Tools::default();
    let exit = open_tls(&lab, &upstream.origin, &trust_file(&lab, &ca), &tools);

    let (status, text) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!((status, text.as_str()), (StatusCode::OK, "answer over tls"));
    let seen = upstream.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(shown(&seen[0].headers, "x-api-key"), ["<host credential>"]);
    assert_eq!(seen[0].body.as_ref(), b"{}");
    // The upstream offers `h2`; the exit speaks HTTP/1 only, whatever features reqwest has.
    assert_eq!(upstream.tls().alpn, [Some("http/1.1".to_owned())]);
    assert_eq!(upstream.tls().failed_handshakes, 0);
}

#[tokio::test]
async fn an_upstream_whose_certificate_does_not_chain_to_a_trusted_root_gets_502() {
    let lab = Lab::new();
    let trusted = TestCa::new("trusted authority");
    let other = TestCa::new("other authority");
    let upstream = FakeUpstream::start_tls(other.server(), |_| {
        http::Response::new(node::body("must not be reached"))
    })
    .await;
    let tools = Tools::default();
    let exit = open_tls(&lab, &upstream.origin, &trust_file(&lab, &trusted), &tools);

    let (status, text) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!((status, text.as_str()), (StatusCode::BAD_GATEWAY, ""));
    assert!(upstream.seen().is_empty());
    assert_eq!(upstream.tls().alpn, Vec::<Option<String>>::new());
    assert_eq!(upstream.tls().failed_handshakes, 1);
}

#[tokio::test]
async fn an_extra_root_that_is_not_a_certificate_is_refused_at_open() {
    let lab = Lab::new();
    let path = lab.path("not-a-root.pem");
    std::fs::write(&path, "not a certificate\n").expect("write");
    let upstream = Upstream::new("https://127.0.0.1:1", UpstreamAuth::BotSupplied)
        .expect("upstream")
        .with_extra_root(&path);
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.upstream = upstream;
    let dir = config.dir.clone();
    match Exit::open(config, Tools::default()) {
        Err(ExitError::InvalidRoot { path: seen, .. }) => assert_eq!(seen, path),
        other => panic!("{other:?}"),
    }
    assert!(!dir.exists(), "the exit made its directory before failing");
}

// The certificate store is the platform's, so these run in a child process of this test binary
// whose environment points `SSL_CERT_FILE` and `SSL_CERT_DIR` at nothing: an empty store. On
// macOS the platform verifier reads the keychain instead, which these variables do not reach.

const EMPTY_STORE: &str = "NODE_TEST_EMPTY_CERT_STORE";

/// Runs the ignored test `name` of this binary in a child whose certificate store is empty.
fn in_a_child_with_an_empty_store(name: &str) {
    let nowhere = tempfile::tempdir().expect("tempdir");
    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", name, "--ignored", "--test-threads=1"])
        .env("SSL_CERT_FILE", nowhere.path().join("none.pem"))
        .env("SSL_CERT_DIR", nowhere.path().join("none"))
        .env(EMPTY_STORE, "1")
        .output()
        .expect("run the child");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{name} in a child with an empty certificate store:\n{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn in_the_child() {
    assert!(
        std::env::var_os(EMPTY_STORE).is_some(),
        "this test runs only as the child of another; run that one instead"
    );
}

#[cfg(not(target_vendor = "apple"))]
#[test]
fn an_http_exit_opens_with_an_empty_certificate_store() {
    in_a_child_with_an_empty_store("tls::child_an_http_exit_opens");
}

#[cfg(not(target_vendor = "apple"))]
#[test]
fn an_https_exit_with_no_usable_root_fails_and_says_so() {
    in_a_child_with_an_empty_store("tls::child_an_https_exit_without_roots_fails");
}

#[cfg(not(target_vendor = "apple"))]
#[test]
fn an_https_exit_with_an_extra_root_opens_with_an_empty_certificate_store() {
    in_a_child_with_an_empty_store("tls::child_an_https_exit_with_an_extra_root_opens");
}

#[tokio::test]
#[ignore = "child of an_http_exit_opens_with_an_empty_certificate_store"]
async fn child_an_http_exit_opens() {
    in_the_child();
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    if let Err(error) = Exit::open(config, Tools::default()) {
        panic!("{error}");
    }
}

#[tokio::test]
#[ignore = "child of an_https_exit_with_no_usable_root_fails_and_says_so"]
async fn child_an_https_exit_without_roots_fails() {
    in_the_child();
    let lab = Lab::new();
    let config = lab.config("bot-a", "https://127.0.0.1:1", UpstreamAuth::BotSupplied);
    let dir = config.dir.clone();
    match Exit::open(config, Tools::default()) {
        Err(error @ ExitError::UpstreamTls { .. }) => {
            let shown = error.to_string();
            assert!(shown.contains("No CA certificates"), "{shown}");
        }
        other => panic!("{other:?}"),
    }
    assert!(!dir.exists(), "the exit made its directory before failing");
}

#[tokio::test]
#[ignore = "child of an_https_exit_with_an_extra_root_opens_with_an_empty_certificate_store"]
async fn child_an_https_exit_with_an_extra_root_opens() {
    in_the_child();
    let lab = Lab::new();
    let ca = TestCa::new("node test authority");
    let upstream = FakeUpstream::start_tls(ca.server(), |_| {
        http::Response::new(node::body("answer over tls"))
    })
    .await;
    let tools = Tools::default();
    let exit = open_tls(&lab, &upstream.origin, &trust_file(&lab, &ca), &tools);
    let (status, _) = text(send(exit.socket(), post("/v1/messages", "{}")).await).await;
    assert_eq!(status, StatusCode::OK);
}
