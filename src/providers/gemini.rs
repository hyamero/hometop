use super::{FileState, Provider, UsageSource, non_empty};
use crate::core::json::{
    as_array, as_number, as_object, as_string, parse_json_object, total_tokens,
};
use crate::core::num::js_max;
use crate::core::paths::{Env, exists, which};
use crate::core::time::js_date_parse;
use crate::core::types::{TokenCounts, ToolId, UsageRecord};
use serde_json::Value;
use std::path::PathBuf;

fn to_record(value: &Value) -> Option<UsageRecord> {
    let message = value.as_object()?;
    let tokens = as_object(message.get("tokens"))?;
    let id = non_empty(as_string(message.get("id")))?;
    let timestamp = non_empty(as_string(message.get("timestamp")))?;
    if as_string(message.get("type")) != Some("gemini") {
        return None;
    }
    let cached = as_number(tokens.get("cached"));
    let thoughts = as_number(tokens.get("thoughts"));
    // Gemini's `input` already includes `cached`, and `thoughts` are billed as output.
    let counts = TokenCounts {
        input: js_max(0.0, as_number(tokens.get("input")) - cached) + as_number(tokens.get("tool")),
        output: as_number(tokens.get("output")) + thoughts,
        cache_write: 0.0,
        cache_read: cached,
        reasoning: thoughts,
    };
    if total_tokens(&counts) == 0.0 {
        return None;
    }
    Some(UsageRecord {
        counts,
        tool: ToolId::Gemini,
        model: as_string(message.get("model"))
            .unwrap_or("unknown")
            .to_string(),
        time: js_date_parse(timestamp),
        dedup_key: Some(format!("gemini:{id}")),
    })
}

pub fn parse_gemini_line(line: &str, _file: &mut FileState) -> Option<UsageRecord> {
    to_record(&Value::Object(parse_json_object(line)?))
}

pub fn parse_gemini_document(text: &str, _file: &FileState) -> Vec<UsageRecord> {
    let document = parse_json_object(text);
    as_array(
        document
            .as_ref()
            .and_then(|document| document.get("messages")),
    )
    .iter()
    .filter_map(to_record)
    .collect()
}

/// `/\/chats\/.*{extension}$/`: JS `.` stops at line terminators, so the match lies after the last one.
fn is_chat_file(path: &str, extension: &str) -> bool {
    let last_line = path
        .rsplit(['\n', '\r', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or(path);
    last_line
        .strip_suffix(extension)
        .is_some_and(|stem| stem.contains("/chats/"))
}

fn is_chat_document(path: &str) -> bool {
    is_chat_file(path, ".json")
}

fn is_chat_log(path: &str) -> bool {
    is_chat_file(path, ".jsonl")
}

pub(crate) fn tmp_dir(env: &Env) -> PathBuf {
    env.home.join(".gemini").join("tmp")
}

/// Chats Gemini wrote before it switched to one line per message.
pub const LEGACY: UsageSource = UsageSource::Json {
    roots: |env| vec![tmp_dir(env)],
    matches: is_chat_document,
    parse_document: parse_gemini_document,
};

pub const PROVIDER: Provider = Provider {
    id: ToolId::Gemini,
    name: "Gemini",
    detect: |env| which(env, "gemini").is_some() || exists(&tmp_dir(env)),
    limits: None,
    usage: Some(UsageSource::Jsonl {
        roots: |env| vec![tmp_dir(env)],
        matches: is_chat_log,
        prefilter: r#""tokens""#,
        parse_line: parse_gemini_line,
        limits_from_line: None,
    }),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::js_date_parse;
    use crate::core::types::TokenCounts;
    use serde_json::json;

    const SESSION_NEW: &str = include_str!("../../tests/fixtures/gemini/session-new.jsonl");
    const SESSION_OLD: &str = include_str!("../../tests/fixtures/gemini/session-old.json");

    fn file() -> FileState {
        FileState::new("/h/.gemini/tmp/abc/chats/session-1.jsonl")
    }

    fn record() -> UsageRecord {
        UsageRecord {
            counts: TokenCounts {
                input: 4050.0,
                output: 420.0,
                cache_write: 0.0,
                cache_read: 8000.0,
                reasoning: 120.0,
            },
            tool: ToolId::Gemini,
            model: "gemini-3-pro".to_string(),
            time: js_date_parse("2026-12-08T10:00:00.000Z"),
            dedup_key: Some("gemini:7b1c2d3e-0000-4000-8000-000000000001".to_string()),
        }
    }

    #[test]
    fn parse_gemini_line_counts_gemini_messages_with_tokens_only() {
        let mut file = file();
        let records: Vec<Option<UsageRecord>> = SESSION_NEW
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(|line| parse_gemini_line(line, &mut file))
            .collect();
        assert_eq!(records, [None, None, None, Some(record()), None, None]);
    }

    #[test]
    fn parse_gemini_document_reads_the_legacy_messages_array() {
        assert_eq!(parse_gemini_document(SESSION_OLD, &file()), [record()]);
        assert_eq!(parse_gemini_document("{not json", &file()), []);
    }

    #[test]
    fn a_gemini_message_without_a_model_is_unknown() {
        let line = json!({ "id": "x", "timestamp": "2026-12-08T10:00:00.000Z", "type": "gemini",
                           "tokens": { "input": 1, "output": 1 } })
        .to_string();
        assert_eq!(
            parse_gemini_line(&line, &mut file()).map(|record| record.model),
            Some("unknown".to_string())
        );
    }

    #[test]
    fn cached_beyond_input_and_empty_ids_and_zero_tokens() {
        let line = |id: &str, tokens: serde_json::Value| {
            json!({ "id": id, "timestamp": "2026-12-08T10:00:00.000Z", "type": "gemini", "tokens": tokens })
                .to_string()
        };
        let record = parse_gemini_line(
            &line("a", json!({ "input": 5, "cached": 9, "tool": 2 })),
            &mut file(),
        )
        .expect("record");
        assert_eq!((record.counts.input, record.counts.cache_read), (2.0, 9.0));
        assert_eq!(
            parse_gemini_line(&line("", json!({ "input": 5 })), &mut file()),
            None
        );
        assert_eq!(
            parse_gemini_line(&line("b", json!({ "thoughts": 0 })), &mut file()),
            None
        );
    }

    #[test]
    fn gemini_sources_match_chat_files() {
        let Some(UsageSource::Jsonl {
            matches, prefilter, ..
        }) = PROVIDER.usage
        else {
            panic!("gemini reads jsonl");
        };
        let UsageSource::Json {
            matches: matches_legacy,
            ..
        } = LEGACY
        else {
            panic!("legacy gemini reads json");
        };
        assert!(matches("/h/.gemini/tmp/abc/chats/session-1.jsonl"));
        assert!(!matches("/h/.gemini/tmp/abc/logs.json"));
        assert!(matches_legacy("/h/.gemini/tmp/abc/chats/session-1.json"));
        assert_eq!(prefilter, r#""tokens""#);
    }

    #[test]
    fn chat_paths_follow_the_regex_line_rules() {
        assert!(is_chat_document("/chats/.json"));
        assert!(!is_chat_document("/chats.json"));
        assert!(!is_chat_document("/chats/a.jsonl"));
        assert!(!is_chat_document("/chats/a\nb.json"));
        assert!(is_chat_document("/chats/a\n/chats/b.json"));
        assert!(!is_chat_document("/chats/a\u{2028}b.json"));
        assert!(is_chat_document("/a/chats/b/c/d.json"));
        assert!(is_chat_log("/chats/x.jsonl"));
        assert!(!is_chat_log("/chats/x\r.jsonl"));
        assert!(!is_chat_log("/chats/x.json"));
    }
}
