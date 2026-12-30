//! Every bound in the contract, in one place. Strings count Unicode code points.
//!
//! A bound is what a decoder in any language refuses to go past. Narrowing one refuses input an
//! older writer may send, so a bound only grows once a version is published.
//!
//! Input past a bound is refused, never cut. A decoder refuses the frame. The service denies a
//! request whose command line, path, or list of paths passes its bound, instead of showing the
//! owner a part of what it would run or touch. A client never shortens what the owner wrote to
//! fit: see [`MESSAGE_TEXT_MAX`].

/// Every id. A [`CommandId`](crate::CommandId) also has a least length, which the service
/// checks: see there.
pub const ID_MAX: usize = 64;
/// An [`ApprovalToken`](crate::ApprovalToken): at least 128 random bits in base64url take 22.
pub const APPROVAL_TOKEN_MIN: usize = 22;
/// An [`ApprovalToken`](crate::ApprovalToken).
pub const APPROVAL_TOKEN_MAX: usize = 128;
/// A [`DeviceLinkCode`](crate::DeviceLinkCode), exactly: 16 random bytes in base64url.
pub const DEVICE_LINK_CODE_LENGTH: usize = 22;
/// A [`DeviceToken`](crate::DeviceToken), exactly: 32 random bytes in base64url.
pub const DEVICE_TOKEN_LENGTH: usize = 43;
/// A [`Timestamp`](crate::Timestamp). RFC 3339 with nanoseconds and an offset takes 35.
pub const TIMESTAMP_MAX: usize = 40;

/// The text of a message, and one piece of a message being written. A client splits a longer
/// text the owner writes into several messages itself, each its own `postMessage`, and shows the
/// owner that it did; the service refuses a longer one. The service splits a longer text a bot
/// writes the same way.
pub const MESSAGE_TEXT_MAX: usize = 16_384;
/// Attachments on one message.
pub const ATTACHMENTS_MAX: usize = 8;
/// Files that stand in one message. The service goes on in a next message with one more.
pub const MESSAGE_FILES_MAX: usize = 8;
/// Bytes of one file. The service keeps none that is larger, and a client reads no more of an answer.
pub const FILE_BYTES_MAX: usize = 10 << 20;
/// Bytes of one picture that a client sends with `POST /upload`. A client makes a larger one smaller first. So all
/// that one message may carry, [`ATTACHMENTS_MAX`] of these, passes on to a bot at once.
pub const UPLOAD_BYTES_MAX: usize = 512 << 10;
/// Pixels on one side of a picture, and in all of it. What draws one holds 4 bytes for each.
pub const PICTURE_SIDE_MAX: u32 = 16_384;
pub const PICTURE_PIXELS_MAX: u64 = 40_000_000;
/// A media type. RFC 6838 allows 127 characters on each side of the `/`.
pub const MEDIA_TYPE_MAX: usize = 255;
/// Lowercase hex of a SHA-256.
pub const SHA256_HEX_MAX: usize = 64;
/// Different emoji reacting to one message (version 1 only).
pub const REACTIONS_MAX: usize = 64;
/// One emoji, or its short name such as `+1` (version 1 only). A kiss with two skin tones, among
/// the longest sequences Unicode recommends, takes 10 code points; 32 leaves room for the names.
pub const EMOJI_MAX: usize = 32;

/// A bot's name.
pub const BOT_NAME_MAX: usize = 40;
/// One line for a person to judge: a request's summary, an authorization's (version 1), what an
/// app would do.
pub const SUMMARY_MAX: usize = 200;
/// Why a bot asks, and what a question asks.
pub const REASON_MAX: usize = 1_000;

/// A value of an open enum that this build does not know. A new enum value is never longer.
pub const UNKNOWN_VALUE_MAX: usize = 64;

/// The space's name.
pub const SPACE_NAME_MAX: usize = 60;
/// What a bot is for, in its owner's words.
pub const BOT_ROLE_MAX: usize = 120;
/// What a bot does, short enough to stand before its name.
pub const BOT_JOB_MAX: usize = 24;
/// A channel's name, a machine's, an app's, and each part of a destination.
pub const NAME_MAX: usize = 80;
/// Bots in one space.
pub const BOTS_MAX: usize = 50;
/// Channels in one space.
pub const CHANNELS_MAX: usize = 100;
/// Bots in one channel.
pub const CHANNEL_BOTS_MAX: usize = 8;
/// Spaces the owner can have.
pub const SPACES_MAX: usize = 20;
/// Removed bots one state holds, those removed last. A state at its worst fits a frame with 31 of them
/// beside its [`REMOVED_BOT_NOTICES_MAX`] notices, which leaves a later version some room.
pub const REMOVED_BOTS_MAX: usize = 30;
/// Removed bots in one page. As an older reader keeps a reply it does not know, a page at its worst
/// weighs less than [`UNKNOWN_REPLY`], which one of [`REMOVED_BOTS_MAX`] does not.
pub const REMOVED_BOTS_PAGE_MAX: usize = 20;
/// Notices of one bot that were not dismissed. The service keeps no more, and a reader refuses a longer
/// list of them. In a list of them all, each at its worst, it fits more than three times in
/// [`UNKNOWN_REPLY`].
pub const FOLDER_NOTICES_MAX: usize = 20;
/// Notices of removed bots one state holds, beside its [`REMOVED_BOTS_MAX`] removed bots. A state at its
/// worst fits a frame with 7. This leaves room for what a later version adds to it.
pub const REMOVED_BOT_NOTICES_MAX: usize = 4;
/// Notices of removed bots in one page. One at its worst weighs less than [`UNKNOWN_REPLY`] with 36, and
/// this leaves room for what a later version adds to a notice.
pub const REMOVED_BOT_NOTICES_PAGE_MAX: usize = 20;
/// Removed bots named beside one page of a channel's history, of its ended requests, of tasks, or of
/// routines and their runs. More would fit
/// with a full page of history at its worst, 9 of them. This leaves room for a small field that a later
/// version adds to each message.
pub const PAGE_REMOVED_BOTS_MAX: usize = 4;
/// Parts of the contract a service says it does. There are 13 now, and a reader refuses a longer
/// list, so this leaves room for those of later versions.
pub const ABILITIES_MAX: usize = 32;
/// A folder's path, from the owner's home on.
pub const FOLDER_PATH_MAX: usize = 1_024;
/// The name of a folder the computer has: 255, the most Linux takes, in bytes.
pub const FOLDER_NAME_MAX: usize = 255;
/// The name of a folder to make in `FoldBots`.
pub const NEW_FOLDER_NAME_MAX: usize = 64;
/// Folders in one page of a folder's. As an older reader keeps a reply it does not know, a page at
/// its worst weighs less than [`UNKNOWN_REPLY`].
pub const FOLDERS_MAX: usize = 96;
/// Requests open at once in one space. The service refuses a bot more than this.
pub const OPEN_REQUESTS_MAX: usize = 50;
/// Messages in one page of a channel's history.
pub const PAGE_MAX: usize = 16;
/// Ended requests in one page of a channel's. As an older reader keeps a reply it does not know,
/// a page at its worst weighs less than [`UNKNOWN_REPLY`].
pub const ENDED_REQUESTS_MAX: usize = 32;
/// The start of a message, as the home screen shows it.
pub const PREVIEW_MAX: usize = 200;
/// What the owner wrote: a note with a refusal, an answer in their own words.
pub const NOTE_MAX: usize = 4_000;

/// A request's heading, written by the service.
pub const REQUEST_TITLE_MAX: usize = 120;
/// Approvals one request offers: approve once, for the session, or reply.
pub const APPROVALS_MAX: usize = 3;
/// Refusals one request offers: deny, deny with a note, cancel the task, or dismiss.
pub const REFUSALS_MAX: usize = 4;
/// A command line a bot asks to run: 32,768, the most characters Windows takes in one.
pub const COMMAND_LINE_MAX: usize = 32_768;
/// A path: 4,096, Linux's `PATH_MAX`.
pub const PATH_MAX: usize = 4_096;
/// Paths in one request. The most that fits with paths at [`PATH_MAX`], every code point at its
/// 6 bytes, and 5% of [`FRAME_BYTES_MAX`] to spare: a `requestRead` of 80 changed files at their
/// worst takes 1,984,602 bytes. The service denies a request that names more.
pub const PATHS_MAX: usize = 80;
/// Parts of a destination: a machine, a repository, a remote.
pub const DESTINATION_PARTS_MAX: usize = 8;
/// Questions in one request, and replies in one answer.
pub const QUESTIONS_MAX: usize = 8;
/// A question's short heading.
pub const QUESTION_HEADER_MAX: usize = 80;
/// Options of one question, and options chosen in one reply.
pub const OPTIONS_MAX: usize = 16;
/// An option's label.
pub const OPTION_LABEL_MAX: usize = 200;
/// More about an option.
pub const OPTION_DESCRIPTION_MAX: usize = 500;

/// Devices the owner authorised.
pub const DEVICES_MAX: usize = 32;
/// What a device calls itself.
pub const DEVICE_NAME_MAX: usize = 40;
/// The service's outside address: `https://`, a host name of 253 characters, the most DNS takes,
/// and a port.
pub const SERVICE_ADDRESS_MAX: usize = 267;

/// Sentences that say what a newer version changes. The offer counts the others.
pub const UPDATE_CHANGES_MAX: usize = 5;
/// One of those sentences.
pub const UPDATE_CHANGE_MAX: usize = 200;
/// All that a state says of updating, in bytes at its worst, counted as [`FRAME_BYTES_MAX`] is. What a
/// later version adds to an [`Update`](crate::Update) keeps it under this.
pub const UPDATE_BYTES_MAX: usize = 16_000;
/// Notices of updates in a state: with the oldest of two devices, each device finds the one it is shown.
pub const UPDATE_NOTICES_MAX: usize = 2;

/// A task's title.
pub const TASK_TITLE_MAX: usize = 120;
/// Steps of one task.
pub const TASK_STEPS_MAX: usize = 12;
/// One of those steps.
pub const TASK_STEP_MAX: usize = 120;
/// Tasks in one page. As an older reader keeps a reply it does not know, a page at its worst weighs less
/// than [`UNKNOWN_REPLY`], and this leaves room for what a later version adds to a task.
pub const TASKS_PAGE_MAX: usize = 10;

/// A routine's name.
pub const ROUTINE_NAME_MAX: usize = 40;
/// What a routine asks of its bot. Less than a message takes, so that [`ROUTINES_PAGE_MAX`] of them fit.
pub const ROUTINE_TEXT_MAX: usize = 4_000;
/// The days of a week.
pub const WEEKDAYS_MAX: usize = 7;
/// The name of a time zone. The longest there is takes 32.
pub const ZONE_NAME_MAX: usize = 64;
/// Notices of one routine that were not dismissed, one for each device that wrote it. The service refuses the
/// writing of one more device with `noticesFull`.
pub const ROUTINE_NOTICES_MAX: usize = 4;
/// Routines the owner may have, in all the spaces.
pub const ROUTINES_MAX: usize = 50;
/// Routines in one page. As an older reader keeps a reply it does not know, a page at its worst weighs
/// less than [`UNKNOWN_REPLY`]: 38,862 of the 40,000. That leaves about 280 for what a later version adds to
/// each routine. One that adds more sends fewer in a page.
pub const ROUTINES_PAGE_MAX: usize = 4;
/// Runs in one page, by the same rule.
pub const ROUTINE_RUNS_PAGE_MAX: usize = 20;
/// Runs the service keeps of one routine, those due last.
pub const ROUTINE_RUNS_MAX: usize = 100;
/// The one line a run says of how it went.
pub const RUN_RESULT_MAX: usize = 120;

/// Kinds counted in one notice after time away.
pub const AWAY_COUNTS_MAX: usize = 16;

/// The most bytes one frame takes on the wire, as UTF-8 JSON text. A reader refuses a longer
/// frame in its scan, whatever the frame holds. Every value within the other bounds fits, as
/// `client-contract sizes` shows and a test checks, counting 6 bytes for every code point: the
/// most a writer takes when it escapes only what JSON requires (`"`, `\`, and U+0000 to U+001F,
/// as `\u0001`), and writes every other character as UTF-8. A writer that escapes more can write
/// a frame no reader takes. A bound that grows must keep every kind of frame under this one.
pub const FRAME_BYTES_MAX: usize = 2_097_152;
/// The most levels of objects and arrays one frame nests, the envelope included.
pub const FRAME_DEPTH_MAX: usize = 32;
/// The largest whole number TypeScript holds exactly, 2^53 - 1. An unknown member holds only
/// whole numbers within this, either way.
pub const SAFE_INTEGER_MAX: u64 = (1 << 53) - 1;

/// What an unknown member of a union may hold: how deep it nests, the member included, and what
/// it weighs. Its weight is one for each value it holds, the member included, plus every code
/// point of its keys and strings. Each union has its own, and a newer contract never adds a
/// member that does not fit it, so an older reader keeps every member a newer writer sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownBound {
    pub depth: usize,
    pub weight: usize,
}

/// A command, an event, or a reply of a kind the reader does not know.
pub const UNKNOWN_COMMAND: UnknownBound = UnknownBound {
    depth: 16,
    weight: 40_000,
};
pub const UNKNOWN_EVENT: UnknownBound = UnknownBound {
    depth: 16,
    weight: 40_000,
};
pub const UNKNOWN_REPLY: UnknownBound = UnknownBound {
    depth: 16,
    weight: 40_000,
};
/// A kind of author, of task state, or of resolution the reader does not know.
pub const UNKNOWN_AUTHOR: UnknownBound = UnknownBound {
    depth: 4,
    weight: 128,
};
pub const UNKNOWN_TASK_STATE: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
pub const UNKNOWN_RESOLUTION: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
/// What a task came from, and how it ended, of a kind the reader does not know.
pub const UNKNOWN_TASK_ORIGIN: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
pub const UNKNOWN_TASK_OUTCOME: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
/// When a routine runs, whether it does, and how far a run came, of a kind the reader does not know.
pub const UNKNOWN_ROUTINE_SCHEDULE: UnknownBound = UnknownBound {
    depth: 4,
    weight: 512,
};
pub const UNKNOWN_ROUTINE_STATE: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
pub const UNKNOWN_RUN_PROGRESS: UnknownBound = UnknownBound {
    depth: 4,
    weight: 1_024,
};
/// A way a device's link ends the reader does not know.
pub const UNKNOWN_DEVICE_LINK_ENDING: UnknownBound = UnknownBound {
    depth: 4,
    weight: 256,
};
/// A way of choosing a folder the reader does not know. The longest one now holds a path.
pub const UNKNOWN_FOLDER_CHOICE: UnknownBound = UnknownBound {
    depth: 4,
    weight: 4_096,
};
/// A kind of request, or of reply to one, the reader does not know.
pub const UNKNOWN_REQUEST_DETAIL: UnknownBound = UnknownBound {
    depth: 8,
    weight: 4_096,
};
pub const UNKNOWN_REQUEST_REPLY: UnknownBound = UnknownBound {
    depth: 8,
    weight: 4_096,
};
