//! The frames of T3 Code's WebSocket RPC. The client sends `Request` and `Ack`; the server sends
//! `Chunk` for each part of a stream and `Exit` when a call ends.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize)]
#[serde(tag = "_tag")]
pub(crate) enum ClientFrame<'a> {
    Request {
        id: &'a str,
        tag: &'a str,
        payload: &'a Value,
        headers: [(); 0],
    },
    Ack {
        #[serde(rename = "requestId")]
        request_id: &'a str,
    },
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "_tag")]
pub(crate) enum ServerFrame {
    Chunk {
        #[serde(rename = "requestId")]
        request_id: String,
        values: Vec<Value>,
    },
    Exit {
        #[serde(rename = "requestId")]
        request_id: String,
        exit: Exit,
    },
    /// A frame this adapter does not act on.
    #[serde(other)]
    Other,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "_tag")]
pub(crate) enum Exit {
    Success {
        #[serde(default)]
        value: Value,
    },
    Failure {
        cause: Value,
    },
}

pub(crate) fn encode(frame: &ClientFrame<'_>) -> String {
    serde_json::to_string(frame).expect("a client frame always serializes")
}

/// One WebSocket message holds one frame or an array of frames.
pub(crate) fn decode(text: &str) -> serde_json::Result<Vec<ServerFrame>> {
    if text.trim_start().starts_with('[') {
        serde_json::from_str(text)
    } else {
        serde_json::from_str(text).map(|frame| vec![frame])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    #[test]
    fn a_request_has_its_id_tag_payload_and_empty_headers() {
        let payload = json!({ "threadId": "t" });
        let text = encode(&ClientFrame::Request {
            id: "7",
            tag: "orchestration.getThreadProjection",
            payload: &payload,
            headers: [],
        });
        assert_eq!(
            parsed(&text),
            json!({
                "_tag": "Request",
                "id": "7",
                "tag": "orchestration.getThreadProjection",
                "payload": { "threadId": "t" },
                "headers": []
            })
        );
    }

    #[test]
    fn an_ack_names_the_request() {
        let text = encode(&ClientFrame::Ack { request_id: "7" });
        assert_eq!(parsed(&text), json!({ "_tag": "Ack", "requestId": "7" }));
    }

    #[test]
    fn a_chunk_carries_its_values() {
        let frames =
            decode(r#"{"_tag":"Chunk","requestId":"3","values":[{"kind":"synchronized"}]}"#);
        assert_eq!(
            frames.ok(),
            Some(vec![ServerFrame::Chunk {
                request_id: "3".into(),
                values: vec![json!({ "kind": "synchronized" })],
            }])
        );
    }

    #[test]
    fn a_message_can_hold_several_frames() {
        let frames = decode(
            r#"[{"_tag":"Exit","requestId":"1","exit":{"_tag":"Success","value":{"sequence":2}}},
                {"_tag":"Exit","requestId":"2","exit":{"_tag":"Failure","cause":[{"_tag":"Die","defect":"x"}]}}]"#,
        );
        assert_eq!(
            frames.ok(),
            Some(vec![
                ServerFrame::Exit {
                    request_id: "1".into(),
                    exit: Exit::Success {
                        value: json!({ "sequence": 2 })
                    },
                },
                ServerFrame::Exit {
                    request_id: "2".into(),
                    exit: Exit::Failure {
                        cause: json!([{ "_tag": "Die", "defect": "x" }])
                    },
                },
            ])
        );
    }

    #[test]
    fn a_success_without_a_value_is_null() {
        let frames = decode(r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Success"}}"#);
        assert_eq!(
            frames.ok(),
            Some(vec![ServerFrame::Exit {
                request_id: "1".into(),
                exit: Exit::Success { value: Value::Null },
            }])
        );
    }

    #[test]
    fn an_unknown_frame_is_other() {
        let frames = decode(r#"{"_tag":"Pong"}"#);
        assert_eq!(frames.ok(), Some(vec![ServerFrame::Other]));
    }
}
