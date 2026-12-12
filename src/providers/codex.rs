use super::{FileState, LimitsSpec, PROBE_TIMEOUT, Pace, Provider, UsageSource, non_empty};
use crate::core::json::{as_number, as_object, as_string, js_stringify, parse_json_object};
use crate::core::lines::{Request, first_json_reply};
use crate::core::num::{js_max, js_number_string, js_round, js_sort_by};
use crate::core::paths::{Env, exists, which};
use crate::core::time::js_date_parse;
use crate::core::types::{LimitWindow, Limits, TokenCounts, ToolId, UsageRecord};
use crate::state::LogLimits;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::time::Duration;

pub const PROBE_ARGS: [&str; 3] = ["-c", "features.plugins=false", "app-server"];

/// `initialize`, `initialized`, then `account/rateLimits/read`: no thread is started, no model is asked anything.
pub fn probe_requests() -> [String; 3] {
    let version = Value::from(crate::VERSION);
    [
        format!(
            r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"hometop","title":"hometop","version":{version}}},"capabilities":null}}}}"#
        ),
        r#"{"method":"initialized"}"#.to_string(),
        r#"{"id":2,"method":"account/rateLimits/read","params":{}}"#.to_string(),
    ]
}

/// The key names of one window in the app-server reply (camelCase) or in a session log (snake_case).
struct WindowFields {
    used: &'static str,
    minutes: &'static str,
    resets: &'static str,
}

const CAMEL_FIELDS: WindowFields = WindowFields {
    used: "usedPercent",
    minutes: "windowDurationMins",
    resets: "resetsAt",
};

const SNAKE_FIELDS: WindowFields = WindowFields {
    used: "used_percent",
    minutes: "window_minutes",
    resets: "resets_at",
};

fn window_name(minutes: f64) -> (String, String) {
    if minutes == 300.0 {
        ("5h".to_string(), "5h".to_string())
    } else if minutes == 10080.0 {
        ("week".to_string(), "week".to_string())
    } else {
        (
            format!("{}m", js_number_string(minutes)),
            format!("{}h", js_number_string(js_round(minutes / 60.0))),
        )
    }
}

/// Windows ordered by length, whichever slot the CLI put them in.
fn to_windows(snapshot: &Map<String, Value>, fields: &WindowFields) -> Vec<LimitWindow> {
    let mut slots: Vec<&Map<String, Value>> = [snapshot.get("primary"), snapshot.get("secondary")]
        .into_iter()
        .filter_map(as_object)
        .collect();
    js_sort_by(&mut slots, |a, b| {
        as_number(a.get(fields.minutes)) - as_number(b.get(fields.minutes))
    });
    slots
        .into_iter()
        .map(|raw| {
            let (id, label) = window_name(as_number(raw.get(fields.minutes)));
            let resets_at = as_number(raw.get(fields.resets));
            LimitWindow {
                id,
                label,
                used_percent: as_number(raw.get(fields.used)),
                resets_at: (resets_at > 0.0).then_some(resets_at * 1000.0),
            }
        })
        .collect()
}

pub fn parse_codex_rate_limits(result: &Value) -> Result<Limits, String> {
    let body = result.as_object();
    let field = |key: &str| body.and_then(|body| body.get(key));
    let snapshot =
        as_object(as_object(field("rateLimitsByLimitId")).and_then(|by_id| by_id.get("codex")))
            .or_else(|| as_object(field("rateLimits")));
    let Some(snapshot) = snapshot else {
        return Err("codex rate limits unavailable".to_string());
    };
    let mut notes = Vec::new();
    let credits = as_object(snapshot.get("credits"));
    if let Some(credits) =
        credits.filter(|credits| credits.get("hasCredits") == Some(&Value::Bool(true)))
    {
        let balance = as_string(credits.get("balance")).map_or_else(
            || js_number_string(as_number(credits.get("balance"))),
            str::to_string,
        );
        notes.push(format!("credits {balance}"));
    }
    let banked = as_number(
        as_object(field("rateLimitResetCredits")).and_then(|reset| reset.get("availableCount")),
    );
    if banked > 0.0 {
        let plural = if banked == 1.0 { "" } else { "s" };
        notes.push(format!("{} banked reset{plural}", js_number_string(banked)));
    }
    Ok(Limits {
        plan: as_string(snapshot.get("planType")).map(str::to_string),
        windows: to_windows(snapshot, &CAMEL_FIELDS),
        notes,
    })
}

pub fn parse_codex_log_limits(rate_limits: &Value) -> Result<Limits, String> {
    let Some(snapshot) = rate_limits.as_object() else {
        return Err("codex log has no rate limits".to_string());
    };
    Ok(Limits {
        plan: as_string(snapshot.get("plan_type")).map(str::to_string),
        windows: to_windows(snapshot, &SNAKE_FIELDS),
        notes: Vec::new(),
    })
}

fn token_count_payload(entry: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let payload = as_object(entry.get("payload"))?;
    (as_string(entry.get("type")) == Some("event_msg")
        && as_string(payload.get("type")) == Some("token_count"))
    .then_some(payload)
}

/// Node's `path.basename(path, ".jsonl")`.
fn session_name(path: &str) -> &str {
    let base = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    match base.strip_suffix(".jsonl") {
        Some(stem) if !stem.is_empty() => stem,
        _ => base,
    }
}

pub fn parse_codex_line(line: &str, file: &mut FileState) -> Option<UsageRecord> {
    let entry = parse_json_object(line)?;
    if as_string(entry.get("type")) == Some("turn_context") {
        let payload = as_object(entry.get("payload"));
        if let Some(model) = non_empty(as_string(payload.and_then(|payload| payload.get("model"))))
        {
            file.model = Some(model.to_string());
        }
        return None;
    }
    let info = as_object(token_count_payload(&entry)?.get("info"))?;
    let last = as_object(info.get("last_token_usage"))?;
    let timestamp = non_empty(as_string(entry.get("timestamp")))?;
    let cache_read = as_number(last.get("cached_input_tokens"));
    let cache_write = as_number(last.get("cache_write_input_tokens"));
    let total = as_number(
        as_object(info.get("total_token_usage")).and_then(|total| total.get("total_tokens")),
    );
    Some(UsageRecord {
        counts: TokenCounts {
            input: js_max(
                0.0,
                as_number(last.get("input_tokens")) - cache_read - cache_write,
            ),
            output: as_number(last.get("output_tokens")),
            cache_write,
            cache_read,
            reasoning: as_number(last.get("reasoning_output_tokens")),
        },
        tool: ToolId::Codex,
        model: file.model.clone().unwrap_or_else(|| "unknown".to_string()),
        time: js_date_parse(timestamp),
        dedup_key: (total > 0.0).then(|| {
            format!(
                "codex:{}:{}",
                session_name(&file.path),
                js_number_string(total)
            )
        }),
    })
}

pub fn codex_limits_from_line(line: &str) -> Option<LogLimits> {
    let entry = parse_json_object(line)?;
    let rate_limits = token_count_payload(&entry)?
        .get("rate_limits")
        .filter(|value| value.is_object())?;
    let timestamp = non_empty(as_string(entry.get("timestamp")))?;
    Some(LogLimits {
        at: js_date_parse(timestamp),
        limits: parse_codex_log_limits(rate_limits).ok()?,
    })
}

/// The reply to request 2. Every JSON line is read as `{ id, method, result, error }`, so a bare `null` line fails
/// the probe the way reading a property of null throws.
fn pick(message: &Value) -> Result<Option<Limits>, String> {
    if message.is_null() {
        return Err("Cannot read properties of null (reading 'method')".to_string());
    }
    let field = |key: &str| message.as_object().and_then(|reply| reply.get(key));
    if field("method").is_some() || field("id").and_then(Value::as_f64) != Some(2.0) {
        return Ok(None);
    }
    if let Some(error) = field("error") {
        return Err(format!("codex: {}", js_stringify(error)));
    }
    parse_codex_rate_limits(field("result").unwrap_or(&Value::Null)).map(Some)
}

fn probe_within(env: &Env, timeout: Duration) -> Result<Limits, String> {
    let request = Request {
        command: "codex".to_string(),
        args: PROBE_ARGS.map(str::to_string).to_vec(),
        env: Some(env.vars.clone()),
        stdin_lines: probe_requests().to_vec(),
        timeout,
    };
    first_json_reply(&request, pick).map_err(|error| error.to_string())
}

fn probe(env: &Env) -> Result<Limits, String> {
    probe_within(env, PROBE_TIMEOUT)
}

pub(crate) fn codex_home(env: &Env) -> PathBuf {
    env.vars
        .get("CODEX_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| env.home.join(".codex"), PathBuf::from)
}

fn sessions_dir(env: &Env) -> PathBuf {
    codex_home(env).join("sessions")
}

pub const PROVIDER: Provider = Provider {
    id: ToolId::Codex,
    name: "Codex",
    detect: |env| which(env, "codex").is_some() || exists(&sessions_dir(env)),
    limits: Some(LimitsSpec {
        probe,
        pace: Pace::Every(Duration::from_millis(60_000)),
    }),
    usage: Some(UsageSource::Jsonl {
        roots: |env| vec![sessions_dir(env)],
        matches: |path| path.ends_with(".jsonl"),
        prefilter: "",
        parse_line: parse_codex_line,
        limits_from_line: Some(codex_limits_from_line),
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

    const ROLLOUT_NAME: &str = "rollout-2026-12-03T03-14-10-abc";
    const ROLLOUT: &str =
        include_str!("../../tests/fixtures/codex/rollout-2026-12-03T03-14-10-abc.jsonl");
    const RATE_LIMITS: &str = include_str!("../../tests/fixtures/codex/rate-limits.json");

    fn result() -> Value {
        parse_json(RATE_LIMITS).expect("fixture")
    }

    fn lines() -> Vec<&'static str> {
        ROLLOUT
            .split('\n')
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn window(id: &str, used_percent: f64, resets_at: f64) -> LimitWindow {
        LimitWindow {
            id: id.to_string(),
            label: id.to_string(),
            used_percent,
            resets_at: Some(resets_at),
        }
    }

    fn expected_windows() -> Vec<LimitWindow> {
        vec![
            window("5h", 31.0, 1796832592000.0),
            window("week", 12.0, 1797419392000.0),
        ]
    }

    #[test]
    fn parse_codex_rate_limits_prefers_rate_limits_by_limit_id_codex() {
        assert_eq!(
            parse_codex_rate_limits(&result()),
            Ok(Limits {
                plan: Some("team".to_string()),
                windows: expected_windows(),
                notes: vec!["2 banked resets".to_string()],
            })
        );
    }

    #[test]
    fn parse_codex_rate_limits_maps_windows_by_duration_not_slot() {
        let mut swapped = result();
        let codex = swapped["rateLimitsByLimitId"]["codex"]
            .as_object_mut()
            .expect("codex");
        let primary = codex["primary"].clone();
        codex.insert("primary".into(), codex["secondary"].clone());
        codex.insert("secondary".into(), primary);
        assert_eq!(
            parse_codex_rate_limits(&swapped).expect("limits").windows,
            expected_windows()
        );
    }

    #[test]
    fn parse_codex_rate_limits_falls_back_to_rate_limits_and_reports_credits() {
        let mut rate_limits = result()["rateLimits"].clone();
        rate_limits["credits"] =
            json!({ "hasCredits": true, "unlimited": false, "balance": "12.50" });
        let limits =
            parse_codex_rate_limits(&json!({ "rateLimits": rate_limits })).expect("limits");
        let used: Vec<f64> = limits
            .windows
            .iter()
            .map(|window| window.used_percent)
            .collect();
        assert_eq!(used, [0.0, 0.0]);
        assert_eq!(limits.notes, ["credits 12.50"]);
    }

    #[test]
    fn parse_codex_rate_limits_throws_without_any_rate_limits() {
        assert!(parse_codex_rate_limits(&json!({})).is_err());
        assert!(parse_codex_rate_limits(&Value::Null).is_err());
    }

    #[test]
    fn odd_windows_numeric_credits_and_one_banked_reset() {
        let body = json!({
            "rateLimits": {
                "primary": { "usedPercent": 1, "windowDurationMins": 90, "resetsAt": 0 },
                "secondary": null,
                "credits": { "hasCredits": true, "balance": 3.5 }
            },
            "rateLimitResetCredits": { "availableCount": 1 }
        });
        let limits = parse_codex_rate_limits(&body).expect("limits");
        assert_eq!(
            limits.windows,
            [LimitWindow {
                id: "90m".to_string(),
                label: "2h".to_string(),
                used_percent: 1.0,
                resets_at: None,
            }]
        );
        assert_eq!(limits.notes, ["credits 3.5", "1 banked reset"]);
        assert_eq!(limits.plan, None);
    }

    #[test]
    fn parse_codex_line_reads_token_counts_with_the_turn_model() {
        let lines = lines();
        let mut file = FileState::new(format!("/x/{ROLLOUT_NAME}.jsonl"));
        assert_eq!(parse_codex_line(lines[0], &mut file), None);
        assert_eq!(file.model.as_deref(), Some("gpt-6.2-sol"));
        let record = UsageRecord {
            counts: TokenCounts {
                input: 16493.0,
                output: 142.0,
                cache_write: 0.0,
                cache_read: 7040.0,
                reasoning: 0.0,
            },
            tool: ToolId::Codex,
            model: "gpt-6.2-sol".to_string(),
            time: js_date_parse("2026-12-03T03:14:15.767Z"),
            dedup_key: Some(format!("codex:{ROLLOUT_NAME}:23675")),
        };
        assert_eq!(parse_codex_line(lines[1], &mut file), Some(record.clone()));
        assert_eq!(parse_codex_line(lines[2], &mut file), Some(record));
        assert_eq!(parse_codex_line(lines[3], &mut file), None);
    }

    #[test]
    fn parse_codex_line_without_a_turn_context_uses_an_unknown_model() {
        let mut file = FileState::new("/x/a.jsonl");
        assert_eq!(
            parse_codex_line(lines()[1], &mut file).map(|record| record.model),
            Some("unknown".to_string())
        );
    }

    #[test]
    fn an_empty_turn_model_is_ignored_and_the_dedup_key_uses_the_basename() {
        let mut file = FileState::new("/x/.jsonl");
        parse_codex_line(
            r#"{"type":"turn_context","payload":{"model":""}}"#,
            &mut file,
        );
        assert_eq!(file.model, None);
        let record = parse_codex_line(lines()[1], &mut file).expect("record");
        assert_eq!(record.dedup_key.as_deref(), Some("codex:.jsonl:23675"));
        let mut file = FileState::new("/x/b.jsonl/");
        let record = parse_codex_line(lines()[1], &mut file).expect("record");
        assert_eq!(record.dedup_key.as_deref(), Some("codex:b:23675"));
    }

    #[test]
    fn codex_limits_from_line_reads_the_snake_case_rate_limits() {
        let lines = lines();
        assert_eq!(
            codex_limits_from_line(lines[1]),
            Some(LogLimits {
                at: js_date_parse("2026-12-03T03:14:15.767Z"),
                limits: Limits {
                    plan: Some("team".to_string()),
                    windows: vec![
                        window("5h", 4.0, 1796285650000.0),
                        window("week", 11.5, 1796872450000.0)
                    ],
                    notes: vec![],
                },
            })
        );
        assert_eq!(codex_limits_from_line(lines[0]), None);
        assert_eq!(codex_limits_from_line(lines[3]), None);
        let logged = parse_json(lines[1]).expect("line");
        assert_eq!(
            parse_codex_log_limits(&logged["payload"]["rate_limits"])
                .expect("limits")
                .plan
                .as_deref(),
            Some("team")
        );
    }

    #[test]
    fn codex_usage_reads_every_line() {
        match PROVIDER.usage {
            Some(UsageSource::Jsonl {
                prefilter,
                limits_from_line,
                ..
            }) => {
                assert_eq!(prefilter, "");
                assert!(limits_from_line.is_some());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn probe_requests_match_0_1_0() {
        assert_eq!(
            probe_requests(),
            [
                format!(
                    r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"hometop","title":"hometop","version":"{}"}},"capabilities":null}}}}"#,
                    crate::VERSION
                ),
                r#"{"method":"initialized"}"#.to_string(),
                r#"{"id":2,"method":"account/rateLimits/read","params":{}}"#.to_string(),
            ]
        );
    }

    const FAKE_CODEX: &str = r#"
{RECORD_ARGS}
/usr/bin/env > "$here/env"
read -r first; read -r second; read -r third
printf '%s\n%s\n%s\n' "$first" "$second" "$third" > "$here/stdin"
printf '%s\n' '{"id":1,"result":{}}' '{"method":"account/rateLimits/updated","id":2,"params":{}}' '[2]' '"x"'
/bin/cat "$here/reply"
exec /bin/sleep 10"#;

    fn fake_codex(reply: &str) -> (Env, std::path::PathBuf) {
        let (env, dir) = fake::tool(
            "codex",
            &FAKE_CODEX.replace("{RECORD_ARGS}", fake::RECORD_ARGS),
        );
        std::fs::write(dir.join("reply"), format!("{reply}\n")).expect("reply");
        (env, dir)
    }

    #[test]
    fn the_probe_asks_the_app_server_for_rate_limits_only() {
        let (mut env, dir) =
            fake_codex(&format!("{{\"id\":2.0,\"result\":{}}}", RATE_LIMITS.trim()));
        env.vars
            .insert("CODEX_HOME".to_string(), "/kept".to_string());
        let started = Instant::now();
        assert_eq!(probe(&env), parse_codex_rate_limits(&result()));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(
            fake::read(&dir, "args"),
            "[-c]\n[features.plugins=false]\n[app-server]\n"
        );
        assert_eq!(
            fake::read(&dir, "stdin"),
            probe_requests().join("\n") + "\n"
        );
        assert!(
            fake::read(&dir, "env")
                .lines()
                .any(|line| line == "CODEX_HOME=/kept")
        );
    }

    #[test]
    fn an_error_reply_rejects_with_its_json() {
        let (env, _) = fake_codex(r#"{"id":2,"error":{"message":"no","code":-1}}"#);
        assert_eq!(
            probe(&env),
            Err(r#"codex: {"code":-1,"message":"no"}"#.to_string())
        );
        let (env, _) = fake_codex(r#"{"id":2,"error":null,"result":{}}"#);
        assert_eq!(probe(&env), Err("codex: null".to_string()));
    }

    #[test]
    fn a_null_message_rejects_like_a_property_read_on_null() {
        let (env, _) = fake_codex("null");
        assert_eq!(
            probe(&env),
            Err("Cannot read properties of null (reading 'method')".to_string())
        );
    }

    #[test]
    fn the_probe_is_killed_at_the_timeout() {
        let (env, _) = fake::tool("codex", "exec /bin/sleep 10");
        let started = Instant::now();
        assert_eq!(
            probe_within(&env, Duration::from_millis(300)),
            Err("codex timed out after 300 ms".to_string())
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }
}
