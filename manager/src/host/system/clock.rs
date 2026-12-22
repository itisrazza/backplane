//! The top bar's clock and the calendar. The management VM keeps the host's
//! UTC time but has no time zone data, so the host sends its UTC offset and
//! the local time is worked out here.

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A moment as the host's clock reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    /// From 1.
    pub month: u32,
    /// From 1.
    pub day: u32,
    /// From Monday as 0.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
}

/// What the clock and the calendar show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub clock: String,
    pub date_long: String,
    pub month: String,
    /// The month's first day's weekday, from Monday as 0.
    pub month_start: i32,
    pub month_days: i32,
    pub today: i32,
}

/// The local time at `unix` seconds, `utc_offset` seconds east of UTC.
pub fn local_time(unix: i64, utc_offset: i32) -> LocalTime {
    let seconds = unix + i64::from(utc_offset);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    // 1 January 1970 was a Thursday.
    let weekday = (days + 3).rem_euclid(7);
    let small = |value: i64| u32::try_from(value).unwrap_or(0);
    LocalTime {
        year,
        month,
        day,
        weekday: small(weekday),
        hour: small(of_day / 3600),
        minute: small(of_day % 3600 / 60),
    }
}

/// The date `days` after 1 January 1970, by Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let small = |value: i64| u32::try_from(value).unwrap_or(1);
    (year, small(month), small(day))
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_days(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn shown(time: LocalTime) -> Shown {
    let clock = format!("{:02}:{:02}", time.hour, time.minute);
    let month_name = MONTHS[(time.month as usize - 1) % 12];
    let weekday_name = WEEKDAYS[time.weekday as usize % 7];
    let month_start = (time.weekday + 7 * 5 - (time.day - 1) % 7) % 7;
    let small = |value: u32| i32::try_from(value).unwrap_or(0);
    Shown {
        date_long: format!(
            "{weekday_name} {} {month_name} {}, {clock}",
            time.day, time.year
        ),
        month: format!("{month_name} {}", time.year),
        month_start: small(month_start),
        month_days: small(month_days(time.year, time.month)),
        today: small(time.day),
        clock,
    }
}

#[cfg(test)]
mod tests {
    use super::{LocalTime, Shown, local_time, shown};

    #[test]
    fn finds_the_local_time() {
        let time = |year, month, day, weekday, hour, minute| LocalTime {
            year,
            month,
            day,
            weekday,
            hour,
            minute,
        };
        let cases = [
            (0, 0, time(1970, 1, 1, 3, 0, 0)),
            // 22 December 2026, 08:38 UTC, in New Zealand's summer.
            (1_797_928_680, 13 * 3600, time(2026, 12, 22, 1, 21, 38)),
            // The same moment in Honolulu, still the day before.
            (1_797_928_680, -10 * 3600, time(2026, 12, 21, 0, 22, 38)),
            // A leap day.
            (951_782_400, 0, time(2000, 2, 29, 1, 0, 0)),
            (-1, 0, time(1969, 12, 31, 2, 23, 59)),
        ];
        for (unix, offset, expected) in cases {
            assert_eq!(local_time(unix, offset), expected, "{unix} {offset}");
        }
    }

    #[test]
    fn shows_the_clock_and_calendar() {
        let cases = [
            (
                LocalTime {
                    year: 2026,
                    month: 12,
                    day: 22,
                    weekday: 1,
                    hour: 21,
                    minute: 38,
                },
                Shown {
                    clock: "21:38".to_owned(),
                    date_long: "Tuesday 22 December 2026, 21:38".to_owned(),
                    month: "December 2026".to_owned(),
                    month_start: 1,
                    month_days: 31,
                    today: 22,
                },
            ),
            (
                LocalTime {
                    year: 2028,
                    month: 2,
                    day: 1,
                    weekday: 1,
                    hour: 7,
                    minute: 5,
                },
                Shown {
                    clock: "07:05".to_owned(),
                    date_long: "Tuesday 1 February 2028, 07:05".to_owned(),
                    month: "February 2028".to_owned(),
                    month_start: 1,
                    month_days: 29,
                    today: 1,
                },
            ),
        ];
        for (time, expected) in cases {
            assert_eq!(shown(time), expected);
        }
    }
}
