//! Ids, timestamps, and the unsigned 64-bit integer, as they travel in JSON.

use crate::bounded::fits;
use crate::bounds::{
    COMMAND_LINE_MAX, ID_MAX, NAME_MAX, PATH_MAX, REASON_MAX, SUMMARY_MAX, TIMESTAMP_MAX,
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::borrow::Cow;

macro_rules! branded_strings {
    ($($(#[doc = $doc:literal])* $name:ident: $max:expr),* $(,)?) => {$(
        $(#[doc = $doc])*
        ///
        /// A string on the wire. Its own type in Rust, TypeScript, and Dart, so it cannot be
        /// passed where another of these types is expected. Decoding refuses one longer than its
        /// bound.
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                fits(&s, $max).map_err(de::Error::custom)?;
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
    CommandId: ID_MAX,
    /// One client of the service: a browser or an app, signed in as the owner. The service gives
    /// each client its own, keeps it across that client's connections, and tells it in `welcome`.
    /// A resolution names the client that answered by this id.
    ClientId: ID_MAX,
    /// A [Channel](crate#glossary).
    ChannelId: ID_MAX,
    /// A [Bot](crate#glossary).
    BotId: ID_MAX,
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
    /// Stored content that a message refers to instead of carrying it.
    AttachmentId: ID_MAX,
    /// An instant in RFC 3339 form, in UTC, as the service writes it.
    Timestamp: TIMESTAMP_MAX,
);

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
                "expected a u64 as a decimal string without leading zeros, got {s:?}"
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
