//! The connection itself: who a client says it is, how each side learns that the other is gone,
//! and why the service closes.
//!
//! # Who a client is
//!
//! A client makes a key once, keeps it, and offers it on every connection as a WebSocket
//! subprotocol, beside the contract's own: [`SUBPROTOCOL`] and [`CLIENT_KEY_PREFIX`] followed by
//! the key, [`CLIENT_KEY_MIN`] to [`CLIENT_KEY_MAX`] characters of base64url drawn from a secure
//! random source. The service answers with [`SUBPROTOCOL`] alone, and `welcome` tells the client
//! the [`ClientId`](crate::ClientId) that key has.
//!
//! **Alone, this is an identity and not authentication.** The key tells one client from another, so
//! that a resent command is recognized and a resolution names who answered. It does not prove that
//! whoever holds it may read the space: until the service asks for a credential, it takes any key
//! it never saw. It travels in the upgrade request because a browser can set no other header there.
//!
//! On the loopback it is also half of a credential. A browser sends a cookie to every port of the
//! computer, so another program there can receive it. The key is kept apart for each port, so for
//! a browser that was authorised on the loopback the service asks for the cookie and for the key
//! it was authorised with. A client therefore keeps its key to itself, and writes it in no log and
//! no address.
//!
//! # Where a credential goes
//!
//! In the headers of an HTTP request: a cookie from a browser, `Authorization: Bearer` from an
//! app. Two requests carry it: the upgrade, before there is a connection, and `POST /session`,
//! which asks whether it is still good (see [`SessionRequest`](crate::SessionRequest)). A device
//! gets it once, from `POST /pair` (see [`PairRequest`](crate::PairRequest)). It never goes in
//! `hello`, nor in a subprotocol:
//!
//! - A script cannot read the browser's cookie, which is `HttpOnly` so that no script can send it
//!   away. So a page could not write it in `hello`. The browser sends it with the upgrade by
//!   itself.
//! - `hello` comes after the service gave the connection a place. Strangers who never say it
//!   could hold every place there is.
//! - Servers and proxies write subprotocols to their logs. `Cookie` and `Authorization` are the
//!   headers made for credentials. The key does travel in a subprotocol, but where it is half of a
//!   credential no proxy stands between the browser and the service.
//!
//! And it goes in no second place: two would be two sources of one truth. No frame of the
//! contract carries it. The one [`DeviceToken`](crate::DeviceToken) a body carries is in the
//! answer to an app's `POST /pair`.
//!
//! # Whether the other side is there
//!
//! A network can go silent without either side being told. Each side finds out on its own:
//!
//! - **The client** sends [`Ping`](crate::Command::Ping) when no frame arrived for
//!   [`PING_AFTER_MS`], and gives the connection up when none arrives for
//!   [`GIVE_UP_AFTER_MS`] after it. Any frame counts, not only the reply. One ping waits at a
//!   time. So a silent network is noticed within the two together, 25 seconds, whether or not a
//!   command was waiting. The rule is the contract's own because a page can neither send a
//!   WebSocket ping nor see one. A client sends no ping to a service that negotiated version 2,
//!   which would remember each one as a command: there, only a command without an answer tells.
//!
//!   A page hears of a frame when all of it arrived, not of its parts. So a long frame on a slow
//!   network looks like silence, and it would again on every new connection. After a connection
//!   given up for silence, the client therefore waits twice as long after a ping on the next one,
//!   up to [`GIVE_UP_AFTER_MAX_MS`]. It goes back to [`GIVE_UP_AFTER_MS`] once a ping is answered
//!   within that. Unless one was on that connection, it also counts as one that failed, however
//!   long it had lasted, when the client decides how long to wait before it connects again.
//! - **The service** sends a WebSocket ping when no byte moved for [`SERVICE_PING_AFTER_MS`],
//!   to the client or from it, and closes with [`CloseReason::Silent`] when none moves for
//!   [`SERVICE_GIVE_UP_AFTER_MS`] after it. Unlike a page, it sees the parts of a frame, so it does
//!   not give up a client that is taking a long one. Every WebSocket client answers it without the
//!   program's help, a page in the background too, whose timers a browser slows to one a minute.
//!   So the service never gives up a client for being an older version or for being hidden.
//!
//! A ping is a command like any other: it takes its place in the service's limits, so a client
//! that floods them is slowed down like one that floods anything else. The service applies
//! nothing and remembers nothing for it.

use crate::open::open_enum;

/// The subprotocol every client offers, and the one the service answers with.
pub const SUBPROTOCOL: &str = "foldbots";
/// What the offered subprotocol that carries the client's key starts with.
pub const CLIENT_KEY_PREFIX: &str = "foldbots.key.";
/// The least characters of a client's key: 128 random bits in base64url take 22.
pub const CLIENT_KEY_MIN: usize = 22;
/// The most characters of a client's key.
pub const CLIENT_KEY_MAX: usize = 128;

/// How long a client hears nothing before it sends a ping, in milliseconds.
pub const PING_AFTER_MS: u32 = 10_000;
/// How long a client then still waits for any frame before it gives the connection up, in
/// milliseconds.
pub const GIVE_UP_AFTER_MS: u32 = 15_000;
/// The longest a client waits for a frame after a ping, on connections that follow one it gave up
/// for silence, in milliseconds. With [`PING_AFTER_MS`], the largest frame arrives in it at 9 kB a
/// second, and the service waits as long: it sees the bytes move. A longer one would leave a
/// client on a dead network for minutes, though only one that gave up four connections in a row.
pub const GIVE_UP_AFTER_MAX_MS: u32 = 240_000;
/// How long the service hears nothing before it sends a WebSocket ping, in milliseconds.
pub const SERVICE_PING_AFTER_MS: u32 = 30_000;
/// How long the service then still waits before it closes the connection, in milliseconds.
pub const SERVICE_GIVE_UP_AFTER_MS: u32 = 30_000;

open_enum!(
    /// Why the service closed a connection: the reason of the WebSocket close frame. A client
    /// reads a reason it does not know, and the empty one of a connection that just broke, as a
    /// lost connection, and connects again.
    ///
    /// Only a connection that was opened can carry one. A browser tells a page nothing about an
    /// upgrade that failed, so that no page can probe the network: a service that is down, a name
    /// the service does not answer to (`Host`), a page's origin it does not serve, every other
    /// upgrade it refuses with an HTTP status, and a network that is gone are all code 1006 with
    /// no reason. From version 4 on, `POST /session` tells a device that is not authorised from
    /// the rest: a client asks it after a connection that failed before it opened (see
    /// [`SessionRequest`](crate::SessionRequest)).
    CloseReason {
        /// The client sent a frame the service cannot decode. The client must not send the same
        /// bytes again.
        UndecodableFrame = "undecodableFrame",
        /// The client's contract version is older than the oldest served.
        UnsupportedVersion = "unsupportedVersion",
        /// The client did not say `hello` in time.
        HelloTimeout = "helloTimeout",
        /// The client reads slower than the service writes, past the service's bound.
        SlowReader = "slowReader",
        /// The service is stopping.
        GoingAway = "goingAway",
        /// This client, or all of them together, hold as many connections as the service takes.
        /// There is room again once one closes: a tab, say.
        TooManyConnections = "tooManyConnections",
        /// Nothing arrived from the client for too long, not even the answer to a ping.
        Silent = "silent",
        /// This device was removed, alone or in the chain of another. The client drops everything
        /// it holds of the space, and does not connect again until a link authorises it anew.
        DeviceRemoved = "deviceRemoved",
    }
);

impl CloseReason {
    /// Every reason this version knows.
    pub const ALL: [Self; 8] = [
        Self::UndecodableFrame,
        Self::UnsupportedVersion,
        Self::HelloTimeout,
        Self::SlowReader,
        Self::GoingAway,
        Self::TooManyConnections,
        Self::Silent,
        Self::DeviceRemoved,
    ];

    /// The close frame's status code. The reason decides: two reasons can share a code.
    pub fn code(&self) -> u16 {
        match self {
            Self::UndecodableFrame => 1007,
            Self::UnsupportedVersion | Self::HelloTimeout | Self::Silent | Self::DeviceRemoved => {
                1008
            }
            Self::SlowReader | Self::TooManyConnections => 1013,
            Self::GoingAway => 1001,
            Self::Unknown(_) => 1000,
        }
    }

    /// The close frame's reason text.
    pub fn as_str(&self) -> &str {
        match self {
            Self::UndecodableFrame => "undecodableFrame",
            Self::UnsupportedVersion => "unsupportedVersion",
            Self::HelloTimeout => "helloTimeout",
            Self::SlowReader => "slowReader",
            Self::GoingAway => "goingAway",
            Self::TooManyConnections => "tooManyConnections",
            Self::Silent => "silent",
            Self::DeviceRemoved => "deviceRemoved",
            Self::Unknown(reason) => reason.as_str(),
        }
    }
}
