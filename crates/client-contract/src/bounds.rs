//! Every bound in the contract, in one place. Strings count Unicode code points.
//!
//! A bound is what a decoder in any language refuses to go past. Narrowing one refuses input an
//! older writer may send, so a bound only grows once a version is published.

/// Every id.
pub const ID_MAX: usize = 128;
/// A [`Timestamp`](crate::Timestamp). RFC 3339 with nanoseconds and an offset takes 35.
pub const TIMESTAMP_MAX: usize = 40;

/// The text of a message, and one piece of a message being written.
pub const MESSAGE_TEXT_MAX: usize = 65_536;
/// Attachments on one message.
pub const ATTACHMENTS_MAX: usize = 20;
/// A media type. RFC 6838 allows 127 characters on each side of the `/`.
pub const MEDIA_TYPE_MAX: usize = 255;
/// Lowercase hex of a SHA-256.
pub const SHA256_HEX_MAX: usize = 64;
/// Different emoji reacting to one message.
pub const REACTIONS_MAX: usize = 64;
/// One emoji, or its short name. A family emoji with skin tones takes 11 code points.
pub const EMOJI_MAX: usize = 32;

/// A bot's name.
pub const BOT_NAME_MAX: usize = 40;
/// A sentence for a person to judge: a summary, a title.
pub const SUMMARY_MAX: usize = 1_000;
