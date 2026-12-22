//! The owner's devices: the list a client shows, and how a link that authorises one ends.

use crate::bounded::Text;
use crate::bounds::DEVICE_NAME_MAX;
use crate::open::{Member, UnknownMember, open_enum};
use crate::scalar::{ClientId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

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
    /// The owner dismissed the notice that this device was added, or it never had one: a device
    /// added while the list is empty has no other to show it. Every other device shows the notice
    /// while this is false.
    pub noticed: bool,
    /// The device this one descends from: its author, whose link authorised it, or the author's
    /// own author once the service forgot the first. Absent when that is the computer's own
    /// command.
    ///
    /// The service forgets a device that was not used for 90 days. That is no removal, and the
    /// devices it authorised do not leave with it. They pass to its own author: this field moves
    /// up to it, or goes absent if it had none. So no chain is cut in the middle, and removing a
    /// device further up still removes them. The service sends `devicesChanged` then, as after a
    /// removal, and neither leaves a device here whose author is not in the list.
    ///
    /// A device the list still has, let in again by a link, keeps its `addedBy`: a removal reaches
    /// it through the one that first let it in, and no list can loop.
    ///
    /// A client that reads one all the same shows it as authorised by a device it does not know,
    /// and counts it in the chain of none. It visits each device once, so that even a list that
    /// loops, which no service sends, comes to an end.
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
    Unknown(UnknownMember),
}

/// A device was authorised by the link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsedLink {
    /// The device that got in. The `devicesChanged` that lists it, with its name, came before.
    ///
    /// It can be one the list already had, if it lost its credential and the service knew it again
    /// and kept its id. A client then says that this device was authorised again, not that one was
    /// added.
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
