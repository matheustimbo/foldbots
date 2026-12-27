//! An exit whose bot uses the owner's own Claude login: it takes that login's current access token
//! and nothing else, and says what the owner can do about a call it refuses. The login is a made-up
//! file and the upstream a stand-in.

use crate::support;

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use http::{HeaderMap, StatusCode};
use node::{CredentialKind, Decision, Exit, LoginRefusal, Refusal, UpstreamAuth};
use support::*;

const FIRST: &str = "sk-ant-oat01-MADE-UP-FIRST";
const SECOND: &str = "sk-ant-oat01-MADE-UP-SECOND";
const REFRESH: &str = "sk-ant-ort01-MADE-UP-REFRESH";
const OAUTH: &str = "oauth-2025-04-20";

/// Puts a login of `token` in the lab as Claude Code does, a new file over the old, good for
/// `left` more seconds.
fn sign_in(lab: &Lab, token: &str, left: i64) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let expires = now.as_millis() as i64 + left * 1000;
    let text = format!(
        r#"{{"claudeAiOauth":{{"accessToken":"{token}","refreshToken":"{REFRESH}","expiresAt":{expires}}}}}"#
    );
    write_private(&lab.path("login.new"), &text);
    let path = lab.path("login");
    std::fs::rename(lab.path("login.new"), &path).expect("rename");
    path
}

fn write_private(path: &std::path::Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).expect("write");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
}

fn open(lab: &Lab, upstream: &FakeUpstream, tools: &Tools) -> Exit {
    let auth = UpstreamAuth::ClaudeLogin(lab.path("login"));
    let config = lab.config("bot-a", &upstream.origin, auth);
    assert!(!format!("{config:?}").contains("MADE-UP"), "Debug");
    Exit::open(config, tools.clone()).expect("open exit")
}

/// Sends a model call with `headers`, and gives its answer.
async fn call(exit: &Exit, headers: &[(&'static str, String)]) -> (StatusCode, HeaderMap, String) {
    let mut request = post("/v1/messages", "{}");
    for (name, value) in headers {
        request
            .headers_mut()
            .append(*name, value.parse().expect("a header value"));
    }
    let answer = send(exit.socket(), request).await;
    let headers = answer.headers().clone();
    let (status, text) = text(answer).await;
    (status, headers, text)
}

fn bearer(token: &str) -> (&'static str, String) {
    ("authorization", format!("Bearer {token}"))
}

/// The answer to a call without the current login: the error form a provider shows, with the
/// sentence, and nothing of either token.
fn assert_refused(answer: (StatusCode, HeaderMap, String), why: LoginRefusal, what: &str) {
    let (status, headers, text) = answer;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{what}");
    assert_eq!(headers["content-type"], "application/json", "{what}");
    let body: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(
        body,
        serde_json::json!({"type": "error", "error": {
            "type": "authentication_error", "message": why.sentence()}}),
        "{what}"
    );
}

fn last(exit: &Exit) -> Decision {
    exit.decisions().pop().expect("a decision")
}

#[tokio::test]
async fn only_the_logins_own_token_goes_upstream() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    sign_in(&lab, FIRST, 3600);
    let exit = open(&lab, &upstream, &Tools::default());

    for (what, headers) in [
        ("none", vec![]),
        ("another", vec![bearer(SECOND)]),
        ("the refresh token", vec![bearer(REFRESH)]),
        ("a longer one", vec![bearer(&format!("{FIRST}x"))]),
        ("not a bearer", vec![("authorization", FIRST.into())]),
        ("as a key", vec![("x-api-key", FIRST.into())]),
        ("two", vec![bearer(FIRST), bearer(SECOND)]),
        ("twice", vec![bearer(FIRST), bearer(FIRST)]),
    ] {
        assert_refused(call(&exit, &headers).await, LoginRefusal::NotCurrent, what);
        let refusal = last(&exit).refusal;
        assert_eq!(refusal, Some(Refusal::Login(LoginRefusal::NotCurrent)));
    }
    assert!(upstream.seen().is_empty(), "a refused call went upstream");

    let beta = ("anthropic-beta", format!("claude-code-20250219,{OAUTH}"));
    let key = ("x-api-key", "another key".to_owned());
    let (status, _, text) = call(&exit, &[bearer(FIRST), key, beta.clone()]).await;
    assert_eq!((status, text.as_str()), (StatusCode::OK, "upstream answer"));
    assert_eq!(last(&exit).refusal, None);
    let seen = upstream.seen().pop().expect("a call");
    let sent = seen.headers.get("authorization").expect("a token");
    assert!(sent.as_bytes() == format!("Bearer {FIRST}").as_bytes());
    assert!(!seen.headers.contains_key("x-api-key"), "the key went");
    assert_eq!(seen.headers["anthropic-beta"], beta.1.as_str());
    assert!(!format!("{:?}{exit:?}", exit.decisions()).contains("MADE-UP"));
}

/// The owner's Claude Code renews its login while the bot runs: the old token stops at once, and
/// the new one, which a new session takes, passes with the exit still open.
#[tokio::test]
async fn a_renewed_login_is_picked_up_with_the_exit_open() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    sign_in(&lab, FIRST, 3600);
    let exit = open(&lab, &upstream, &Tools::default());
    assert_eq!(call(&exit, &[bearer(FIRST)]).await.0, StatusCode::OK);
    assert_refused(
        call(&exit, &[bearer(SECOND)]).await,
        LoginRefusal::NotCurrent,
        "the control",
    );
    sign_in(&lab, SECOND, 3600);
    assert_refused(
        call(&exit, &[bearer(FIRST)]).await,
        LoginRefusal::NotCurrent,
        "the old token",
    );
    assert_eq!(call(&exit, &[bearer(SECOND)]).await.0, StatusCode::OK);
    assert_eq!(upstream.seen().len(), 2);
}

#[tokio::test]
async fn an_expired_or_missing_login_says_what_to_do() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let path = sign_in(&lab, FIRST, -1);
    let before = std::fs::read(&path).expect("read");
    let exit = open(&lab, &upstream, &Tools::default());
    assert_refused(
        call(&exit, &[bearer(FIRST)]).await,
        LoginRefusal::Expired,
        "expired",
    );
    assert!(std::fs::read(&path).expect("read") == before, "rewritten");

    std::fs::remove_file(&path).expect("remove");
    let gone = call(&exit, &[bearer(FIRST)]).await;
    assert_refused(gone, LoginRefusal::Unreadable, "signed out");
    let elsewhere = lab.path("elsewhere");
    write_private(&elsewhere, &String::from_utf8_lossy(&before));
    std::os::unix::fs::symlink(&elsewhere, &path).expect("symlink");
    let link = call(&exit, &[bearer(FIRST)]).await;
    assert_refused(link, LoginRefusal::Unreadable, "a link");
    assert!(upstream.seen().is_empty(), "a refused call went upstream");
}

/// Every other mode keeps refusing the beta, and answers a refusal with 403 and no body.
#[tokio::test]
async fn the_login_beta_passes_in_no_other_mode() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let host = UpstreamAuth::HostCredential(lab.credential(CredentialKind::Bearer));
    for (bot, auth) in [("bot-host", host), ("bot-own", UpstreamAuth::BotSupplied)] {
        let config = lab.config(bot, &upstream.origin, auth);
        let exit = Exit::open(config, Tools::default()).expect("open exit");
        let beta = ("anthropic-beta", OAUTH.to_owned());
        let (status, _, text) = call(&exit, &[bearer(FIRST), beta]).await;
        assert_eq!(
            (status, text.as_str()),
            (StatusCode::FORBIDDEN, ""),
            "{bot}"
        );
        let name = OAUTH;
        assert_eq!(last(&exit).refusal, Some(Refusal::Beta { name }), "{bot}");
    }
    assert!(upstream.seen().is_empty());
}
