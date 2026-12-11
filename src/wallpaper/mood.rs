use crate::core::jsmath::exp;
use crate::core::num::{js_max, js_min};
use crate::core::time::local;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mood {
    pub daylight: f64,
    pub rain: f64,
    pub warmth: f64,
}

/// `auto` follows the clock and the weather.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MoodSetting {
    Auto,
    Day,
    Night,
    Rain,
}

impl MoodSetting {
    pub const ALL: [MoodSetting; 4] = [
        MoodSetting::Auto,
        MoodSetting::Day,
        MoodSetting::Night,
        MoodSetting::Rain,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MoodSetting::Auto => "auto",
            MoodSetting::Day => "day",
            MoodSetting::Night => "night",
            MoodSetting::Rain => "rain",
        }
    }

    pub fn from_name(name: &str) -> Option<MoodSetting> {
        MoodSetting::ALL
            .into_iter()
            .find(|setting| setting.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weather {
    Rain,
    Snow,
}

struct Span {
    from: f64,
    to: f64,
}

const DAWN: Span = Span { from: 5.0, to: 8.0 };
const DUSK: Span = Span {
    from: 18.0,
    to: 21.0,
};
const FADE_MS: f64 = 650.0;

fn clamp(value: f64) -> f64 {
    js_max(0.0, js_min(1.0, value))
}

fn ramp(value: f64, span: &Span) -> f64 {
    clamp((value - span.from) / (span.to - span.from))
}

/// 0 in light brighter than `from`, rising to 1 in full dark.
pub fn darkness(mood: &Mood, from: f64) -> f64 {
    clamp((from - mood.daylight) / from)
}

pub struct ClockLight {
    pub daylight: f64,
    pub warmth: f64,
}

pub fn clock_light(hour: f64) -> ClockLight {
    let daylight = if hour < 12.0 {
        ramp(hour, &DAWN)
    } else {
        1.0 - ramp(hour, &DUSK)
    };
    ClockLight {
        daylight,
        warmth: 1.0 - (daylight * 2.0 - 1.0).abs(),
    }
}

/// `date` is epoch ms; an invalid date has NaN hours, as in JS.
pub fn target_mood(setting: MoodSetting, date: f64) -> Mood {
    match setting {
        MoodSetting::Day => Mood {
            daylight: 1.0,
            rain: 0.0,
            warmth: 0.0,
        },
        MoodSetting::Night => Mood {
            daylight: 0.0,
            rain: 0.0,
            warmth: 0.0,
        },
        MoodSetting::Auto | MoodSetting::Rain => {
            let hour = local(date).map_or(f64::NAN, |time| {
                f64::from(time.hours) + f64::from(time.minutes) / 60.0
            });
            let light = clock_light(hour);
            Mood {
                daylight: light.daylight,
                rain: if setting == MoodSetting::Rain {
                    1.0
                } else {
                    0.0
                },
                warmth: light.warmth,
            }
        }
    }
}

pub fn ease_mood(current: Mood, target: Mood, delta_ms: f64) -> Mood {
    let share = 1.0 - exp(-js_max(0.0, delta_ms) / FADE_MS);
    let step = |from: f64, to: f64| from + (to - from) * share;
    Mood {
        daylight: step(current.daylight, target.daylight),
        rain: step(current.rain, target.rain),
        warmth: step(current.warmth, target.warmth),
    }
}

pub fn mood_name(setting: MoodSetting, mood: Mood, hour: f64, weather: Weather) -> String {
    match setting {
        MoodSetting::Rain => match weather {
            Weather::Rain => "rain",
            Weather::Snow => "snow",
        }
        .to_string(),
        MoodSetting::Day | MoodSetting::Night => setting.as_str().to_string(),
        MoodSetting::Auto if mood.daylight >= 0.75 => "auto · day".to_string(),
        MoodSetting::Auto if mood.daylight <= 0.25 => "auto · night".to_string(),
        MoodSetting::Auto if hour < 12.0 => "auto · dawn".to_string(),
        MoodSetting::Auto => "auto · dusk".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::local_time;

    fn at(hour: f64) -> f64 {
        local_time(2026.0, 11.0, 9.0, hour, 0.0, 0.0, 0.0)
    }

    fn mood(daylight: f64, rain: f64, warmth: f64) -> Mood {
        Mood {
            daylight,
            rain,
            warmth,
        }
    }

    #[test]
    fn the_clock_gives_full_light_at_noon_and_none_at_2am() {
        assert_eq!(clock_light(13.0).daylight, 1.0);
        assert_eq!(clock_light(2.0).daylight, 0.0);
        assert_eq!(clock_light(13.0).warmth, 0.0);
    }

    #[test]
    fn dawn_and_dusk_sit_between_warmest_halfway() {
        let dawn = clock_light(6.5);
        assert!(dawn.daylight > 0.0 && dawn.daylight < 1.0);
        assert!(dawn.warmth > 0.5);
        assert!(clock_light(19.5).warmth > 0.5);
    }

    #[test]
    fn day_and_night_pin_the_light_rain_keeps_the_clocks() {
        assert_eq!(target_mood(MoodSetting::Day, at(2.0)), mood(1.0, 0.0, 0.0));
        assert_eq!(
            target_mood(MoodSetting::Night, at(12.0)),
            mood(0.0, 0.0, 0.0)
        );
        assert_eq!(
            target_mood(MoodSetting::Rain, at(12.0)),
            mood(1.0, 1.0, 0.0)
        );
        assert_eq!(target_mood(MoodSetting::Auto, at(2.0)).daylight, 0.0);
    }

    #[test]
    fn a_mood_change_has_mostly_faded_in_after_two_seconds() {
        let from = mood(0.0, 0.0, 0.0);
        let to = mood(1.0, 1.0, 0.0);
        let half = ease_mood(from, to, 500.0);
        assert!(half.daylight > 0.2 && half.daylight < 0.9);
        assert!(ease_mood(from, to, 2000.0).rain >= 0.95);
    }

    #[test]
    fn negative_delta_does_not_move_the_mood() {
        let from = mood(0.25, 0.5, 0.1);
        assert_eq!(ease_mood(from, mood(1.0, 1.0, 1.0), -50.0), from);
    }

    #[test]
    fn nan_hour_stays_nan() {
        assert!(clock_light(f64::NAN).daylight.is_nan());
        assert!(target_mood(MoodSetting::Auto, f64::NAN).daylight.is_nan());
    }

    #[test]
    fn mood_names_follow_the_light() {
        let name = |setting, daylight, hour| {
            mood_name(setting, mood(daylight, 0.0, 0.0), hour, Weather::Rain)
        };
        assert_eq!(name(MoodSetting::Auto, 0.9, 13.0), "auto · day");
        assert_eq!(name(MoodSetting::Auto, 0.1, 2.0), "auto · night");
        assert_eq!(name(MoodSetting::Auto, 0.5, 6.0), "auto · dawn");
        assert_eq!(name(MoodSetting::Auto, 0.5, 19.0), "auto · dusk");
        assert_eq!(name(MoodSetting::Night, 0.9, 13.0), "night");
        assert_eq!(
            mood_name(MoodSetting::Rain, mood(0.5, 0.0, 0.0), 6.0, Weather::Snow),
            "snow"
        );
        assert_eq!(name(MoodSetting::Rain, 0.5, 6.0), "rain");
    }

    #[test]
    fn darkness_rises_to_one_in_full_dark() {
        assert_eq!(darkness(&mood(1.0, 0.0, 0.0), 0.5), 0.0);
        assert_eq!(darkness(&mood(0.0, 0.0, 0.0), 0.5), 1.0);
        assert_eq!(darkness(&mood(0.25, 0.0, 0.0), 0.5), 0.5);
    }
}
