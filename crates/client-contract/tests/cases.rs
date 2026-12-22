//! The rules no frame carries, against `cases.json`. TypeScript and Dart read the same file
//! (`check/cases.mjs`, `tool/cases.dart`).

use client_contract::{BLANK, ClientId, CloseReason, CommandRejection, Device, Reply, is_blank};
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

/// Who leaves when `named` is removed: it, then its chain in the order of the list. A pass that
/// finds nobody new ends it, so a loop does too.
fn leaving(devices: &[Device], named: &ClientId) -> Vec<ClientId> {
    let mut gone = vec![named.clone()];
    loop {
        let more: Vec<ClientId> = devices
            .iter()
            .filter(|d| !gone.contains(&d.client_id))
            .filter(|d| d.added_by.as_ref().is_some_and(|by| gone.contains(by)))
            .map(|d| d.client_id.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
    }
    let chain = devices.iter().map(|d| &d.client_id);
    let chain = chain.filter(|id| *id != named && gone.contains(id));
    std::iter::once(named).chain(chain).cloned().collect()
}

#[test]
fn a_removal_takes_the_chain_the_list_shows() {
    let cases = cases();
    let removals = cases["removals"].as_array().expect("removals");
    assert!(!removals.is_empty());
    for case in removals {
        let devices: Vec<Device> =
            serde_json::from_value(case["devices"].clone()).expect("devices");
        let named = serde_json::from_value(case["remove"].clone()).expect("an id");
        let about = &case["about"];
        assert_eq!(json!(leaving(&devices, &named)), case["leave"], "{about}");
        let listed = |id: &ClientId| devices.iter().any(|d| d.client_id == *id);
        let unknown: Vec<&ClientId> = devices
            .iter()
            .filter(|d| d.added_by.as_ref().is_some_and(|by| !listed(by)))
            .map(|d| &d.client_id)
            .collect();
        assert_eq!(json!(unknown), case["unknownAuthor"], "{about}");
    }
}

/// What a client does with the answer to `makeDeviceLink`, by whether the owner still waits.
fn next(reply: &Reply, waiting: bool) -> &'static str {
    match reply {
        Reply::DeviceLinkMade(_) if waiting => "show",
        Reply::DeviceLinkMade(_) => "endLink",
        _ if !waiting => "nothing",
        Reply::CommandAccepted(_) => "makeAnother",
        Reply::CommandRejected(r) if r.reason == CommandRejection::Busy => "sendAgain",
        _ => "sayWhy",
    }
}

#[test]
fn a_client_answers_each_link_reply_as_recorded() {
    let cases = cases();
    let answers = cases["linkAnswers"].as_array().expect("linkAnswers");
    assert!(!answers.is_empty());
    for case in answers {
        let reply: Reply = serde_json::from_value(case["reply"].clone()).expect("a reply");
        let waiting = case["waiting"].as_bool().expect("waiting");
        assert_eq!(next(&reply, waiting), case["then"], "{}", case["about"]);
    }
}
