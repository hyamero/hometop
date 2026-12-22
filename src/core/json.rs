//! `JSON.parse`, and readers that take numbers and strings out of its values with JavaScript's
//! coercions.

use crate::core::num::{js_number_string, truthy};
use crate::core::types::TokenCounts;
use serde_json::{Map, Value};

/// `JSON.parse`: serde_json for speed, and for the two inputs it refuses but `JSON.parse` takes, a lone
/// surrogate escape (kept as U+FFFD) and a number beyond f64 (±Infinity in JS, `null` here), a reader that
/// accepts them and is otherwise as strict.
pub fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok().or_else(|| lenient(text))
}

fn lenient(text: &str) -> Option<Value> {
    let mut reader = Reader {
        text,
        at: 0,
        depth: 0,
    };
    let value = reader.value()?;
    reader.skip_whitespace();
    (reader.at == text.len()).then_some(value)
}

/// Nesting deeper than this is refused rather than risk a collector thread's stack.
const MAX_DEPTH: usize = 512;

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.skip_whitespace();
        match self.peek()? {
            b'{' => self.nested(Self::object),
            b'[' => self.nested(Self::array),
            b'"' => self.string().map(Value::String),
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'n' => self.literal("null", Value::Null),
            _ => self.number(),
        }
    }

    fn nested(&mut self, read: fn(&mut Self) -> Option<Value>) -> Option<Value> {
        self.depth += 1;
        let value = if self.depth > MAX_DEPTH {
            None
        } else {
            read(self)
        };
        self.depth -= 1;
        value
    }

    fn literal(&mut self, word: &str, value: Value) -> Option<Value> {
        self.text[self.at..].starts_with(word).then(|| {
            self.at += word.len();
            value
        })
    }

    fn object(&mut self) -> Option<Value> {
        self.at += 1;
        let mut object = Map::new();
        self.skip_whitespace();
        if self.eat(b'}') {
            return Some(Value::Object(object));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return None;
            }
            let key = self.string()?;
            self.skip_whitespace();
            if !self.eat(b':') {
                return None;
            }
            object.insert(key, self.value()?);
            self.skip_whitespace();
            if self.eat(b'}') {
                return Some(Value::Object(object));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }

    fn array(&mut self) -> Option<Value> {
        self.at += 1;
        let mut array = Vec::new();
        self.skip_whitespace();
        if self.eat(b']') {
            return Some(Value::Array(array));
        }
        loop {
            array.push(self.value()?);
            self.skip_whitespace();
            if self.eat(b']') {
                return Some(Value::Array(array));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let digits = self.text.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u16::from_str_radix(digits, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let run = self.text[self.at..].find(|c: char| c == '"' || c == '\\' || c < ' ')?;
            out.push_str(&self.text[self.at..self.at + run]);
            self.at += run;
            match self.peek()? {
                b'"' => {
                    self.at += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.at += 1;
                    let escape = self.peek()?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.escaped_char()?),
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }

    /// The character after `\u`, pairing surrogates; an unpaired one becomes U+FFFD.
    fn escaped_char(&mut self) -> Option<char> {
        let unit = self.hex4()?;
        if (0xD800..0xDC00).contains(&unit) && self.text[self.at..].starts_with("\\u") {
            let resume = self.at;
            self.at += 2;
            let low = self.hex4()?;
            if (0xDC00..0xE000).contains(&low) {
                let code = 0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                return char::from_u32(code);
            }
            self.at = resume;
        }
        Some(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.at;
        self.eat(b'-');
        let whole = self.at;
        let whole_digits = self.digits();
        if whole_digits == 0 || (whole_digits > 1 && self.text.as_bytes()[whole] == b'0') {
            return None;
        }
        let mut integer = true;
        if self.eat(b'.') {
            integer = false;
            if self.digits() == 0 {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            integer = false;
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                return None;
            }
        }
        let literal = &self.text[start..self.at];
        if integer && literal != "-0" {
            if let Ok(n) = literal.parse::<u64>() {
                return Some(Value::from(n));
            }
            if let Ok(n) = literal.parse::<i64>() {
                return Some(Value::from(n));
            }
        }
        let n: f64 = literal.parse().ok()?;
        Some(serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number))
    }
}

/// The `SyntaxError` message `JSON.parse` would give for text `parse_json` refused.
pub fn parse_error(text: &str) -> String {
    if text.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
        "Unexpected end of JSON input".to_string()
    } else {
        format!("{text:?} is not valid JSON")
    }
}

pub fn parse_json_object(text: &str) -> Option<Map<String, Value>> {
    match parse_json(text)? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

pub fn as_object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value?.as_object()
}

/// A finite number, else 0.
pub fn as_number(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}

pub fn as_string(value: Option<&Value>) -> Option<&str> {
    value?.as_str()
}

pub fn as_array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// JavaScript truthiness of a parsed value; `None` is `undefined`.
pub fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_f64().is_some_and(truthy),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `JSON.stringify` of a parsed value. Keys come out in `Map` order, which is sorted rather than JS's insertion
/// order.
pub fn js_stringify(value: &Value) -> String {
    match value {
        Value::Number(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map_or_else(|| "null".to_string(), js_number_string),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(js_stringify).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(object) => {
            let fields: Vec<String> = object
                .iter()
                .map(|(key, value)| {
                    format!("{}:{}", Value::from(key.as_str()), js_stringify(value))
                })
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Null | Value::Bool(_) | Value::String(_) => value.to_string(),
    }
}

/// Every token kind that is billed; reasoning is already inside output.
pub fn total_tokens(counts: &TokenCounts) -> f64 {
    counts.input + counts.output + counts.cache_write + counts.cache_read
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::TokenCounts;

    #[test]
    fn readers_fall_back_like_0_1_0() {
        let value =
            parse_json(r#"{"n": 2.5, "s": "x", "a": [1], "o": {}, "big": 1e300}"#).expect("json");
        assert_eq!(as_number(value.get("n")), 2.5);
        assert_eq!(as_number(value.get("s")), 0.0);
        assert_eq!(as_number(value.get("missing")), 0.0);
        assert_eq!(as_number(value.get("big")), 1e300);
        assert_eq!(as_string(value.get("s")), Some("x"));
        assert_eq!(as_string(value.get("n")), None);
        assert_eq!(as_array(value.get("a")).len(), 1);
        assert!(as_array(value.get("o")).is_empty());
        assert!(as_object(value.get("o")).is_some());
        assert!(as_object(value.get("a")).is_none());
        assert!(parse_json_object("[1]").is_none());
        assert!(parse_json_object("{").is_none());
        assert!(parse_json_object(" {\"a\": 1, \"a\": 2} ").is_some_and(|object| object["a"] == 2));
    }

    #[test]
    fn js_truthy_follows_javascript() {
        let value = parse_json(
            r#"{"zero": 0, "negative_zero": -0.0, "one": 1, "empty": "", "text": "x", "no": false,
                "yes": true, "null": null, "array": [], "object": {}}"#,
        )
        .expect("json");
        for falsy in ["zero", "negative_zero", "empty", "no", "null", "missing"] {
            assert!(!js_truthy(value.get(falsy)), "{falsy}");
        }
        for truthy in ["one", "text", "yes", "array", "object"] {
            assert!(js_truthy(value.get(truthy)), "{truthy}");
        }
    }

    #[test]
    fn js_stringify_matches_node() {
        let value = parse_json(
            r#"{"code":-32600,"message":"bad \"x\"\n\u001f\u007f\u2028","data":[1.0,2.5,1e21,1e-7,null,true,{}]}"#,
        )
        .expect("json");
        assert_eq!(
            js_stringify(&value),
            "{\"code\":-32600,\"data\":[1,2.5,1e+21,1e-7,null,true,{}],\"message\":\"bad \\\"x\\\"\\n\\u001f\u{7f}\u{2028}\"}"
        );
    }

    #[test]
    fn lone_surrogate_becomes_replacement() {
        let value = parse_json(
            r#"{"a":"x\ud800y","b":"\udc00","c":"\ud83d\ude00","d":"\ud800\u0041","e":"\ud800"}"#,
        )
        .expect("json");
        assert_eq!(value["a"], "x\u{FFFD}y");
        assert_eq!(value["b"], "\u{FFFD}");
        assert_eq!(value["c"], "😀");
        assert_eq!(value["d"], "\u{FFFD}A");
        assert_eq!(value["e"], "\u{FFFD}");
        assert_eq!(parse_json(r#"{"\udfff":1}"#).expect("json")["\u{FFFD}"], 1);
    }

    #[test]
    fn out_of_range_number_is_null_not_rejection() {
        let value =
            parse_json("[1e400, -1e400, 1e-400, 5, -0, 18446744073709551616]").expect("json");
        assert_eq!(value[0], Value::Null);
        assert_eq!(value[1], Value::Null);
        assert_eq!(value[2].as_f64(), Some(0.0));
        assert_eq!(value[3], 5);
        assert!(
            value[4]
                .as_f64()
                .is_some_and(|zero| zero == 0.0 && zero.is_sign_negative())
        );
        assert_eq!(value[5].as_f64(), Some(18446744073709551616.0));
        let config = crate::config::parse_config(
            r#"{"intervalMs":5000,"temps":true,"x":1e400}"#,
            crate::config::default_config(),
        );
        assert_eq!(config.interval_ms, crate::config::Interval::Ms5000);
        assert_eq!(config.temps, Some(true));
    }

    #[test]
    fn invalid_json_is_still_rejected() {
        let invalid = [
            "",
            " ",
            "[1,]",
            "{\"a\":1,}",
            "// x\n{}",
            "{'a':1}",
            "01",
            "1.",
            ".5",
            "+1",
            "-",
            "1e",
            "\"\t\"",
            "NaN",
            "Infinity",
            "[",
            "{\"a\"}",
            "\u{FEFF}{}",
            "\"\\x\"",
            "\"\\u12\"",
            "[1e400,]",
            "\"\\ud800",
            "tru",
            "nulll",
            "[1] [2]",
            "{\"a\":1e400",
            "\"\u{2028}\"x",
        ];
        for text in invalid {
            assert_eq!(parse_json(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_lenient_reader_agrees_with_serde_json_on_valid_json() {
        let documents = [
            r#"{"a":[1,-2,3.5,-0.0,1e3,1E-2,12345678901234567890,-9223372036854775809],"b":{"c":null,"d":true,"e":false},"f":"q\"\\\/\b\f\n\r\t\u00e9é😀","a":2}"#,
            " [ ] ",
            " { } ",
            "\t\n\r 42 ",
            r#""\u0000""#,
            "-0",
            "0.1",
            "9007199254740993",
            "[[[[[]]]]]",
        ];
        for text in documents {
            let lenient = lenient(text).expect("lenient parses it");
            let strict: Value = serde_json::from_str(text).expect("serde parses it");
            assert_eq!(lenient, strict, "{text:?}");
            if let (Some(a), Some(b)) = (lenient.as_f64(), strict.as_f64()) {
                assert_eq!(a.to_bits(), b.to_bits(), "{text:?}");
            }
        }
    }

    #[test]
    fn total_tokens_leaves_out_reasoning() {
        let counts = TokenCounts {
            input: 1.0,
            output: 2.0,
            cache_write: 3.0,
            cache_read: 4.0,
            reasoning: 100.0,
        };
        assert_eq!(total_tokens(&counts), 10.0);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn any_value() -> impl Strategy<Value = Value> {
            let leaf = prop_oneof![
                Just(Value::Null),
                any::<bool>().prop_map(Value::Bool),
                any::<i64>().prop_map(Value::from),
                any::<u64>().prop_map(Value::from),
                any::<f64>()
                    .prop_filter("finite", |n| n.is_finite())
                    .prop_map(Value::from),
                "[a\"\\\\/\u{0}-\u{1f}é😀\u{2028}]{0,6}".prop_map(Value::String),
            ];
            leaf.prop_recursive(4, 48, 6, |inner| {
                prop_oneof![
                    prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
                    prop::collection::btree_map("[a-c\"é]{0,3}", inner, 0..6)
                        .prop_map(|map| Value::Object(map.into_iter().collect())),
                ]
            })
        }

        const TOKENS: &[&str] = &[
            "{",
            "}",
            "[",
            "]",
            ",",
            ":",
            " ",
            "\t\n",
            "\"a\"",
            "\"\\u00e9\"",
            "\"\\ud800\"",
            "\"\\udc00x\"",
            "\"\\ud83d\\ude00\"",
            "\"\\ud800\\u0041\"",
            "\"\\\\\"",
            "\"\\/\"",
            "\"x",
            "\"\u{1}\"",
            "\\",
            "1",
            "-0",
            "0.5",
            "1e400",
            "-1e400",
            "1e-400",
            "01",
            "1.",
            "-",
            "18446744073709551616",
            "-9223372036854775809",
            "true",
            "nul",
            "null",
            "e5",
            ".",
        ];

        /// Token soup, and JSON with one token spliced in or one character cut out, so that both
        /// near misses and valid documents with odd escapes and numbers come up.
        fn soup() -> impl Strategy<Value = String> {
            let spliced = (
                any_value(),
                any::<prop::sample::Index>(),
                prop::sample::select(TOKENS),
                any::<bool>(),
            )
                .prop_map(|(value, at, token, cut)| {
                    let text = exact(&value);
                    let boundaries: Vec<usize> = text
                        .char_indices()
                        .map(|(at, _)| at)
                        .chain([text.len()])
                        .collect();
                    let at = boundaries[at.index(boundaries.len())];
                    match text[at..].chars().next() {
                        Some(ch) if cut => {
                            format!("{}{}", &text[..at], &text[at + ch.len_utf8()..])
                        }
                        _ => format!("{}{token}{}", &text[..at], &text[at..]),
                    }
                });
            prop_oneof![
                prop::collection::vec(prop::sample::select(TOKENS), 1..12)
                    .prop_map(|parts| parts.concat()),
                spliced,
            ]
        }

        /// Text serde_json refuses but `JSON.parse` takes: an unpaired surrogate escape or a number
        /// beyond f64.
        fn only_json_parse_takes(text: &str) -> bool {
            let beyond_f64 = text
                .split(|ch: char| !(ch.is_ascii_digit() || "+-.eE".contains(ch)))
                .any(|number| number.parse::<f64>().is_ok_and(f64::is_infinite));
            beyond_f64 || text.contains("\\ud8") || text.contains("\\udc")
        }

        fn exact(value: &Value) -> String {
            serde_json::to_string(value).expect("a value serializes")
        }

        proptest! {
            #[test]
            fn the_lenient_reader_reads_what_serde_json_writes(value in any_value(), pretty in any::<bool>()) {
                let text = if pretty {
                    serde_json::to_string_pretty(&value).unwrap()
                } else {
                    exact(&value)
                };
                let read = lenient(&text);
                prop_assert_eq!(read.as_ref().map(exact), Some(exact(&value)));
            }

            #[test]
            fn the_lenient_reader_agrees_with_serde_json_wherever_serde_json_answers(text in soup()) {
                match serde_json::from_str::<Value>(&text) {
                    Ok(strict) => prop_assert_eq!(lenient(&text).as_ref().map(exact), Some(exact(&strict))),
                    Err(_) => {
                        if lenient(&text).is_some() {
                            prop_assert!(only_json_parse_takes(&text), "{text:?}");
                        }
                    }
                }
            }

            #[test]
            fn stringify_reads_back_to_the_same_text(value in any_value()) {
                let once = js_stringify(&value);
                let read = parse_json(&once).expect("JSON.stringify writes JSON");
                prop_assert_eq!(js_stringify(&read), once);
            }
        }
    }
}
