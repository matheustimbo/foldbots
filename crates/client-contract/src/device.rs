//! The owner's devices: the list a client shows, and how a link that authorises one ends.

use crate::bounded::Text;
use crate::bounds::DEVICE_NAME_MAX;
use crate::open::{Member, open_enum};
use crate::scalar::{ClientId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// A [Device](crate#glossary) the owner authorised, as the list of them shows it.
///
/// Every authorised device may authorise another and remove each one. Removing one removes with it
/// every device it authorised, and those they authorised, and so on: its chain. A client finds
/// the chain in the list alone, by following `addedBy`, and tells the owner who leaves too before
/// it sends [`RemoveDevice`](crate::RemoveDevice).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// The id `welcome` told the device, and by which `botRequestResolved` names who answered.
    pub client_id: ClientId,
    /// What the device calls itself, as in "Safari on iPhone". The service does not check that it
    /// is true: a client shows it as a claim, cleaned like a bot's name.
    pub name: Text<DEVICE_NAME_MAX>,
    pub added_at: Timestamp,
    /// When the service last heard from it. Written at most once an hour.
    pub last_seen_at: Timestamp,
    pub way: DeviceWay,
    /// The owner dismissed the notice that this device was added, or it never had one: the first
    /// device of all has no other to show it. Every other device shows the notice while this is
    /// false.
    pub noticed: bool,
    /// The device whose link authorised this one. Absent when the computer's own command made the
    /// link.
    ///
    /// The service never lists a device whose author is gone, since it left with it. A client that
    /// reads one all the same shows it as authorised by a device it does not know, and counts it
    /// in the chain of none. It visits each device once, so that a list that loops ends too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<ClientId>,
}

open_enum!(
    /// How a device reached the service when it was authorised, as the service itself saw it.
    DeviceWay {
        /// By a name of the computer the service runs on, from that computer.
        ThisComputer = "thisComputer",
        /// By the service's outside address.
        Network = "network",
    }
);

/// How a link that authorises a device ended. A client that shows a link whose ending it does not
/// know closes it, and says only that it is no longer good.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "how", rename_all = "camelCase")]
pub enum DeviceLinkEnding {
    Used(UsedLink),
    /// Its time was over.
    Expired,
    /// The device that made it ended it, or was removed.
    Cancelled,
    /// A newer link took its place, made by a device or by the computer's command: one link is
    /// open at a time.
    Replaced,
    /// An ending this build does not know. Keeps every field that arrived.
    #[serde(untagged)]
    Unknown(Map<String, Value>),
}

/// A device was authorised by the link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsedLink {
    /// The new device. The `devicesChanged` that lists it, with its name, came before.
    pub client_id: ClientId,
}

impl<'de> Deserialize<'de> for DeviceLinkEnding {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "how")?;
        Ok(match member.kind.as_str() {
            "used" => Self::Used(member.known()?),
            "expired" => Self::Expired,
            "cancelled" => Self::Cancelled,
            "replaced" => Self::Replaced,
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_DEVICE_LINK_ENDING)?),
        })
    }
}
