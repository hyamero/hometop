use crate::core::num::js_trim;
use crate::core::time::{local, local_day};

/// Who the dashboard greets: a name set by hand, else the macOS account.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Owner {
    #[serde(rename = "override")]
    pub override_name: Option<String>,
    pub account: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Early,
    Morning,
    Afternoon,
    Evening,
    Late,
}

impl Period {
    fn as_str(self) -> &'static str {
        match self {
            Period::Early => "early",
            Period::Morning => "morning",
            Period::Afternoon => "afternoon",
            Period::Evening => "evening",
            Period::Late => "late",
        }
    }

    fn phrases(self) -> &'static [&'static str] {
        match self {
            Period::Early => &["good morning, {name}", "early start, {name}"],
            Period::Morning => &["good morning, {name}", "morning, {name}"],
            Period::Afternoon => &["good afternoon, {name}", "afternoon, {name}", "hey, {name}"],
            Period::Evening => &["good evening, {name}", "evening, {name}"],
            Period::Late => &["still up, {name}?", "working late, {name}?"],
        }
    }
}

const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];
const DAYS_WORTH_NAMING: [usize; 3] = [0, 5, 6];

pub fn period_of(now: f64) -> Period {
    match local(now).map(|time| time.hours) {
        Some(5..=7) => Period::Early,
        Some(8..=11) => Period::Morning,
        Some(12..=17) => Period::Afternoon,
        Some(18..=22) => Period::Evening,
        _ => Period::Late,
    }
}

pub fn phrases_for(now: f64) -> Vec<String> {
    let period = period_of(now);
    let mut phrases: Vec<String> = period
        .phrases()
        .iter()
        .map(|phrase| phrase.to_string())
        .collect();
    if let Some(day) = local(now).map(|time| time.weekday)
        && period != Period::Late
        && DAYS_WORTH_NAMING.contains(&day)
    {
        phrases.push(format!("happy {}, {{name}}", WEEKDAYS[day]));
    }
    phrases
}

/// FNV-1a over the first UTF-16 unit of each character: the hash the golden screens' greetings were
/// picked with.
fn hash(text: &str) -> u32 {
    let mut value = 2_166_136_261u32 as i32;
    for c in text.chars() {
        let mut units = [0u16; 2];
        let unit = c.encode_utf16(&mut units)[0];
        value = (value ^ i32::from(unit)).wrapping_mul(16_777_619);
    }
    value as u32
}

/// `text.replace(pattern, replacement)` with a string pattern, including its `$$`, `$&`, `` $` `` and `$'`.
fn replace_first(text: &str, pattern: &str, replacement: &str) -> String {
    let Some(at) = text.find(pattern) else {
        return text.to_string();
    };
    let (before, after) = (&text[..at], &text[at + pattern.len()..]);
    let mut out = String::from(before);
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        let substitution = match (c, chars.peek()) {
            ('$', Some('$')) => Some("$"),
            ('$', Some('&')) => Some(pattern),
            ('$', Some('`')) => Some(before),
            ('$', Some('\'')) => Some(after),
            _ => None,
        };
        match substitution {
            Some(text) => {
                out.push_str(text);
                chars.next();
            }
            None => out.push(c),
        }
    }
    out.push_str(after);
    out
}

/// One phrase per period per day, so the greeting holds still until the time of day turns.
pub fn greeting(now: f64, name: &str) -> String {
    let phrases = phrases_for(now);
    let key = format!("{}:{}", local_day(now), period_of(now).as_str());
    let phrase = phrases
        .get(hash(&key) as usize % phrases.len())
        .map_or("hello, {name}", String::as_str);
    replace_first(phrase, "{name}", name)
}

pub fn display_name(owner: &Owner, github_login: Option<&str>) -> Option<String> {
    [
        owner.override_name.as_deref().map(js_trim),
        github_login,
        Some(owner.account.as_str()),
    ]
    .into_iter()
    .flatten()
    .find(|name| !name.is_empty())
    .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::local_time;

    fn on(day: f64, hour: f64) -> f64 {
        local_time(2026.0, 11.0, day, hour, 30.0, 0.0, 0.0)
    }

    fn at(hour: f64) -> f64 {
        on(9.0, hour)
    }

    #[test]
    fn the_time_of_day_picks_the_period() {
        assert_eq!(period_of(at(4.0)), Period::Late);
        assert_eq!(period_of(at(5.0)), Period::Early);
        assert_eq!(period_of(at(8.0)), Period::Morning);
        assert_eq!(period_of(at(12.0)), Period::Afternoon);
        assert_eq!(period_of(at(18.0)), Period::Evening);
        assert_eq!(period_of(at(23.0)), Period::Late);
        assert_eq!(period_of(f64::NAN), Period::Late);
    }

    #[test]
    fn only_fridays_and_weekends_are_named_and_never_late_at_night() {
        assert!(
            !phrases_for(on(9.0, 19.0))
                .iter()
                .any(|phrase| phrase.contains("wednesday"))
        );
        assert!(
            phrases_for(on(11.0, 19.0))
                .iter()
                .any(|phrase| phrase == "happy friday, {name}")
        );
        assert!(
            !phrases_for(on(11.0, 23.0))
                .iter()
                .any(|phrase| phrase.contains("friday"))
        );
    }

    #[test]
    fn display_name_prefers_the_override_then_the_github_login_then_the_account() {
        let owner = |override_name: Option<&str>, account: &str| Owner {
            override_name: override_name.map(str::to_string),
            account: account.to_string(),
        };
        assert_eq!(
            display_name(&owner(Some("Dale"), "hyamero-mac"), Some("hyamero")).as_deref(),
            Some("Dale")
        );
        assert_eq!(
            display_name(&owner(Some("  "), "hyamero-mac"), Some("hyamero")).as_deref(),
            Some("hyamero")
        );
        assert_eq!(
            display_name(&owner(None, "hyamero-mac"), None).as_deref(),
            Some("hyamero-mac")
        );
        assert_eq!(display_name(&owner(None, ""), None), None);
        assert_eq!(display_name(&owner(Some("\u{FEFF}"), ""), Some("")), None);
    }

    #[test]
    fn greetings_match_node_over_a_fortnight() {
        let node = [
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "afternoon, octo",
            "evening, octo",
            "still up, octo?",
            "early start, octo",
            "good morning, octo",
            "afternoon, octo",
            "good evening, octo",
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "hey, octo",
            "evening, octo",
            "still up, octo?",
            "good morning, octo",
            "happy friday, octo",
            "hey, octo",
            "evening, octo",
            "working late, octo?",
            "good morning, octo",
            "good morning, octo",
            "afternoon, octo",
            "good evening, octo",
            "still up, octo?",
            "early start, octo",
            "happy sunday, octo",
            "good afternoon, octo",
            "good evening, octo",
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "afternoon, octo",
            "evening, octo",
            "still up, octo?",
            "early start, octo",
            "good morning, octo",
            "good afternoon, octo",
            "good evening, octo",
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "good afternoon, octo",
            "evening, octo",
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "hey, octo",
            "evening, octo",
            "still up, octo?",
            "good morning, octo",
            "morning, octo",
            "good afternoon, octo",
            "good evening, octo",
            "working late, octo?",
            "happy saturday, octo",
            "good morning, octo",
            "afternoon, octo",
            "good evening, octo",
            "still up, octo?",
            "good morning, octo",
            "morning, octo",
            "hey, octo",
            "happy sunday, octo",
            "working late, octo?",
            "good morning, octo",
            "morning, octo",
            "good afternoon, octo",
            "evening, octo",
        ];
        let mut ours = Vec::new();
        for day in 1..=14 {
            for hour in [3.0, 6.0, 10.0, 15.0, 20.0] {
                ours.push(greeting(
                    local_time(2026.0, 11.0, day as f64, hour, 0.0, 0.0, 0.0),
                    "octo",
                ));
            }
        }
        assert_eq!(ours, node);
    }

    #[test]
    fn the_name_goes_in_like_string_replace() {
        assert_eq!(
            greeting(
                local_time(2026.0, 11.0, 9.0, 19.0, 0.0, 0.0, 0.0),
                "a$&b$$c$'d$`e"
            ),
            "evening, a{name}b$cdevening, e"
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        const HOUR: f64 = 3_600_000.0;

        proptest! {
            #[test]
            fn a_greeting_is_one_of_its_periods_phrases_and_holds_until_the_period_turns(
                hours in 0u32..24 * 366 * 3,
                later in 0u32..6 * 60,
                name in "[a-zA-Zé ]{1,8}",
            ) {
                let now = 1_767_225_600_000.0 + f64::from(hours) * HOUR;
                let phrases = phrases_for(now);
                let said = greeting(now, &name);
                prop_assert!(
                    phrases.iter().any(|phrase| phrase.replacen("{name}", &name, 1) == said),
                    "{said:?} is none of {phrases:?}"
                );

                let time = local(now).expect("a valid instant");
                let named: Vec<&str> = WEEKDAYS
                    .iter()
                    .copied()
                    .filter(|day| phrases.iter().any(|phrase| phrase.contains(day)))
                    .collect();
                let worth_naming = period_of(now) != Period::Late && DAYS_WORTH_NAMING.contains(&time.weekday);
                let today: &[&str] = if worth_naming { &[WEEKDAYS[time.weekday]] } else { &[] };
                prop_assert_eq!(named, today);

                let soon = now + f64::from(later) * 60_000.0;
                if local_day(soon) == local_day(now) && period_of(soon) == period_of(now) {
                    prop_assert_eq!(said, greeting(soon, &name));
                }
            }
        }
    }
}
