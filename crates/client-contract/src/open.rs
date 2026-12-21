//! Decoding of open unions and open enums.
//!
//! serde's derive can fall back to an `Unknown` variant, but it also falls back when a known
//! member is malformed, which hides the error. So each union's `Deserialize` is written by hand:
//! read the tag, decode a known member strictly, and keep anything else as it arrived.
//! `Serialize` and `JsonSchema` stay derived, and the derived schema marks the union as open.
//!
//! Each open enum's `Deserialize` comes from `open_enum!`, through a bounded string. The derive would
//! also take the externally tagged form `{"approve": null}`, which the schema and the other
//! languages refuse.

use crate::bounds::UnknownBound;
use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer, Error};
use serde_json::{Map, Value};

/// A union member as it arrived: its tag and all of its fields, the tag included.
pub(crate) struct Member {
    pub kind: String,
    pub fields: Map<String, Value>,
}

impl Member {
    pub fn read<'de, D: Deserializer<'de>>(d: D, tag: &'static str) -> Result<Self, D::Error> {
        let fields = Map::deserialize(d)?;
        match fields.get(tag) {
            Some(Value::String(kind)) => Ok(Self {
                kind: kind.clone(),
                fields,
            }),
            Some(other) => Err(D::Error::custom(format_args!(
                "the tag `{tag}` must be a string, got {other}"
            ))),
            None => Err(D::Error::custom(format_args!("missing the tag `{tag}`"))),
        }
    }

    /// Keeps a member this build does not know, within its union's bound.
    pub fn unknown<E: Error>(mut self, bound: UnknownBound) -> Result<Map<String, Value>, E> {
        crate::frame::check_unknown(&mut self.fields, bound)
            .map_err(|e| E::custom(format_args!("{}: {e}", self.kind)))?;
        Ok(self.fields)
    }

    /// Decodes the fields of a member this build knows. The tag field is ignored.
    pub fn known<T: DeserializeOwned, E: Error>(self) -> Result<T, E> {
        let kind = self.kind;
        serde_json::from_value(Value::Object(self.fields))
            .map_err(|e| E::custom(format_args!("{kind}: {e}")))
    }
}

/// Declares an open enum: its known values, each with its wire spelling, and an `Unknown` case
/// that keeps a value this build does not know, up to
/// [`UNKNOWN_VALUE_MAX`](crate::bounds::UNKNOWN_VALUE_MAX) code points.
macro_rules! open_enum {
    (
        $(#[$meta:meta])*
        $name:ident {
            $($(#[$vmeta:meta])* $variant:ident = $wire:literal,)+
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $wire)] $variant,)+
            /// A value this build does not know, sent by a newer one. Keeps the value.
            #[serde(untagged)]
            Unknown($crate::bounded::Text<{ $crate::bounds::UNKNOWN_VALUE_MAX }>),
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let value =
                    <$crate::bounded::Text<{ $crate::bounds::UNKNOWN_VALUE_MAX }>>::deserialize(d)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}
pub(crate) use open_enum;
