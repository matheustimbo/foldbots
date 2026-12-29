//! How a device gets in: the bodies of `POST /pair` and `POST /session`, which a client sends
//! over HTTP before it opens the WebSocket. They are no frames and have no envelope. A reader
//! reads one from its text by the same scan as a frame.
//!
//! `POST /pair` takes a [`PairRequest`] and answers 200 with a [`PairAnswer`]. `POST /session`
//! takes a [`SessionRequest`], renews the credential, and answers 204 with no body.
//!
//! Either one refuses with an [`EntryRefused`], and the HTTP status its reason has. Three refusals
//! may come without one, and a client reads those from the status alone: 403 for a `Host` or an
//! `Origin` the service does not answer to, before the body is read; 413 for a body that is too
//! long, as soon as the service knows that it is; and 503 when too many requests wait at once or
//! the service could not hear this one through, which may come after the whole body was read.

use crate::bounded::Text;
use crate::bounds::DEVICE_NAME_MAX;
use crate::file::FileRequest;
use crate::frame::{FrameError, body_from_text};
use crate::open::open_enum;
use crate::scalar::{ClientId, ClientKey, DeviceLinkCode, DeviceToken};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The body of `POST /pair`: a device asks to be authorised by a link.
///
/// A device that got no answer sends the same body again. While the link has time left, the
/// service knows the `code` and the `key` as a pair, and answers for the same device with a new
/// credential in place of the first. It does so only while that device is still authorised. If it
/// was removed since, the answer is `linkUsed` and no credential is made, or a removed device would
/// let itself in again. Another key hears `linkUsed` too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PairRequest {
    /// From the link: what follows its `#`.
    pub code: DeviceLinkCode,
    /// What the device calls itself, for the owner to know it by. A [blank](crate::is_blank) one
    /// is `invalid`: the service's check, not a decoder's.
    pub name: Text<DEVICE_NAME_MAX>,
    /// The key it offers on every connection.
    pub key: ClientKey,
}

/// The body of `POST /session`: a device asks whether its credential is good, and renews it. The
/// credential itself travels as it does at the upgrade, never in the body.
///
/// A client sends it when it loads, and after a connection that failed before it opened. A page
/// learns nothing from such a failure, and this answer says what it was: 204 when the device is
/// authorised, and the fault lies elsewhere; 401 with an [`EntryRefused`] when it is not. Only a
/// 401 says that the device is not authorised. Any other answer, and none, says nothing of the
/// device. So a client does not ask for a new link on a 403, a 413 or a 503, nor on what a service
/// older than version 4 answers, which has no `/session`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionRequest {
    /// The key it offers on every connection, so that the verdict is the one an upgrade gets.
    pub key: ClientKey,
}

/// The device is authorised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PairAnswer {
    /// The id `welcome` will tell this device.
    pub client_id: ClientId,
    /// Only for a request without an `Origin`, which no browser makes: an app. A browser gets its
    /// credential in a cookie no script can read, and never here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<DeviceToken>,
}

/// The service did not let the device in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EntryRefused {
    pub reason: EntryRefusal,
}

open_enum!(
    /// Why a device was not let in. A client that does not know a reason says that this device is
    /// not authorised, and how to authorise it. From `/session` it does so only with a 401.
    EntryRefusal {
        /// `/pair`, 404: no link has this code, or the service no longer remembers it.
        LinkUnknown = "linkUnknown",
        /// `/pair`, 410: the link authorised a device already: another one, or this one, which
        /// was removed since.
        LinkUsed = "linkUsed",
        /// `/pair`, 410: the link is over and no device used it: its time ended, its maker ended
        /// it, or a newer one took its place. An authorised device can make another, and so can
        /// the computer's own command.
        LinkExpired = "linkExpired",
        /// `/pair`, 409: the space has as many devices as it takes. The link stays open.
        TooManyDevices = "tooManyDevices",
        /// `/pair`, 429: too many wrong codes in the last minute. A right code is never refused
        /// for it.
        TooManyAttempts = "tooManyAttempts",
        /// 400: the body does not decode, or its name is blank.
        Invalid = "invalid",
        /// `/session`, 401: no credential, or one the service does not know.
        NotPaired = "notPaired",
        /// `/session`, 401: the device was removed.
        DeviceRemoved = "deviceRemoved",
        /// `/session`, 401: the device was not used for 90 days, and the service forgot it.
        DeviceExpired = "deviceExpired",
    }
);

macro_rules! bodies {
    ($($name:ident),* $(,)?) => {$(
        impl $name {
            /// Reads the body from its text: the scan in `frame.rs`, then the types. The error
            /// never holds a value of the body, which may be a credential in the wrong place.
            pub fn from_text(text: &str) -> Result<Self, FrameError> {
                body_from_text(stringify!($name), text)
            }
        }
    )*};
}

bodies!(
    PairRequest,
    SessionRequest,
    PairAnswer,
    EntryRefused,
    FileRequest
);
