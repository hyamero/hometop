use super::{LimitsSpec, PROBE_TIMEOUT, Pace, Provider};
use crate::core::exec::{self, ExecError};
use crate::core::json::{as_number, as_object, as_string, parse_json};
use crate::core::num::{js_number_string, js_round};
use crate::core::paths::{Env, which};
use crate::core::time::local_date;
use crate::core::types::{LimitWindow, Limits, ToolId};
use serde_json::Value;
use std::time::Duration;

/// `gh` answers this from its own sign-in; hometop never sees the token.
pub const PROBE_ARGS: [&str; 2] = ["api", "/copilot_internal/user"];

/// `(quota_snapshots key, window id)`, premium first.
const QUOTAS: [(&str, &str); 3] = [
    ("premium_interactions", "premium"),
    ("chat", "chat"),
    ("completions", "completions"),
];

/// Local midnight of the `YYYY-MM-DD` (ASCII digits) the value starts with.
fn reset_date(value: Option<&str>) -> Option<f64> {
    let value = value?;
    let is_date = value
        .as_bytes()
        .get(..10)?
        .iter()
        .enumerate()
        .all(|(at, byte)| {
            if at == 4 || at == 7 {
                *byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    if !is_date {
        return None;
    }
    let number = |range: std::ops::Range<usize>| value[range].parse::<f64>().ok();
    Some(local_date(
        number(0..4)?,
        number(5..7)? - 1.0,
        number(8..10)?,
    ))
}

pub fn parse_copilot_user(body: &Value) -> Result<Limits, String> {
    let user = body.as_object();
    let field = |key: &str| user.and_then(|user| user.get(key));
    let snapshots = as_object(field("quota_snapshots"));
    let resets_at = reset_date(as_string(field("quota_reset_date")));
    let mut windows = Vec::new();
    let mut notes = Vec::new();
    for (key, id) in QUOTAS {
        let Some(quota) = as_object(snapshots.and_then(|snapshots| snapshots.get(key))) else {
            continue;
        };
        let is_true = |key: &str| quota.get(key) == Some(&Value::Bool(true));
        if !is_true("has_quota")
            || is_true("unlimited")
            || as_number(quota.get("entitlement")) <= 0.0
        {
            continue;
        }
        let used_percent =
            js_round((100.0 - as_number(quota.get("percent_remaining"))) * 10.0) / 10.0;
        windows.push(LimitWindow {
            id: id.to_string(),
            label: id.to_string(),
            used_percent,
            resets_at,
        });
        let overage = as_number(quota.get("overage_count"));
        if overage > 0.0 {
            notes.push(format!("{id} overage {}", js_number_string(overage)));
        }
    }
    if windows.is_empty() {
        return Err("no copilot quota".to_string());
    }
    Ok(Limits {
        plan: as_string(field("copilot_plan")).map(str::to_string),
        windows,
        notes,
    })
}

/// What Node's `execFile` error message would have said.
fn command_error(error: ExecError) -> String {
    let command_line = format!("gh {}", PROBE_ARGS.join(" "));
    match error {
        ExecError::NotFound => "spawn gh ENOENT".to_string(),
        ExecError::Spawn(error) => error.to_string(),
        ExecError::TooLarge { .. } => "stdout maxBuffer length exceeded".to_string(),
        ExecError::Failed { stderr, .. } | ExecError::TimedOut { stderr } => {
            format!("Command failed: {command_line}\n{stderr}")
        }
    }
}

fn probe_within(env: &Env, timeout: Duration) -> Result<Limits, String> {
    let reply = exec::run_in(&env.vars, "gh", &PROBE_ARGS, timeout).map_err(command_error)?;
    let body = parse_json(&reply).ok_or_else(|| {
        if reply.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
            "Unexpected end of JSON input".to_string()
        } else {
            format!("{reply:?} is not valid JSON")
        }
    })?;
    parse_copilot_user(&body)
}

fn probe(env: &Env) -> Result<Limits, String> {
    probe_within(env, PROBE_TIMEOUT)
}

pub const PROVIDER: Provider = Provider {
    id: ToolId::Copilot,
    name: "Copilot",
    detect: |env| which(env, "gh").is_some(),
    limits: Some(LimitsSpec {
        probe,
        pace: Pace::Every(Duration::from_millis(600_000)),
    }),
    usage: None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::json::parse_json;
    use crate::core::time::local_date;
    use crate::core::types::LimitWindow;
    use crate::providers::fake;
    use serde_json::json;

    const USER: &str = include_str!("../../tests/fixtures/copilot/user.json");

    fn body() -> Value {
        parse_json(USER).expect("fixture")
    }

    fn resets_at() -> Option<f64> {
        Some(local_date(2027.0, 0.0, 1.0))
    }

    fn window(id: &str, used_percent: f64) -> LimitWindow {
        LimitWindow {
            id: id.to_string(),
            label: id.to_string(),
            used_percent,
            resets_at: resets_at(),
        }
    }

    #[test]
    fn parse_copilot_user_keeps_only_quota_windows() {
        assert_eq!(
            parse_copilot_user(&body()),
            Ok(Limits {
                plan: Some("individual".to_string()),
                windows: vec![window("chat", 0.0)],
                notes: vec![],
            })
        );
    }

    #[test]
    fn premium_requests_come_first_and_report_overage() {
        let mut body = body();
        body["quota_snapshots"]["premium_interactions"] = json!({ "entitlement": 300, "remaining": 251,
            "percent_remaining": 83.7, "has_quota": true, "unlimited": false, "overage_count": 4 });
        let limits = parse_copilot_user(&body).expect("limits");
        assert_eq!(
            limits.windows,
            [window("premium", 16.3), window("chat", 0.0)]
        );
        assert_eq!(limits.notes, ["premium overage 4"]);
    }

    #[test]
    fn parse_copilot_user_throws_when_every_quota_is_unlimited() {
        let unlimited = json!({ "entitlement": 0, "remaining": 0, "percent_remaining": 100, "unlimited": true,
            "has_quota": false, "overage_count": 0 });
        let mut body = body();
        body["quota_snapshots"] = json!({ "chat": unlimited, "completions": unlimited, "premium_interactions": unlimited });
        assert!(parse_copilot_user(&body).is_err());
        assert!(parse_copilot_user(&json!({ "message": "Not Found" })).is_err());
    }

    #[test]
    fn reset_dates_need_four_two_two_ascii_digits() {
        let reset_of = |date: Value| {
            let mut body = body();
            body["quota_reset_date"] = date;
            parse_copilot_user(&body).expect("limits").windows[0].resets_at
        };
        assert_eq!(reset_of(json!("2027-01-01T00:00:00Z")), resets_at());
        assert_eq!(
            reset_of(json!("2026-13-01")),
            Some(local_date(2026.0, 12.0, 1.0))
        );
        assert_eq!(reset_of(json!("２０２７-01-01")), None);
        assert_eq!(reset_of(json!("2027-1-01")), None);
        assert_eq!(reset_of(json!(20270101)), None);
    }

    #[test]
    fn the_probe_runs_gh_api_and_parses_its_reply() {
        let (env, dir) = fake::tool(
            "gh",
            &format!("{}\n/bin/cat \"$here/reply\"", fake::RECORD_ARGS),
        );
        std::fs::write(dir.join("reply"), USER).expect("reply");
        assert_eq!(probe(&env), parse_copilot_user(&body()));
        assert_eq!(
            fake::read(&dir, "args"),
            "[api]\n[/copilot_internal/user]\n"
        );
    }

    #[test]
    fn the_probe_fails_on_a_failed_command_or_a_bad_reply() {
        let (env, _) = fake::tool("gh", "echo '{}'; echo 'gh auth login' >&2; exit 1");
        assert!(probe(&env).expect_err("failed").contains("gh auth login"));
        let (env, _) = fake::tool("gh", "echo 'not json'");
        assert!(probe(&env).is_err());
        let (env, _) = fake::tool("gh", "true");
        assert_eq!(probe(&env), Err("Unexpected end of JSON input".to_string()));
    }

    #[test]
    fn the_probe_is_killed_at_the_timeout() {
        let (env, _) = fake::tool("gh", "exec /bin/sleep 10");
        let started = std::time::Instant::now();
        assert!(probe_within(&env, Duration::from_millis(300)).is_err());
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }
}
