//! Calendar dates and times of day.

use std::fmt;

/// A proleptic Gregorian date without a time or time zone.
///
/// The value of [`Ui::calendar`](crate::Ui::calendar) and
/// [`Ui::date_picker`](crate::Ui::date_picker). Ordered by time; displays as `2026-03-09`.
///
/// # Examples
///
/// ```
/// use cpui::Date;
///
/// let date = Date::new(2024, 2, 29).unwrap();
/// assert_eq!((date.year(), date.month(), date.day()), (2024, 2, 29));
/// assert_eq!(date.to_string(), "2024-02-29");
/// assert_eq!(date.add_days(1), Date::new(2024, 3, 1).unwrap());
/// assert!(Date::new(2023, 2, 29).is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// Returns the date `year`-`month`-`day`, with month and day counted from 1.
    ///
    /// Returns `None` when there is no such day or the year is outside 1–9999.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// assert!(Date::new(2026, 12, 31).is_some());
    /// assert!(Date::new(2026, 13, 1).is_none());
    /// assert!(Date::new(2026, 4, 31).is_none());
    /// ```
    pub const fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        if year < 1 || year > 9999 || month < 1 || month > 12 {
            return None;
        }
        if day < 1 || day > days_in_month(year, month) {
            return None;
        }
        Some(Date { year, month, day })
    }

    /// Returns today's date in the system's time zone.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let today = Date::today();
    /// assert!(today.year() >= 2025);
    /// ```
    pub fn today() -> Date {
        let (year, month, day) = crate::platform::local_date();
        Date::new(year, month, day).unwrap_or(Date {
            year: 1970,
            month: 1,
            day: 1,
        })
    }

    /// Returns the year.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// assert_eq!(Date::new(2026, 3, 9).unwrap().year(), 2026);
    /// ```
    pub const fn year(self) -> i32 {
        self.year
    }

    /// Returns the month, 1–12.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// assert_eq!(Date::new(2026, 3, 9).unwrap().month(), 3);
    /// ```
    pub const fn month(self) -> u8 {
        self.month
    }

    /// Returns the day of the month, 1–31.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// assert_eq!(Date::new(2026, 3, 9).unwrap().day(), 9);
    /// ```
    pub const fn day(self) -> u8 {
        self.day
    }

    /// Returns the day of the week, from 0 for Monday to 6 for Sunday.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// // 1 January 2000 was a Saturday.
    /// assert_eq!(Date::new(2000, 1, 1).unwrap().weekday(), 5);
    /// ```
    pub const fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday.
        (self.to_days() + 3).rem_euclid(7) as u8
    }

    /// Returns how many days later `other` is; negative if it is earlier.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let arrival = Date::new(2026, 2, 27).unwrap();
    /// let departure = Date::new(2026, 3, 2).unwrap();
    /// assert_eq!(arrival.days_until(departure), 3);
    /// assert_eq!(departure.days_until(arrival), -3);
    /// ```
    pub const fn days_until(self, other: Date) -> i64 {
        other.to_days() - self.to_days()
    }

    /// Returns the date `days` days later (earlier if negative), clamped to the years 1–9999.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let date = Date::new(2025, 12, 31).unwrap();
    /// assert_eq!(date.add_days(1), Date::new(2026, 1, 1).unwrap());
    /// assert_eq!(date.add_days(-365), Date::new(2024, 12, 31).unwrap());
    /// ```
    pub const fn add_days(self, days: i64) -> Date {
        Date::from_days(self.to_days().saturating_add(days))
    }

    /// Returns the same day `months` months later (earlier if negative).
    ///
    /// A missing day becomes the month's last day. The month is clamped to the years 1–9999.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let date = Date::new(2024, 1, 31).unwrap();
    /// assert_eq!(date.add_months(1), Date::new(2024, 2, 29).unwrap());
    /// assert_eq!(date.add_months(-2), Date::new(2023, 11, 30).unwrap());
    /// ```
    pub const fn add_months(self, months: i32) -> Date {
        let index = (self.year as i64 * 12 + self.month as i64 - 1).saturating_add(months as i64);
        let (first, last) = (12, 9999 * 12 + 11);
        let index = if index < first {
            first
        } else if index > last {
            last
        } else {
            index
        };
        let (year, month) = ((index / 12) as i32, (index % 12) as u8 + 1);
        let longest = days_in_month(year, month);
        let day = if self.day > longest {
            longest
        } else {
            self.day
        };
        Date { year, month, day }
    }

    pub(crate) const fn to_days(self) -> i64 {
        // Howard Hinnant's days_from_civil: years start in March, so the leap day comes last.
        let year = self.year as i64 - (self.month <= 2) as i64;
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let month = (self.month as i64 + 9) % 12;
        let of_year = (153 * month + 2) / 5 + self.day as i64 - 1;
        let days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
        era * 146_097 + days - 719_468
    }

    pub(crate) const FIRST_DAY: i64 = Date {
        year: 1,
        month: 1,
        day: 1,
    }
    .to_days();
    pub(crate) const LAST_DAY: i64 = Date {
        year: 9999,
        month: 12,
        day: 31,
    }
    .to_days();

    /// The date `days` after 1970-01-01, clamped to the years 1–9999.
    pub(crate) const fn from_days(days: i64) -> Date {
        let days = if days < Self::FIRST_DAY {
            Self::FIRST_DAY
        } else if days > Self::LAST_DAY {
            Self::LAST_DAY
        } else {
            days
        };
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let of_era = z.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = (of_year - (153 * month + 2) / 5 + 1) as u8;
        let month = if month < 10 { month + 3 } else { month - 9 } as u8;
        let year = (year + era * 400 + (month <= 2) as i64) as i32;
        Date { year, month, day }
    }

    pub(crate) const fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }
}

/// Written as ISO 8601 `year-month-day`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// A time of day, to the minute, without a date or time zone.
///
/// The value of [`Ui::time_input`](crate::Ui::time_input). Ordered by time; displays as `09:05`.
///
/// # Examples
///
/// ```
/// use cpui::Time;
///
/// let time = Time::new(9, 5).unwrap();
/// assert_eq!((time.hour(), time.minute()), (9, 5));
/// assert_eq!(time.to_string(), "09:05");
/// assert!(time < Time::new(13, 0).unwrap());
/// assert!(Time::new(24, 0).is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    hour: u8,
    minute: u8,
}

impl Time {
    /// Returns the time `hour` (0 to 23) and `minute` (0 to 59), if there is one.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(cpui::Time::new(23, 59).is_some());
    /// assert!(cpui::Time::new(12, 60).is_none());
    /// ```
    pub const fn new(hour: u8, minute: u8) -> Option<Time> {
        if hour < 24 && minute < 60 {
            Some(Time { hour, minute })
        } else {
            None
        }
    }

    /// Returns the hour, 0 to 23.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(cpui::Time::new(21, 30).unwrap().hour(), 21);
    /// ```
    pub const fn hour(self) -> u8 {
        self.hour
    }

    /// Returns the minute, 0 to 59.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(cpui::Time::new(21, 30).unwrap().minute(), 30);
    /// ```
    pub const fn minute(self) -> u8 {
        self.minute
    }
}

/// Written as `hour:minute` on the 24-hour clock.
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// The UTC date at `secs` seconds since the Unix epoch.
#[cfg_attr(any(unix, windows, target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn utc_date(seconds: i64) -> (i32, u8, u8) {
    let date = Date::from_days(seconds.div_euclid(86_400));
    (date.year, date.month, date.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip_across_centuries_and_leap_years() {
        let epoch = Date::new(1970, 1, 1).unwrap();
        assert_eq!(epoch.to_days(), 0);
        assert_eq!(Date::new(2000, 3, 1).unwrap().to_days(), 11_017);
        // Every day round-trips and weekdays are consecutive.
        let start = Date::new(1899, 12, 25).unwrap().to_days();
        let mut weekday = Date::from_days(start).weekday();
        for days in start..start + 366 * 250 {
            let date = Date::from_days(days);
            assert_eq!(date.to_days(), days, "{date}");
            assert!(
                Date::new(date.year, date.month, date.day).is_some(),
                "{date}"
            );
            assert_eq!(date.weekday(), weekday, "{date}");
            weekday = (weekday + 1) % 7;
        }
    }

    #[test]
    fn arithmetic_stops_at_the_supported_years() {
        let first = Date::new(1, 1, 1).unwrap();
        let last = Date::new(9999, 12, 31).unwrap();
        assert_eq!(first.add_days(-1), first);
        assert_eq!(last.add_days(i64::MAX), last);
        assert_eq!(first.add_months(-1), first);
        assert_eq!(last.add_months(i32::MAX), last);
        assert_eq!(first.add_months(12), Date::new(2, 1, 1).unwrap());
    }

    #[test]
    fn utc_dates_follow_the_epoch() {
        assert_eq!(utc_date(0), (1970, 1, 1));
        assert_eq!(utc_date(-1), (1969, 12, 31));
        assert_eq!(utc_date(1_700_000_000), (2023, 11, 14));
    }
}
