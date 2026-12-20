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

/// Describes a failed decode into `T` from what serde reports without values: the kind of
/// failure, the target type, and where in the text. serde's own message is never used, because
/// it quotes what the server sent, and that can be a ticket or a signed URL.
pub(crate) fn decode_detail<T>(error: &serde_json::Error) -> String {
    let kind = match error.classify() {
        serde_json::error::Category::Io => "read error",
        serde_json::error::Category::Syntax => "malformed JSON",
        serde_json::error::Category::Data => "unexpected shape",
        serde_json::error::Category::Eof => "truncated JSON",
    };
    let target = std::any::type_name::<T>();
    match (error.line(), error.column()) {
        (0, _) => format!("{kind} for {target}"),
        (line, column) => format!("{kind} for {target} at line {line} column {column}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail<T: serde::de::DeserializeOwned + std::fmt::Debug>(text: &str) -> String {
        serde_json::from_str::<T>(text)
            .err()
            .map(|e| decode_detail::<T>(&e))
            .unwrap_or_default()
    }

    #[test]
    fn decode_detail_hides_a_value_with_escaped_quotes() {
        let shown = detail::<u32>(r#""a\"secret-xyz\"b""#);
        assert!(!shown.contains("secret-xyz"), "{shown}");
        assert_eq!(shown, "unexpected shape for u32 at line 1 column 18");
    }

    #[test]
    fn decode_detail_hides_quoted_values() {
        let shown = detail::<u32>("\"/api/assets/signed-secret\"");
        assert!(!shown.contains("signed-secret"), "{shown}");
        assert_eq!(shown, "unexpected shape for u32 at line 1 column 27");
    }

    #[test]
    fn decode_detail_names_a_syntax_error() {
        assert_eq!(
            detail::<u32>("12 tic-secret"),
            "malformed JSON for u32 at line 1 column 4"
        );
    }
}
