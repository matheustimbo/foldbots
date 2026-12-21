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

/// A value of an open enum that this build does not know.
pub const UNKNOWN_VALUE_MAX: usize = 64;

/// The space's name.
pub const SPACE_NAME_MAX: usize = 60;
/// What a bot is for, in its owner's words.
pub const BOT_ROLE_MAX: usize = 120;
/// A channel's name, and a machine's.
pub const NAME_MAX: usize = 80;
/// Bots in one space.
pub const BOTS_MAX: usize = 100;
/// Channels in one space.
pub const CHANNELS_MAX: usize = 500;
/// Bots in one channel.
pub const CHANNEL_BOTS_MAX: usize = 32;
/// Requests open at once in one space. The service refuses a bot more than this.
pub const OPEN_REQUESTS_MAX: usize = 100;
/// Messages in one page of a channel's history.
pub const PAGE_MAX: usize = 50;
/// The start of a message, as the home screen shows it.
pub const PREVIEW_MAX: usize = 200;
/// What the owner wrote: a note with a refusal, an answer in their own words.
pub const NOTE_MAX: usize = 4_000;

/// A request's heading, in the bot's voice.
pub const REQUEST_TITLE_MAX: usize = 120;
/// Answers one request offers.
pub const ANSWERS_MAX: usize = 8;
/// A command line a bot asks to run.
pub const COMMAND_LINE_MAX: usize = 8_192;
/// A path.
pub const PATH_MAX: usize = 1_024;
/// Paths in one request.
pub const PATHS_MAX: usize = 100;
/// Parts of a destination: a machine, a repository, a remote.
pub const DESTINATION_PARTS_MAX: usize = 8;
/// Questions in one request, and replies in one answer.
pub const QUESTIONS_MAX: usize = 8;
/// A question's short heading.
pub const QUESTION_HEADER_MAX: usize = 80;
/// Options of one question, and options chosen in one reply.
pub const OPTIONS_MAX: usize = 32;
/// An option's label.
pub const OPTION_LABEL_MAX: usize = 200;

/// Kinds counted in one notice after time away.
pub const AWAY_COUNTS_MAX: usize = 16;
