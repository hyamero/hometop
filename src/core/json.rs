//! Readers that treat parsed JSON the way 0.1.0's `asNumber`/`asString` helpers do.

use crate::core::types::TokenCounts;
use serde_json::{Map, Value};

pub fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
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
}
