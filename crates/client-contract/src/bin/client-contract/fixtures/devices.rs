//! Fixtures for the owner's devices: the list, the links that authorise one, and the bodies a
//! device sends and reads over HTTP before it connects.
//!
//! Every code, token, and key here is one letter repeated, so none looks like a real one.

use super::{Case, Envelope, Fixture, command, event, list, raw, reply, text, to_json};
use client_contract::bounds::{DEVICE_LINK_CODE_LENGTH, DEVICE_TOKEN_LENGTH};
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
    })
}

fn ended(ending: DeviceLinkEnding) -> Event {
    Event::DeviceLinkEnded(DeviceLinkEnded {
        link_id: link(),
        ending,
    })
}

fn body<T: serde::Serialize>(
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
        command(
            "cmd_remove_device",
            &[],
            Command::RemoveDevice(RemoveDevice {
                client_id: client("cl_phone"),
            }),
        ),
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
