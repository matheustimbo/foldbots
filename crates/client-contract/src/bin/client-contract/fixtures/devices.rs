//! Fixtures for the owner's devices: the list, the links that authorise one, and the bodies a
//! device sends and reads over HTTP before it connects.
//!
//! Every code, token, and key here is one letter repeated, or [`EVERY_KIND`] at a bound, so none
//! looks like a real one.
//!
//! Each bound and shape that came with the devices stands in a `_bounds` fixture, at the bound
//! itself. The corpus in `must-reject/` stops a bound that grows by mistake, and these one that
//! shrinks, in every language.

use super::{Case, Envelope, Fixture, command, event, list, raw, reply, text, to_json};
use client_contract::bounds::{
    DEVICE_LINK_CODE_LENGTH, DEVICE_NAME_MAX, DEVICE_TOKEN_LENGTH, DEVICES_MAX, ID_MAX,
    SERVICE_ADDRESS_MAX, UNKNOWN_DEVICE_LINK_ENDING, UNKNOWN_VALUE_MAX,
};
use client_contract::*;
use serde_json::json;

fn client(id: &str) -> ClientId {
    ClientId(id.into())
}

fn link() -> DeviceLinkId {
    DeviceLinkId("link_1".into())
}

fn code() -> DeviceLinkCode {
    DeviceLinkCode("A".repeat(DEVICE_LINK_CODE_LENGTH))
}

fn key() -> ClientKey {
    ClientKey("k".repeat(32))
}

/// One character of each kind base64url has, repeated: a shape that loses a kind loses the frame.
const EVERY_KIND: &str = "aZ09-_";

fn every_kind(length: usize) -> String {
    EVERY_KIND.chars().cycle().take(length).collect()
}

/// `start`, then a filler up to `length` characters.
pub(super) fn fill(start: &str, length: usize) -> String {
    format!("{start}{}", "x".repeat(length - start.len()))
}

/// A name of as many characters as one takes, each of two UTF-16 units and four bytes, so that a
/// reader that counts anything but characters refuses it.
fn longest_name<const MAX: usize>() -> Text<MAX> {
    text(&"😀".repeat(DEVICE_NAME_MAX))
}

fn longest_id(n: usize) -> ClientId {
    ClientId(fill(&format!("cl_{n:02}_"), ID_MAX))
}

fn longest_link() -> DeviceLinkId {
    DeviceLinkId(fill("link_", ID_MAX))
}

/// As long as the shape lets one be.
fn longest_time() -> Timestamp {
    Timestamp("2026-12-19T10:00:00.123456789Z".into())
}

/// As many devices as the list takes, each authorised by the one before. The last has every
/// string at its bound.
fn most_devices() -> Vec<Device> {
    let last = DEVICES_MAX - 1;
    let device = |n: usize| Device {
        client_id: longest_id(n),
        name: text("Safari on iPhone"),
        added_at: at("09:00:00"),
        last_seen_at: at("10:00:00"),
        way: DeviceWay::Network,
        noticed: true,
        added_by: n.checked_sub(1).map(longest_id),
        author_removed: Some(false),
    };
    let mut devices: Vec<Device> = (0..last).map(device).collect();
    devices.push(Device {
        name: longest_name(),
        added_at: longest_time(),
        last_seen_at: longest_time(),
        way: DeviceWay::Unknown(text(&fill("x-unknown-", UNKNOWN_VALUE_MAX))),
        ..device(last)
    });
    devices
}

/// An ending no version knows, as deep and as heavy as a reader keeps one.
fn heaviest_ending() -> DeviceLinkEnding {
    // The member, its tag, and the three keys and values around the filler.
    let around = 1 + (3 + 1 + 16) + (1 + 1) + (1 + 1) + 1 + (1 + 1);
    let filler = "x".repeat(UNKNOWN_DEVICE_LINK_ENDING.weight - around);
    DeviceLinkEnding::Unknown(raw(
        json!({ "how": "x-unknown-ending", "a": { "b": [{ "c": filler }] } }),
    ))
}

/// An address as long as one can be: a host name of 253 characters, in labels of 63 at most, and a
/// port of 5 digits.
fn longest_address() -> String {
    let label = "x".repeat(63);
    let address = format!("https://{label}.{label}.{label}.{}:65535", "x".repeat(61));
    assert_eq!(address.len(), SERVICE_ADDRESS_MAX);
    address
}

fn at(time: &str) -> Timestamp {
    Timestamp(format!("2026-12-19T{time}Z"))
}

/// The owner's computer, the phone it authorised, a tablet the phone authorised, and one that
/// came in by a way this version does not know.
fn devices() -> Vec<Device> {
    let device = |id: &str, name: &str, way, added_by: Option<&str>| Device {
        client_id: client(id),
        name: text(name),
        added_at: at("09:00:00"),
        last_seen_at: at("10:00:00"),
        way,
        noticed: true,
        added_by: added_by.map(client),
        author_removed: None,
    };
    vec![
        device(
            "cl_laptop",
            "Firefox on Linux",
            DeviceWay::ThisComputer,
            None,
        ),
        device(
            "cl_phone",
            "Safari on iPhone",
            DeviceWay::Network,
            Some("cl_laptop"),
        ),
        Device {
            noticed: false,
            ..device(
                "cl_tablet",
                "Chrome on Android",
                DeviceWay::Network,
                Some("cl_phone"),
            )
        },
        device(
            "cl_other",
            "FoldBots",
            DeviceWay::Unknown(text("x-unknown-way")),
            None,
        ),
    ]
}

/// The same as version 5 tells of them, once a device between the phone and the laptop was removed,
/// and the one that let the last in.
fn devices_after_removals() -> Vec<Device> {
    let removed = [false, true, false, true];
    let told = devices().into_iter().zip(removed);
    told.map(|(device, removed)| Device {
        author_removed: Some(removed),
        ..device
    })
    .collect()
}

fn state(devices: Vec<Device>, open_link_id: Option<DeviceLinkId>) -> Reply {
    Reply::StateRead(StateRead {
        position: Uint64(130),
        space: SpaceProfile { name: text("Lume") },
        owner: PersonId("p_owner".into()),
        bots: list(vec![]),
        channels: list(vec![]),
        requests: list(vec![]),
        away: None,
        space_full: Some(false),
        devices: Some(list(devices)),
        open_link_id,
        spaces: None,
        removed_bots: None,
        older_removed_bots: None,
        removed_bot_notices: None,
        older_removed_bot_notices: None,
        had_bots: None,
        computer: None,
        abilities: None,
        update: None,
    })
}

fn ended(ending: DeviceLinkEnding) -> Event {
    Event::DeviceLinkEnded(DeviceLinkEnded {
        link_id: link(),
        ending,
    })
}

pub fn body<T: serde::Serialize>(
    name: &'static str,
    envelope: Envelope,
    cases: &[Case],
    body: &T,
) -> Fixture {
    Fixture {
        name,
        envelope,
        cases: cases.to_vec(),
        json: to_json(body),
    }
}

fn refused(name: &'static str, cases: &[Case], reason: EntryRefusal) -> Fixture {
    body(
        name,
        Envelope::EntryRefused,
        cases,
        &EntryRefused { reason },
    )
}

pub fn all() -> Vec<Fixture> {
    use Case::*;
    vec![
        reply(
            "rpl_state_read_devices",
            &[Absent, Enum, UnknownEnumValue],
            "cmd_read_state",
            state(devices(), Some(link())),
        ),
        reply(
            "rpl_state_read_first_device",
            &[Absent],
            "cmd_read_state",
            state(devices()[..1].to_vec(), None),
        ),
        event(
            "evt_devices_changed",
            &[Absent, Enum, UnknownEnumValue],
            131,
            Event::DevicesChanged(DevicesChanged {
                devices: list(devices()),
            }),
        ),
        event(
            "evt_devices_changed_author_removed",
            &[Absent, Enum, UnknownEnumValue],
            132,
            Event::DevicesChanged(DevicesChanged {
                devices: list(devices_after_removals()),
            }),
        ),
        reply(
            "rpl_state_read_devices_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_state",
            state(most_devices(), Some(longest_link())),
        ),
        event(
            "evt_devices_changed_bounds",
            &[LengthBounds, UnknownEnumValue],
            137,
            Event::DevicesChanged(DevicesChanged {
                devices: list(most_devices()),
            }),
        ),
        // More ids than a removal names: the bound of the shape, see `DevicesRemoved`.
        reply(
            "rpl_devices_removed_bounds",
            &[LengthBounds],
            "cmd_remove_device",
            Reply::DevicesRemoved(DevicesRemoved {
                client_ids: list((0..DEVICES_MAX).map(longest_id).collect()),
            }),
        ),
        reply(
            "rpl_device_link_made_bounds",
            &[LengthBounds],
            "cmd_make_device_link",
            Reply::DeviceLinkMade(DeviceLinkMade {
                link_id: longest_link(),
                code: DeviceLinkCode(every_kind(DEVICE_LINK_CODE_LENGTH)),
                ends_at: longest_time(),
                address: Some(text(&longest_address())),
            }),
        ),
        event(
            "evt_device_link_used_bounds",
            &[LengthBounds, NestedUnion],
            138,
            Event::DeviceLinkEnded(DeviceLinkEnded {
                link_id: longest_link(),
                ending: DeviceLinkEnding::Used(UsedLink {
                    client_id: longest_id(0),
                }),
            }),
        ),
        event(
            "evt_unknown_device_link_ending_bounds",
            &[LengthBounds, UnknownUnionMember],
            139,
            ended(heaviest_ending()),
        ),
        body(
            "http_pair_request_bounds",
            Envelope::PairRequest,
            &[LengthBounds],
            &PairRequest {
                code: DeviceLinkCode(every_kind(DEVICE_LINK_CODE_LENGTH)),
                name: longest_name(),
                key: ClientKey(every_kind(CLIENT_KEY_MAX)),
            },
        ),
        // The shortest key there is.
        body(
            "http_session_request_bounds",
            Envelope::SessionRequest,
            &[LengthBounds],
            &SessionRequest {
                key: ClientKey(every_kind(CLIENT_KEY_MIN)),
            },
        ),
        body(
            "http_pair_answer_bounds",
            Envelope::PairAnswer,
            &[LengthBounds],
            &PairAnswer {
                client_id: longest_id(0),
                token: Some(DeviceToken(every_kind(DEVICE_TOKEN_LENGTH))),
            },
        ),
        refused(
            "http_refused_unknown_reason_bounds",
            &[LengthBounds, UnknownEnumValue],
            EntryRefusal::Unknown(text(&fill("x-unknown-", UNKNOWN_VALUE_MAX))),
        ),
        command(
            "cmd_remove_device",
            &[],
            Command::RemoveDevice(RemoveDevice {
                client_id: client("cl_phone"),
            }),
        ),
        // Recorded under the rule withdrawn since, and frozen: it stands for the shape only, see
        // `DevicesRemoved`.
        reply(
            "rpl_devices_removed",
            &[],
            "cmd_remove_device",
            Reply::DevicesRemoved(DevicesRemoved {
                client_ids: list(vec![client("cl_phone"), client("cl_tablet")]),
            }),
        ),
        command(
            "cmd_notice_device",
            &[],
            Command::NoticeDevice(NoticeDevice {
                client_id: client("cl_tablet"),
            }),
        ),
        command("cmd_make_device_link", &[], Command::MakeDeviceLink),
        reply(
            "rpl_device_link_made",
            &[],
            "cmd_make_device_link",
            Reply::DeviceLinkMade(DeviceLinkMade {
                link_id: link(),
                code: code(),
                ends_at: at("10:05:00"),
                address: Some(text("https://lab.example.ts.net:8443")),
            }),
        ),
        reply(
            "rpl_device_link_made_without_address",
            &[Absent],
            "cmd_make_device_link",
            Reply::DeviceLinkMade(DeviceLinkMade {
                link_id: link(),
                code: code(),
                ends_at: at("10:05:00"),
                address: None,
            }),
        ),
        reply(
            "rpl_rejected_too_many_devices",
            &[Enum],
            "cmd_make_device_link",
            Reply::CommandRejected(CommandRejected {
                reason: CommandRejection::TooManyDevices,
                folder_problem: None,
                bot_id: None,
            }),
        ),
        command(
            "cmd_end_device_link",
            &[],
            Command::EndDeviceLink(EndDeviceLink { link_id: link() }),
        ),
        event(
            "evt_device_link_used",
            &[NestedUnion],
            132,
            ended(DeviceLinkEnding::Used(UsedLink {
                client_id: client("cl_phone"),
            })),
        ),
        event(
            "evt_device_link_expired",
            &[NestedUnion],
            133,
            ended(DeviceLinkEnding::Expired),
        ),
        event(
            "evt_device_link_cancelled",
            &[NestedUnion],
            134,
            ended(DeviceLinkEnding::Cancelled),
        ),
        event(
            "evt_device_link_replaced",
            &[NestedUnion],
            135,
            ended(DeviceLinkEnding::Replaced),
        ),
        event(
            "evt_unknown_device_link_ending",
            &[UnknownUnionMember],
            136,
            ended(DeviceLinkEnding::Unknown(raw(
                json!({ "how": "x-unknown-ending", "minutes": 5 }),
            ))),
        ),
        body(
            "http_pair_request",
            Envelope::PairRequest,
            &[],
            &PairRequest {
                code: code(),
                name: text("Safari on iPhone"),
                key: key(),
            },
        ),
        body(
            "http_session_request",
            Envelope::SessionRequest,
            &[],
            &SessionRequest { key: key() },
        ),
        body(
            "http_pair_answer_browser",
            Envelope::PairAnswer,
            &[Absent],
            &PairAnswer {
                client_id: client("cl_phone"),
                token: None,
            },
        ),
        body(
            "http_pair_answer_app",
            Envelope::PairAnswer,
            &[],
            &PairAnswer {
                client_id: client("cl_phone"),
                token: Some(DeviceToken("B".repeat(DEVICE_TOKEN_LENGTH))),
            },
        ),
        refused(
            "http_refused_link_unknown",
            &[Enum],
            EntryRefusal::LinkUnknown,
        ),
        refused("http_refused_link_used", &[Enum], EntryRefusal::LinkUsed),
        refused(
            "http_refused_link_expired",
            &[Enum],
            EntryRefusal::LinkExpired,
        ),
        refused(
            "http_refused_too_many_devices",
            &[Enum],
            EntryRefusal::TooManyDevices,
        ),
        refused(
            "http_refused_too_many_attempts",
            &[Enum],
            EntryRefusal::TooManyAttempts,
        ),
        refused("http_refused_invalid", &[Enum], EntryRefusal::Invalid),
        refused("http_refused_not_paired", &[Enum], EntryRefusal::NotPaired),
        refused(
            "http_refused_device_removed",
            &[Enum],
            EntryRefusal::DeviceRemoved,
        ),
        refused(
            "http_refused_device_expired",
            &[Enum],
            EntryRefusal::DeviceExpired,
        ),
        refused(
            "http_refused_unknown_reason",
            &[UnknownEnumValue],
            EntryRefusal::Unknown(text("x-unknown-refusal")),
        ),
    ]
}
