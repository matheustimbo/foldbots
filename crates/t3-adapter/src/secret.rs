//! Values that grant access. None of them can be printed, displayed, or serialized.

use serde::Deserialize;
use std::fmt;

macro_rules! secret {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub(crate) fn expose(&self) -> &str {
                &self.0
            }
        }

        /// T3 Code sends these in its answers. Reading one is allowed; writing one out is not.
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(Self)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(<redacted>)"))
            }
        }
    };
}

secret!(
    /// A bearer token for one T3 Code server, issued by `t3 auth session issue`.
    SessionToken
);
secret!(
    /// A single-use ticket that opens one WebSocket.
    WsTicket
);
secret!(
    /// A server-relative URL whose path is a signed capability (upload or asset download).
    SignedPath
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_value() {
        let shown = format!(
            "{:?} {:?} {:?}",
            SessionToken::new("tok-abc123"),
            WsTicket::new("tic-def456"),
            SignedPath::new("/api/assets/sig-789")
        );
        assert_eq!(
            shown,
            "SessionToken(<redacted>) WsTicket(<redacted>) SignedPath(<redacted>)"
        );
    }

    #[test]
    fn debug_of_a_struct_holding_a_secret_stays_redacted() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Holder {
            token: SessionToken,
        }
        let shown = format!(
            "{:#?}",
            Holder {
                token: SessionToken::new("tok-abc123")
            }
        );
        assert!(!shown.contains("tok-abc123"), "{shown}");
    }
}
