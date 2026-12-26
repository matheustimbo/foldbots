//! How the client reads HTTP answers T3 Code gives only when something is wrong, against an
//! in-process fake server.

use crate::fake;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fake::*;
use serde_json::json;
use t3_adapter::{T3Client, T3Error, environment};

const SHORT: Duration = Duration::from_millis(300);
const LIMIT: Duration = Duration::from_secs(5);

/// A fake whose `attachments.createUploadUrl` answers `relative_url`, and whose other POSTs
/// answer `upload_status` and are counted.
async fn upload(relative_url: &'static str, upload_status: u16) -> (t3_adapter::Result<()>, usize) {
    let uploads = Arc::new(AtomicUsize::new(0));
    let endpoint = serve(
        {
            let uploads = uploads.clone();
            move |method, path| match (method, path) {
                ("POST", "/api/auth/websocket-ticket/rpc") => {
                    Reply::json(json!({ "ticket": "tic-fake" }))
                }
                ("GET", path) if path.starts_with("/ws?") => Reply::Upgrade,
                ("POST", _) => {
                    uploads.fetch_add(1, Ordering::SeqCst);
                    Reply::Body(upload_status, Vec::new())
                }
                _ => Reply::Body(404, Vec::new()),
            }
        },
        move |mut ws| async move {
            while let Some((id, _)) = next_request(&mut ws).await {
                let answer = json!({ "attachmentId": "pending-1", "relativeUrl": relative_url });
                send(&mut ws, success(&id, answer)).await;
            }
        },
    )
    .await;
    let client = T3Client::connect_with_timeout(&endpoint, &token(), LIMIT)
        .await
        .expect("connect");
    let result = client
        .upload_attachment("a.txt", "text/plain", b"x".to_vec())
        .await
        .map(|_| ());
    (result, uploads.load(Ordering::SeqCst))
}

#[tokio::test]
async fn a_refused_signed_url_is_a_status_and_not_a_refused_session() {
    let (result, _) = upload("/api/attachments/upload/sig", 403).await;
    assert!(
        matches!(result, Err(T3Error::Status { status: 403, .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_server_error_carries_its_status() {
    let (result, _) = upload("/api/attachments/upload/sig", 503).await;
    assert!(
        matches!(result, Err(T3Error::Status { status: 503, .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn an_empty_signed_path_is_refused_and_nothing_is_sent() {
    let (result, uploads) = upload("", 200).await;
    assert!(
        matches!(result, Err(T3Error::ForeignPath { .. })),
        "{result:?}"
    );
    assert_eq!(uploads, 0, "the file was posted somewhere");
}

#[tokio::test]
async fn a_refused_session_token_is_auth() {
    let endpoint = serve(|_, _| Reply::Body(401, Vec::new()), |_| async {}).await;
    let result = T3Client::connect_with_timeout(&endpoint, &token(), LIMIT).await;
    assert!(
        matches!(result, Err(T3Error::Auth { status: 401 })),
        "{result:?}"
    );
}

#[tokio::test]
async fn an_oversized_environment_answer_fails_to_decode() {
    let endpoint = serve(
        |_, _| {
            Reply::json(json!({
                "environmentId": "e",
                "serverVersion": "v",
                "orchestrationProtocolVersion": 2,
                "padding": "x".repeat(2_000_000),
            }))
        },
        |_| async {},
    )
    .await;
    let result = tokio::time::timeout(LIMIT, environment(&endpoint))
        .await
        .expect("environment in time");
    assert!(
        matches!(
            result,
            Err(T3Error::Decode {
                tag: "environment",
                ..
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_ticket_request_that_never_answers_times_out() {
    let endpoint = serve(|_, _| Reply::Never, |_| async {}).await;
    let result = tokio::time::timeout(
        LIMIT,
        T3Client::connect_with_timeout(&endpoint, &token(), SHORT),
    )
    .await
    .expect("connect gave up in time");
    assert!(
        matches!(
            result,
            Err(T3Error::Timeout {
                tag: "websocket ticket"
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_handshake_that_never_answers_times_out() {
    let endpoint = serve(
        |method, _| match method {
            "POST" => Reply::json(json!({ "ticket": "tic-fake" })),
            _ => Reply::Never,
        },
        |_| async {},
    )
    .await;
    let result = tokio::time::timeout(
        LIMIT,
        T3Client::connect_with_timeout(&endpoint, &token(), SHORT),
    )
    .await
    .expect("connect gave up in time");
    assert!(
        matches!(result, Err(T3Error::Timeout { tag: "websocket" })),
        "{result:?}"
    );
}
