//! Telling the user when something happened, in the words of their day.
//!
//! Times are kept as seconds since the Unix epoch. What day that was depends
//! on where the user is, so every question is asked of a [`Clock`]: the time
//! it is and how far the user's clock is from UTC.

use crate::history::Timestamp;

const DAY: i64 = 24 * 60 * 60;
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The time it is, where the user is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub now: Timestamp,
    /// How many seconds the user's clock is ahead of UTC.
    pub utc_offset: i32,
}

/// A stretch of days, counted back from today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    AllTime,
    Today,
    Yesterday,
    /// The five days before yesterday.
    EarlierThisWeek,
}

impl Period {
    pub const ALL: [Period; 4] = [
        Period::AllTime,
        Period::Today,
        Period::Yesterday,
        Period::EarlierThisWeek,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Period::AllTime => "All time",
            Period::Today => "Today",
            Period::Yesterday => "Yesterday",
            Period::EarlierThisWeek => "Earlier this week",
        }
    }
}

impl Clock {
    /// Whether `time` falls in `period`.
    pub fn is_in(&self, time: Timestamp, period: Period) -> bool {
        let days_ago = self.days_ago(time);
        match period {
            Period::AllTime => true,
            Period::Today => days_ago <= 0,
            Period::Yesterday => days_ago == 1,
            Period::EarlierThisWeek => (2..=6).contains(&days_ago),
        }
    }

    /// When `time` was, said as shortly as the distance allows: the hour for
    /// today, the weekday for this week, the date before that.
    pub fn when(&self, time: Timestamp) -> String {
        let local = self.local(time);
        let (hour, minute) = (local.rem_euclid(DAY) / 3600, local.rem_euclid(3600) / 60);
        let (year, month, day) = date_of(local.div_euclid(DAY));
        let (this_year, ..) = date_of(self.local(self.now).div_euclid(DAY));
        match self.days_ago(time) {
            ..=0 => format!("{hour:02}:{minute:02}"),
            1 => format!("Yesterday {hour:02}:{minute:02}"),
            2..=6 => {
                let weekday = WEEKDAYS[local.div_euclid(DAY).rem_euclid(7) as usize];
                format!("{weekday} {hour:02}:{minute:02}")
            }
            _ if year == this_year => format!("{day} {}", MONTHS[month - 1]),
            _ => format!("{day} {} {year}", MONTHS[month - 1]),
        }
    }

    /// How many of the user's days ago `time` was. Today is 0.
    /// Today, as the number of days since the Unix epoch where the user is.
    pub fn today(&self) -> i64 {
        self.local(self.now).div_euclid(DAY)
    }

    /// The day `time` fell on where the user is, counted as
    /// [`Clock::today`] counts.
    pub fn day_of(&self, time: Timestamp) -> i64 {
        self.local(time).div_euclid(DAY)
    }

    /// The hour `time` was at where the user is: "09:05".
    pub fn hour_of(&self, time: Timestamp) -> String {
        let local = self.local(time);
        let (hour, minute) = (local.rem_euclid(DAY) / 3600, local.rem_euclid(3600) / 60);
        format!("{hour:02}:{minute:02}")
    }

    /// A day counted as [`Clock::today`] counts, in words: "Today",
    /// "Yesterday", or its date.
    pub fn day_name(&self, day: i64) -> String {
        match self.today() - day {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            _ => self.date(day),
        }
    }

    /// The date of a day counted as [`Clock::today`] counts: "17 Dec", with
    /// its year when that is not this one.
    pub fn date(&self, day: i64) -> String {
        let (year, month, day_of_month) = date_of(day);
        let (this_year, ..) = date_of(self.today());
        let month = MONTHS[month - 1];
        if year == this_year {
            format!("{day_of_month} {month}")
        } else {
            format!("{day_of_month} {month} {year}")
        }
    }

    /// `time` where the user is, as a file name may hold it and its order
    /// is the files': "2026-12-18 14.03.22".
    pub fn stamp(&self, time: Timestamp) -> String {
        let local = self.local(time);
        let (year, month, day) = date_of(local.div_euclid(DAY));
        let seconds = local.rem_euclid(DAY);
        let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        format!("{year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}")
    }

    fn days_ago(&self, time: Timestamp) -> i64 {
        self.local(self.now).div_euclid(DAY) - self.local(time).div_euclid(DAY)
    }

    /// `time` on the user's clock: seconds since the epoch, had it been
    /// counted where they are.
    fn local(&self, time: Timestamp) -> i64 {
        time as i64 + i64::from(self.utc_offset)
    }
}

/// The year, month (from 1) and day of the month of a day counted from the
/// epoch, in the Gregorian calendar.
fn date_of(days: i64) -> (i64, usize, i64) {
    // Counted from 1 March 2000 BC-style eras of 400 years, so that leap days
    // fall at the end of a year. (Howard Hinnant's `civil_from_days`.)
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as usize, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday 16 December 2026, 21:30 UTC.
    const NOW: Timestamp = 1_797_456_600;
    const HOUR: u64 = 3600;

    fn clock() -> Clock {
        Clock {
            now: NOW,
            utc_offset: 0,
        }
    }

    #[test]
    fn a_day_is_named_and_an_hour_told_where_the_user_is() {
        let today = clock().today();
        assert_eq!(clock().day_of(NOW - HOUR), today);
        assert_eq!(clock().day_name(today), "Today");
        assert_eq!(
            clock().day_name(clock().day_of(NOW - 24 * HOUR)),
            "Yesterday"
        );
        assert_eq!(clock().day_name(today - 3), "13 Dec");
        assert_eq!(clock().hour_of(NOW), "21:30");
        let tokyo = Clock {
            now: NOW,
            utc_offset: 9 * 3600,
        };
        assert_eq!(tokyo.hour_of(NOW), "06:30");
        assert_eq!(tokyo.day_of(NOW), today + 1);
    }

    #[test]
    fn dates_are_read_from_days() {
        assert_eq!(date_of(0), (1970, 1, 1));
        assert_eq!(date_of(11_016), (2000, 2, 29));
        assert_eq!(date_of(NOW as i64 / DAY), (2026, 12, 16));
    }

    #[test]
    fn a_time_is_stamped_for_a_file_name() {
        assert_eq!(clock().stamp(NOW + 7), "2026-12-16 21.30.07");
        let tokyo = Clock {
            now: NOW,
            utc_offset: 9 * 3600,
        };
        assert_eq!(tokyo.stamp(NOW), "2026-12-17 06.30.00");
    }

    #[test]
    fn today_shows_the_hour() {
        assert_eq!(clock().when(NOW - 7 * HOUR), "14:30");
    }

    #[test]
    fn this_week_shows_the_day() {
        assert_eq!(clock().when(NOW - 24 * HOUR), "Yesterday 21:30");
        assert_eq!(clock().when(NOW - 48 * HOUR), "Mon 21:30");
    }

    #[test]
    fn older_shows_the_date_and_the_year_when_it_is_another() {
        assert_eq!(clock().when(NOW - 30 * 24 * HOUR), "16 Nov");
        assert_eq!(clock().when(NOW - 400 * 24 * HOUR), "11 Nov 2025");
    }

    #[test]
    fn a_day_is_named_by_its_date_and_by_its_year_when_it_is_another() {
        let today = clock().today();
        assert_eq!(clock().date(today), "16 Dec");
        assert_eq!(clock().date(today - 28), "18 Nov");
        assert_eq!(clock().date(today - 400), "11 Nov 2025");
    }

    #[test]
    fn today_is_the_user_s_day_and_not_utc_s() {
        // 21:30 UTC is already the next day in Tokyo.
        let tokyo = Clock {
            now: NOW,
            utc_offset: 9 * 3600,
        };
        assert_eq!(tokyo.today(), clock().today() + 1);
        assert_eq!(tokyo.date(tokyo.today()), "17 Dec");
    }

    #[test]
    fn the_day_is_the_user_s_and_not_utc_s() {
        // 21:30 UTC is already tomorrow, 06:30, in Tokyo: something from
        // 14:00 UTC, 23:00 there, was yesterday.
        let tokyo = Clock {
            now: NOW,
            utc_offset: 9 * 3600,
        };
        let earlier = NOW - 7 * HOUR - 30 * 60;
        assert!(clock().is_in(earlier, Period::Today));
        assert!(tokyo.is_in(earlier, Period::Yesterday));
        assert_eq!(tokyo.when(earlier), "Yesterday 23:00");
    }

    #[test]
    fn periods_do_not_overlap() {
        let clock = clock();
        for days in 0..10 {
            let time = NOW - days * 24 * HOUR;
            let periods = [Period::Today, Period::Yesterday, Period::EarlierThisWeek]
                .into_iter()
                .filter(|period| clock.is_in(time, *period))
                .count();
            assert_eq!(periods, usize::from(days <= 6), "{days} days ago");
            assert!(clock.is_in(time, Period::AllTime));
        }
    }

    #[test]
    fn a_time_ahead_of_the_clock_counts_as_today() {
        assert!(clock().is_in(NOW + 48 * HOUR, Period::Today));
    }
}
