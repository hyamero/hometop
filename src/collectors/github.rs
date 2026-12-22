//! The GitHub contribution calendar.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::core::exec::{self, ExecError};
use crate::core::json::{as_array, as_number, as_object, as_string, parse_error, parse_json};
use crate::core::num::{js_number_string, js_trim};
use crate::core::paths::{Env, current_env};
use crate::core::time::day_offset;
use crate::logs::cache::{uv_error, write_atomically};
use crate::state::{Calendar, CalendarDay};

#[derive(Clone, Debug, PartialEq)]
pub struct CachedCalendar {
    pub at: f64,
    pub calendar: Calendar,
}

/// The fixed query's `contributionLevel` names, in level order.
const LEVELS: [&str; 5] = [
    "NONE",
    "FIRST_QUARTILE",
    "SECOND_QUARTILE",
    "THIRD_QUARTILE",
    "FOURTH_QUARTILE",
];

const QUERY: &str = "query { viewer { login contributionsCollection { contributionCalendar { totalContributions weeks { contributionDays { date contributionCount contributionLevel } } } } } }";

pub const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

const CACHE_FILE: &str = "github-v1.json";

fn level_of(name: Option<&str>) -> u8 {
    LEVELS
        .iter()
        .position(|level| Some(*level) == name)
        .map_or(0, |level| level as u8)
}

pub fn parse_calendar(body: &Value) -> Result<Calendar, String> {
    let viewer = as_object(
        as_object(as_object(Some(body)).and_then(|body| body.get("data")))
            .and_then(|data| data.get("viewer")),
    );
    let calendar = as_object(
        as_object(viewer.and_then(|viewer| viewer.get("contributionsCollection")))
            .and_then(|collection| collection.get("contributionCalendar")),
    );
    let (Some(viewer), Some(calendar)) = (viewer, calendar) else {
        return Err("no contribution calendar in the GitHub response".to_string());
    };
    let days = as_array(calendar.get("weeks"))
        .iter()
        .flat_map(|week| {
            as_array(as_object(Some(week)).and_then(|week| week.get("contributionDays")))
        })
        .map(|value| {
            let day = as_object(Some(value));
            let field = |key: &str| day.and_then(|day| day.get(key));
            CalendarDay {
                date: as_string(field("date")).unwrap_or_default().to_string(),
                count: as_number(field("contributionCount")),
                level: level_of(as_string(field("contributionLevel"))),
            }
        })
        .collect();
    Ok(Calendar {
        login: as_string(viewer.get("login"))
            .unwrap_or_default()
            .to_string(),
        total: as_number(calendar.get("totalContributions")),
        days,
    })
}

/// The message a failed `gh` shows, from the error's code and stderr.
fn gh_failure(error: ExecError) -> String {
    let (code, stderr) = match error {
        ExecError::NotFound => return "gh not installed".to_string(),
        ExecError::Spawn(error) => {
            let code = error
                .raw_os_error()
                .and_then(uv_error)
                .map_or_else(|| error.to_string(), |(code, _)| code.to_string());
            (code, String::new())
        }
        ExecError::Failed { code, stderr, .. } => (
            code.map_or_else(|| "null".to_string(), |code| code.to_string()),
            stderr,
        ),
        ExecError::TimedOut { stderr } => ("null".to_string(), stderr),
        ExecError::TooLarge { stderr } => ("ERR_CHILD_PROCESS_STDIO_MAXBUFFER".to_string(), stderr),
    };
    if stderr.contains("gh auth login") {
        return "gh not signed in (run gh auth login)".to_string();
    }
    match stderr.split('\n').find(|line| !js_trim(line).is_empty()) {
        Some(line) => js_trim(line).to_string(),
        None => format!("gh exited with {code}"),
    }
}

/// `gh` holds the sign-in; hometop only ever sees the reply.
pub fn fetch_calendar() -> Result<Calendar, String> {
    fetch_calendar_with(&current_env(), FETCH_TIMEOUT)
}

fn fetch_calendar_with(env: &Env, timeout: Duration) -> Result<Calendar, String> {
    let query = format!("query={QUERY}");
    let args = ["api", "graphql", "-f", query.as_str()];
    let output = exec::run_in(&env.vars, "gh", &args, timeout).map_err(gh_failure)?;
    let body = parse_json(&output).ok_or_else(|| parse_error(&output))?;
    parse_calendar(&body)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Busiest {
    pub date: String,
    pub count: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarStats {
    pub current: u32,
    pub longest: u32,
    pub busiest: Option<Busiest>,
}

fn current_streak(days: &[CalendarDay], today: &str) -> u32 {
    let counts: HashMap<&str, f64> = days
        .iter()
        .map(|day| (day.date.as_str(), day.count))
        .collect();
    let count = |date: &str| counts.get(date).copied().unwrap_or(0.0);
    let mut date = if count(today) > 0.0 {
        today.to_string()
    } else {
        day_offset(today, -1)
    };
    let mut streak = 0;
    while count(&date) > 0.0 {
        streak += 1;
        date = day_offset(&date, -1);
    }
    streak
}

pub fn calendar_stats(calendar: &Calendar, today: &str) -> CalendarStats {
    let mut longest = 0;
    let mut run = 0;
    let mut busiest: Option<Busiest> = None;
    for day in &calendar.days {
        run = if day.count > 0.0 { run + 1 } else { 0 };
        longest = longest.max(run);
        let busier = busiest.as_ref().is_none_or(|top| day.count > top.count);
        if day.count > 0.0 && busier {
            busiest = Some(Busiest {
                date: day.date.clone(),
                count: day.count,
            });
        }
    }
    CalendarStats {
        current: current_streak(&calendar.days, today),
        longest,
        busiest,
    }
}

fn read_calendar(value: &Value) -> Option<Calendar> {
    let calendar = value.get("calendar")?;
    let days = calendar.get("days")?.as_array()?;
    let days = days
        .iter()
        .map(|day| {
            let field = |key: &str| day.get(key);
            CalendarDay {
                date: as_string(field("date")).unwrap_or_default().to_string(),
                count: as_number(field("count")),
                level: level_of(LEVELS.get(as_number(field("level")) as usize).copied()),
            }
        })
        .collect();
    Some(Calendar {
        login: as_string(calendar.get("login"))
            .unwrap_or_default()
            .to_string(),
        total: as_number(calendar.get("total")),
        days,
    })
}

/// The saved calendar, a file 0.1.0 reads and writes too, or `None` when it is missing,
/// unreadable, or not shaped like one.
pub fn load_calendar_cache(dir: &Path) -> Option<CachedCalendar> {
    let bytes = fs::read(dir.join(CACHE_FILE)).ok()?;
    let value = parse_json(&String::from_utf8_lossy(&bytes))?;
    let at = value.get("at")?.as_f64()?;
    Some(CachedCalendar {
        at,
        calendar: read_calendar(&value)?,
    })
}

fn number(n: f64) -> String {
    if n.is_finite() {
        js_number_string(n)
    } else {
        "null".to_string()
    }
}

/// `JSON.stringify(value)`, keys in the order 0.1.0 writes them, so the file the two versions share
/// reads the same whichever wrote it.
fn cache_json(value: &CachedCalendar) -> String {
    let calendar = &value.calendar;
    let days: Vec<String> = calendar
        .days
        .iter()
        .map(|day| {
            format!(
                r#"{{"date":{},"count":{},"level":{}}}"#,
                Value::from(day.date.as_str()),
                number(day.count),
                day.level
            )
        })
        .collect();
    format!(
        r#"{{"at":{},"calendar":{{"login":{},"total":{},"days":[{}]}}}}"#,
        number(value.at),
        Value::from(calendar.login.as_str()),
        number(calendar.total),
        days.join(",")
    )
}

/// Writes through a temporary file, so a crash never leaves half a cache.
pub fn save_calendar_cache(dir: &Path, value: &CachedCalendar) -> Result<(), String> {
    write_atomically(dir, CACHE_FILE, |out| {
        out.write_all(cache_json(value).as_bytes())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::Env;
    #[cfg(unix)]
    use crate::providers::fake;
    use serde_json::json;
    use std::path::PathBuf;
    #[cfg(unix)]
    use std::time::Instant;

    const FIXTURE: &str = include_str!("../../tests/fixtures/github/calendar.json");

    fn body() -> Value {
        parse_json(FIXTURE).expect("fixture")
    }

    fn fixture() -> Calendar {
        parse_calendar(&body()).expect("calendar")
    }

    fn fetch(env: &Env) -> Result<Calendar, String> {
        fetch_calendar_with(env, FETCH_TIMEOUT)
    }

    #[test]
    fn parse_calendar_flattens_weeks_and_maps_levels() {
        let calendar = fixture();
        assert_eq!(calendar.login, "octo");
        assert_eq!(calendar.total, 31.0);
        assert_eq!(calendar.days.len(), 14);
        let day = |date: &str, count: f64, level: u8| CalendarDay {
            date: date.to_string(),
            count,
            level,
        };
        assert_eq!(calendar.days[0], day("2026-11-29", 0.0, 0));
        assert_eq!(calendar.days[11], day("2026-12-10", 9.0, 4));
        let errors = json!({"errors": [{"message": "bad"}]});
        assert_eq!(
            parse_calendar(&errors),
            Err("no contribution calendar in the GitHub response".to_string())
        );
    }

    #[test]
    fn parse_calendar_defaults_what_is_missing() {
        let body = json!({"data": {"viewer": {"contributionsCollection": {"contributionCalendar": {
            "totalContributions": "x",
            "weeks": [{"contributionDays": [7, {"date": "d", "contributionCount": 2, "contributionLevel": "BOGUS"}]}, 3]
        }}}}});
        let calendar = parse_calendar(&body).expect("calendar");
        assert_eq!((calendar.login.as_str(), calendar.total), ("", 0.0));
        assert_eq!(calendar.days.len(), 2);
        assert_eq!(calendar.days[0].date, "");
        assert_eq!(calendar.days[1].level, 0);
        assert!(parse_calendar(&json!({"data": {"viewer": {}}})).is_err());
        assert!(parse_calendar(&json!([])).is_err());
    }

    #[test]
    fn the_calendar_cache_round_trips_and_ignores_corrupt_files() {
        let dir = crate::core::test_dir("gh-cache").join("cache");
        let value = CachedCalendar {
            at: 123.0,
            calendar: fixture(),
        };
        save_calendar_cache(&dir, &value).expect("save");
        assert_eq!(load_calendar_cache(&dir), Some(value));
        fs::write(dir.join("github-v1.json"), "{oops").expect("corrupt");
        assert_eq!(load_calendar_cache(&dir), None);
        assert_eq!(load_calendar_cache(&dir.join("missing")), None);
        let shapeless = [
            r#"{"at":"1","calendar":{"days":[]}}"#,
            r#"{"at":1,"calendar":{"days":null}}"#,
            r#"{"at":1}"#,
            "null",
            "[]",
        ];
        for text in shapeless {
            fs::write(dir.join("github-v1.json"), text).expect("write");
            assert_eq!(load_calendar_cache(&dir), None, "{text}");
        }
    }

    #[test]
    fn the_cache_file_is_what_0_1_0_writes_and_reads() {
        let dir = crate::core::test_dir("gh-cache-compat");
        let value = CachedCalendar {
            at: 123.0,
            calendar: Calendar {
                login: "octo".to_string(),
                total: 31.0,
                days: vec![
                    CalendarDay {
                        date: "2026-11-29".to_string(),
                        count: 0.0,
                        level: 0,
                    },
                    CalendarDay {
                        date: "2026-12-10".to_string(),
                        count: 9.0,
                        level: 4,
                    },
                ],
            },
        };
        save_calendar_cache(&dir, &value).expect("save");
        let written = fs::read_to_string(dir.join("github-v1.json")).expect("read");
        assert_eq!(
            written,
            r#"{"at":123,"calendar":{"login":"octo","total":31,"days":[{"date":"2026-11-29","count":0,"level":0},{"date":"2026-12-10","count":9,"level":4}]}}"#
        );
        let leftovers = fs::read_dir(&dir).expect("dir").count();
        assert_eq!(leftovers, 1, "no temporary file stays behind");
        let old = r#"{"at":1765500000000,"calendar":{"login":"octo","total":2,"days":[{"date":"2026-12-10","count":2,"level":1}]}}"#;
        fs::write(dir.join("github-v1.json"), old).expect("write");
        let loaded = load_calendar_cache(&dir).expect("load");
        assert_eq!(loaded.at, 1765500000000.0);
        assert_eq!(loaded.calendar.days[0].count, 2.0);
    }

    #[test]
    fn a_cache_that_cannot_be_saved_says_why() {
        let dir = crate::core::test_dir("gh-cache-blocked");
        let blocker = dir.join("file");
        fs::write(&blocker, "").expect("file");
        let value = CachedCalendar {
            at: 1.0,
            calendar: fixture(),
        };
        let error = save_calendar_cache(&blocker.join("cache"), &value).expect_err("blocked");
        assert!(
            error.starts_with("ENOTDIR") || error.starts_with("EEXIST"),
            "{error}"
        );
    }

    #[test]
    fn a_failed_rename_leaves_no_temporary_file() {
        let dir = crate::core::test_dir("gh-cache-rename");
        fs::create_dir_all(dir.join(CACHE_FILE).join("taken")).expect("block the cache path");
        let value = CachedCalendar {
            at: 1.0,
            calendar: fixture(),
        };
        let error = save_calendar_cache(&dir, &value).expect_err("rename onto a folder");
        assert!(error.contains("rename"), "{error}");
        assert_eq!(
            crate::core::leftover_temporaries(&dir),
            Vec::<String>::new()
        );
    }

    #[cfg(unix)]
    #[test]
    fn gh_is_asked_with_the_same_query_as_0_1_0() {
        let (env, dir) = fake::tool(
            "gh",
            &format!("{}\n/bin/cat \"$here/reply\"", fake::RECORD_ARGS),
        );
        fs::write(dir.join("reply"), FIXTURE).expect("reply");
        assert_eq!(fetch(&env), Ok(fixture()));
        let query = "query { viewer { login contributionsCollection { contributionCalendar { totalContributions weeks { contributionDays { date contributionCount contributionLevel } } } } } }";
        assert_eq!(
            fake::read(&dir, "args"),
            format!("[api]\n[graphql]\n[-f]\n[query={query}]\n")
        );
        assert_eq!(FETCH_TIMEOUT, Duration::from_secs(15));
    }

    #[cfg(unix)]
    #[test]
    fn a_signed_out_gh_says_how_to_sign_in() {
        let (env, _) = fake::tool(
            "gh",
            "echo 'To get started with GitHub CLI, please run:  gh auth login' >&2\nexit 4",
        );
        assert_eq!(
            fetch(&env),
            Err("gh not signed in (run gh auth login)".to_string())
        );
    }

    #[test]
    fn a_missing_gh_says_it_is_not_installed() {
        let env = Env {
            home: PathBuf::new(),
            path: String::new(),
            cache_home: PathBuf::new(),
            data_home: PathBuf::new(),
            vars: HashMap::from([("PATH".to_string(), "/nonexistent".to_string())]),
        };
        assert_eq!(fetch(&env), Err("gh not installed".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn other_gh_failures_show_the_first_line_of_stderr() {
        let (env, _) = fake::tool(
            "gh",
            "echo 'HTTP 502: Bad Gateway' >&2\necho 'second line' >&2\nexit 1",
        );
        assert_eq!(fetch(&env), Err("HTTP 502: Bad Gateway".to_string()));
        let (env, _) = fake::tool("gh", "printf '\\n  \\n  padded  \\n' >&2\nexit 1");
        assert_eq!(fetch(&env), Err("padded".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn a_silent_failure_names_the_exit_code() {
        let (env, _) = fake::tool("gh", "exit 7");
        assert_eq!(fetch(&env), Err("gh exited with 7".to_string()));
        let (env, _) = fake::tool("gh", "kill -9 $$");
        assert_eq!(fetch(&env), Err("gh exited with null".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_gh_is_killed_at_the_timeout() {
        let (env, _) = fake::tool("gh", "exec /bin/sleep 10");
        let started = Instant::now();
        let result = fetch_calendar_with(&env, Duration::from_millis(300));
        assert_eq!(result, Err("gh exited with null".to_string()));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_reply_that_is_not_json_or_has_no_calendar_is_an_error() {
        let (env, _) = fake::tool("gh", "echo 'oops'");
        assert!(
            fetch(&env)
                .expect_err("not json")
                .contains("not valid JSON")
        );
        let (env, _) = fake::tool("gh", "true");
        assert_eq!(fetch(&env), Err("Unexpected end of JSON input".to_string()));
        let (env, _) = fake::tool("gh", r#"echo '{"errors":[{"message":"bad"}]}'"#);
        assert_eq!(
            fetch(&env),
            Err("no contribution calendar in the GitHub response".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn gh_runs_with_the_environment_it_was_given() {
        let (env, dir) = fake::tool("gh", "/usr/bin/env > \"$here/env\"\necho '{}'");
        let _ = fetch(&env);
        assert_eq!(
            fake::child_env(&dir),
            [format!("PATH={}", env.path)],
            "gh runs with the environment it was given, nothing added"
        );
    }

    fn counted_fixture() -> Calendar {
        let counts = [0, 2, 3, 0, 1, 5, 0, 4, 4, 1, 0, 9, 2, 0];
        let days = counts
            .iter()
            .enumerate()
            .map(|(index, &count)| CalendarDay {
                date: day_offset("2026-11-29", index as i64),
                count: f64::from(count),
                level: 0,
            })
            .collect();
        Calendar {
            login: "octo".to_string(),
            total: 31.0,
            days,
        }
    }

    #[test]
    fn calendar_stats_counts_streaks_and_the_busiest_day() {
        let calendar = counted_fixture();
        let busiest = Busiest {
            date: "2026-12-10".to_string(),
            count: 9.0,
        };
        let expected = CalendarStats {
            current: 3,
            longest: 3,
            busiest: Some(busiest),
        };
        assert_eq!(calendar_stats(&calendar, "2026-12-09"), expected);
        assert_eq!(calendar_stats(&calendar, "2026-12-11").current, 2);
        assert_eq!(calendar_stats(&calendar, "2026-12-12").current, 2);
        let mut quiet = calendar.clone();
        for day in &mut quiet.days {
            day.count = 0.0;
        }
        let none = CalendarStats {
            current: 0,
            longest: 0,
            busiest: None,
        };
        assert_eq!(calendar_stats(&quiet, "2026-12-09"), none);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn count() -> impl Strategy<Value = f64> {
            prop_oneof![3 => Just(0.0), 4 => (1u32..40).prop_map(f64::from), 1 => -1e300..1e300f64]
        }

        /// Days from 2026-02-20 on, one per date, across a month end.
        fn days() -> impl Strategy<Value = Vec<CalendarDay>> {
            prop::collection::vec((count(), 0u8..5), 0..20).prop_map(|rows| {
                rows.into_iter()
                    .enumerate()
                    .map(|(offset, (count, level))| CalendarDay {
                        date: day_offset("2026-02-20", offset as i64),
                        count,
                        level,
                    })
                    .collect()
            })
        }

        proptest! {
            #[test]
            fn calendar_stats_count_runs_of_active_days_and_the_first_busiest(
                days in days(),
                today_offset in 0usize..22,
            ) {
                let today = day_offset("2026-02-20", today_offset as i64);
                let calendar = Calendar { login: String::new(), total: 0.0, days: days.clone() };
                let stats = calendar_stats(&calendar, &today);

                let active: Vec<bool> = days.iter().map(|day| day.count > 0.0).collect();
                let longest = active.split(|&on| !on).map(<[bool]>::len).max().unwrap_or(0);
                prop_assert_eq!(stats.longest as usize, longest);

                let mut through = active.clone();
                through.resize(today_offset + 1, false);
                let ends = if through[today_offset] { today_offset + 1 } else { today_offset };
                let current = through[..ends].iter().rev().take_while(|&&on| on).count();
                prop_assert_eq!(stats.current as usize, current);

                let top = days.iter().map(|day| day.count).fold(0.0, f64::max);
                let busiest = days.iter().find(|day| day.count > 0.0 && day.count == top);
                prop_assert_eq!(
                    stats.busiest,
                    busiest.map(|day| Busiest { date: day.date.clone(), count: day.count })
                );
            }

            #[test]
            fn a_saved_calendar_loads_back_unchanged(
                at in -1e15..1e15f64,
                login in "[a-zA-Z0-9\"\\\\é😀\u{1}-]{0,10}",
                total in count(),
                days in days(),
            ) {
                let dir = crate::core::test_dir("gh-cache-prop");
                let value = CachedCalendar { at, calendar: Calendar { login, total, days } };
                save_calendar_cache(&dir, &value).expect("save");
                let loaded = load_calendar_cache(&dir);
                let _ = fs::remove_dir_all(&dir);
                prop_assert_eq!(loaded, Some(value));
            }
        }
    }
}
