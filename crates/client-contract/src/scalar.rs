//! Ids, timestamps, and the unsigned 64-bit integer, as they travel in JSON.

use crate::bounded::fits;
use crate::bounds::{ID_MAX, TIMESTAMP_MAX};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::borrow::Cow;

macro_rules! branded_strings {
    ($($(#[$doc:meta])* $name:ident: $max:expr),* $(,)?) => {$(
        $(#[$doc])*
        ///
        /// A string on the wire. Its own type in Rust, TypeScript, and Dart, so it cannot be
        /// passed where another id is expected. Decoding refuses one longer than its bound.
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
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "type": "string", "maxLength": $max })
            }
        }
    )*};
}

branded_strings!(
    /// Chosen by the client for each command. A resend carries the same id.
    CommandId: ID_MAX,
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
