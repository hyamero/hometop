use super::{FileState, LimitsSpec, PROBE_TIMEOUT, Pace, Provider, UsageSource, non_empty};
use crate::core::jsmath;
use crate::core::json::{
    as_array, as_number, as_object, as_string, parse_json_object, total_tokens,
};
use crate::core::lines::{Request, first_json_reply};
use crate::core::num::{js_trim, to_fixed};
use crate::core::paths::{Env, exists, which};
use crate::core::time::js_date_parse;
use crate::core::types::{LimitWindow, Limits, TokenCounts, ToolId, UsageRecord};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

pub const PROBE_ARGS: [&str; 16] = [
    "--print",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--tools",
    "",
    "--strict-mcp-config",
    "--mcp-config",
    r#"{"mcpServers":{}}"#,
    "--setting-sources",
    "",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

/// `initialize`, then `get_usage`: the CLI answers from its account, no model is asked anything.
pub const PROBE_REQUESTS: [&str; 2] = [
    r#"{"type":"control_request","request_id":"i","request":{"subtype":"initialize"}}"#,
    r#"{"type":"control_request","request_id":"u","request":{"subtype":"get_usage","skip_behaviors":true}}"#,
];

/// `(rate_limits key, window id, label)`.
const FIXED_WINDOWS: [(&str, &str, &str); 4] = [
    ("five_hour", "5h", "5h"),
    ("seven_day", "week", "week"),
    ("seven_day_opus", "week-opus", "week Opus"),
    ("seven_day_sonnet", "week-sonnet", "week Sonnet"),
];

fn to_window(id: String, label: String, raw: &Map<String, Value>) -> LimitWindow {
    let precise = raw.get("utilization_precise").and_then(Value::as_f64);
    LimitWindow {
        id,
        label,
        used_percent: precise.unwrap_or_else(|| as_number(raw.get("utilization"))),
        resets_at: non_empty(as_string(raw.get("resets_at"))).map(js_date_parse),
    }
}

/// `n.toFixed(digits)`, which throws a RangeError outside 0..=100 digits.
fn fixed(n: f64, digits: f64) -> Result<String, String> {
    let digits = digits.trunc();
    if !(0.0..=100.0).contains(&digits) {
        return Err("toFixed() digits argument must be between 0 and 100".to_string());
    }
    Ok(to_fixed(n, digits as usize))
}

fn extra_usage_note(raw: Option<&Map<String, Value>>) -> Result<Option<String>, String> {
    let Some(raw) = raw.filter(|raw| raw.get("is_enabled") == Some(&Value::Bool(true))) else {
        return Ok(None);
    };
    let places = as_number(raw.get("decimal_places"));
    let scale = jsmath::pow(10.0, places);
    let used = fixed(as_number(raw.get("used_credits")) / scale, places)?;
    let limit = fixed(as_number(raw.get("monthly_limit")) / scale, places)?;
    let currency = as_string(raw.get("currency")).unwrap_or("");
    Ok(Some(
        js_trim(&format!("extra usage {used}/{limit} {currency}")).to_string(),
    ))
}

pub fn parse_claude_usage(response: &Value) -> Result<Limits, String> {
    let body = response.as_object();
    let rate_limits = as_object(body.and_then(|body| body.get("rate_limits")));
    let (Some(body), Some(rate_limits)) = (body, rate_limits) else {
        return Err("claude rate limits unavailable".to_string());
    };
    if body.get("rate_limits_available") != Some(&Value::Bool(true)) {
        return Err("claude rate limits unavailable".to_string());
    }
    let mut windows = Vec::new();
    for (key, id, label) in FIXED_WINDOWS {
        if let Some(raw) = as_object(rate_limits.get(key)) {
            windows.push(to_window(id.to_string(), label.to_string(), raw));
        }
    }
    for scoped in as_array(rate_limits.get("model_scoped")) {
        let raw = scoped.as_object();
        let name = non_empty(as_string(raw.and_then(|raw| raw.get("display_name"))));
        if let (Some(raw), Some(name)) = (raw, name) {
            windows.push(to_window(
                format!("week-{}", name.to_lowercase()),
                format!("week {name}"),
                raw,
            ));
        }
    }
    let note = extra_usage_note(as_object(rate_limits.get("extra_usage")))?;
    Ok(Limits {
        plan: as_string(body.get("subscription_type")).map(str::to_string),
        windows,
        notes: note.into_iter().collect(),
    })
}

/// An assistant message's `usage`.
pub(crate) fn usage_counts(usage: &Map<String, Value>) -> TokenCounts {
    TokenCounts {
        input: as_number(usage.get("input_tokens")),
        output: as_number(usage.get("output_tokens")),
        cache_write: as_number(usage.get("cache_creation_input_tokens")),
        cache_read: as_number(usage.get("cache_read_input_tokens")),
        reasoning: as_number(
            as_object(usage.get("output_tokens_details"))
                .and_then(|details| details.get("thinking_tokens")),
        ),
    }
}

pub fn parse_claude_line(line: &str, _file: &mut FileState) -> Option<UsageRecord> {
    let entry = parse_json_object(line)?;
    if as_string(entry.get("type")) != Some("assistant") {
        return None;
    }
    let message = as_object(entry.get("message"))?;
    let usage = as_object(message.get("usage"))?;
    let timestamp = non_empty(as_string(entry.get("timestamp")))?;
    let counts = usage_counts(usage);
    if total_tokens(&counts) == 0.0 {
        return None;
    }
    let message_id = non_empty(as_string(message.get("id")));
    let request_id = non_empty(as_string(entry.get("requestId")));
    Some(UsageRecord {
        counts,
        tool: ToolId::Claude,
        model: as_string(message.get("model"))
            .unwrap_or("unknown")
            .to_string(),
        time: js_date_parse(timestamp),
        dedup_key: message_id
            .zip(request_id)
            .map(|(message_id, request_id)| format!("claude:{message_id}:{request_id}")),
    })
}

/// Our environment minus `CLAUDE_*`, `ANTHROPIC_*` and `CLAUDECODE`, so an inherited session or API key can't
/// steer the probe away from the signed-in CLI. A `DISABLE_AUTOUPDATER` of the caller's own still wins.
fn probe_env(env: &Env) -> HashMap<String, String> {
    let mut vars = HashMap::from([("DISABLE_AUTOUPDATER".to_string(), "1".to_string())]);
    vars.extend(
        env.vars
            .iter()
            .filter(|(key, _)| {
                !(key.starts_with("CLAUDE_")
                    || key.starts_with("ANTHROPIC_")
                    || *key == "CLAUDECODE")
            })
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    vars
}

/// The `get_usage` reply among the CLI's stream-json lines.
fn pick(message: &Value) -> Result<Option<Limits>, String> {
    let outer = message.as_object();
    let response = as_object(outer.and_then(|outer| outer.get("response")));
    let is_usage_reply = as_string(outer.and_then(|outer| outer.get("type")))
        == Some("control_response")
        && as_string(response.and_then(|response| response.get("request_id"))) == Some("u");
    if !is_usage_reply {
        return Ok(None);
    }
    let usage = response.and_then(|response| response.get("response"));
    parse_claude_usage(usage.unwrap_or(&Value::Null)).map(Some)
}

fn probe_within(env: &Env, timeout: Duration) -> Result<Limits, String> {
    let request = Request {
        command: "claude".to_string(),
        args: PROBE_ARGS.map(str::to_string).to_vec(),
        env: Some(probe_env(env)),
        stdin_lines: PROBE_REQUESTS.map(str::to_string).to_vec(),
        timeout,
    };
    first_json_reply(&request, pick).map_err(|error| error.to_string())
}

fn probe(env: &Env) -> Result<Limits, String> {
    probe_within(env, PROBE_TIMEOUT)
}

pub(crate) fn claude_dir(env: &Env) -> PathBuf {
    env.vars
        .get("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| env.home.join(".claude"), PathBuf::from)
}

fn projects_dir(env: &Env) -> PathBuf {
    claude_dir(env).join("projects")
}

pub const PROVIDER: Provider = Provider {
    id: ToolId::Claude,
    name: "Claude",
    detect: |env| which(env, "claude").is_some() || exists(&projects_dir(env)),
    limits: Some(LimitsSpec {
        probe,
        pace: Pace::Activity,
    }),
    usage: Some(UsageSource::Jsonl {
        roots: |env| vec![projects_dir(env)],
        matches: |path| path.ends_with(".jsonl"),
        prefilter: r#""usage""#,
        parse_line: parse_claude_line,
        limits_from_line: None,
    }),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::json::parse_json;
    use crate::core::time::js_date_parse;
    use crate::core::types::{LimitWindow, TokenCounts};
    use crate::providers::fake;
    use serde_json::json;
    use std::time::Instant;

    const GET_USAGE: &str = include_str!("../../tests/fixtures/claude/get-usage.json");
    const SESSION: &str = include_str!("../../tests/fixtures/claude/session.jsonl");

    fn usage_response() -> Value {
        parse_json(GET_USAGE).expect("fixture")["response"]["response"].clone()
    }

    fn window(id: &str, label: &str, used_percent: f64, resets_at: Option<f64>) -> LimitWindow {
        LimitWindow {
            id: id.to_string(),
            label: label.to_string(),
            used_percent,
            resets_at,
        }
    }

    #[test]
    fn parse_claude_usage_maps_the_rate_limit_windows() {
        assert_eq!(
            parse_claude_usage(&usage_response()),
            Ok(Limits {
                plan: Some("team".to_string()),
                windows: vec![
                    window(
                        "5h",
                        "5h",
                        9.6,
                        Some(js_date_parse("2026-12-09T14:00:00.897Z"))
                    ),
                    window(
                        "week",
                        "week",
                        54.2,
                        Some(js_date_parse("2026-12-11T00:00:00.897Z"))
                    ),
                    window(
                        "week-fable",
                        "week Fable",
                        0.0,
                        Some(js_date_parse("2026-12-11T00:00:00Z"))
                    ),
                ],
                notes: vec![],
            })
        );
    }

    #[test]
    fn parse_claude_usage_adds_opus_sonnet_and_extra_usage() {
        let mut response = usage_response();
        let rate_limits = response["rate_limits"]
            .as_object_mut()
            .expect("rate limits");
        rate_limits.insert(
            "five_hour".into(),
            json!({ "utilization": 12, "resets_at": null }),
        );
        rate_limits.insert(
            "seven_day_opus".into(),
            json!({ "utilization": 40, "utilization_precise": 40.5, "resets_at": "2026-12-11T00:00:00Z" }),
        );
        rate_limits.insert(
            "seven_day_sonnet".into(),
            json!({ "utilization": 3, "resets_at": "2026-12-11T00:00:00Z" }),
        );
        rate_limits.insert(
            "extra_usage".into(),
            json!({ "is_enabled": true, "monthly_limit": 5000, "used_credits": 1234, "currency": "EUR", "decimal_places": 2 }),
        );
        rate_limits.insert("model_scoped".into(), json!([]));
        let limits = parse_claude_usage(&response).expect("limits");
        let rows: Vec<(&str, &str, f64)> = limits
            .windows
            .iter()
            .map(|window| {
                (
                    window.id.as_str(),
                    window.label.as_str(),
                    window.used_percent,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("5h", "5h", 12.0),
                ("week", "week", 54.2),
                ("week-opus", "week Opus", 40.5),
                ("week-sonnet", "week Sonnet", 3.0),
            ]
        );
        assert_eq!(limits.windows[0].resets_at, None);
        assert_eq!(limits.notes, ["extra usage 12.34/50.00 EUR"]);
    }

    #[test]
    fn parse_claude_usage_throws_when_rate_limits_are_unavailable() {
        assert!(parse_claude_usage(&json!({ "rate_limits_available": false })).is_err());
        assert!(parse_claude_usage(&Value::Null).is_err());
    }

    #[test]
    fn extra_usage_without_a_currency_is_trimmed_and_bad_places_throw() {
        let with_extra = |extra: Value| {
            let mut response = usage_response();
            response["rate_limits"]["extra_usage"] = extra;
            parse_claude_usage(&response)
        };
        assert_eq!(
            with_extra(json!({ "is_enabled": true, "used_credits": 5, "monthly_limit": 10 }))
                .expect("limits")
                .notes,
            ["extra usage 5/10"]
        );
        assert_eq!(
            with_extra(json!({ "is_enabled": true, "used_credits": 125, "monthly_limit": 1000, "decimal_places": 1.9 }))
                .expect("limits")
                .notes,
            ["extra usage 1.6/12.6"]
        );
        assert!(with_extra(json!({ "is_enabled": true, "decimal_places": -1 })).is_err());
        assert!(with_extra(json!({ "is_enabled": true, "decimal_places": 101 })).is_err());
    }

    #[test]
    fn scoped_windows_without_a_name_are_skipped_and_an_empty_reset_is_null() {
        let mut response = usage_response();
        response["rate_limits"]["model_scoped"] = json!([
            { "display_name": "", "utilization": 1 },
            "x",
            { "display_name": "ÉLAN", "utilization": "9", "resets_at": "" }
        ]);
        let limits = parse_claude_usage(&response).expect("limits");
        assert_eq!(
            limits.windows[2],
            window("week-élan", "week ÉLAN", 0.0, None)
        );
        assert_eq!(limits.windows.len(), 3);
    }

    #[test]
    fn parse_claude_line_reads_assistant_usage_and_skips_the_rest() {
        let mut file = FileState::new("/x/session.jsonl");
        let records: Vec<Option<UsageRecord>> = SESSION
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(|line| parse_claude_line(line, &mut file))
            .collect();
        let first = UsageRecord {
            counts: TokenCounts {
                input: 2.0,
                output: 482.0,
                cache_write: 27527.0,
                cache_read: 21759.0,
                reasoning: 292.0,
            },
            tool: ToolId::Claude,
            model: "claude-opus-5-5".to_string(),
            time: js_date_parse("2026-12-07T04:02:59.306Z"),
            dedup_key: Some("claude:msg_1:req_1".to_string()),
        };
        assert_eq!(records[0].as_ref(), Some(&first));
        assert_eq!(records[1].as_ref(), Some(&first));
        assert_eq!(records[2], None);
        assert_eq!(records[3], None);
        assert_eq!(records[4], None);
        let last = records[5].as_ref().expect("last record");
        assert_eq!(last.dedup_key, None);
        assert_eq!(last.counts.reasoning, 0.0);
        assert_eq!(last.counts.output, 20.0);
    }

    #[test]
    fn an_empty_timestamp_or_id_counts_as_missing() {
        let mut file = FileState::new("/x/a.jsonl");
        let line = |timestamp: &str, id: &str| {
            json!({ "type": "assistant", "timestamp": timestamp, "requestId": "r",
                    "message": { "id": id, "usage": { "input_tokens": 1 } } })
            .to_string()
        };
        assert_eq!(parse_claude_line(&line("", "m"), &mut file), None);
        let record =
            parse_claude_line(&line("2026-12-07T04:02:59Z", ""), &mut file).expect("record");
        assert_eq!(record.dedup_key, None);
        assert_eq!(record.model, "unknown");
        let unparseable = parse_claude_line(&line("soon", "m"), &mut file).expect("record");
        assert!(unparseable.time.is_nan());
    }

    #[test]
    fn claude_usage_prefilter() {
        match PROVIDER.usage {
            Some(UsageSource::Jsonl {
                prefilter,
                matches,
                limits_from_line,
                ..
            }) => {
                assert_eq!(prefilter, r#""usage""#);
                assert!(matches("/h/.claude/projects/p/s.jsonl"));
                assert!(!matches("/h/.claude/projects/p/s.json"));
                assert!(limits_from_line.is_none());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn usage_roots_follow_claude_config_dir() {
        let Some(UsageSource::Jsonl { roots, .. }) = PROVIDER.usage else {
            panic!("claude reads jsonl usage");
        };
        let mut env = fake::tool("claude", "exit 0").0;
        assert_eq!(roots(&env), [env.home.join(".claude/projects")]);
        env.vars
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/elsewhere".to_string());
        assert_eq!(roots(&env), [PathBuf::from("/elsewhere/projects")]);
    }

    const FAKE_CLAUDE: &str = r#"
{RECORD_ARGS}
/usr/bin/env > "$here/env"
read -r first; read -r second
printf '%s\n%s\n' "$first" "$second" > "$here/stdin"
printf '%s\n' 'not json' '{"type":"control_response","response":{"request_id":"i","response":{}}}'
/bin/cat "$here/reply"
exec /bin/sleep 10"#;

    #[test]
    fn the_probe_asks_claude_for_usage_and_nothing_else() {
        let (mut env, dir) = fake::tool(
            "claude",
            &FAKE_CLAUDE.replace("{RECORD_ARGS}", fake::RECORD_ARGS),
        );
        std::fs::write(dir.join("reply"), GET_USAGE).expect("reply");
        for (key, value) in [
            ("CLAUDE_CONFIG_DIR", "/elsewhere"),
            ("ANTHROPIC_API_KEY", "placeholder"),
            ("CLAUDECODE", "1"),
            ("CLAUDECODEX", "kept"),
            ("MY_CLAUDE_THING", "kept"),
        ] {
            env.vars.insert(key.to_string(), value.to_string());
        }
        let started = Instant::now();
        let limits = probe(&env).expect("limits");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(
            limits,
            parse_claude_usage(&usage_response()).expect("fixture")
        );

        let args: Vec<String> = PROBE_ARGS.iter().map(|arg| format!("[{arg}]")).collect();
        assert_eq!(fake::read(&dir, "args"), args.join("\n") + "\n");
        assert_eq!(
            fake::read(&dir, "args"),
            "[--print]\n[--input-format]\n[stream-json]\n[--output-format]\n[stream-json]\n[--verbose]\n\
             [--no-session-persistence]\n[--tools]\n[]\n[--strict-mcp-config]\n[--mcp-config]\n\
             [{\"mcpServers\":{}}]\n[--setting-sources]\n[]\n[--settings]\n[{\"disableAllHooks\":true}]\n"
        );
        assert_eq!(fake::read(&dir, "stdin"), PROBE_REQUESTS.join("\n") + "\n");

        let child_env = fake::child_env(&dir);
        let path = format!("PATH={}", env.path);
        assert_eq!(
            child_env,
            [
                "CLAUDECODEX=kept",
                "DISABLE_AUTOUPDATER=1",
                "MY_CLAUDE_THING=kept",
                path.as_str()
            ]
        );
    }

    #[test]
    fn the_callers_disable_autoupdater_wins() {
        let env = Env {
            vars: HashMap::from([("DISABLE_AUTOUPDATER".to_string(), "0".to_string())]),
            ..fake::tool("claude", "exit 0").0
        };
        assert_eq!(
            probe_env(&env)
                .get("DISABLE_AUTOUPDATER")
                .map(String::as_str),
            Some("0")
        );
    }

    #[test]
    fn the_probe_fails_when_rate_limits_are_unavailable() {
        let (env, dir) = fake::tool("claude", r#"/bin/cat "$here/reply"; exec /bin/sleep 10"#);
        std::fs::write(
            dir.join("reply"),
            r#"{"type":"control_response","response":{"request_id":"u","response":{"rate_limits_available":false}}}"#.to_string() + "\n",
        )
        .expect("reply");
        assert_eq!(
            probe(&env),
            Err("claude rate limits unavailable".to_string())
        );
    }

    #[test]
    fn the_probe_is_killed_at_the_timeout() {
        let (env, dir) = fake::tool("claude", r#"echo $$ > "$here/pid"; exec /bin/sleep 10"#);
        let started = Instant::now();
        let error = probe_within(&env, Duration::from_millis(300)).expect_err("timed out");
        assert_eq!(error, "claude timed out after 300 ms");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        // Under load the shell can be killed before it writes its pid; then there is nothing left to check.
        let written = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
        if let Ok(pid) = written.trim().parse::<i32>() {
            // SAFETY: signal 0 only checks whether the process exists.
            assert_ne!(unsafe { libc::kill(pid, 0) }, 0);
        }
    }

    #[test]
    fn the_probe_fails_without_claude() {
        let (mut env, _) = fake::tool("not-claude", "exit 0");
        env.vars
            .insert("PATH".to_string(), "/nonexistent".to_string());
        assert!(probe(&env).is_err());
    }
}
