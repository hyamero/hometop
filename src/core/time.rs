//! JavaScript `Date` semantics: local time from the system zone, `new Date(y, m, d)` normalising out-of-range
//! fields, and `Date.parse`. Times are epoch milliseconds as `f64`, NaN for an invalid date.

use crate::core::num::{js_number_string, js_to_number, js_trim, pad_start};

#[cfg(any(windows, test))]
mod windows_zone;

const MS_PER_DAY: f64 = 86_400_000.0;
const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const MAX_TIME: f64 = 8.64e15;
/// FILETIME's 100 ns ticks from 1601-01-01 to the Unix epoch.
const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
const FILETIME_TICKS_PER_MS: f64 = 10_000.0;

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const WEEKDAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
pub const MONTH_NAMES: [&str; 12] = [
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

pub trait Zone {
    /// Local time minus UTC at this instant.
    fn offset_ms(&self, utc_ms: f64) -> f64;
}

/// The machine's zone: on Unix the one `localtime_r` uses (`TZ`, else `/etc/localtime`), on Windows the
/// time-zone rules the system sets.
pub struct SystemZone;

#[cfg(unix)]
impl Zone for SystemZone {
    fn offset_ms(&self, utc_ms: f64) -> f64 {
        let seconds = (utc_ms / 1000.0).floor() as i64;
        // SAFETY: `tm` is plain data that `localtime_r` fills in; both pointers are valid for the call.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&seconds, &mut tm).is_null() {
                0.0
            } else {
                tm.tm_gmtoff as f64 * 1000.0
            }
        }
    }
}

#[cfg(windows)]
impl Zone for SystemZone {
    fn offset_ms(&self, utc_ms: f64) -> f64 {
        windows_zone::system_offset_ms(utc_ms)
    }
}

/// The fields `Date`'s local getters return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i64,
    /// 0 for January.
    pub month: usize,
    pub date: u32,
    /// 0 for Sunday.
    pub weekday: usize,
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub millis: u32,
}

fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > MAX_TIME {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = i64::from(if month > 2 { month - 3 } else { month + 9 });
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A Windows FILETIME (100 ns ticks since 1601) as epoch ms; one at or before 1970 reads 0, an
/// unknown start as on Linux.
pub fn filetime_ms(ticks: u64) -> f64 {
    ticks
        .checked_sub(FILETIME_UNIX_EPOCH)
        .map_or(0.0, |since_epoch| {
            since_epoch as f64 / FILETIME_TICKS_PER_MS
        })
}

fn local_in(zone: &dyn Zone, ms: f64) -> Option<Local> {
    let t = time_clip(ms);
    if t.is_nan() {
        return None;
    }
    let local = t + zone.offset_ms(t);
    let days = (local / MS_PER_DAY).floor();
    let in_day = (local - days * MS_PER_DAY) as u32;
    let (year, month, date) = civil_from_days(days as i64);
    Some(Local {
        year,
        month: month as usize - 1,
        date,
        weekday: (days as i64 + 4).rem_euclid(7) as usize,
        hours: in_day / 3_600_000,
        minutes: in_day / 60_000 % 60,
        seconds: in_day / 1000 % 60,
        millis: in_day % 1000,
    })
}

/// `new Date(ms)` read through the local getters; `None` for an invalid date.
pub fn local(ms: f64) -> Option<Local> {
    local_in(&SystemZone, ms)
}

fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !(year.is_finite() && month.is_finite() && date.is_finite()) {
        return f64::NAN;
    }
    let (year, month, date) = (year.trunc(), month.trunc(), date.trunc());
    let whole_year = year + (month / 12.0).floor();
    // Far outside the ±275,760 years a Date can hold, so TimeClip would reject it anyway.
    if whole_year.abs() > 400_000.0 {
        return f64::NAN;
    }
    days_from_civil(whole_year as i64, month.rem_euclid(12.0) as u32 + 1, 1) as f64 + date - 1.0
}

fn make_time(hours: f64, minutes: f64, seconds: f64, ms: f64) -> f64 {
    if !(hours.is_finite() && minutes.is_finite() && seconds.is_finite() && ms.is_finite()) {
        return f64::NAN;
    }
    hours.trunc() * HOUR + minutes.trunc() * MINUTE + seconds.trunc() * 1000.0 + ms.trunc()
}

fn make_date(day: f64, time: f64) -> f64 {
    let date = day * MS_PER_DAY + time;
    if date.is_finite() { date } else { f64::NAN }
}

/// Local wall-clock ms to UTC: a repeated hour takes its earlier instant, and a skipped one is read with the
/// offset from before the jump, so a DST-gap midnight lands at 01:00.
fn to_utc_in(zone: &dyn Zone, local: f64) -> f64 {
    if !local.is_finite() {
        return f64::NAN;
    }
    let before = zone.offset_ms(local - MS_PER_DAY);
    let after = zone.offset_ms(local + MS_PER_DAY);
    if before == after {
        return local - before;
    }
    let (earlier, later) = (local - before, local - after);
    match (
        zone.offset_ms(earlier) == before,
        zone.offset_ms(later) == after,
    ) {
        (true, true) => earlier.min(later),
        (false, true) => later,
        _ => earlier,
    }
}

fn local_time_in(
    zone: &dyn Zone,
    [year, month, day, hours, minutes, seconds, ms]: [f64; 7],
) -> f64 {
    let full_year = if !year.is_nan() && (0.0..=99.0).contains(&year.trunc()) {
        1900.0 + year.trunc()
    } else {
        year
    };
    let local = make_date(
        make_day(full_year, month, day),
        make_time(hours, minutes, seconds, ms),
    );
    time_clip(to_utc_in(zone, local))
}

/// `new Date(year, month, day, hours, minutes, seconds, ms).getTime()`, month 0-based.
pub fn local_time(
    year: f64,
    month: f64,
    day: f64,
    hours: f64,
    minutes: f64,
    seconds: f64,
    ms: f64,
) -> f64 {
    local_time_in(&SystemZone, [year, month, day, hours, minutes, seconds, ms])
}

/// `new Date(year, month, day).getTime()`, month 0-based.
pub fn local_date(year: f64, month: f64, day: f64) -> f64 {
    local_time(year, month, day, 0.0, 0.0, 0.0, 0.0)
}

fn pad(n: f64) -> String {
    pad_start(&js_number_string(n), 2, "0")
}

fn number_or_nan(value: Option<i64>) -> f64 {
    value.map_or(f64::NAN, |n| n as f64)
}

/// The `YYYY-MM-DD` key of the local day.
pub fn local_day(ms: f64) -> String {
    let local = local(ms);
    format!(
        "{}-{}-{}",
        js_number_string(number_or_nan(local.map(|l| l.year))),
        pad(number_or_nan(local.map(|l| l.month as i64 + 1))),
        pad(number_or_nan(local.map(|l| i64::from(l.date))))
    )
}

/// `dayKey.split("-").map(Number)`.
pub(crate) fn day_parts(day_key: &str) -> (f64, Option<f64>, Option<f64>) {
    let mut parts = day_key.split('-').map(js_to_number);
    (parts.next().unwrap_or(f64::NAN), parts.next(), parts.next())
}

pub fn day_offset(day_key: &str, days: i64) -> String {
    let (year, month, date) = day_parts(day_key);
    local_day(local_date(
        year,
        month.unwrap_or(1.0) - 1.0,
        date.unwrap_or(1.0) + days as f64,
    ))
}

fn month_at(index: f64) -> Option<&'static str> {
    (index >= 0.0 && index.fract() == 0.0)
        .then(|| MONTHS.get(index as usize).copied())
        .flatten()
}

pub fn format_reset(now: f64, resets_at: Option<f64>) -> String {
    let Some(resets_at) = resets_at else {
        return String::new();
    };
    let left = resets_at - now;
    if left <= 0.0 {
        return "now".to_string();
    }
    if left < HOUR {
        return format!("{}m", js_number_string((left / MINUTE).floor()));
    }
    if left < 24.0 * HOUR {
        return format!(
            "{}h{}m",
            js_number_string((left / HOUR).floor()),
            pad(((left % HOUR) / MINUTE).floor())
        );
    }
    let local = local(resets_at);
    if left < 7.0 * 24.0 * HOUR {
        return weekday_name(resets_at).to_string();
    }
    format!(
        "{} {}",
        js_number_string(number_or_nan(local.map(|l| i64::from(l.date)))),
        local.map_or("undefined", |l| MONTHS[l.month])
    )
}

pub fn weekday_name(ms: f64) -> &'static str {
    local(ms).map_or("", |l| WEEKDAYS[l.weekday])
}

pub fn month_name(ms: f64) -> &'static str {
    local(ms).map_or("", |l| MONTHS[l.month])
}

pub fn month_of_day(day_key: &str) -> Option<&'static str> {
    let (_, month, _) = day_parts(day_key);
    month_at(month? - 1.0)
}

/// `27 Dec`: `format_day` without the year.
pub fn short_day(day_key: &str) -> String {
    let (_, _, date) = day_parts(day_key);
    format!(
        "{} {}",
        date.map_or_else(|| "undefined".to_string(), js_number_string),
        month_of_day(day_key).unwrap_or("undefined")
    )
}

pub fn format_day(day_key: &str) -> String {
    let (year, month, date) = day_parts(day_key);
    format!(
        "{} {} {}",
        date.map_or_else(|| "undefined".to_string(), js_number_string),
        month_at(month.unwrap_or(1.0) - 1.0).unwrap_or("undefined"),
        js_number_string(year)
    )
}

/// `Date.parse`: V8's ISO path in full, and of its legacy fallback only `YYYY-M-D[ H:M[:S[.f]]][ zone]`,
/// which is all a log or API timestamp has been seen to need. Other legacy forms give NaN.
pub fn js_date_parse(text: &str) -> f64 {
    parse_in(&SystemZone, text)
}

struct Fields {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    ms: i64,
    /// Minutes east of UTC; `None` means local time.
    offset: Option<i64>,
}

impl Fields {
    fn time(&self, zone: &dyn Zone) -> f64 {
        let day = make_day(self.year as f64, (self.month - 1) as f64, self.day as f64);
        let date = make_date(
            day,
            make_time(
                self.hour as f64,
                self.minute as f64,
                self.second as f64,
                self.ms as f64,
            ),
        );
        time_clip(match self.offset {
            Some(offset) => date - offset as f64 * MINUTE,
            None => to_utc_in(zone, date),
        })
    }
}

enum Iso {
    Parsed(Fields),
    Invalid,
    Legacy,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    /// A run of ASCII digits: its value (saturating) and how many digits it had.
    fn number(&mut self) -> (i64, usize, &[u8]) {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        let digits = &self.bytes[start..self.at];
        let value = digits.iter().fold(0i64, |value, digit| {
            value
                .saturating_mul(10)
                .saturating_add(i64::from(digit - b'0'))
        });
        (value, digits.len(), digits)
    }

    fn at_end(&self) -> bool {
        self.at == self.bytes.len()
    }

    /// The single-letter word `letter`, as V8's scanner reads a run of letters as one word.
    fn eat_letter(&mut self, letter: u8) -> bool {
        let is_word = self
            .peek()
            .is_some_and(|byte| byte.eq_ignore_ascii_case(&letter))
            && !self
                .bytes
                .get(self.at + 1)
                .is_some_and(|next| next.is_ascii_alphabetic() || *next >= 0x80);
        if is_word {
            self.at += 1;
        }
        is_word
    }
}

/// The first three digits of a fraction, as milliseconds.
fn millis(digits: &[u8]) -> i64 {
    (0..3).fold(0, |ms, index| {
        ms * 10 + digits.get(index).map_or(0, |digit| i64::from(digit - b'0'))
    })
}

fn parse_in(zone: &dyn Zone, text: &str) -> f64 {
    match iso(text) {
        Iso::Parsed(fields) => fields.time(zone),
        Iso::Invalid => f64::NAN,
        Iso::Legacy => legacy(text).map_or(f64::NAN, |fields| fields.time(zone)),
    }
}

/// V8's `ParseES5DateTime`: `Legacy` where it hands over to the legacy parser, `Invalid` where it gives up.
fn iso(text: &str) -> Iso {
    let mut cursor = Cursor {
        bytes: text.as_bytes(),
        at: 0,
    };
    let year = match cursor.peek() {
        Some(sign @ (b'+' | b'-')) => {
            cursor.at += 1;
            let (value, len, _) = cursor.number();
            if len != 6 || (sign == b'-' && value == 0) {
                return Iso::Legacy;
            }
            if sign == b'-' { -value } else { value }
        }
        _ => {
            let (value, len, _) = cursor.number();
            if len != 4 {
                return Iso::Legacy;
            }
            value
        }
    };
    let mut fields = Fields {
        year,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        ms: 0,
        offset: None,
    };
    if cursor.eat(b'-') {
        let (month, len, _) = cursor.number();
        if len != 2 || !(1..=12).contains(&month) {
            return Iso::Legacy;
        }
        fields.month = month;
        if cursor.eat(b'-') {
            let (day, len, _) = cursor.number();
            if len != 2 || !(1..=31).contains(&day) {
                return Iso::Legacy;
            }
            fields.day = day;
        }
    }
    if cursor.at_end() {
        fields.offset = Some(0);
        return Iso::Parsed(fields);
    }
    if !cursor.eat_letter(b't') {
        return Iso::Legacy;
    }
    let (hour, len, _) = cursor.number();
    if len != 2 || hour > 24 {
        return Iso::Invalid;
    }
    let hour_is_24 = hour == 24;
    fields.hour = hour;
    if !cursor.eat(b':') {
        return Iso::Invalid;
    }
    let (minute, len, _) = cursor.number();
    if len != 2 || minute > 59 || (hour_is_24 && minute > 0) {
        return Iso::Invalid;
    }
    fields.minute = minute;
    if cursor.eat(b':') {
        let (second, len, _) = cursor.number();
        if len != 2 || second > 59 || (hour_is_24 && second > 0) {
            return Iso::Invalid;
        }
        fields.second = second;
        if cursor.eat(b'.') {
            let (value, len, digits) = cursor.number();
            if len == 0 || (hour_is_24 && value > 0) {
                return Iso::Invalid;
            }
            fields.ms = millis(digits);
        }
    }
    if cursor.eat_letter(b'z') {
        fields.offset = Some(0);
    } else if let Some(sign @ (b'+' | b'-')) = cursor.peek() {
        cursor.at += 1;
        let (value, len, _) = cursor.number();
        let (hours, minutes) = if len == 4 {
            (value / 100, value % 100)
        } else if len == 2 && value <= 23 && cursor.eat(b':') {
            let (minutes, len, _) = cursor.number();
            if len != 2 {
                return Iso::Invalid;
            }
            (value, minutes)
        } else {
            return Iso::Invalid;
        };
        if hours > 23 || minutes > 59 {
            return Iso::Invalid;
        }
        let offset = hours * 60 + minutes;
        fields.offset = Some(if sign == b'-' { -offset } else { offset });
    }
    if !cursor.at_end() {
        return Iso::Invalid;
    }
    Iso::Parsed(fields)
}

fn skip_spaces(cursor: &mut Cursor) -> bool {
    let rest = std::str::from_utf8(&cursor.bytes[cursor.at..]).unwrap_or("");
    let skipped = rest.len() - rest.trim_start_matches(crate::core::num::is_js_space).len();
    cursor.at += skipped;
    skipped > 0
}

/// One or two digits, as the legacy parser takes for month, day and time fields.
fn short_number(cursor: &mut Cursor) -> Option<i64> {
    let (value, len, _) = cursor.number();
    (1..=2).contains(&len).then_some(value)
}

/// The slice of V8's legacy parser that a date with a space before its time, a short month or day, or
/// surrounding spaces falls into. Without a zone it is local time, even when there is no time.
fn legacy(text: &str) -> Option<Fields> {
    let text = js_trim(text);
    let mut cursor = Cursor {
        bytes: text.as_bytes(),
        at: 0,
    };
    let (year, len, _) = cursor.number();
    if len != 4 || !cursor.eat(b'-') {
        return None;
    }
    let month = short_number(&mut cursor).filter(|month| (1..=12).contains(month))?;
    if !cursor.eat(b'-') {
        return None;
    }
    let day = short_number(&mut cursor).filter(|day| (1..=31).contains(day))?;
    let mut fields = Fields {
        year,
        month,
        day,
        hour: 0,
        minute: 0,
        second: 0,
        ms: 0,
        offset: None,
    };
    if cursor.at_end() {
        return Some(fields);
    }
    if !skip_spaces(&mut cursor) {
        return None;
    }
    if cursor.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        fields.hour = short_number(&mut cursor)?;
        if !cursor.eat(b':') {
            return None;
        }
        fields.minute = short_number(&mut cursor)?;
        if cursor.eat(b':') {
            fields.second = short_number(&mut cursor)?;
            if cursor.eat(b'.') {
                let (_, len, digits) = cursor.number();
                if len == 0 {
                    return None;
                }
                fields.ms = millis(digits);
            }
        }
        let past_midnight = fields.minute > 0 || fields.second > 0 || fields.ms > 0;
        if fields.hour > 24
            || fields.minute > 59
            || fields.second > 59
            || (fields.hour == 24 && past_midnight)
        {
            return None;
        }
        skip_spaces(&mut cursor);
    }
    let rest = &text[cursor.at..];
    if rest.is_empty() {
        return Some(fields);
    }
    if ["z", "utc", "gmt"]
        .iter()
        .any(|name| rest.eq_ignore_ascii_case(name))
    {
        fields.offset = Some(0);
        return Some(fields);
    }
    let sign = match cursor.peek()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    cursor.at += 1;
    let (value, len, _) = cursor.number();
    let (hours, minutes) = if len == 4 {
        (value / 100, value % 100)
    } else if (1..=2).contains(&len) && cursor.eat(b':') {
        let (minutes, len, _) = cursor.number();
        if len != 2 {
            return None;
        }
        (value, minutes)
    } else {
        return None;
    };
    if !cursor.at_end() || hours > 24 || minutes > 59 {
        return None;
    }
    fields.offset = Some(sign * (hours * 60 + minutes));
    Some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: f64 = 3_600_000.0;

    /// America/New_York through 2026: EST, then EDT from 8 March 07:00 UTC to 1 November 06:00 UTC.
    struct NewYork2026;

    impl Zone for NewYork2026 {
        fn offset_ms(&self, utc_ms: f64) -> f64 {
            if (1_772_953_200_000.0..1_793_512_800_000.0).contains(&utc_ms) {
                -4.0 * HOUR
            } else {
                -5.0 * HOUR
            }
        }
    }

    fn new_york([year, month, day, hours, minutes]: [f64; 5]) -> f64 {
        local_time_in(&NewYork2026, [year, month, day, hours, minutes, 0.0, 0.0])
    }

    fn at(year: f64, month: f64, day: f64, hours: f64, minutes: f64) -> f64 {
        local_time(year, month, day, hours, minutes, 0.0, 0.0)
    }

    #[test]
    fn format_reset() {
        let now = at(2026.0, 11.0, 9.0, 18.0, 42.0);
        assert_eq!(super::format_reset(now, Some(now - 1000.0)), "now");
        assert_eq!(super::format_reset(now, Some(now + 13.0 * 60_000.0)), "13m");
        assert_eq!(
            super::format_reset(now, Some(now + (2.0 * 60.0 + 13.0) * 60_000.0)),
            "2h13m"
        );
        assert_eq!(
            super::format_reset(now, Some(now + (2.0 * 60.0 + 5.0) * 60_000.0)),
            "2h05m"
        );
        assert_eq!(
            super::format_reset(now, Some(at(2026.0, 11.0, 11.0, 1.0, 0.0))),
            "Fri"
        );
        assert_eq!(
            super::format_reset(now, Some(local_date(2027.0, 0.0, 1.0))),
            "1 Jan"
        );
        assert_eq!(super::format_reset(now, None), "");
        assert_eq!(super::format_reset(0.0, Some(f64::NAN)), "NaN undefined");
    }

    #[test]
    fn local_day_rolls_over_at_local_midnight() {
        assert_eq!(local_day(at(2026.0, 11.0, 9.0, 23.0, 59.0)), "2026-12-09");
        assert_eq!(local_day(at(2026.0, 11.0, 10.0, 0.0, 0.0)), "2026-12-10");
        assert_eq!(day_offset("2026-12-09", -6), "2026-12-03");
        assert_eq!(day_offset("2026-03-01", -1), "2026-02-28");
    }

    #[test]
    fn day_keys_go_through_number_like_0_1_0() {
        assert_eq!(super::format_day("2025-13-01"), "1 undefined 2025");
        assert_eq!(super::format_day("2025"), "undefined Jan 2025");
        assert_eq!(super::format_day("2025-05-05"), "5 May 2025");
        assert_eq!(super::format_day("x-1-2"), "2 Jan NaN");
        assert_eq!(super::format_day("2025-00-01"), "1 undefined 2025");
        assert_eq!(super::format_day(" 2025 - 1 - 0x1f"), "31 Jan 2025");
        assert_eq!(day_offset("2026-12-09", 30), "2027-01-08");
        assert_eq!(day_offset("bad", 1), "NaN-NaN-NaN");
        assert_eq!(day_offset("0099-01-01", 0), "1999-01-01");
        assert_eq!(day_offset("2026-02-30", 0), "2026-03-02");
        assert_eq!(day_offset("2026", 0), "2026-01-01");
    }

    #[test]
    fn local_day_covers_the_js_date_range() {
        assert_eq!(local_day(8.64e15), "275760-09-13");
        assert_eq!(local_day(8.64e15 + 1.0), "NaN-NaN-NaN");
        assert_eq!(local_day(f64::NAN), "NaN-NaN-NaN");
        assert_eq!(local_day(-1.0), "1969-12-31");
        assert_eq!(local_day(1.9), "1970-01-01");
        assert_eq!(local_day(-62_198_755_200_001.0), "-2-12-31");
        assert_eq!(weekday_name(f64::NAN), "");
        assert_eq!(month_name(at(2026.0, 11.0, 9.0, 0.0, 0.0)), "Dec");
        assert_eq!(weekday_name(at(2026.0, 11.0, 9.0, 0.0, 0.0)), "Wed");
    }

    #[test]
    fn date_only_is_utc() {
        assert_eq!(parse_in(&NewYork2026, "2026-12-09"), 1_796_774_400_000.0);
        assert_eq!(parse_in(&NewYork2026, "2026-12"), 1_796_083_200_000.0);
        assert_eq!(parse_in(&NewYork2026, "2026"), 1_767_225_600_000.0);
    }

    #[test]
    fn iso_without_offset_is_local() {
        assert_eq!(
            parse_in(&NewYork2026, "2026-12-09T18:00:00"),
            1_796_857_200_000.0
        );
        assert_eq!(
            parse_in(&NewYork2026, "2026-12-09T18:00:00Z"),
            1_796_839_200_000.0
        );
    }

    #[test]
    fn month_13_rolls_over() {
        assert_eq!(new_york([2026.0, 12.0, 1.0, 0.0, 0.0]), 1_798_779_600_000.0);
        assert_eq!(new_york([2026.0, 0.0, 0.0, 0.0, 0.0]), 1_767_157_200_000.0);
        assert_eq!(new_york([2026.0, -1.0, 1.0, 0.0, 0.0]), 1_764_565_200_000.0);
        assert_eq!(new_york([2026.0, 2.0, 8.0, 0.0, 0.0]), 1_772_946_000_000.0);
    }

    #[test]
    fn local_times_in_a_dst_gap_use_the_offset_before_it() {
        assert_eq!(new_york([2026.0, 2.0, 8.0, 2.0, 30.0]), 1_772_955_000_000.0);
        assert_eq!(
            parse_in(&NewYork2026, "2026-03-08T02:30:00"),
            1_772_955_000_000.0
        );
        assert_eq!(
            parse_in(&NewYork2026, "2026-11-01T01:30:00"),
            1_793_511_000_000.0
        );
    }

    #[test]
    fn date_parse_matches_node() {
        let cases = [
            ("2026-12-09T18:00:00.123456+00:00", 1_796_839_200_123.0),
            ("2026-12-09T18:00:00.1Z", 1_796_839_200_100.0),
            ("2026-12-09T18:00Z", 1_796_839_200_000.0),
            ("2026-12-09 18:00:00", 1_796_857_200_000.0),
            ("2026-12-09 18:00:00Z", 1_796_839_200_000.0),
            ("2026-12-09T18:00:00+0530", 1_796_819_400_000.0),
            ("+002026-12-09T00:00:00Z", 1_796_774_400_000.0),
            ("2026-12-09t18:00:00z", 1_796_839_200_000.0),
            ("2026-02-30", 1_772_409_600_000.0),
            ("2026-12-09T24:00:00Z", 1_796_860_800_000.0),
            (" 2026-12-09", 1_796_792_400_000.0),
            ("2026-12-9", 1_796_792_400_000.0),
            ("2026-12-09T18:00:00.1234567890123Z", 1_796_839_200_123.0),
            ("2026-12-09T18:00:00-00:00", 1_796_839_200_000.0),
            ("2026-12-09 18:00", 1_796_857_200_000.0),
            ("2026-12-09 18:00:00.5", 1_796_857_200_500.0),
            ("2026-12-09  18:00:00", 1_796_857_200_000.0),
            ("2026-12-09 18:00:00 Z", 1_796_839_200_000.0),
            ("2026-12-09 18:00:00+05:30", 1_796_819_400_000.0),
            ("2026-12-09 18:00:00 +05:30", 1_796_819_400_000.0),
            ("2026-12-09 18:00:00 GMT", 1_796_839_200_000.0),
            ("2026-12-09 18:00:00 UTC", 1_796_839_200_000.0),
            ("2026-12-09 8:00:00", 1_796_821_200_000.0),
            ("2026-12-09 18:00:00Z ", 1_796_839_200_000.0),
            ("2026-12-09 24:00:00", 1_796_878_800_000.0),
            ("2026-1-9", 1_767_934_800_000.0),
            ("2026-12-09 18:00:00-0800", 1_796_868_000_000.0),
            ("2026-12-09 18:00:00.123456Z", 1_796_839_200_123.0),
            ("2026-12-09T18:00:00+23:59", 1_796_752_860_000.0),
            ("+275760-09-13T00:00:00Z", 8.64e15),
        ];
        for (text, want) in cases {
            assert_eq!(parse_in(&NewYork2026, text), want, "{text:?}");
        }
        let invalid = [
            "2026-12-09T18Z",
            "2026-12-09T18:00:00+05",
            "2026-13-09",
            "2026-12-09T24:00:01Z",
            "2026-12-09T18:60:00Z",
            "2026-12-09T18:00:00.Z",
            "2026-12-09T18:00:00.123Zjunk",
            "garbage",
            "",
            "1765302000000",
            "-000000-01-01T00:00:00Z",
            "2026-12-09T18:00:00Z ",
            "2026-12-09 25:00:00",
            "2026-12-09T18:00:00 Z",
            "2026-12-09 18:00:61",
            "2026-12-32",
            "2026-12-09T18:00:00+24:00",
            "2026-12-09T18:00:00+2400",
            "275760-09-13",
            "+275760-09-13T00:00:00.001Z",
            "2026-12-09 18:00:00.Z",
        ];
        for text in invalid {
            assert!(parse_in(&NewYork2026, text).is_nan(), "{text:?}");
        }
        assert_eq!(js_date_parse("2026-12-09T18:00:00"), 1_796_839_200_000.0);
    }

    /// Every day a `Date` can hold, which is ±10^8 days around the epoch.
    const DATE_DAYS: i64 = 100_000_001;

    fn is_leap(year: i64) -> bool {
        year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
    }

    fn month_length(year: i64, month: u32) -> u32 {
        match month {
            2 if is_leap(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Walks `from..=to` a day at a time, checking each date against the one before it.
    fn check_days(from: i64, to: i64) {
        let (mut year, mut month, mut day) = civil_from_days(from);
        assert_eq!(days_from_civil(year, month, day), from);
        for days in from + 1..=to {
            if day < month_length(year, month) {
                day += 1;
            } else if month < 12 {
                (month, day) = (month + 1, 1);
            } else {
                (year, month, day) = (year + 1, 1, 1);
            }
            assert_eq!(civil_from_days(days), (year, month, day), "day {days}");
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn days_and_civil_dates_are_inverse_and_each_day_follows_the_last_over_the_date_range() {
        let pieces = 16;
        let step = 2 * DATE_DAYS / pieces;
        std::thread::scope(|scope| {
            for piece in 0..pieces {
                let from = -DATE_DAYS + piece * step;
                let to = if piece == pieces - 1 {
                    DATE_DAYS
                } else {
                    from + step
                };
                scope.spawn(move || check_days(from, to));
            }
        });
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    struct Offset(f64);

    impl Zone for Offset {
        fn offset_ms(&self, _: f64) -> f64 {
            self.0
        }
    }

    /// `toISOString`'s form of an instant's fields in `zone`, without a zone designator.
    fn iso_fields(zone: &dyn Zone, ms: f64, legacy: bool) -> String {
        let at = local_in(zone, ms).expect("an instant in range");
        let year = if (0..=9999).contains(&at.year) {
            format!("{:04}", at.year)
        } else {
            format!(
                "{}{:06}",
                if at.year < 0 { '-' } else { '+' },
                at.year.abs()
            )
        };
        let separator = if legacy { ' ' } else { 'T' };
        format!(
            "{year}-{:02}-{:02}{separator}{:02}:{:02}:{:02}.{:03}",
            at.month + 1,
            at.date,
            at.hours,
            at.minutes,
            at.seconds,
            at.millis
        )
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// Where New York's clocks went back in 2026: the hour after it repeats the hour before.
        const FALL_BACK: f64 = 1_793_512_800_000.0;

        /// Whether the legacy form, which takes only four-digit years, can write the instant.
        fn has_four_digit_year(zone: &dyn Zone, ms: f64) -> bool {
            local_in(zone, ms).is_some_and(|at| (0..=9999).contains(&at.year))
        }

        fn instant() -> impl Strategy<Value = f64> {
            prop_oneof![
                (-8_640_000_000_000_000i64..=8_640_000_000_000_000).prop_map(|ms| ms as f64),
                (1_767_225_600_000i64..1_798_761_600_000).prop_map(|ms| ms as f64),
                (-62_198_755_200_000i64..-58_000_000_000_000).prop_map(|ms| ms as f64),
                (-7_200_000i64..7_200_000).prop_map(|ms| (ms as f64) + FALL_BACK),
                (-7_200_000i64..7_200_000).prop_map(|ms| (ms as f64) + 1_772_953_200_000.0),
            ]
        }

        proptest! {
            #[test]
            fn an_iso_string_in_utc_parses_back_to_its_instant(ms in instant(), legacy in any::<bool>()) {
                let legacy = legacy && has_four_digit_year(&Offset(0.0), ms);
                let text = format!("{}Z", iso_fields(&Offset(0.0), ms, legacy));
                prop_assert_eq!(parse_in(&NewYork2026, &text), ms, "{}", text);
            }

            #[test]
            fn an_iso_string_with_an_offset_parses_back_to_its_instant(
                ms in instant(),
                minutes in -(23 * 60 + 59)..=(23 * 60 + 59i64),
            ) {
                let offset = minutes as f64 * MINUTE;
                let sign = if minutes < 0 { '-' } else { '+' };
                let text = format!(
                    "{}{sign}{:02}:{:02}",
                    iso_fields(&Offset(offset), ms, false),
                    minutes.abs() / 60,
                    minutes.abs() % 60
                );
                prop_assert_eq!(parse_in(&NewYork2026, &text), ms, "{}", text);
            }

            #[test]
            fn a_local_iso_string_parses_back_to_its_instant_or_the_earlier_of_a_repeated_hour(
                ms in instant(),
                legacy in any::<bool>(),
            ) {
                let legacy = legacy && has_four_digit_year(&NewYork2026, ms);
                let text = iso_fields(&NewYork2026, ms, legacy);
                let repeated = (FALL_BACK..FALL_BACK + HOUR).contains(&ms);
                let want = if repeated { ms - HOUR } else { ms };
                prop_assert_eq!(parse_in(&NewYork2026, &text), want, "{}", text);
            }
        }
    }
}
