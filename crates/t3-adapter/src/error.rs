//! What can go wrong talking to T3 Code. No variant carries a credential.

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum T3Error {
    /// The caller gave the adapter something it cannot use: an endpoint that is not a plain
    /// `http://host:port` URL, or a request that cannot be written as JSON.
    #[error("invalid {what}: {reason}")]
    InvalidInput {
        what: &'static str,
        reason: &'static str,
    },

    /// The HTTP or WebSocket connection could not be made, or it broke mid-request.
    #[error("{context}: connection failed: {detail}")]
    Connection {
        context: &'static str,
        detail: String,
    },

    /// T3 Code answered an HTTP request with a status the adapter does not expect.
    #[error("{context}: T3 Code answered HTTP {status}")]
    Status { context: &'static str, status: u16 },

    /// T3 Code refused the session token. Only requests that carry the token, or the ticket it
    /// bought, end here.
    #[error("T3 Code refused the session (HTTP {status})")]
    Auth { status: u16 },

    /// T3 Code sent a signed path that is not a path on its own server. The adapter did not
    /// follow it.
    #[error("{context}: T3 Code sent a path that leads off the server")]
    ForeignPath { context: &'static str },

    /// The socket closed before the call ended.
    #[error("disconnected from T3 Code")]
    Disconnected,

    /// No answer within the client's timeout.
    #[error("{tag} timed out")]
    Timeout { tag: &'static str },

    /// T3 Code answered the call with a failure. `cause` is T3 Code's own cause, unchanged.
    #[error("{tag} was rejected: {}", excerpt(cause))]
    Rejected { tag: &'static str, cause: Value },

    /// T3 Code reported a protocol defect, a failure of the connection and not of one call. The
    /// adapter closes the connection, and every call on it ends with this.
    #[error("{tag} ended: T3 Code reported a protocol defect: {}", excerpt(defect))]
    Defect { tag: &'static str, defect: Value },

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
/// it quotes what the server sent, and that can be a ticket or a signed URL. The one exception is
/// a missing field: serde takes its name from the Rust type, a `&'static str`, never from the text.
/// A hand-written `Deserialize` can word its own error the same way, so the name is shown only
/// when the message is exactly serde's and the name reads as an identifier. Such a decoder that
/// puts an identifier it read from the server in that message would still be shown. So would
/// digits it put at the end as ` at line L column C`, which serde_json reads back as the error's
/// position. None exists here, and [`crate::rpc::Rpc`] and [`crate::rpc::StreamRpc`] ask the
/// same of their implementers.
pub(crate) fn decode_detail<T>(error: &serde_json::Error) -> String {
    let kind = match error.classify() {
        serde_json::error::Category::Io => "read error".to_owned(),
        serde_json::error::Category::Syntax => "malformed JSON".to_owned(),
        serde_json::error::Category::Data => missing_field(error).map_or_else(
            || "unexpected shape".to_owned(),
            |f| format!("missing field `{f}`"),
        ),
        serde_json::error::Category::Eof => "truncated JSON".to_owned(),
    };
    let target = std::any::type_name::<T>();
    match (error.line(), error.column()) {
        (0, _) => format!("{kind} for {target}"),
        (line, column) => format!("{kind} for {target} at line {line} column {column}"),
    }
}

fn missing_field(error: &serde_json::Error) -> Option<String> {
    let text = error.to_string();
    let (field, rest) = text.strip_prefix("missing field `")?.split_once('`')?;
    let position = match (error.line(), error.column()) {
        (0, _) => String::new(),
        (line, column) => format!(" at line {line} column {column}"),
    };
    let identifier = !field.is_empty()
        && field.len() <= 64
        && field
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (rest == position && identifier).then(|| field.to_owned())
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

    #[derive(Debug, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Stored {
        #[allow(dead_code)]
        created_by: String,
    }

    #[test]
    fn decode_detail_names_a_missing_field_and_hides_the_values() {
        let answer = serde_json::json!({ "author": "secret-xyz" });
        let error = serde_json::from_value::<Stored>(answer).expect_err("createdBy is missing");
        let shown = decode_detail::<Stored>(&error);
        assert!(!shown.contains("secret-xyz"), "{shown}");
        assert_eq!(
            shown,
            "missing field `createdBy` for t3_adapter::error::tests::Stored"
        );
    }

    #[test]
    fn decode_detail_names_a_missing_field_read_from_text() {
        let shown = detail::<Stored>(r#"{"author":"secret-xyz"}"#);
        assert!(!shown.contains("secret-xyz"), "{shown}");
        assert_eq!(
            shown,
            "missing field `createdBy` for t3_adapter::error::tests::Stored at line 1 column 23"
        );
    }

    /// A decoder that words its own error and puts in it what the server sent.
    #[derive(Debug)]
    struct Echo;

    impl<'de> serde::Deserialize<'de> for Echo {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let sent = String::deserialize(deserializer)?;
            Err(serde::de::Error::custom(sent))
        }
    }

    #[test]
    fn decode_detail_shows_a_field_name_only_from_serde_s_own_message() {
        for sent in [
            "missing field `secret xyz`",
            "missing field `secret\nxyz`",
            "missing field `a`b`",
            "missing field ``",
            "missing field `ok` and then secret-xyz",
        ] {
            let text = serde_json::to_string(sent).expect("a string serializes");
            let shown = detail::<Echo>(&text);
            assert!(
                shown.starts_with("unexpected shape for "),
                "{sent:?} was shown as {shown:?}"
            );
        }
    }

    #[test]
    fn decode_detail_names_a_syntax_error() {
        assert_eq!(
            detail::<u32>("12 tic-secret"),
            "malformed JSON for u32 at line 1 column 4"
        );
    }
}
