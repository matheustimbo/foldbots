//! Files that stand in a message, and how a client gets one.
//!
//! The bytes are in no frame. A client asks for them over HTTP, with `POST /file` and a [`FileRequest`], by the
//! credential it opens the WebSocket with, and the answer is 200 with the bytes. **Its type is always
//! `application/octet-stream`**, whatever the file is: what a client may do with them, the [`Picture`] of the
//! [`MessageFile`] says. It refuses as `POST /session` does, and with 404 for a file that is not there, or is gone.

use crate::bounded::Text;
use crate::bounds::MEDIA_TYPE_MAX;
use crate::open::open_enum;
use crate::scalar::{ClientKey, FileId, Uint64};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A file that a bot shows in its message. From version 9.
///
/// Words of the message stand for it: the `length` code points of its text from `at` on, which say what it shows. A
/// client that shows the file puts it in their place, and gives it these words as its name. One that does not, or
/// does not know its `state`, shows the words. In a message being written, the words are always there before the file is
/// told, and each file has its own.
///
/// **What a bot shows is not trusted.** The service looked at the first bytes of a picture and at its size, and at
/// nothing else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MessageFile {
    pub file_id: FileId,
    pub at: u32,
    pub length: u32,
    pub state: FileState,
    /// What it is. There when the state is `ready` and it is a picture. A client shows a file that is `ready` without
    /// this as one it does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// Why it cannot be had. There when the state is `missing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<FileMissing>,
}

open_enum!(
    /// Whether the file can be had.
    FileState {
        /// The service is getting it.
        Coming = "coming",
        /// `POST /file` gives it.
        Ready = "ready",
        /// It cannot be had, for good.
        Missing = "missing",
    }
);

open_enum!(
    /// Why a file cannot be had. A client says of one it does not know only that.
    FileMissing {
        /// There is no such file on the computer, or it cannot be read.
        NotFound = "notFound",
        /// The bot named a place that it may show nothing of: one outside its folder, or by a link.
        Outside = "outside",
        /// It is of no kind that can be shown, or it is broken.
        NotShown = "notShown",
        /// It has too many bytes, or too many pixels.
        TooLarge = "tooLarge",
        /// The service keeps as many files as it can.
        NoRoom = "noRoom",
        /// It was there, and was deleted with the bot.
        Removed = "removed",
        /// The computer could not be asked for it in time.
        Unavailable = "unavailable",
    }
);

/// A picture that can be drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    /// `image/jpeg`, `image/png`, `image/gif` or `image/webp`, as its bytes say. A client draws no other.
    pub media_type: Text<MEDIA_TYPE_MAX>,
    pub size_bytes: Uint64,
    /// In pixels, as the file has them, before the turning that it may ask for itself.
    pub width: u32,
    pub height: u32,
}

/// The body of `POST /file`. The credential travels as it does at the upgrade, never in the body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileRequest {
    /// The key it offers on every connection, so that the verdict is the one an upgrade gets.
    pub key: ClientKey,
    pub file_id: FileId,
}
