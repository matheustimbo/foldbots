//! What can go wrong talking to T3 Code. No variant carries a credential.

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum T3Error {
    /// The HTTP side failed: the server is unreachable, or it answered with an unexpected status.
    #[error("HTTP {context}: {detail}")]
    Http {
        context: &'static str,
        detail: String,
    },

    /// The server refused the session token.
    #[error("T3 Code refused the session (HTTP {status})")]
    Auth { status: u16 },

    /// The socket closed before the call ended.
    #[error("disconnected from T3 Code")]
    Disconnected,

    #[error("{tag} timed out")]
    Timeout { tag: &'static str },

    /// T3 Code answered the call with a failure. `cause` is T3 Code's own cause, unchanged.
    #[error("{tag} was rejected: {}", excerpt(cause))]
    Rejected { tag: &'static str, cause: Value },

    /// T3 Code answered with a shape this adapter does not know. This is how API drift shows up.
    #[error("{tag} answered a shape the adapter does not know: {detail}")]
    Decode { tag: &'static str, detail: String },

    /// The `t3` command line failed.
    #[error("t3 {command} failed: {detail}")]
    Cli {
        command: &'static str,
        detail: String,
    },
}

pub type Result<T, E = T3Error> = std::result::Result<T, E>;

const EXCERPT: usize = 240;

fn excerpt(cause: &Value) -> String {
    short(&cause.to_string())
}

/// Cuts a text to a short excerpt on a character boundary.
pub(crate) fn short(text: &str) -> String {
    match text.char_indices().nth(EXCERPT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// A decode error without the values serde quotes in its message: a quoted value can be a
/// signed URL or another capability.
pub(crate) fn decode_detail(error: &serde_json::Error) -> String {
    let message = error.to_string();
    let mut out = String::with_capacity(message.len());
    let mut quoted = false;
    for c in message.chars() {
        match (c, quoted) {
            ('"', false) => {
                quoted = true;
                out.push_str("\"…");
            }
            ('"', true) => {
                quoted = false;
                out.push('"');
            }
            (_, true) => {}
            (c, false) => out.push(c),
        }
    }
    short(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_detail_hides_quoted_values() {
        let error = serde_json::from_str::<u32>("\"/api/assets/signed-secret\"")
            .err()
            .map(|e| decode_detail(&e))
            .unwrap_or_default();
        assert!(!error.contains("signed-secret"), "{error}");
        assert!(error.contains("expected u32"), "{error}");
    }
}
