use crate::core::num::{js_max, js_number_string, js_round, to_fixed};

const TOKEN_UNITS: [(f64, &str); 3] = [(1e9, "B"), (1e6, "M"), (1e3, "K")];

pub fn compact_tokens(n: f64) -> String {
    match TOKEN_UNITS.iter().find(|(size, _)| n >= *size) {
        None => js_number_string(js_round(n)),
        Some((size, suffix)) => {
            let value = n / size;
            format!(
                "{}{suffix}",
                to_fixed(value, if value >= 100.0 { 0 } else { 1 })
            )
        }
    }
}

fn dollars(usd: f64) -> String {
    if usd >= 1000.0 {
        format!("${}K", to_fixed(usd / 1000.0, 1))
    } else if usd >= 100.0 {
        format!("${}", js_number_string(js_round(usd)))
    } else {
        format!("${}", to_fixed(usd, 2))
    }
}

/// `+?` marks a total that leaves out models without a price.
pub fn money(usd: f64, unpriced: bool) -> String {
    if !unpriced {
        dollars(usd)
    } else if usd > 0.0 {
        format!("{}+?", dollars(usd))
    } else {
        "$?".to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Danger,
}

pub fn meter_tone(used_percent: f64) -> Tone {
    if used_percent > 90.0 {
        Tone::Danger
    } else if used_percent >= 70.0 {
        Tone::Warn
    } else {
        Tone::Ok
    }
}

const BYTE_UNITS: [&str; 5] = ["B", "K", "M", "G", "T"];

pub fn compact_bytes(bytes: f64) -> String {
    let mut value = js_max(0.0, bytes);
    let mut unit = 0;
    while value >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let digits = if unit > 0 && value < 10.0 { 1 } else { 0 };
    format!("{}{}", to_fixed(value, digits), BYTE_UNITS[unit])
}

pub fn age_text(ms: f64) -> String {
    let minutes = (ms / 60_000.0).floor();
    if minutes < 1.0 {
        return "just now".to_string();
    }
    if minutes < 60.0 {
        return format!("{}m ago", js_number_string(minutes));
    }
    let hours = (minutes / 60.0).floor();
    if hours < 48.0 {
        return format!("{}h ago", js_number_string(hours));
    }
    format!("{}d ago", js_number_string((hours / 24.0).floor()))
}

/// The two largest units of an uptime in seconds.
pub fn uptime_text(seconds: f64) -> String {
    let minutes = (seconds / 60.0).floor();
    let hours = (minutes / 60.0).floor();
    let days = (hours / 24.0).floor();
    if days > 0.0 {
        format!(
            "{}d {}h",
            js_number_string(days),
            js_number_string(hours % 24.0)
        )
    } else if hours > 0.0 {
        format!(
            "{}h {}m",
            js_number_string(hours),
            js_number_string(minutes % 60.0)
        )
    } else {
        format!("{}m", js_number_string(minutes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_tokens() {
        assert_eq!(super::compact_tokens(999.0), "999");
        assert_eq!(super::compact_tokens(1234.0), "1.2K");
        assert_eq!(super::compact_tokens(360_000.0), "360K");
        assert_eq!(super::compact_tokens(1_200_000.0), "1.2M");
        assert_eq!(super::compact_tokens(18_400_000.0), "18.4M");
        assert_eq!(super::compact_tokens(2_100_000_000.0), "2.1B");
    }

    #[test]
    fn money() {
        assert_eq!(super::money(3.4, false), "$3.40");
        assert_eq!(super::money(412.3, false), "$412");
        assert_eq!(super::money(12_345.0, false), "$12.3K");
        assert_eq!(super::money(3.4, true), "$3.40+?");
        assert_eq!(super::money(0.0, true), "$?");
    }

    #[test]
    fn meter_tone() {
        assert_eq!(super::meter_tone(69.9), Tone::Ok);
        assert_eq!(super::meter_tone(70.0), Tone::Warn);
        assert_eq!(super::meter_tone(90.0), Tone::Warn);
        assert_eq!(super::meter_tone(90.1), Tone::Danger);
    }

    #[test]
    fn compact_bytes() {
        assert_eq!(super::compact_bytes(500.0), "500B");
        assert_eq!(super::compact_bytes(80.0 * 1024.0), "80K");
        assert_eq!(super::compact_bytes(1.2 * 1024.0 * 1024.0), "1.2M");
        assert_eq!(super::compact_bytes(14.2 * 1024f64.powi(3)), "14G");
        assert_eq!(super::compact_bytes(1.5 * 1024f64.powi(4)), "1.5T");
    }

    #[test]
    fn age_text() {
        assert_eq!(super::age_text(30_000.0), "just now");
        assert_eq!(super::age_text(17.0 * 60_000.0), "17m ago");
        assert_eq!(super::age_text(3.0 * 3_600_000.0), "3h ago");
        assert_eq!(super::age_text(50.0 * 3_600_000.0), "2d ago");
    }

    #[test]
    fn uptime_text_shows_the_two_largest_units() {
        assert_eq!(
            uptime_text(7.0 * 86_400.0 + 4.0 * 3_600.0 + 59.0 * 60.0),
            "7d 4h"
        );
        assert_eq!(uptime_text(3.0 * 3_600.0 + 5.0 * 60.0), "3h 5m");
        assert_eq!(uptime_text(42.0 * 60.0 + 10.0), "42m");
    }

    #[test]
    fn edge_values_match_node() {
        assert_eq!(super::compact_tokens(f64::NAN), "NaN");
        assert_eq!(super::compact_tokens(999.5), "1000");
        assert_eq!(super::compact_tokens(99_950.0), "100.0K");
        assert_eq!(super::compact_tokens(99_950_000.0), "100.0M");
        assert_eq!(super::compact_bytes(f64::NAN), "NaNB");
        assert_eq!(super::compact_bytes(-5.0), "0B");
        assert_eq!(super::compact_bytes(1023.6), "1024B");
        assert_eq!(super::compact_bytes(10239.0), "10.0K");
        assert_eq!(super::money(f64::NAN, false), "$NaN");
        assert_eq!(super::money(999.995, false), "$1000");
        assert_eq!(super::money(99.995, false), "$100.00");
        assert_eq!(super::money(-3.0, true), "$?");
        assert_eq!(super::age_text(f64::NAN), "NaNd ago");
        assert_eq!(super::age_text(-1.0), "just now");
        assert_eq!(uptime_text(f64::NAN), "NaNm");
        assert_eq!(uptime_text(59.9), "0m");
    }
}
