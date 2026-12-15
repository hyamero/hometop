//! Plan limits, thirty days of tokens per model, and a year of contributions.

use std::collections::HashMap;

use super::noise::Channel;
use crate::core::time::{day_offset, local, local_day};
use crate::core::types::{LimitWindow, Limits, RollupEntry, TokenCounts, ToolId};
use crate::state::{Calendar, CalendarDay, UsageSnapshot};

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAYS: Channel = Channel(30);
const GITHUB: Channel = Channel(31);

const FIVE_HOURS: f64 = 300.0;
const WEEK: f64 = 7.0 * 1440.0;
const MONTH: f64 = 30.0 * 1440.0;

/// A limit window `period` minutes long that was `used` percent full at the start, filling by
/// `per_hour` points and emptying at each reset, the first `resets_in` minutes in.
struct Plan {
    id: &'static str,
    period: f64,
    used: f64,
    per_hour: f64,
    resets_in: f64,
}

impl Plan {
    fn at(&self, origin: f64, t: f64) -> LimitWindow {
        let minutes = t / 60.0;
        let (used, reset) = if minutes < self.resets_in {
            (self.used + self.per_hour * minutes / 60.0, self.resets_in)
        } else {
            let laps = ((minutes - self.resets_in) / self.period).floor();
            let last = self.resets_in + laps * self.period;
            (self.per_hour * (minutes - last) / 60.0, last + self.period)
        };
        LimitWindow {
            id: self.id.to_string(),
            label: self.id.to_string(),
            used_percent: used.round().min(100.0),
            resets_at: Some(origin + reset * MINUTE),
        }
    }
}

const CLAUDE: [Plan; 2] = [
    Plan {
        id: "5h",
        period: FIVE_HOURS,
        used: 41.0,
        per_hour: 14.0,
        resets_in: 133.0,
    },
    Plan {
        id: "week",
        period: WEEK,
        used: 63.0,
        per_hour: 0.6,
        resets_in: 3.0 * 1440.0 + 310.0,
    },
];

const CODEX: [Plan; 2] = [
    Plan {
        id: "5h",
        period: FIVE_HOURS,
        used: 18.0,
        per_hour: 9.0,
        resets_in: 214.0,
    },
    Plan {
        id: "week",
        period: WEEK,
        used: 36.0,
        per_hour: 0.4,
        resets_in: 5.0 * 1440.0 + 95.0,
    },
];

const COPILOT: [Plan; 1] = [Plan {
    id: "chat",
    period: MONTH,
    used: 12.0,
    per_hour: 0.05,
    resets_in: 16.0 * 1440.0,
}];

/// Each limited tool's plan at `t` seconds: the windows fill as the agents work and empty at
/// their resets.
pub fn limits(origin: f64, t: f64) -> Vec<(ToolId, Limits)> {
    let plan = |name: &str, windows: &[Plan]| Limits {
        plan: Some(name.to_string()),
        windows: windows.iter().map(|window| window.at(origin, t)).collect(),
        notes: Vec::new(),
    };
    vec![
        (ToolId::Claude, plan("max", &CLAUDE)),
        (ToolId::Codex, plan("pro", &CODEX)),
        (ToolId::Copilot, plan("individual", &COPILOT)),
    ]
}

/// Tool, model and its typical day in millions of tokens read from cache.
const MODELS: [(ToolId, &str, f64); 6] = [
    (ToolId::Claude, "claude-opus-5-5", 38.0),
    (ToolId::Claude, "claude-sonnet-5-5", 14.0),
    (ToolId::Claude, "claude-haiku-5-5", 3.0),
    (ToolId::Codex, "gpt-6.2-sol", 21.0),
    (ToolId::Gemini, "gemini-3.1-pro-preview", 6.0),
    (ToolId::Opencode, "claude-sonnet-5-5", 5.0),
];

fn counts(cache_read_m: f64) -> TokenCounts {
    let read = cache_read_m * 1e6;
    TokenCounts {
        input: (read * 0.018).round(),
        output: (read * 0.011).round(),
        cache_write: (read * 0.07).round(),
        cache_read: read.round(),
        reasoning: (read * 0.004).round(),
    }
}

/// Thirty days of tokens up to today, where today's grow as `t` goes on.
pub fn usage(origin: f64, t: f64) -> UsageSnapshot {
    let now = origin + t * 1000.0;
    let today = local_day(now);
    let weekday = local(now).map_or(0, |now| now.weekday);
    let mut entries = Vec::new();
    for back in (0..30i64).rev() {
        let day = day_offset(&today, -back);
        let on_weekend = matches!((weekday as i64 - back).rem_euclid(7), 0 | 6);
        let quiet = if on_weekend { 0.35 } else { 1.0 };
        for (index, &(tool, model, typical)) in MODELS.iter().enumerate() {
            let swing = 0.45 + 1.1 * DAYS.nth(index).unit(back);
            let mut scale = typical * swing * quiet;
            if back == 0 {
                scale *= 0.55 + (t / 3_600.0).min(0.6);
            }
            entries.push(RollupEntry {
                counts: counts(scale),
                day: day.clone(),
                tool,
                model: model.to_string(),
            });
        }
    }
    let last_activity = HashMap::from([
        (ToolId::Claude, now - 0.2 * MINUTE),
        (ToolId::Codex, now - 1.5 * MINUTE),
        (ToolId::Opencode, now - 3.0 * MINUTE),
        (ToolId::Gemini, now - 0.4 * HOUR),
    ]);
    UsageSnapshot::new(entries, last_activity, None)
}

fn level(count: f64) -> u8 {
    match count {
        c if c <= 0.0 => 0,
        c if c < 4.0 => 1,
        c if c < 8.0 => 2,
        c if c < 13.0 => 3,
        _ => 4,
    }
}

const CALENDAR_DAYS: i64 = 371;
const CURRENT_STREAK: i64 = 19;
const LONG_STREAK: (i64, i64) = (160, 201);
const BUSIEST_BACK: i64 = 64;

/// A year of contributions to today: weekday work, a quiet weekend now and then, a long streak in
/// the spring and the current one.
pub fn calendar(origin: f64) -> Calendar {
    let today = local_day(origin);
    let weekday = local(origin).map_or(0, |now| now.weekday);
    let days: Vec<CalendarDay> = (0..CALENDAR_DAYS)
        .rev()
        .map(|back| {
            let on_weekend = matches!((weekday as i64 - back).rem_euclid(7), 0 | 6);
            let roll = GITHUB.unit(back);
            let streaking = back < CURRENT_STREAK || (LONG_STREAK.0..LONG_STREAK.1).contains(&back);
            let busy = GITHUB.nth(1).unit(back);
            let count = if back == BUSIEST_BACK {
                41.0
            } else if streaking || roll > if on_weekend { 0.7 } else { 0.18 } {
                (1.0 + busy * busy * 17.0).round()
            } else {
                0.0
            };
            let count = if back == CURRENT_STREAK { 0.0 } else { count };
            CalendarDay {
                date: day_offset(&today, -back),
                count,
                level: level(count),
            }
        })
        .collect();
    Calendar {
        login: super::ACCOUNT.to_string(),
        total: days.iter().map(|day| day.count).sum(),
        days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::github::calendar_stats;

    const ORIGIN: f64 = 1_796_841_720_000.0;

    #[test]
    fn the_calendar_has_streaks_and_a_busiest_day() {
        let calendar = calendar(ORIGIN);
        let stats = calendar_stats(&calendar, &local_day(ORIGIN));
        assert_eq!(stats.current, CURRENT_STREAK as u32);
        assert!(stats.longest >= (LONG_STREAK.1 - LONG_STREAK.0) as u32);
        assert_eq!(stats.busiest.map(|day| day.count), Some(41.0));
    }

    #[test]
    fn limits_empty_at_their_resets_and_stay_ahead() {
        for t in [0.0, 3_600.0, 5.0 * 3_600.0, 30.0 * 3_600.0, 9.0 * 86_400.0] {
            for (_, limits) in limits(ORIGIN, t) {
                for window in limits.windows {
                    assert!(window.resets_at.expect("a reset") > ORIGIN + t * 1000.0);
                    assert!((0.0..=100.0).contains(&window.used_percent), "{window:?}");
                }
            }
        }
    }

    #[test]
    fn thirty_days_of_every_model() {
        let usage = usage(ORIGIN, 0.0);
        assert_eq!(usage.entries.len(), 30 * MODELS.len());
        let later = usage_today(&super::usage(ORIGIN, 600.0));
        assert!(later > usage_today(&usage), "today grows");
    }

    fn usage_today(usage: &UsageSnapshot) -> f64 {
        let today = local_day(ORIGIN);
        usage
            .entries
            .iter()
            .filter(|entry| entry.day == today)
            .map(|entry| entry.counts.cache_read)
            .sum()
    }
}
