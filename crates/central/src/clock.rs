//! The service's clock, which a test can set.

use client_contract::Timestamp;
use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Where the service reads the time.
#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> SystemTime + Send + Sync>);

impl Clock {
    pub fn system() -> Self {
        Self(Arc::new(SystemTime::now))
    }

    /// A clock that says what `now` says.
    pub fn new(now: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        Self(Arc::new(now))
    }

    /// The time now, as the service writes it on the wire.
    pub fn timestamp(&self) -> Timestamp {
        self.now().timestamp()
    }

    pub(crate) fn now(&self) -> Now {
        let since = (self.0)().duration_since(UNIX_EPOCH).unwrap_or_default();
        Now(i64::try_from(since.as_millis())
            .unwrap_or(i64::MAX)
            .min(LAST))
    }
}

impl fmt::Debug for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clock(..)")
    }
}

/// The last millisecond of the year 9999, the last a [`Timestamp`] can write.
const LAST: i64 = 253_402_300_799_999;

/// One reading of the clock, in milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Now(pub i64);

impl Now {
    pub fn timestamp(self) -> Timestamp {
        let ms = self.0.clamp(0, LAST);
        let written = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .ok()
            .and_then(|t| t.format(&Rfc3339).ok());
        Timestamp(written.unwrap_or_else(|| "1970-01-01T00:00:00Z".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_as_the_contract_reads_it() {
        for (ms, written) in [
            (0, "1970-01-01T00:00:00Z"),
            (1_797_838_200_250, "2026-12-21T07:30:00.25Z"),
            (LAST, "9999-12-31T23:59:59.999Z"),
            (i64::MAX, "9999-12-31T23:59:59.999Z"),
            (-5, "1970-01-01T00:00:00Z"),
        ] {
            let at = Now(ms).timestamp();
            assert_eq!(at.0, written);
            let json = serde_json::to_string(&at).expect("written");
            assert_eq!(serde_json::from_str::<Timestamp>(&json).expect("read"), at);
        }
    }
}
