//! The rules no frame carries, against `cases.json`. TypeScript and Dart read the same file
//! (`check/cases.mjs`, `tool/cases.dart`).

use client_contract::{BLANK, CloseReason, is_blank};
use serde_json::{Value, json};

fn cases() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json");
    let text = std::fs::read_to_string(path).expect("cases.json");
    serde_json::from_str(&text).expect("JSON")
}

#[test]
fn every_text_is_blank_or_not_as_recorded() {
    let cases = cases();
    let list = cases["blank"].as_array().expect("blank");
    assert!(!list.is_empty());
    for case in list {
        let text = case["text"].as_str().expect("text");
        assert_eq!(is_blank(text), case["blank"], "{text:?}");
    }
}

/// The cases hold both ends of every range and the characters around them, so a list that differs
/// by one character in any language fails.
#[test]
fn the_cases_hold_the_edges_of_every_blank_range() {
    let cases = cases();
    let held: Vec<&str> = cases["blank"]
        .as_array()
        .expect("blank")
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect();
    for (first, last) in BLANK {
        for point in [first - 1, first, last, last + 1] {
            let text = char::from_u32(point).expect("a character").to_string();
            assert!(held.contains(&text.as_str()), "no case for U+{point:04X}");
        }
    }
}

#[test]
fn every_close_reason_is_recorded_with_its_code() {
    let recorded = cases()["closeReasons"]["known"].clone();
    let written: Vec<Value> = CloseReason::ALL
        .iter()
        .map(|r| json!({ "reason": r.as_str(), "code": r.code() }))
        .collect();
    assert_eq!(recorded, json!(written));
    for reason in &CloseReason::ALL {
        assert_eq!(json!(reason), reason.as_str());
        let read: CloseReason = serde_json::from_value(json!(reason.as_str())).expect("a reason");
        assert_eq!(&read, reason);
        // A close frame takes 123 bytes of reason.
        assert!(reason.as_str().len() <= 123);
    }
    for reason in cases()["closeReasons"]["unknown"]
        .as_array()
        .expect("unknown")
    {
        let read: CloseReason = serde_json::from_value(reason.clone()).expect("a reason");
        assert!(matches!(read, CloseReason::Unknown(_)), "{reason}");
    }
}
