//! Ids, timestamps, and the unsigned 64-bit integer, as they travel in JSON.

use crate::bounded::fits;
use crate::bounds::{
    APPROVAL_TOKEN_MAX, APPROVAL_TOKEN_MIN, COMMAND_LINE_MAX, DEVICE_LINK_CODE_LENGTH,
    DEVICE_TOKEN_LENGTH, FOLDER_NAME_MAX, FOLDER_PATH_MAX, ID_MAX, NAME_MAX, NEW_FOLDER_NAME_MAX,
    PATH_MAX, REASON_MAX, SUMMARY_MAX, TIMESTAMP_MAX, ZONE_NAME_MAX,
};
use crate::connection::{CLIENT_KEY_MAX, CLIENT_KEY_MIN};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::borrow::Cow;
use std::fmt;

/// What the `Debug` of a branded string shows of it.
macro_rules! shown {
    ($this:ident) => {
        &$this.0
    };
    ($this:ident secret) => {
        &format_args!("[redacted]")
    };
}

// An entry is `Name: MAX`, then `; min MIN` for a least length, then `; shape "PATTERN" check` for a
// shape: the pattern goes into the schema, which TypeScript and Dart test with their own regular
// expressions, and `check` is the same test written by hand. The differential set holds both.
// `Name (secret)` is a credential, or half of one, or names a folder of the owner's: its `Debug`
// shows nothing of it. A secret in the wrong field stays unseen too, as far as this goes: no
// error of a `from_text` shows a text it found, and an unknown union member shows none in its
// `Debug`. What it does not cover: a secret written in a field of text (a device's name, say), in
// an id (`commandId`, `clientId`, `linkId`), or as an unknown value of an enum is that field's
// own value, and `Debug` shows it.
macro_rules! branded_strings {
    ($($(#[doc = $doc:literal])* $name:ident $(($secret:ident))?: $max:expr $(; min $min:expr)? $(; shape $pattern:literal $shape:path)?),* $(,)?) => {$(
        $(#[doc = $doc])*
        ///
        /// A string on the wire. Its own type in Rust, TypeScript, and Dart, so it cannot be
        /// passed where another of these types is expected. Decoding refuses one longer than its
        /// bound, and one shorter than its least length or off its shape where it has them.
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple(stringify!($name)).field(shown!(self $($secret)?)).finish()
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                fits(&s, $max).map_err(de::Error::custom)?;
                $(
                    let found = s.chars().count();
                    if found < $min {
                        return Err(de::Error::custom(format_args!(
                            "expected at least {} characters, got {found}", $min
                        )));
                    }
                )?
                $(
                    if !$shape(&s) {
                        return Err(de::Error::custom(format_args!(
                            "expected a string of the shape {}", $pattern
                        )));
                    }
                )?
                Ok(Self(s))
            }
        }

        // Written by hand so the schema keeps the name, which the generators turn into a brand.
        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }
            // The doc comment goes into the schema, so TypeScript and Dart carry it too.
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                let doc: &[&str] = &[$($doc),*];
                let doc: Vec<&str> = doc.iter().map(|l| l.strip_prefix(' ').unwrap_or(l)).collect();
                let mut schema = json_schema!({ "type": "string", "maxLength": $max });
                $(schema.insert("minLength".into(), $min.into());)?
                $(schema.insert("pattern".into(), $pattern.into());)?
                if !doc.is_empty() {
                    schema.insert("description".into(), doc.join("\n").into());
                }
                schema
            }
        }
    )*};
}

branded_strings!(
    /// Chosen by the client for each command. A resend carries the same id.
    ///
    /// The client draws it from a cryptographically secure random source, with at least 122 bits
    /// of randomness, and writes it in at least 22 characters: a version 4 UUID, or 16 random
    /// bytes in base64url. The service refuses a shorter one as `invalid`. It remembers the ids
    /// each client sent for at least 24 hours, apart for each client and never across clients,
    /// and answers a resend within that time without applying the command again. A command id
    /// says nothing about who answered a request: [`ClientId`] does.
    ///
    /// The least length is the service's check, not a decoder's: version 1 recorded commands
    /// with shorter ids, which every decoder still reads, so the schema carries no `minLength`
    /// for it. A decoder that refused them would close the connection where the service answers
    /// `invalid`.
    CommandId: ID_MAX,
    /// One client of the service: a browser or an app, signed in as the owner. The service gives
    /// each client its own, keeps it across that client's connections, and tells it in `welcome`.
    /// A resolution names the client that answered by this id.
    ///
    /// Two tabs of one browser that share its storage can share one id: the service cannot tell
    /// them apart, and a resolution that names it names both.
    ClientId: ID_MAX,
    /// A link that authorises a device, by a name that is no secret: the service draws it apart
    /// from the link's code, and it tells nothing of it.
    DeviceLinkId: ID_MAX,
    /// A [Channel](crate#glossary).
    ChannelId: ID_MAX,
    /// A [Bot](crate#glossary).
    BotId: ID_MAX,
    /// A [Space](crate#glossary).
    SpaceId: ID_MAX,
    /// One [notice of a folder](crate::FolderNotice). The service gives each its own, and never the
    /// same twice.
    FolderNoticeId: ID_MAX,
    /// The version of FoldBots that runs. It tells one from another, and nothing else: it is no commit,
    /// and no command takes it.
    RunningVersionId: ID_MAX,
    /// One [newer version](crate::UpdateOffer) as it was shown to the owner. It says which offer they
    /// answer, and chooses no version: the service refuses every one but the offer it shows now.
    UpdateOfferId: ID_MAX,
    /// One [update](crate::UpdateRun), from the yes to its end. The service gives each its own, and never the
    /// same twice.
    UpdateRunId: ID_MAX,
    /// One [notice of an update](crate::UpdateNotice). The service gives each its own, and never the
    /// same twice.
    UpdateNoticeId: ID_MAX,
    /// A person who uses the service.
    PersonId: ID_MAX,
    /// An [Authorization](crate#glossary).
    AuthorizationId: ID_MAX,
    /// A [Request](crate#glossary).
    BotRequestId: ID_MAX,
    /// A message in a channel.
    MessageId: ID_MAX,
    /// A [Task](crate#glossary).
    TaskId: ID_MAX,
    /// A [Routine](crate#glossary).
    RoutineId: ID_MAX,
    /// One [run](crate::RoutineRun) of a routine.
    RoutineRunId: ID_MAX,
    /// One [notice of a routine](crate::RoutineNotice). The service gives each its own, and never the same
    /// twice.
    RoutineNoticeId: ID_MAX,
    /// A time zone by its name in the IANA database, as in `America/Sao_Paulo`. The service refuses one it does
    /// not know with `unknownZone`. A client that does not know one shows the name.
    ZoneName: ZONE_NAME_MAX,
    /// Stored content that a message refers to instead of carrying it.
    AttachmentId: ID_MAX,
    /// One [file](crate::MessageFile) that stands in a message. It opens nothing by itself.
    FileId: ID_MAX,
    /// An instant in RFC 3339 form, in UTC, with one shape: `YYYY-MM-DDTHH:MM:SS`, an optional
    /// fraction of 1 to 9 digits after a dot, then `Z`, as in `2026-12-19T10:00:00Z` and
    /// `2026-12-19T10:00:00.250Z`. No offset, not even `+00:00`, no lower case `t` or `z`, and no
    /// leap second. The shape bounds each field, not the calendar: `2026-02-30` has it.
    Timestamp: TIMESTAMP_MAX; shape "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{1,9})?Z$" timestamp,
    /// Proof that the service sent a request whole to this client: the service makes one for each
    /// `requestRead` it sends, for that request, that client, and that read, and an answer that
    /// approves returns it. The client treats it as opaque and never makes one.
    ///
    /// It proves the service sent the full request to that client. It does not prove that a
    /// person read it: what the client shows, and whether the owner looked, the service cannot
    /// see. Written in the base64url alphabet, without padding.
    ApprovalToken (secret): APPROVAL_TOKEN_MAX; min APPROVAL_TOKEN_MIN; shape "^[A-Za-z0-9_-]*$" base64url,
);

// What lets a device in. Whoever holds one can act with it, so each has a `Debug` that shows none
// of it, and no error of a decoder quotes it.
branded_strings!(
    /// The secret of a link that authorises a device: 16 random bytes in base64url, without
    /// padding. It works once and for minutes. It stands in the link after a `#`, which a browser
    /// never sends to a server. A client shows it to the owner, as a link or a QR code, and writes
    /// it nowhere else.
    DeviceLinkCode (secret): DEVICE_LINK_CODE_LENGTH; min DEVICE_LINK_CODE_LENGTH; shape "^[A-Za-z0-9_-]*$" base64url,
    /// The credential of an authorised device that is no browser: 32 random bytes in base64url,
    /// without padding. An app keeps it in the system's keystore, and sends it as
    /// `Authorization: Bearer` at the upgrade and on `POST /session`, and nowhere else.
    DeviceToken (secret): DEVICE_TOKEN_LENGTH; min DEVICE_TOKEN_LENGTH; shape "^[A-Za-z0-9_-]*$" base64url,
    /// The key a client drew once and offers on every connection. Alone it lets nobody in, but it
    /// is one half of what a browser on the service's own computer proves itself with.
    ClientKey (secret): CLIENT_KEY_MAX; min CLIENT_KEY_MIN; shape "^[A-Za-z0-9_-]*$" base64url,
);

// The owner's folders. Each shape leaves out what a real path begins with, so one that slips into a
// frame is refused where it stands, and each `Debug` shows nothing, so none reaches a log.
branded_strings!(
    /// A folder, by the names on the way down to it from the owner's home, with `/` between them, as
    /// in `Projetos/cartazes`. The home itself is not named: no path starts with `/`, and a client
    /// drops a `~/` or a `/` at either end that the owner typed. No name in it is empty, `.`, or
    /// `..`.
    ///
    /// The shape says only that it is such a path. Whether the folder is there, and whether a bot may
    /// have it, the computer says. It holds each name to what [`FolderName`] says of one.
    FolderPath (secret): FOLDER_PATH_MAX; shape "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*([/]([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*)*$" folder_path,
    /// The name of one folder, without the path to it: no `/`, no NUL, and neither empty, `.`, nor
    /// `..`.
    ///
    /// The bound counts characters, and a file system counts bytes: the computer refuses a name too
    /// long for it with `cannotWork`. Nobody normalises a name, on either side, so two that look the
    /// same can be two folders. A character that only looks like a `/` is one of the name.
    FolderName (secret): FOLDER_NAME_MAX; shape "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*$" folder_name,
    /// The name of a folder to make in `FoldBots`, of the same shape as a [`FolderName`].
    NewFolderName (secret): NEW_FOLDER_NAME_MAX; shape "^([^/.\\u0000]|[.][^/.\\u0000]|[.][.][^/\\u0000])[^/\\u0000]*$" folder_name,
);

/// Whether `s` has the shape of a [`FolderPath`].
fn folder_path(s: &str) -> bool {
    s.split('/').all(folder_name)
}

/// Whether `s` has the shape of a [`FolderName`].
fn folder_name(s: &str) -> bool {
    !matches!(s, "" | "." | "..") && !s.contains(['/', '\0'])
}

/// Whether `s` has the shape of a [`Timestamp`].
fn timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |from: usize, to: usize| b[from..to].iter().all(u8::is_ascii_digit);
    let two = |at: usize| (b[at] - b'0') * 10 + (b[at + 1] - b'0');
    let shaped = b.len() >= 20
        && digits(0, 4)
        && b[4] == b'-'
        && digits(5, 7)
        && b[7] == b'-'
        && digits(8, 10)
        && b[10] == b'T'
        && digits(11, 13)
        && b[13] == b':'
        && digits(14, 16)
        && b[16] == b':'
        && digits(17, 19);
    shaped
        && (1..=12).contains(&two(5))
        && (1..=31).contains(&two(8))
        && two(11) <= 23
        && two(14) <= 59
        && two(17) <= 59
        && match &b[19..] {
            [b'Z'] => true,
            [b'.', fraction @ .., b'Z'] => {
                (1..=9).contains(&fraction.len()) && fraction.iter().all(u8::is_ascii_digit)
            }
            _ => false,
        }
}

/// Whether `s` is written in the base64url alphabet: `A-Z`, `a-z`, `0-9`, `-`, `_`.
fn base64url(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// What a request shows, by who vouches for it. A bot's words are only what it claims: a client
// shows them as the bot's, never as the app's own. A fact is what the service itself knows and
// will act on.
//
// What a request says, as a bot claims it or as the service knows it. `BotRequest` says how a
// client shows them.
branded_strings!(
    /// The bot's one line about what it asks, in its own words: what the bot claims, not what the
    /// app or the service says.
    ClaimedSummary: SUMMARY_MAX,
    /// Why the bot says it asks, in its own words.
    ClaimedReason: REASON_MAX,
    /// What the bot says an app would do or reach, in its own words.
    ClaimedAction: SUMMARY_MAX,
    /// A name the bot gives: an app, a part of a destination. The service does not check it.
    ClaimedName: NAME_MAX,
    /// A folder the bot says a command runs in. The service does not check it.
    ClaimedPath: PATH_MAX,
    /// A command line exactly as the service will run it, if the owner approves: a fact from the
    /// service. It holds every Unicode character but U+0000, a line feed included.
    CommandLine: COMMAND_LINE_MAX,
    /// A path the service will read or change, if the owner approves: a fact from the service. It
    /// holds every Unicode character but U+0000. The service denies a request for a path that is not
    /// Unicode text, which it could not show.
    FilePath: PATH_MAX,
);

/// An unsigned 64-bit integer. A decimal string on the wire, because JSON numbers lose
/// precision above 2^53 in JavaScript and in Dart.
///
/// Each number has one spelling: no sign, no leading zero, no space, at most `u64::MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uint64(pub u64);

impl Serialize for Uint64 {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Uint64 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        let canonical = match s.as_bytes() {
            [b'0'] => true,
            [b'1'..=b'9', rest @ ..] => rest.len() < 20 && rest.iter().all(u8::is_ascii_digit),
            _ => false,
        };
        let value = canonical.then(|| s.parse().ok()).flatten();
        value.map(Uint64).ok_or_else(|| {
            de::Error::custom(format_args!(
                "expected a u64 as a decimal string without leading zeros"
            ))
        })
    }
}

impl JsonSchema for Uint64 {
    fn schema_name() -> Cow<'static, str> {
        "Uint64".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": "^(0|[1-9][0-9]{0,19})$",
            "description": "An unsigned 64-bit integer as a decimal string."
        })
    }
}

/// The schema of a field that is always present and may be null. schemars, given `required` on
/// an `Option`, drops the null.
pub(crate) fn nullable<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    let some = generator.subschema_for::<T>();
    json_schema!({ "anyOf": [some, { "type": "null" }] })
}
