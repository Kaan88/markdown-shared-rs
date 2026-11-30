//! A day of the Gregorian calendar and a time of day, for the date picker. The days from 1970
//! to a date come from [`mdshared_app::fmt::Civil::from_unix`]; only the other way, a date to
//! its day count, is written here (it is not in `fmt`), and the tests check each against the
//! other. Years run from 1 to 9999: arithmetic that would leave that range stops at its ends.

use mdshared_app::fmt::Civil;

/// The first day this module handles, 0001-01-01, as days since 1970-01-01.
const FIRST_DAY: i64 = -719_162;
/// The last, 9999-12-31.
const LAST_DAY: i64 = 2_932_896;

/// A day of the proleptic Gregorian calendar between the years 1 and 9999, always a real day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

/// Whether `year` has a 29 February.
pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The number of days in `month` (1 to 12) of `year`; 0 for a month out of range.
pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    /// The day `day` of `month` of `year`, or `None` when there is no such day (30 February,
    /// month 13, day 0) or the year is outside 1 to 9999.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        ((1..=9999).contains(&year) && day >= 1 && day <= days_in_month(year, month))
            .then_some(Date { year, month, day })
    }

    /// The day `days` days after 1970-01-01 (before it when negative), held to the years 1 to
    /// 9999.
    pub fn from_days(days: i64) -> Date {
        let c = Civil::from_unix(days.clamp(FIRST_DAY, LAST_DAY) * 86_400, 0);
        Date {
            year: c.year as i32,
            month: c.month,
            day: c.day,
        }
    }

    /// The day of a moment, `unix_secs` seconds after 1970-01-01 00:00 UTC on a clock
    /// `offset_minutes` ahead of UTC: what an application passes as today. The offset is the
    /// caller's to find.
    pub fn from_unix(unix_secs: i64, offset_minutes: i32) -> Date {
        let c = Civil::from_unix(unix_secs, offset_minutes);
        match c.year {
            ..1 => Date::from_days(FIRST_DAY),
            10_000.. => Date::from_days(LAST_DAY),
            year => Date {
                year: year as i32,
                month: c.month,
                day: c.day,
            },
        }
    }

    /// The days from 1970-01-01 to this date, after Howard Hinnant's `days_from_civil`.
    pub fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let year_of_era = y.rem_euclid(400);
        let m = i64::from(self.month);
        let day_of_year =
            (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// The year, 1 to 9999.
    pub fn year(self) -> i32 {
        self.year
    }

    /// The month, 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, 1 to 31.
    pub fn day(self) -> u8 {
        self.day
    }

    /// The day of the week: 0 is Monday, 6 is Sunday, as in [`Civil`].
    pub fn weekday(self) -> u8 {
        (self.days() + 3).rem_euclid(7) as u8
    }

    /// The date `n` days later (earlier when negative), held to the years 1 to 9999.
    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days().saturating_add(n))
    }

    /// The same day `n` months later (earlier when negative), or the month's last day when it
    /// is shorter (31 January plus one month is 28 or 29 February); held to the years 1 to 9999.
    pub fn add_months(self, n: i32) -> Date {
        let index = i64::from(self.year) * 12 + i64::from(self.month) - 1 + i64::from(n);
        let index = index.clamp(12, 9999 * 12 + 11);
        let (year, month) = ((index / 12) as i32, (index % 12) as u8 + 1);
        let day = self.day.min(days_in_month(year, month));
        Date { year, month, day }
    }

    /// The first day of this date's month.
    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }
}

/// A time of day on a 24-hour clock, to the minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    hour: u8,
    minute: u8,
}

impl Time {
    /// `hour`:`minute`, or `None` past 23:59.
    pub fn new(hour: u8, minute: u8) -> Option<Time> {
        (hour < 24 && minute < 60).then_some(Time { hour, minute })
    }

    /// The hour, 0 to 23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_from_days_agree_with_fmt_over_the_whole_range_of_years() {
        // A second way: every 37th day from the first to the last, through fmt's Civil.
        let mut day = FIRST_DAY;
        while day <= LAST_DAY {
            let d = Date::from_days(day);
            let c = Civil::from_unix(day * 86_400, 0);
            assert_eq!(
                (i64::from(d.year()), d.month(), d.day()),
                (c.year, c.month, c.day)
            );
            assert_eq!(d.days(), day);
            assert_eq!(d.weekday(), c.weekday);
            day += 37;
        }
        assert_eq!(Date::new(1970, 1, 1).unwrap().days(), 0);
        assert_eq!(Date::new(1, 1, 1).unwrap().days(), FIRST_DAY);
        assert_eq!(Date::new(9999, 12, 31).unwrap().days(), LAST_DAY);
    }

    #[test]
    fn only_real_days_are_dates() {
        assert!(Date::new(2024, 2, 29).is_some());
        assert!(Date::new(2023, 2, 29).is_none());
        assert!(Date::new(1900, 2, 29).is_none());
        assert!(Date::new(2000, 2, 29).is_some());
        for (y, m, d) in [
            (2026, 13, 1),
            (2026, 0, 1),
            (2026, 4, 31),
            (2026, 1, 0),
            (0, 1, 1),
            (10_000, 1, 1),
        ] {
            assert!(Date::new(y, m, d).is_none(), "{y}-{m}-{d}");
        }
        assert_eq!(days_in_month(2026, 0), 0);
    }

    #[test]
    fn adding_months_keeps_the_day_or_takes_the_last_one() {
        let jan31 = Date::new(2024, 1, 31).unwrap();
        assert_eq!(jan31.add_months(1), Date::new(2024, 2, 29).unwrap());
        assert_eq!(jan31.add_months(-2), Date::new(2023, 11, 30).unwrap());
        assert_eq!(jan31.add_months(12), Date::new(2025, 1, 31).unwrap());
        assert_eq!(jan31.add_months(i32::MAX), Date::new(9999, 12, 31).unwrap());
        assert_eq!(jan31.add_months(i32::MIN), Date::new(1, 1, 31).unwrap());
    }

    #[test]
    fn adding_days_stops_at_the_ends_of_the_range() {
        let d = Date::new(2026, 11, 30).unwrap();
        assert_eq!(d.add_days(1), Date::new(2026, 12, 1).unwrap());
        assert_eq!(d.add_days(-30), Date::new(2026, 10, 31).unwrap());
        assert_eq!(d.add_days(i64::MAX), Date::from_days(LAST_DAY));
        assert_eq!(d.add_days(i64::MIN), Date::from_days(FIRST_DAY));
        assert_eq!(d.first_of_month(), Date::new(2026, 11, 1).unwrap());
    }

    #[test]
    fn a_moment_gives_its_local_day() {
        // 2026-11-30 23:30 UTC is already 1 December two hours east.
        let t = Date::new(2026, 11, 30).unwrap().days() * 86_400 + 23 * 3600 + 1800;
        assert_eq!(Date::from_unix(t, 0), Date::new(2026, 11, 30).unwrap());
        assert_eq!(Date::from_unix(t, 120), Date::new(2026, 12, 1).unwrap());
        assert_eq!(Date::from_unix(i64::MAX, 0), Date::from_days(LAST_DAY));
        assert_eq!(Date::from_unix(i64::MIN, 0), Date::from_days(FIRST_DAY));
    }

    #[test]
    fn times_past_23_59_are_refused() {
        assert_eq!(
            Time::new(23, 59).map(|t| (t.hour(), t.minute())),
            Some((23, 59))
        );
        assert!(Time::new(24, 0).is_none());
        assert!(Time::new(0, 60).is_none());
    }
}
