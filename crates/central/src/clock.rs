//! The service's clock, which a test can set.

use client_contract::Timestamp;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Where the service reads the time: the wall clock, which says when something happened and which
/// a person or a time server may set, and a steady one, which only counts on and says how long
/// something took.
#[derive(Clone)]
pub struct Clock {
    wall: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    steady: Arc<dyn Fn() -> Duration + Send + Sync>,
}

impl Clock {
    pub fn system() -> Self {
        let started = Instant::now();
        Self::new(SystemTime::now, move || started.elapsed())
    }

    /// A clock whose wall says what `wall` says. `steady` gives the time since any fixed moment,
    /// and never goes back.
    pub fn new(
        wall: impl Fn() -> SystemTime + Send + Sync + 'static,
        steady: impl Fn() -> Duration + Send + Sync + 'static,
    ) -> Self {
        Self {
            wall: Arc::new(wall),
            steady: Arc::new(steady),
        }
    }

    /// The time now, as the service writes it on the wire.
    pub fn timestamp(&self) -> Timestamp {
        self.now().timestamp()
    }

    pub(crate) fn now(&self) -> Now {
        let since = (self.wall)().duration_since(UNIX_EPOCH).unwrap_or_default();
        Now(millis(since).min(LAST))
    }

    /// Both clocks at once.
    pub(crate) fn moment(&self) -> Moment {
        Moment {
            wall: self.now(),
            steady: self.steady(),
        }
    }

    /// Milliseconds on the steady clock.
    pub(crate) fn steady(&self) -> i64 {
        millis((self.steady)())
    }
}

pub(crate) fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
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

/// One moment, by both clocks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    pub wall: Now,
    /// Milliseconds on the steady clock.
    pub steady: i64,
}

impl Now {
    pub fn timestamp(self) -> Timestamp {
        let ms = self.0.clamp(0, LAST);
        let written = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .ok()
            .and_then(|t| t.format(&Rfc3339).ok());
        Timestamp(written.unwrap_or_else(|| "1970-01-01T00:00:00Z".into()))
    }
}

/// The moment a timestamp names, in whole milliseconds.
pub(crate) fn parse(at: &Timestamp) -> Option<Now> {
    let at = OffsetDateTime::parse(&at.0, &Rfc3339).ok()?;
    let ms = i64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()?;
    Some(Now(ms))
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
            assert_eq!(parse(&at).expect("a time").0, ms.clamp(0, LAST));
            let json = serde_json::to_string(&at).expect("written");
            assert_eq!(serde_json::from_str::<Timestamp>(&json).expect("read"), at);
        }
    }
}
