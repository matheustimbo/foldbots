//! The times of a routine: the moments that a clock on a wall of its zone shows them. All of it is pure but for the
//! rules of the zones, which come from the system, and from this program when the system does not have one.

use client_contract::{CommandRejection, RoutineSchedule, Weekday, WeeklySchedule, ZoneName};
use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, TimeZone, TimeZoneDatabase};
use jiff::{SignedDuration, Timestamp, ToSpan};

/// The days looked at for the next time. One of a week that is not free is a rare thing, and so many never are.
const DAYS: usize = 366;

/// A schedule that can be reckoned with.
#[derive(Clone)]
pub(crate) struct Week {
    /// From Monday on.
    days: [bool; 7],
    at: Time,
    zone: TimeZone,
}

fn zone(name: &ZoneName) -> Option<TimeZone> {
    let found = TimeZone::get(&name.0).or_else(|_| TimeZoneDatabase::bundled().get(&name.0));
    // `Etc/Unknown` is a name that says that there is none.
    found.ok().filter(|zone| !zone.is_unknown())
}

/// The zone of this computer, or UTC when it does not say.
pub(crate) fn here() -> ZoneName {
    let zone = TimeZone::system();
    ZoneName(zone.iana_name().unwrap_or("UTC").to_owned())
}

fn place(day: &Weekday) -> Option<usize> {
    Some(match day {
        Weekday::Monday => 0,
        Weekday::Tuesday => 1,
        Weekday::Wednesday => 2,
        Weekday::Thursday => 3,
        Weekday::Friday => 4,
        Weekday::Saturday => 5,
        Weekday::Sunday => 6,
        Weekday::Unknown(_) => return None,
    })
}

fn moment(ms: i64) -> Timestamp {
    Timestamp::from_millisecond(ms).unwrap_or(Timestamp::MAX)
}

impl Week {
    /// What a client sent, or why the service does not take it.
    pub fn read(schedule: &RoutineSchedule) -> Result<Self, CommandRejection> {
        let RoutineSchedule::Weekly(weekly) = schedule else {
            return Err(CommandRejection::UnknownCommand);
        };
        let zone = zone(&weekly.zone);
        Self::of(weekly, zone.ok_or(CommandRejection::UnknownZone))
    }

    /// One the service took before. A zone that nobody knows any more is taken for UTC: the routine then runs at
    /// another hour, and not never.
    pub fn held(schedule: &RoutineSchedule) -> Option<Self> {
        let RoutineSchedule::Weekly(weekly) = schedule else {
            return None;
        };
        Self::of(weekly, Ok(zone(&weekly.zone).unwrap_or(TimeZone::UTC))).ok()
    }

    fn of(
        weekly: &WeeklySchedule,
        zone: Result<TimeZone, CommandRejection>,
    ) -> Result<Self, CommandRejection> {
        let mut days = [false; 7];
        for day in weekly.days.iter() {
            let day = place(day).ok_or(CommandRejection::UnknownCommand)?;
            if std::mem::replace(&mut days[day], true) {
                return Err(CommandRejection::Invalid);
            }
        }
        let clock = |n: u8| i8::try_from(n).map_err(|_| CommandRejection::Invalid);
        let at = Time::new(clock(weekly.hour)?, clock(weekly.minute)?, 0, 0);
        let at = at.map_err(|_| CommandRejection::Invalid)?;
        if days == [false; 7] {
            return Err(CommandRejection::NoDays);
        }
        let zone = zone?;
        Ok(Self { days, at, zone })
    }

    /// Whether both have the same times.
    pub fn is_as(&self, other: &Self) -> bool {
        (self.days, self.at, &self.zone) == (other.days, other.at, &other.zone)
    }

    /// The day it is there at this moment.
    pub fn day(&self, ms: i64) -> Date {
        self.zone.to_datetime(moment(ms)).date()
    }

    /// The first time after this moment that is `free`, by the day it is on and its moment.
    pub fn after(&self, ms: i64, free: impl Fn(Date, i64) -> bool) -> Option<i64> {
        let first = self.day(ms);
        first.series(1.day()).take(DAYS).find_map(|date| {
            let weekday = date.weekday().to_monday_zero_offset();
            if !self.days[usize::try_from(weekday).ok()?] {
                return None;
            }
            self.on(date)
                .filter(|at| *at > ms && free(self.day(*at), *at))
        })
    }

    /// Its time on this day, which is on the next one where the clock goes over midnight. `None` when the zone never had
    /// the day.
    fn on(&self, date: Date) -> Option<i64> {
        let wall = self.zone.to_ambiguous_timestamp(date.to_datetime(self.at));
        let gap = matches!(wall.offset(), AmbiguousOffset::Gap { .. });
        // Of a time that happens twice this is the first, and one the clock goes over is as far after the gap as it
        // was into it.
        let mut at = wall.compatible().ok()?;
        if gap {
            // The gap can end at that very moment, and what is asked for is before the one given.
            let after = at.checked_add(SignedDuration::from_secs(1)).ok()?;
            at = self.zone.preceding(after).next()?.timestamp();
        }
        let ms = at.as_millisecond();
        (self.day(ms) == date || self.day(ms - 1) == date).then_some(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use client_contract::List;

    fn week(days: &[Weekday], hour: u8, minute: u8, zone: &str) -> RoutineSchedule {
        RoutineSchedule::Weekly(WeeklySchedule {
            days: List::new(days.to_vec()).expect("seven at most"),
            hour,
            minute,
            zone: ZoneName(zone.into()),
        })
    }

    const ALL: [Weekday; 7] = [
        Weekday::Sunday,
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
    ];

    fn ms(at: &str) -> i64 {
        at.parse::<Timestamp>().expect("a time").as_millisecond()
    }

    /// The next `count` times after a moment.
    fn times(schedule: &RoutineSchedule, after: &str, count: usize) -> Vec<String> {
        let week = Week::read(schedule).expect("a schedule");
        let mut at = ms(after);
        let next = || {
            at = week.after(at, |_, _| true).expect("a time");
            moment(at).to_string()
        };
        std::iter::repeat_with(next).take(count).collect()
    }

    #[test]
    fn a_time_is_that_of_the_wall_in_its_zone_through_both_changes_of_the_clock() {
        let new_york = |hour, minute| week(&ALL, hour, minute, "America/New_York");
        for (schedule, after, expected) in [
            // The clock goes from 2:00 to 3:00 on 8 March: the first moment after, and not an hour later.
            (
                new_york(2, 30),
                "2026-03-07T00:00:00Z",
                [
                    "2026-03-07T07:30:00Z",
                    "2026-03-08T07:00:00Z",
                    "2026-03-09T06:30:00Z",
                ],
            ),
            (
                new_york(2, 0),
                "2026-03-07T00:00:00Z",
                [
                    "2026-03-07T07:00:00Z",
                    "2026-03-08T07:00:00Z",
                    "2026-03-09T06:00:00Z",
                ],
            ),
            (
                new_york(8, 0),
                "2026-03-07T00:00:00Z",
                [
                    "2026-03-07T13:00:00Z",
                    "2026-03-08T12:00:00Z",
                    "2026-03-09T12:00:00Z",
                ],
            ),
            // It is 1:30 twice on 1 November: the first, and only that.
            (
                new_york(1, 30),
                "2026-10-31T00:00:00Z",
                [
                    "2026-10-31T05:30:00Z",
                    "2026-11-01T05:30:00Z",
                    "2026-11-02T06:30:00Z",
                ],
            ),
            // A day that began at 1:00.
            (
                week(&ALL, 0, 0, "America/Sao_Paulo"),
                "2018-11-03T00:00:00Z",
                [
                    "2018-11-03T03:00:00Z",
                    "2018-11-04T03:00:00Z",
                    "2018-11-05T02:00:00Z",
                ],
            ),
            // On Saturday 27 March the clock goes from 23:00 to 0:00: the first moment after is on Sunday.
            (
                week(&ALL, 23, 30, "America/Nuuk"),
                "2027-03-27T00:00:00Z",
                [
                    "2027-03-27T01:30:00Z",
                    "2027-03-28T01:00:00Z",
                    "2027-03-29T00:30:00Z",
                ],
            ),
            // Samoa had no 30 December.
            (
                week(&ALL, 8, 0, "Pacific/Apia"),
                "2011-12-29T00:00:00Z",
                [
                    "2011-12-29T18:00:00Z",
                    "2011-12-30T18:00:00Z",
                    "2011-12-31T18:00:00Z",
                ],
            ),
        ] {
            assert_eq!(times(&schedule, after, 3), expected, "{schedule:?}");
        }
    }

    #[test]
    fn only_the_days_of_the_week_that_were_chosen_and_that_are_free_count() {
        let schedule = week(&[Weekday::Friday, Weekday::Monday], 8, 0, "UTC");
        // 27 December 2026 is a Sunday.
        assert_eq!(
            times(&schedule, "2026-12-27T00:00:00Z", 3),
            [
                "2026-12-28T08:00:00Z",
                "2027-01-01T08:00:00Z",
                "2027-01-04T08:00:00Z"
            ]
        );
        let week = Week::read(&schedule).expect("a schedule");
        let monday = ms("2026-12-28T08:00:00Z");
        let used = week.day(monday);
        let after = |at, free: &dyn Fn(Date, i64) -> bool| week.after(at, free);
        assert_eq!(after(monday - 1, &|_, _| true), Some(monday));
        let friday = Some(ms("2027-01-01T08:00:00Z"));
        assert_eq!(after(monday, &|_, _| true), friday, "never the same again");
        assert_eq!(after(monday - 1, &|day, _| day != used), friday);
        assert_eq!(after(monday - 1, &|_, _| false), None);
        assert_eq!(after(i64::MAX, &|_, _| true), None);
    }

    #[test]
    fn a_schedule_that_no_clock_shows_is_refused() {
        let twice = [Weekday::Monday, Weekday::Monday];
        let later = [Weekday::Unknown(
            client_contract::Text::new("someday").expect("short"),
        )];
        for (schedule, why) in [
            (week(&[], 8, 0, "UTC"), CommandRejection::NoDays),
            (week(&twice, 8, 0, "UTC"), CommandRejection::Invalid),
            (week(&ALL, 24, 0, "UTC"), CommandRejection::Invalid),
            (week(&ALL, 200, 0, "UTC"), CommandRejection::Invalid),
            (week(&ALL, 8, 60, "UTC"), CommandRejection::Invalid),
            (
                week(&ALL, 8, 0, "America/Lume"),
                CommandRejection::UnknownZone,
            ),
            (
                week(&ALL, 8, 0, "Etc/Unknown"),
                CommandRejection::UnknownZone,
            ),
            (
                week(&ALL, 8, 0, "../localtime"),
                CommandRejection::UnknownZone,
            ),
            (week(&later, 8, 0, "UTC"), CommandRejection::UnknownCommand),
        ] {
            assert_eq!(Week::read(&schedule).err(), Some(why), "{schedule:?}");
        }
        let gone = week(&ALL, 8, 0, "America/Lume");
        let held = Week::held(&gone).expect("it still runs");
        let utc = Week::read(&week(&ALL, 8, 0, "UTC")).expect("a schedule");
        assert!(held.is_as(&utc));
    }

    #[test]
    fn this_computer_has_a_zone_that_a_routine_can_take() {
        assert!(Week::read(&week(&ALL, 8, 0, &here().0)).is_ok());
    }
}
