//! The GitHub contribution calendar (`collectors/github.ts`).

use std::collections::HashMap;

use crate::core::time::day_offset;
use crate::state::{Calendar, CalendarDay};

#[derive(Clone, Debug, PartialEq)]
pub struct Busiest {
    pub date: String,
    pub count: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarStats {
    pub current: u32,
    pub longest: u32,
    pub busiest: Option<Busiest>,
}

fn current_streak(days: &[CalendarDay], today: &str) -> u32 {
    let counts: HashMap<&str, f64> = days
        .iter()
        .map(|day| (day.date.as_str(), day.count))
        .collect();
    let count = |date: &str| counts.get(date).copied().unwrap_or(0.0);
    let mut date = if count(today) > 0.0 {
        today.to_string()
    } else {
        day_offset(today, -1)
    };
    let mut streak = 0;
    while count(&date) > 0.0 {
        streak += 1;
        date = day_offset(&date, -1);
    }
    streak
}

pub fn calendar_stats(calendar: &Calendar, today: &str) -> CalendarStats {
    let mut longest = 0;
    let mut run = 0;
    let mut busiest: Option<Busiest> = None;
    for day in &calendar.days {
        run = if day.count > 0.0 { run + 1 } else { 0 };
        longest = longest.max(run);
        let busier = busiest.as_ref().is_none_or(|top| day.count > top.count);
        if day.count > 0.0 && busier {
            busiest = Some(Busiest {
                date: day.date.clone(),
                count: day.count,
            });
        }
    }
    CalendarStats {
        current: current_streak(&calendar.days, today),
        longest,
        busiest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `test/fixtures/github/calendar.json`'s days.
    fn fixture() -> Calendar {
        let counts = [0, 2, 3, 0, 1, 5, 0, 4, 4, 1, 0, 9, 2, 0];
        let days = counts
            .iter()
            .enumerate()
            .map(|(index, &count)| CalendarDay {
                date: day_offset("2026-11-29", index as i64),
                count: f64::from(count),
                level: 0,
            })
            .collect();
        Calendar {
            login: "octo".to_string(),
            total: 31.0,
            days,
        }
    }

    #[test]
    fn calendar_stats_counts_streaks_and_the_busiest_day() {
        let calendar = fixture();
        let busiest = Busiest {
            date: "2026-12-10".to_string(),
            count: 9.0,
        };
        let expected = CalendarStats {
            current: 3,
            longest: 3,
            busiest: Some(busiest),
        };
        assert_eq!(calendar_stats(&calendar, "2026-12-09"), expected);
        assert_eq!(calendar_stats(&calendar, "2026-12-11").current, 2);
        assert_eq!(calendar_stats(&calendar, "2026-12-12").current, 2);
        let mut quiet = calendar.clone();
        for day in &mut quiet.days {
            day.count = 0.0;
        }
        let none = CalendarStats {
            current: 0,
            longest: 0,
            busiest: None,
        };
        assert_eq!(calendar_stats(&quiet, "2026-12-09"), none);
    }
}
