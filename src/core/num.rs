//! JavaScript number and string semantics, which the golden fixtures and the files shared with
//! 0.1.0 were written with.

pub use super::jssort::js_sort_by;

/// `Math.round`: halves round toward +∞, so `-2.5` gives `-2`.
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() || x == x.trunc() {
        return x;
    }
    let up = x.ceil();
    if up - 0.5 > x { up - 1.0 } else { up }
}

/// `Number.prototype.toFixed`: the exact binary value rounded half up, sign kept for `-0.001`.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return js_number_string(x);
    }
    let magnitude = x.abs();
    let precision = exact_fraction_digits(magnitude).max(digits + 1);
    let exact = format!("{magnitude:.precision$}");
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut kept: Vec<u8> = whole.bytes().chain(fraction.bytes().take(digits)).collect();
    if fraction.as_bytes()[digits] >= b'5' {
        increment_decimal(&mut kept);
    }
    let point = kept.len() - digits;
    let mut text = String::with_capacity(kept.len() + 2);
    if x < 0.0 {
        text.push('-');
    }
    text.extend(kept[..point].iter().map(|&digit| char::from(digit)));
    if digits > 0 {
        text.push('.');
        text.extend(kept[point..].iter().map(|&digit| char::from(digit)));
    }
    text
}

/// How many decimals a finite double needs to be written out exactly.
fn exact_fraction_digits(x: f64) -> usize {
    if x == 0.0 {
        return 0;
    }
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7FF) as i64;
    let fraction = bits & ((1 << 52) - 1);
    let (mantissa, exponent) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), biased - 1075)
    };
    let exponent = exponent + i64::from(mantissa.trailing_zeros());
    if exponent < 0 {
        (-exponent) as usize
    } else {
        0
    }
}

fn increment_decimal(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            return;
        }
    }
    digits.insert(0, b'1');
}

/// `toLocaleString("en-US")` for whole numbers.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// `String.prototype.length`, which counts UTF-16 code units.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

fn filler(width: usize, len: usize, fill: &str) -> String {
    let units: Vec<u16> = fill.encode_utf16().cycle().take(width - len).collect();
    String::from_utf16_lossy(&units)
}

/// `String.prototype.padStart` with widths in UTF-16 units.
pub fn pad_start(s: &str, width: usize, fill: &str) -> String {
    let len = utf16_len(s);
    if width <= len || fill.is_empty() {
        return s.to_string();
    }
    filler(width, len, fill) + s
}

/// `String.prototype.padEnd` with widths in UTF-16 units.
pub fn pad_end(s: &str, width: usize, fill: &str) -> String {
    let len = utf16_len(s);
    if width <= len || fill.is_empty() {
        return s.to_string();
    }
    s.to_string() + &filler(width, len, fill)
}

/// `String.prototype.slice` over UTF-16 units; a cut through a surrogate pair becomes U+FFFD.
pub fn slice16(s: &str, start: i64, end: Option<i64>) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let len = units.len() as i64;
    let clamp = |index: i64| {
        if index < 0 {
            (len + index).max(0)
        } else {
            index.min(len)
        }
    };
    let (from, to) = (clamp(start), clamp(end.unwrap_or(len)));
    if from >= to {
        return String::new();
    }
    String::from_utf16_lossy(&units[from as usize..to as usize])
}

/// `Math.max(a, b)`: NaN wins and `+0` beats `-0`.
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

/// `Math.min(a, b)`: NaN wins and `-0` beats `+0`.
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

/// JavaScript truthiness of a number.
pub fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// `String(n)`, which switches to exponent form at 1e21 and below 1e-6.
pub fn js_number_string(x: f64) -> String {
    ryu_js::Buffer::new().format(x).to_string()
}

/// JavaScript's `WhiteSpace` and `LineTerminator`, as `trim` and `\s` see them.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{D}'
            | ' '
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `String.prototype.trimEnd`.
pub fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}

/// `Number(string)`.
pub fn js_to_number(s: &str) -> f64 {
    let text = js_trim(s);
    if text.is_empty() {
        return 0.0;
    }
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => 10,
    };
    if radix != 10 {
        let digits = &text[2..];
        if digits.is_empty() {
            return f64::NAN;
        }
        return digits
            .chars()
            .try_fold(0.0, |value, c| {
                c.to_digit(radix)
                    .map(|d| value * f64::from(radix) + f64::from(d))
            })
            .unwrap_or(f64::NAN);
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if is_decimal_literal(unsigned) {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `StrUnsignedDecimalLiteral` without `Infinity`: Rust's float parser also takes `inf`, `nan` and the like.
fn is_decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits_from = |mut at: usize| {
        let start = at;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
        }
        (at, at - start)
    };
    let (mut at, whole) = digits_from(0);
    let mut fraction = 0;
    if bytes.get(at) == Some(&b'.') {
        (at, fraction) = digits_from(at + 1);
    }
    if whole + fraction == 0 {
        return false;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let (end, exponent) = digits_from(at);
        if exponent == 0 {
            return false;
        }
        at = end;
    }
    at == bytes.len()
}

/// `ToInt32`, as `|`, `^`, `<<` and `>>` apply it.
pub fn to_int32(x: f64) -> i32 {
    if x.abs() < 2_147_483_648.0 {
        return x as i32;
    }
    if !x.is_finite() {
        return 0;
    }
    let wrapped = x.trunc().rem_euclid(4_294_967_296.0);
    (if wrapped >= 2_147_483_648.0 {
        wrapped - 4_294_967_296.0
    } else {
        wrapped
    }) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_rounds_the_exact_binary_value_half_up() {
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(2.5, 0), "3");
        let cases: [(f64, [&str; 4]); 16] = [
            (0.125, ["0", "0.1", "0.13", "0.125"]),
            (1.005, ["1", "1.0", "1.00", "1.005"]),
            (2.5, ["3", "2.5", "2.50", "2.500"]),
            (-2.5, ["-3", "-2.5", "-2.50", "-2.500"]),
            (1.45, ["1", "1.4", "1.45", "1.450"]),
            (8.345, ["8", "8.3", "8.35", "8.345"]),
            (-0.001, ["-0", "-0.0", "-0.00", "-0.001"]),
            (-0.0, ["0", "0.0", "0.00", "0.000"]),
            (1e21, ["1e+21", "1e+21", "1e+21", "1e+21"]),
            (123.456, ["123", "123.5", "123.46", "123.456"]),
            (0.5, ["1", "0.5", "0.50", "0.500"]),
            (1e-7, ["0", "0.0", "0.00", "0.000"]),
            (10.235, ["10", "10.2", "10.23", "10.235"]),
            (-1.005, ["-1", "-1.0", "-1.00", "-1.005"]),
            (4.35, ["4", "4.3", "4.35", "4.350"]),
            (1.1, ["1", "1.1", "1.10", "1.100"]),
        ];
        for (value, expected) in cases {
            for (digits, want) in expected.iter().enumerate() {
                assert_eq!(to_fixed(value, digits), *want, "{value}.toFixed({digits})");
            }
        }
        assert_eq!(to_fixed(f64::NAN, 2), "NaN");
        assert_eq!(to_fixed(f64::NEG_INFINITY, 1), "-Infinity");
    }

    #[test]
    fn js_round_rounds_half_toward_positive_infinity() {
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
        assert_eq!(js_round(-1.5), -1.0);
        assert_eq!(js_round(1.5), 2.0);
        assert_eq!(js_round(4503599627370497.0), 4503599627370497.0);
        assert!(js_round(-0.4).is_sign_negative());
        assert!(js_round(-0.5).is_sign_negative());
        assert!(js_round(f64::NAN).is_nan());
    }

    #[test]
    fn grouped_adds_thousands_commas() {
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
    }

    #[test]
    fn utf16_len_counts_middle_dot_as_one() {
        assert_eq!(utf16_len("a·b"), 3);
        assert_eq!(utf16_len("…"), 1);
        assert_eq!(utf16_len("😀"), 2);
    }

    #[test]
    fn padding_and_slicing_count_utf16_units() {
        assert_eq!(pad_start("5", 2, "0"), "05");
        assert_eq!(pad_start("abc", 2, " "), "abc");
        assert_eq!(pad_start("x", 6, "ab"), "ababax");
        assert_eq!(pad_end("·", 3, " "), "·  ");
        assert_eq!(pad_end("x", 4, "ab"), "xaba");
        assert_eq!(pad_start("😀", 3, " "), " 😀");
        assert_eq!(slice16("hello", 1, Some(3)), "el");
        assert_eq!(slice16("hello", -3, None), "llo");
        assert_eq!(slice16("hello", 2, Some(-1)), "ll");
        assert_eq!(slice16("hello", 4, Some(2)), "");
        assert_eq!(slice16("a😀b", 0, Some(3)), "a😀");
        assert_eq!(slice16("a😀b", 0, Some(2)), "a\u{FFFD}");
    }

    #[test]
    fn js_max_keeps_nan() {
        assert!(js_max(1.0, f64::NAN).is_nan());
        assert!(js_max(f64::NAN, 1.0).is_nan());
        assert!(js_min(1.0, f64::NAN).is_nan());
        assert_eq!(js_max(-1.0, 2.0), 2.0);
        assert_eq!(js_min(-1.0, 2.0), -1.0);
        assert!(js_max(-0.0, 0.0).is_sign_positive());
        assert!(js_min(0.0, -0.0).is_sign_negative());
    }

    #[test]
    fn truthy_treats_zero_and_nan_as_false() {
        assert!(!truthy(0.0));
        assert!(!truthy(-0.0));
        assert!(!truthy(f64::NAN));
        assert!(truthy(0.5));
        assert!(truthy(f64::NEG_INFINITY));
    }

    #[test]
    fn js_number_string_exponent_forms() {
        let cases = [
            (1e21, "1e+21"),
            (1e-7, "1e-7"),
            (123e-20, "1.23e-18"),
            (1.5, "1.5"),
            (-0.0, "0"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (0.000001, "0.000001"),
            (123456789012345680000.0, "123456789012345680000"),
            (9007199254740992.0, "9007199254740992"),
            (0.1 + 0.2, "0.30000000000000004"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (100.0, "100"),
            (1e20, "100000000000000000000"),
            (-1e-7, "-1e-7"),
        ];
        for (value, want) in cases {
            assert_eq!(js_number_string(value), want);
        }
    }

    #[test]
    fn js_trim_strips_bom() {
        assert_eq!(js_trim("\u{FEFF} Dale \u{3000}\n"), "Dale");
        assert_eq!(js_trim("\u{85}x\u{85}"), "\u{85}x\u{85}");
        assert_eq!(js_trim_end(" a\u{FEFF}\u{A0} "), " a");
        assert!(is_js_space('\u{2028}'));
        assert!(is_js_space('\u{A0}'));
        assert!(!is_js_space('\u{200B}'));
    }

    #[test]
    fn js_to_number_follows_string_to_number() {
        let cases = [
            ("", 0.0),
            (" 12 ", 12.0),
            ("0x1f", 31.0),
            ("0X1F", 31.0),
            ("1e3", 1000.0),
            ("09", 9.0),
            ("Infinity", f64::INFINITY),
            ("+Infinity", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
            (".5", 0.5),
            ("5.", 5.0),
            ("\u{FEFF}5", 5.0),
            ("0b101", 5.0),
            ("0o17", 15.0),
            ("+.5e-1", 0.05),
            ("00012", 12.0),
        ];
        for (text, want) in cases {
            assert_eq!(js_to_number(text), want, "{text:?}");
        }
        for text in [
            "-0x1", "1_000", "1e", "infinity", "- 5", "abc", ".", "0x", "1.2.3", "inf", "NaN",
        ] {
            assert!(js_to_number(text).is_nan(), "{text:?}");
        }
        assert!(js_to_number("-0").is_sign_negative());
    }

    #[test]
    fn to_int32_wraps_like_js() {
        assert_eq!(to_int32(f64::NAN), 0);
        assert_eq!(to_int32(f64::INFINITY), 0);
        assert_eq!(to_int32(2166136261.0), -2128831035);
        assert_eq!(to_int32(-1.9), -1);
        assert_eq!(to_int32(4294967296.0 + 5.0), 5);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn any_double() -> impl Strategy<Value = f64> {
            prop_oneof![
                any::<u64>().prop_map(f64::from_bits),
                -1e6..1e6f64,
                (-4096i64..4096).prop_map(|n| n as f64 / 8.0),
            ]
        }

        /// Finite doubles under 1e21, the ones `toFixed` writes out: any bits with the exponent cut
        /// below 2^69.
        fn below_1e21() -> impl Strategy<Value = f64> {
            prop_oneof![
                any::<u64>().prop_map(|bits| {
                    let exponent = ((bits >> 52) & 0x7FF) % 1091;
                    f64::from_bits(bits & !(0x7FF << 52) | exponent << 52)
                }),
                -1e6..1e6f64,
                (-4096i64..4096).prop_map(|n| n as f64 / 8.0),
            ]
        }

        /// `|x|` written out exactly, cut after `digits` decimals.
        fn truncated(x: f64, digits: usize) -> String {
            let exact = format!("{:.1100}", x.abs());
            let point = exact.find('.').expect("a point");
            exact[..point + digits + usize::from(digits > 0)].to_string()
        }

        /// Whether `|x|` lies exactly halfway between two numbers of `digits` decimals.
        fn is_tie(x: f64, digits: usize) -> bool {
            let exact = format!("{:.1100}", x.abs());
            let fraction = exact.split_once('.').map_or("", |(_, fraction)| fraction);
            let fraction = fraction.trim_end_matches('0');
            fraction.len() == digits + 1 && fraction.ends_with('5')
        }

        proptest! {
            #[test]
            fn js_round_is_the_nearest_integer_with_halves_up(x in any_double()) {
                let rounded = js_round(x);
                if !x.is_finite() {
                    prop_assert_eq!(rounded.to_bits(), x.to_bits());
                } else {
                    prop_assert_eq!(rounded, rounded.trunc());
                    let gap = x - rounded;
                    prop_assert!((-0.5..0.5).contains(&gap), "{x} -> {rounded}");
                    if rounded == 0.0 {
                        prop_assert_eq!(rounded.is_sign_negative(), x.is_sign_negative());
                    }
                }
            }

            #[test]
            fn to_fixed_is_the_exact_value_rounded_half_up(x in below_1e21(), digits in 0usize..21) {
                let text = to_fixed(x, digits);
                let magnitude = text.strip_prefix('-').unwrap_or(&text);
                prop_assert_eq!(text.starts_with('-'), x < 0.0);
                let rust = format!("{:.digits$}", x.abs());
                let down = truncated(x, digits);
                if is_tie(x, digits) && rust == down {
                    let above = (magnitude.len(), magnitude) > (down.len(), down.as_str());
                    prop_assert!(above, "{x}.toFixed({digits}) = {text}, not above {down}");
                } else {
                    prop_assert_eq!(magnitude, rust);
                }
            }

            #[test]
            fn number_strings_read_back_as_the_same_number(x in any_double()) {
                let back = js_to_number(&js_number_string(x));
                if x.is_nan() {
                    prop_assert!(back.is_nan());
                } else if x == 0.0 {
                    prop_assert_eq!(back.to_bits(), 0.0f64.to_bits());
                } else {
                    prop_assert_eq!(back.to_bits(), x.to_bits(), "{}", js_number_string(x));
                }
            }

            #[test]
            fn to_int32_is_the_truncated_value_modulo_two_to_the_32(x in any_double()) {
                let want = if !x.is_finite() || x.abs() >= 2f64.powi(84) {
                    0
                } else {
                    (x.trunc() as i128).rem_euclid(1 << 32) as u32 as i32
                };
                prop_assert_eq!(to_int32(x), want);
            }

            #[test]
            fn grouped_puts_a_comma_before_every_third_digit_from_the_right(n in any::<u64>()) {
                let text = grouped(n);
                prop_assert_eq!(text.replace(',', ""), n.to_string());
                let groups: Vec<&str> = text.split(',').collect();
                prop_assert!((1..=3).contains(&groups[0].len()));
                prop_assert!(groups[1..].iter().all(|group| group.len() == 3));
            }

            #[test]
            fn padding_reaches_the_width_in_utf16_units_and_keeps_the_text(
                text in "[a😀·]{0,6}",
                fill in "[ab😀]{0,3}",
                width in 0usize..16,
            ) {
                let len = utf16_len(&text);
                for (padded, at_end) in [(pad_start(&text, width, &fill), false), (pad_end(&text, width, &fill), true)] {
                    if fill.is_empty() || width <= len {
                        prop_assert_eq!(&padded, &text);
                    } else {
                        prop_assert_eq!(utf16_len(&padded), width);
                        if at_end {
                            prop_assert!(padded.starts_with(&text));
                        } else {
                            prop_assert!(padded.ends_with(&text));
                        }
                    }
                }
            }

            #[test]
            fn slices_count_utf16_units_and_rejoin_at_any_cut_outside_a_pair(
                text in "[ab😀é]{0,8}",
                start in -10i64..10,
                end in proptest::option::of(-10i64..10),
            ) {
                let len = utf16_len(&text) as i64;
                let clamp = |index: i64| if index < 0 { (len + index).max(0) } else { index.min(len) };
                let (from, to) = (clamp(start), clamp(end.unwrap_or(len)));
                prop_assert_eq!(utf16_len(&slice16(&text, start, end)) as i64, (to - from).max(0));
                let units: Vec<u16> = text.encode_utf16().collect();
                let inside_pair = from > 0 && from < len && (0xDC00..0xE000).contains(&units[from as usize]);
                if !inside_pair {
                    prop_assert_eq!(slice16(&text, 0, Some(from)) + &slice16(&text, from, None), text);
                }
            }

            #[test]
            fn js_max_and_min_pick_an_argument_and_commute(a in any_double(), b in any_double()) {
                for (pick, other) in [(js_max(a, b), js_max(b, a)), (js_min(a, b), js_min(b, a))] {
                    if a.is_nan() || b.is_nan() {
                        prop_assert!(pick.is_nan() && other.is_nan());
                    } else {
                        prop_assert_eq!(pick.to_bits(), other.to_bits());
                        prop_assert!(pick.to_bits() == a.to_bits() || pick.to_bits() == b.to_bits());
                    }
                }
                if !a.is_nan() && !b.is_nan() {
                    prop_assert!(js_max(a, b) >= a && js_max(a, b) >= b);
                    prop_assert!(js_min(a, b) <= a && js_min(a, b) <= b);
                }
            }
        }
    }
}
