//! The frames of T3 Code's WebSocket RPC. The client sends `Request`, `Ack`, and `Interrupt`;
//! the server sends `Chunk` for each part of a stream, `Exit` when a call ends, and `Defect` when
//! the connection itself failed.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::decode_detail;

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
    Interrupt {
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
    Defect {
        #[serde(default)]
        defect: Value,
    },
    /// A frame of a tag this adapter does not act on, such as `Pong`.
    #[serde(skip)]
    Ignored,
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

/// One WebSocket message holds one frame or an array of frames. Each frame decodes on its own: a
/// tag the adapter does not know is ignored, and a known tag with a wrong shape fails the whole
/// message with a detail that holds no value the server sent.
pub(crate) fn decode(text: &str) -> Result<Vec<ServerFrame>, String> {
    let message: Value =
        serde_json::from_str(text).map_err(|error| decode_detail::<Value>(&error))?;
    let frames = match message {
        Value::Array(frames) => frames,
        frame => vec![frame],
    };
    frames.into_iter().map(decode_frame).collect()
}

fn decode_frame(frame: Value) -> Result<ServerFrame, String> {
    match frame.get("_tag").and_then(Value::as_str) {
        Some("Chunk" | "Exit" | "Defect") => {
            serde_json::from_value(frame).map_err(|error| decode_detail::<ServerFrame>(&error))
        }
        Some(_) => Ok(ServerFrame::Ignored),
        None => Err("a frame without a `_tag`".into()),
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
    fn an_interrupt_names_the_request() {
        let text = encode(&ClientFrame::Interrupt { request_id: "7" });
        assert_eq!(
            parsed(&text),
            json!({ "_tag": "Interrupt", "requestId": "7" })
        );
    }

    #[test]
    fn a_frame_of_an_unknown_tag_is_ignored() {
        let frames = decode(r#"[{"_tag":"Pong"},{"_tag":"SomethingNew","x":[1]}]"#);
        assert_eq!(
            frames.ok(),
            Some(vec![ServerFrame::Ignored, ServerFrame::Ignored])
        );
    }

    #[test]
    fn a_known_tag_with_a_wrong_shape_fails_the_message_without_its_values() {
        for text in [
            r#"[{"_tag":"Exit","requestId":"1"}]"#,
            r#"{"_tag":"Chunk","requestId":2,"values":["secret-value"]}"#,
            r#"{"_tag":"Chunk","requestId":"2"}"#,
            r#"[{"_tag":"Chunk","requestId":"2","values":[]}, "secret-value"]"#,
        ] {
            let error = decode(text).err().unwrap_or_default();
            assert!(!error.is_empty(), "{text} decoded");
            assert!(!error.contains("secret-value"), "{error}");
        }
    }

    #[test]
    fn a_defect_carries_its_defect() {
        let frames = decode(r#"{"_tag":"Defect","defect":"Unknown request tag: X"}"#);
        assert_eq!(
            frames.ok(),
            Some(vec![ServerFrame::Defect {
                defect: json!("Unknown request tag: X")
            }])
        );
    }
}
