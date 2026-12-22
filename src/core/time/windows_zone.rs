//! Local time from the time-zone rules Windows sets (`TIME_ZONE_INFORMATION`).

use super::{HOUR, MAX_TIME, MINUTE, MS_PER_DAY, civil_from_days, days_from_civil};

/// A recurring transition: the `week`th `weekday` of `month` at `hour:minute:second.millisecond` local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub month: u16,
    /// 1–5, 5 for the last one in the month.
    pub week: u16,
    /// 0 for Sunday.
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
}

/// Minutes, with `TIME_ZONE_INFORMATION`'s sign: UTC = local + bias.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneRules {
    pub bias: i32,
    pub standard_bias: i32,
    pub daylight_bias: i32,
    pub standard: Option<Rule>,
    pub daylight: Option<Rule>,
}

impl Rule {
    /// The wall-clock instant this rule names in `year`, as epoch milliseconds of local time.
    fn local_ms(&self, year: i64) -> f64 {
        let month = u32::from(self.month);
        let first = days_from_civil(year, month, 1);
        let days_in_month = days_in_month(year, month);
        let first_weekday = (first + 4).rem_euclid(7);
        let first_match = (i64::from(self.weekday) - first_weekday).rem_euclid(7);
        let mut day_index = first_match + 7 * (i64::from(self.week) - 1);
        while day_index >= days_in_month {
            day_index -= 7;
        }
        (first + day_index) as f64 * MS_PER_DAY
            + f64::from(self.hour) * HOUR
            + f64::from(self.minute) * MINUTE
            + f64::from(self.second) * 1000.0
            + f64::from(self.millisecond)
    }
}

fn days_in_month(year: i64, month: u32) -> i64 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)
}

impl ZoneRules {
    fn standard_offset_ms(&self) -> f64 {
        -f64::from(self.bias + self.standard_bias) * MINUTE
    }

    fn daylight_offset_ms(&self) -> f64 {
        -f64::from(self.bias + self.daylight_bias) * MINUTE
    }
}

/// The calendar year of epoch milliseconds, held to the years a `Date` can reach.
fn year_at(ms: f64) -> i64 {
    let last_day = MAX_TIME / MS_PER_DAY + 1.0;
    let days = (ms / MS_PER_DAY).floor().clamp(-last_day, last_day);
    civil_from_days(days as i64).0
}

/// The year whose rules apply at this instant: the year on the local standard-time clock.
fn rule_year(rules: &ZoneRules, utc_ms: f64) -> i64 {
    year_at(utc_ms + rules.standard_offset_ms())
}

/// Local time minus UTC at this instant.
pub fn offset_ms(rules: &ZoneRules, utc_ms: f64) -> f64 {
    let standard = rules.standard_offset_ms();
    let (Some(daylight_rule), Some(standard_rule)) = (rules.daylight, rules.standard) else {
        return standard;
    };
    let daylight = rules.daylight_offset_ms();
    let year = rule_year(rules, utc_ms);
    let daylight_starts = daylight_rule.local_ms(year) - standard;
    let standard_starts = standard_rule.local_ms(year) - daylight;
    let in_daylight = if daylight_starts < standard_starts {
        (daylight_starts..standard_starts).contains(&utc_ms)
    } else {
        !(standard_starts..daylight_starts).contains(&utc_ms)
    };
    if in_daylight { daylight } else { standard }
}

/// The offset at this instant from the time-zone rules Windows sets for its year.
#[cfg(windows)]
pub fn system_offset_ms(utc_ms: f64) -> f64 {
    let utc_year = year_at(utc_ms);
    let Some(rules) = system::rules_for(utc_year) else {
        return 0.0;
    };
    let year = rule_year(&rules, utc_ms);
    let rules = if year == utc_year {
        Some(rules)
    } else {
        system::rules_for(year)
    };
    rules.map_or(0.0, |rules| offset_ms(&rules, utc_ms))
}

#[cfg(windows)]
mod system {
    use std::sync::{Mutex, PoisonError};

    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::{
        GetTimeZoneInformation, GetTimeZoneInformationForYear, TIME_ZONE_ID_INVALID,
        TIME_ZONE_INFORMATION,
    };

    use super::{Rule, ZoneRules};

    static LAST_READ: Mutex<Option<(i64, Option<ZoneRules>)>> = Mutex::new(None);

    pub fn rules_for(year: i64) -> Option<ZoneRules> {
        let mut last_read = LAST_READ.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((read_year, rules)) = *last_read
            && read_year == year
        {
            return rules;
        }
        let rules = read_rules(year);
        *last_read = Some((year, rules));
        rules
    }

    /// The rules for `year`, else the ones in force now for a year the API can't take.
    fn read_rules(year: i64) -> Option<ZoneRules> {
        let mut tzi = TIME_ZONE_INFORMATION::default();
        // SAFETY: a null dynamic zone asks for the current one; `tzi` is valid for the call to fill.
        let read_for_year = u16::try_from(year).is_ok_and(|year| {
            year > 0
                && unsafe { GetTimeZoneInformationForYear(year, std::ptr::null(), &mut tzi) } != 0
        });
        // SAFETY: `tzi` is valid for the call to fill.
        let read =
            read_for_year || unsafe { GetTimeZoneInformation(&mut tzi) } != TIME_ZONE_ID_INVALID;
        read.then(|| ZoneRules {
            bias: tzi.Bias,
            standard_bias: tzi.StandardBias,
            daylight_bias: tzi.DaylightBias,
            standard: rule(&tzi.StandardDate),
            daylight: rule(&tzi.DaylightDate),
        })
    }

    /// `wDay` is the week of the month (5 for the last) and `wDayOfWeek` the weekday; no month, no rule.
    fn rule(date: &SYSTEMTIME) -> Option<Rule> {
        (date.wMonth != 0).then_some(Rule {
            month: date.wMonth,
            week: date.wDay,
            weekday: date.wDayOfWeek,
            hour: date.wHour,
            minute: date.wMinute,
            second: date.wSecond,
            millisecond: date.wMilliseconds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> f64 {
        days_from_civil(year, month, day) as f64 * MS_PER_DAY
            + f64::from(hour) * HOUR
            + f64::from(minute) * MINUTE
    }

    fn last_sunday(month: u16, hour: u16) -> Option<Rule> {
        Some(Rule {
            month,
            week: 5,
            weekday: 0,
            hour,
            minute: 0,
            second: 0,
            millisecond: 0,
        })
    }

    fn first_sunday(month: u16, hour: u16) -> Option<Rule> {
        Some(Rule {
            week: 1,
            ..last_sunday(month, hour)?
        })
    }

    fn berlin() -> ZoneRules {
        ZoneRules {
            bias: -60,
            standard_bias: 0,
            daylight_bias: -60,
            standard: last_sunday(10, 3),
            daylight: last_sunday(3, 2),
        }
    }

    fn sydney() -> ZoneRules {
        ZoneRules {
            bias: -600,
            standard_bias: 0,
            daylight_bias: -60,
            standard: first_sunday(4, 3),
            daylight: first_sunday(10, 2),
        }
    }

    #[test]
    fn berlin_moves_to_summer_time_on_the_last_sunday_of_march() {
        assert_eq!(offset_ms(&berlin(), utc(2026, 1, 15, 12, 0)), 3_600_000.0);
        assert_eq!(offset_ms(&berlin(), utc(2026, 7, 1, 12, 0)), 7_200_000.0);
        assert_eq!(offset_ms(&berlin(), utc(2026, 3, 29, 0, 59)), 3_600_000.0);
        assert_eq!(offset_ms(&berlin(), utc(2026, 3, 29, 1, 0)), 7_200_000.0);
    }

    #[test]
    fn berlin_returns_to_standard_time_on_the_last_sunday_of_october() {
        assert_eq!(offset_ms(&berlin(), utc(2026, 10, 25, 0, 59)), 7_200_000.0);
        assert_eq!(offset_ms(&berlin(), utc(2026, 10, 25, 1, 0)), 3_600_000.0);
    }

    #[test]
    fn sydney_is_on_daylight_time_in_its_summer() {
        assert_eq!(offset_ms(&sydney(), utc(2026, 1, 15, 0, 0)), 39_600_000.0);
        assert_eq!(offset_ms(&sydney(), utc(2026, 7, 1, 0, 0)), 36_000_000.0);
    }

    #[test]
    fn sydney_returns_to_standard_time_on_the_first_sunday_of_april() {
        assert_eq!(offset_ms(&sydney(), utc(2026, 4, 4, 15, 59)), 39_600_000.0);
        assert_eq!(offset_ms(&sydney(), utc(2026, 4, 4, 16, 0)), 36_000_000.0);
    }

    #[test]
    fn the_new_year_reads_the_rules_of_the_local_year() {
        let new_year_daylight = ZoneRules {
            daylight: Some(Rule {
                month: 1,
                week: 1,
                weekday: 5,
                hour: 1,
                minute: 0,
                second: 0,
                millisecond: 0,
            }),
            standard: last_sunday(3, 2),
            ..sydney()
        };
        // Local 2027-01-01T06:00: 2026's rules would put it after March's return to standard time.
        assert_eq!(
            offset_ms(&new_year_daylight, utc(2026, 12, 31, 20, 0)),
            39_600_000.0
        );
        assert_eq!(offset_ms(&berlin(), utc(2026, 12, 31, 23, 30)), 3_600_000.0);
    }

    #[test]
    fn egypt_returns_to_standard_time_at_the_last_millisecond_of_the_day() {
        let egypt_2026 = ZoneRules {
            bias: -120,
            standard_bias: 0,
            daylight_bias: -60,
            standard: Some(Rule {
                month: 10,
                week: 5,
                weekday: 4,
                hour: 23,
                minute: 59,
                second: 59,
                millisecond: 999,
            }),
            daylight: Some(Rule {
                month: 4,
                week: 5,
                weekday: 5,
                hour: 0,
                minute: 0,
                second: 0,
                millisecond: 0,
            }),
        };
        let last_minute = utc(2026, 10, 29, 20, 59);
        assert_eq!(offset_ms(&egypt_2026, last_minute), 10_800_000.0);
        assert_eq!(offset_ms(&egypt_2026, last_minute + 59_998.0), 10_800_000.0);
        assert_eq!(offset_ms(&egypt_2026, last_minute + 59_999.0), 7_200_000.0);
    }

    #[test]
    fn instants_beyond_the_date_range_still_have_an_offset() {
        for instant in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
            assert!(offset_ms(&berlin(), instant).is_finite(), "{instant}");
        }
    }

    #[test]
    fn a_zone_without_rules_keeps_its_standard_offset() {
        let utc_zone = ZoneRules {
            bias: 0,
            standard_bias: 0,
            daylight_bias: 0,
            standard: None,
            daylight: None,
        };
        assert_eq!(offset_ms(&utc_zone, utc(2026, 7, 1, 12, 0)), 0.0);
        let india = ZoneRules {
            bias: -330,
            ..utc_zone
        };
        assert_eq!(offset_ms(&india, utc(2026, 7, 1, 12, 0)), 19_800_000.0);
    }

    #[cfg(windows)]
    #[test]
    fn the_system_offset_is_one_the_current_rules_give() {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

        let mut tzi = TIME_ZONE_INFORMATION::default();
        // SAFETY: `tzi` is valid for the call to fill.
        unsafe { GetTimeZoneInformation(&mut tzi) };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as f64;
        let offset = system_offset_ms(now);
        let standard = -f64::from(tzi.Bias + tzi.StandardBias) * MINUTE;
        let daylight = -f64::from(tzi.Bias + tzi.DaylightBias) * MINUTE;
        assert!(offset == standard || offset == daylight, "{offset}");
        assert!(
            offset.abs() <= 14.0 * HOUR && offset % MINUTE == 0.0,
            "{offset}"
        );
    }

    /// The Gregorian calendar repeats every 400 years, so these years hold every case a rule meets.
    const CYCLE: std::ops::Range<i64> = 2000..2400;

    #[test]
    fn a_rule_names_its_weekday_in_its_month_and_its_week_or_the_last_one() {
        for year in CYCLE {
            for month in 1..=12u16 {
                for week in 1..=5u16 {
                    for weekday in 0..7u16 {
                        let rule = Rule {
                            month,
                            week,
                            weekday,
                            hour: 0,
                            minute: 0,
                            second: 0,
                            millisecond: 0,
                        };
                        let day = (rule.local_ms(year) / MS_PER_DAY) as i64;
                        let (in_year, in_month, date) = civil_from_days(day);
                        let case = format!("{year} {rule:?}");
                        assert_eq!((in_year, in_month), (year, u32::from(month)), "{case}");
                        assert_eq!((day + 4).rem_euclid(7), i64::from(weekday), "{case}");
                        let occurrence = (date - 1) / 7 + 1;
                        let next_in_month = civil_from_days(day + 7).1 == u32::from(month);
                        if week < 5 {
                            assert_eq!(occurrence, u32::from(week), "{case}");
                        } else {
                            assert!(!next_in_month, "{case}");
                        }
                    }
                }
            }
        }
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn rule(months: std::ops::RangeInclusive<u16>) -> impl Strategy<Value = Rule> {
            (
                months,
                1..=5u16,
                0..7u16,
                0..24u16,
                0..60u16,
                0..60u16,
                0..1000u16,
            )
                .prop_map(
                    |(month, week, weekday, hour, minute, second, millisecond)| Rule {
                        month,
                        week,
                        weekday,
                        hour,
                        minute,
                        second,
                        millisecond,
                    },
                )
        }

        /// Rules on either hemisphere, with transitions kept off the year's ends.
        fn zone() -> impl Strategy<Value = ZoneRules> {
            (
                -14 * 60..=12 * 60i32,
                prop::sample::select(vec![-120, -60, -30]),
                any::<bool>(),
                rule(2..=5),
                rule(8..=11),
            )
                .prop_map(|(bias, daylight_bias, north, spring, autumn)| {
                    let (daylight, standard) = if north {
                        (spring, autumn)
                    } else {
                        (autumn, spring)
                    };
                    ZoneRules {
                        bias,
                        standard_bias: 0,
                        daylight_bias,
                        standard: Some(standard),
                        daylight: Some(daylight),
                    }
                })
        }

        proptest! {
            #[test]
            fn the_offset_changes_at_the_exact_millisecond_each_rule_names(
                rules in zone(),
                year in 1971..2400i64,
            ) {
                let (standard, daylight) = (rules.standard_offset_ms(), rules.daylight_offset_ms());
                let starts_daylight = rules.daylight.unwrap().local_ms(year) - standard;
                let starts_standard = rules.standard.unwrap().local_ms(year) - daylight;
                prop_assert_eq!(offset_ms(&rules, starts_daylight - 1.0), standard);
                prop_assert_eq!(offset_ms(&rules, starts_daylight), daylight);
                prop_assert_eq!(offset_ms(&rules, starts_standard - 1.0), daylight);
                prop_assert_eq!(offset_ms(&rules, starts_standard), standard);
            }
        }
    }
}
