//! Agent sessions in every state, the dev servers they started, and the worktrees they work in.
//! A session runs a loop of tool calls, so its timeline, context and spend move as `t` does.

use super::HOME;
use super::noise::Channel;
use crate::collectors::agents::model::{
    AgentSession, AgentState, AgentsSnapshot, DevServer, FinishedSession, LaunchedBy, Outcome,
    StopTarget, TIMELINE_KEPT, ToolCall,
};
use crate::collectors::worktrees::{LastCommit, Worktree};
use crate::core::procinfo::{Bind, ProcInfo};
use crate::core::types::{TokenCounts, ToolId};
use crate::prices::price_for;

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const CALLS: Channel = Channel(20);

/// How a session's state moves: a loop of states with their lengths in seconds, or one state
/// held since some minutes before the demo started.
enum Rhythm {
    Loop(&'static [(AgentState, f64)]),
    Held(AgentState, f64),
}

struct Script {
    id: &'static str,
    tool: ToolId,
    project: &'static str,
    cwd: &'static str,
    branch: Option<&'static str>,
    title: &'static str,
    model: &'static str,
    window: f64,
    started_min: f64,
    pid: u32,
    rhythm: Rhythm,
    /// Tool name, argument and seconds it runs.
    calls: &'static [(&'static str, &'static str, f64)],
}

const RUST_CALLS: &[(&str, &str, f64)] = &[
    ("Read", "src/limiter/mod.rs", 4.0),
    ("Grep", "\"TokenBucket\" in src", 3.0),
    ("Edit", "src/limiter/bucket.rs", 9.0),
    ("Bash", "cargo test limiter", 21.0),
    ("Read", "src/routes/quota.rs", 5.0),
    ("Edit", "src/routes/quota.rs", 8.0),
    ("Bash", "cargo clippy --all-targets", 17.0),
];

const WEB_CALLS: &[(&str, &str, f64)] = &[
    ("Read", "src/components/TideChart.tsx", 5.0),
    ("Task", "Explore · find the chart legend", 24.0),
    ("Edit", "src/components/Legend.tsx", 10.0),
    ("Bash", "npm test -- legend", 18.0),
    ("Read", "src/styles/chart.css", 4.0),
    ("Edit", "src/styles/chart.css", 7.0),
    ("Bash", "npm run lint", 12.0),
];

const FORM_CALLS: &[(&str, &str, f64)] = &[
    ("Read", "app/checkout/form.tsx", 5.0),
    ("Grep", "\"aria-invalid\" in app", 3.0),
    ("Edit", "app/checkout/form.tsx", 11.0),
    ("Bash", "npm run test:a11y", 26.0),
    ("Edit", "app/checkout/fields.tsx", 9.0),
];

const CLI_CALLS: &[(&str, &str, f64)] = &[
    ("read", "cmd/flags.go", 4.0),
    ("edit", "cmd/flags_test.go", 12.0),
    ("bash", "go test ./cmd/...", 15.0),
    ("read", "internal/parse/args.go", 5.0),
    ("edit", "internal/parse/args.go", 9.0),
];

const TZ_CALLS: &[(&str, &str, f64)] = &[
    ("Read", "src/time/offsets.ts", 4.0),
    ("Edit", "src/time/offsets.ts", 8.0),
    ("Bash", "npm test -- offsets", 16.0),
    ("WebFetch", "tz database release notes", 6.0),
    ("Edit", "src/time/zones.ts", 10.0),
];

const NOTES_CALLS: &[(&str, &str, f64)] = &[
    ("read_file", "scripts/digest.py", 5.0),
    (
        "run_shell_command",
        "python3 scripts/digest.py --week 50",
        600.0,
    ),
];

const MIGRATE_CALLS: &[(&str, &str, f64)] = &[
    ("shell", "sqlite3 pebble.db .schema", 3.0),
    ("apply_patch", "migrations/0007_tags.sql", 6.0),
    ("shell", "make migrate", 9.0),
];

const SCRIPTS: [Script; 8] = [
    Script {
        id: "claude:7f3a",
        tool: ToolId::Claude,
        project: "tidepool",
        cwd: "/Users/octo/code/tidepool",
        branch: Some("feat/legend"),
        title: "tide chart legend",
        model: "claude-opus-5-5",
        window: 200_000.0,
        started_min: 52.0,
        pid: 39001,
        rhythm: Rhythm::Loop(&[
            (AgentState::Working, 34.0),
            (AgentState::Approve, 14.0),
            (AgentState::Working, 22.0),
        ]),
        calls: WEB_CALLS,
    },
    Script {
        id: "codex:019b",
        tool: ToolId::Codex,
        project: "lumen-api",
        cwd: "/Users/octo/.worktrees/lumen-api/feat-limiter",
        branch: Some("feat/limiter"),
        title: "rate limiter refactor",
        model: "gpt-6.2-sol",
        window: 400_000.0,
        started_min: 38.0,
        pid: 40021,
        rhythm: Rhythm::Loop(&[(AgentState::Working, 61.0), (AgentState::YourTurn, 9.0)]),
        calls: RUST_CALLS,
    },
    Script {
        id: "claude:c41d",
        tool: ToolId::Claude,
        project: "web",
        cwd: "/Users/octo/code/acme/web",
        branch: Some("fix/checkout-a11y"),
        title: "checkout form a11y",
        model: "claude-sonnet-5-5",
        window: 200_000.0,
        started_min: 24.0,
        pid: 39114,
        rhythm: Rhythm::Loop(&[(AgentState::YourTurn, 26.0), (AgentState::Working, 40.0)]),
        calls: FORM_CALLS,
    },
    Script {
        id: "gemini:5e02",
        tool: ToolId::Gemini,
        project: "notes",
        cwd: "/Users/octo/notes",
        branch: Some("main"),
        title: "weekly digest script",
        model: "gemini-3.1-pro-preview",
        window: 1_000_000.0,
        started_min: 31.0,
        pid: 41390,
        rhythm: Rhythm::Held(AgentState::Stuck, 7.0),
        calls: NOTES_CALLS,
    },
    Script {
        id: "opencode:ses_8k2",
        tool: ToolId::Opencode,
        project: "atlas-cli",
        cwd: "/Users/octo/code/atlas-cli",
        branch: Some("test/flags"),
        title: "flag parser tests",
        model: "claude-sonnet-5-5",
        window: 200_000.0,
        started_min: 17.0,
        pid: 41075,
        rhythm: Rhythm::Loop(&[(AgentState::Working, 50.0), (AgentState::Approve, 12.0)]),
        calls: CLI_CALLS,
    },
    Script {
        id: "claude:91be",
        tool: ToolId::Claude,
        project: "tidepool",
        cwd: "/Users/octo/.worktrees/tidepool/fix-tz-offsets",
        branch: Some("fix/tz-offsets"),
        title: "timezone offsets",
        model: "claude-opus-5-5",
        window: 200_000.0,
        started_min: 12.0,
        pid: 39340,
        rhythm: Rhythm::Loop(&[(AgentState::Working, 80.0), (AgentState::YourTurn, 18.0)]),
        calls: TZ_CALLS,
    },
    Script {
        id: "codex:01a7",
        tool: ToolId::Codex,
        project: "pebble",
        cwd: "/Users/octo/code/pebble",
        branch: Some("main"),
        title: "migrate tags to sqlite",
        model: "gpt-6.2-sol",
        window: 400_000.0,
        started_min: 96.0,
        pid: 40188,
        rhythm: Rhythm::Held(AgentState::Idle, 41.0),
        calls: MIGRATE_CALLS,
    },
    Script {
        id: "claude:2d90",
        tool: ToolId::Claude,
        project: "web",
        cwd: "/Users/octo/.worktrees/web/chore-deps",
        branch: Some("chore/deps"),
        title: "bump lockfile",
        model: "claude-haiku-5-5",
        window: 200_000.0,
        started_min: 6.0,
        pid: 39522,
        rhythm: Rhythm::Held(AgentState::Background, 2.0),
        calls: RUST_CALLS,
    },
];

/// The state at `t` seconds and since when, in seconds from the demo's start.
fn state_at(rhythm: &Rhythm, t: f64) -> (AgentState, f64) {
    match rhythm {
        Rhythm::Held(state, since_min) => (*state, -since_min * 60.0),
        Rhythm::Loop(phases) => {
            let period: f64 = phases.iter().map(|(_, secs)| secs).sum();
            let lap = (t / period).floor();
            let mut start = lap * period;
            for (state, secs) in phases.iter() {
                if t < start + secs {
                    return (*state, start);
                }
                start += secs;
            }
            (phases[0].0, start)
        }
    }
}

fn call_start(script: &Script, index: i64) -> f64 {
    let lap: f64 = script.calls.iter().map(|call| call.2).sum();
    let len = script.calls.len() as i64;
    let before: f64 = script.calls[..index.rem_euclid(len) as usize]
        .iter()
        .map(|call| call.2)
        .sum();
    index.div_euclid(len) as f64 * lap + before
}

/// The index of the call running `elapsed` seconds into the session.
fn call_at(script: &Script, elapsed: f64) -> i64 {
    let lap: f64 = script.calls.iter().map(|call| call.2).sum();
    let laps = (elapsed / lap).floor();
    let mut start = laps * lap;
    let len = script.calls.len() as i64;
    for (offset, call) in script.calls.iter().enumerate() {
        if elapsed < start + call.2 {
            return laps as i64 * len + offset as i64;
        }
        start += call.2;
    }
    (laps as i64 + 1) * len
}

fn outcome(script: &Script, index: i64) -> Outcome {
    let (name, _, secs) = script.calls[index.rem_euclid(script.calls.len() as i64) as usize];
    if name == "Task" {
        return Outcome::Subagent {
            calls: Some(4 + (CALLS.unit(index) * 9.0) as u32),
        };
    }
    if name.eq_ignore_ascii_case("bash") && CALLS.nth(script.pid as usize).unit(index) < 0.2 {
        return Outcome::Failed;
    }
    Outcome::Done {
        took_ms: (secs >= 8.0).then_some(secs * 1000.0),
    }
}

fn session(script: &Script, origin: f64, t: f64) -> AgentSession {
    let started_at = origin - script.started_min * MINUTE;
    let lag = f64::from(script.pid % 41);
    let (state, since) = state_at(&script.rhythm, t + lag);
    let since = since - lag;
    let elapsed = t + script.started_min * 60.0;
    let moving = matches!(
        state,
        AgentState::Working | AgentState::Approve | AgentState::Stuck
    );
    let current = match state {
        AgentState::Stuck | AgentState::Idle | AgentState::Background => {
            call_at(script, (since + script.started_min * 60.0).max(0.0))
        }
        _ => call_at(script, elapsed),
    };
    let call = |index: i64, outcome: Outcome| {
        let (name, arg, _) = script.calls[index.rem_euclid(script.calls.len() as i64) as usize];
        ToolCall {
            at: started_at + call_start(script, index) * 1000.0,
            name: name.to_string(),
            arg: Some(arg.to_string()),
            outcome,
        }
    };
    let first = (current - TIMELINE_KEPT as i64 + 1).max(0);
    let mut timeline: Vec<ToolCall> = (first..current)
        .map(|index| call(index, outcome(script, index)))
        .collect();
    let doing = moving.then(|| call(current, Outcome::Pending));
    match &doing {
        Some(pending) => timeline.push(pending.clone()),
        None => timeline.push(call(current, outcome(script, current))),
    }
    let busy = elapsed.max(0.0);
    let seed = CALLS.nth(script.pid as usize);
    let fill = 0.12 + 0.8 * ((seed.unit(0) + busy / 2_400.0) % 1.0);
    let tokens = TokenCounts {
        input: (18_000.0 + busy * 160.0).round(),
        output: (4_000.0 + busy * 38.0).round(),
        cache_write: (30_000.0 + busy * 210.0).round(),
        cache_read: (120_000.0 + busy * 2_300.0).round(),
        reasoning: if script.tool == ToolId::Codex {
            (busy * 22.0).round()
        } else {
            0.0
        },
    };
    AgentSession {
        id: script.id.to_string(),
        tool: script.tool,
        project: script.project.to_string(),
        cwd: script.cwd.to_string(),
        branch: script.branch.map(str::to_string),
        title: Some(script.title.to_string()),
        model: Some(script.model.to_string()),
        state,
        state_since: origin + since * 1000.0,
        doing,
        context: Some(((script.window * fill).round(), script.window)),
        cost: price_for(script.model).map(|price| (price.cost(&tokens) * 100.0).round() / 100.0),
        tokens,
        started_at,
        timeline,
        timeline_hidden: false,
        pid: script.pid,
        start_ms: started_at,
    }
}

const FINISHED: [(&str, ToolId, &str, f64); 6] = [
    ("claude:aa01", ToolId::Claude, "tidepool", 8.0),
    ("codex:aa02", ToolId::Codex, "lumen-api", 23.0),
    ("claude:aa03", ToolId::Claude, "notes", 47.0),
    ("opencode:aa04", ToolId::Opencode, "atlas-cli", 66.0),
    ("claude:aa05", ToolId::Claude, "web", 95.0),
    ("gemini:aa06", ToolId::Gemini, "pebble", 130.0),
];

/// The servers, with the processes behind them for the stopper's process table.
struct ServerScript {
    pid: u32,
    name: &'static str,
    args: &'static [&'static str],
    ports: &'static [u16],
    bind: Bind,
    project: &'static str,
    cwd: &'static str,
    branch: Option<&'static str>,
    launched_by: fn() -> LaunchedBy,
    stale: bool,
    age_h: f64,
}

const SERVERS: [ServerScript; 4] = [
    ServerScript {
        pid: 30520,
        name: "node",
        args: &["node", "dev-server.mjs", "--port", "5173"],
        ports: &[5173],
        bind: Bind::Loopback,
        project: "tidepool",
        cwd: "/Users/octo/code/tidepool",
        branch: Some("feat/legend"),
        launched_by: || LaunchedBy::Agent {
            session: "claude:7f3a".to_string(),
            tool: ToolId::Claude,
        },
        stale: false,
        age_h: 0.8,
    },
    ServerScript {
        pid: 30311,
        name: "node",
        args: &["node", "server.js", "--port", "3000"],
        ports: &[3000],
        bind: Bind::Loopback,
        project: "web",
        cwd: "/Users/octo/code/acme/web",
        branch: Some("fix/checkout-a11y"),
        launched_by: || LaunchedBy::Terminal,
        stale: false,
        age_h: 5.0,
    },
    ServerScript {
        pid: 48777,
        name: "lumen-api",
        args: &["target/debug/lumen-api", "--listen", "0.0.0.0:8787"],
        ports: &[8787],
        bind: Bind::All,
        project: "lumen-api",
        cwd: "/Users/octo/.worktrees/lumen-api/feat-limiter",
        branch: Some("feat/limiter"),
        launched_by: || LaunchedBy::AgentEnded {
            name: "seed the quota tables".to_string(),
        },
        stale: true,
        age_h: 27.0,
    },
    ServerScript {
        pid: 31877,
        name: "http.server",
        args: &["python3", "-m", "http.server", "8080"],
        ports: &[8080],
        bind: Bind::All,
        project: "notes",
        cwd: "/Users/octo/notes",
        branch: None,
        launched_by: || LaunchedBy::Orphaned,
        stale: true,
        age_h: 9.0 * 24.0,
    },
];

fn server_start(server: &ServerScript, origin: f64) -> f64 {
    origin - server.age_h * HOUR
}

fn servers(origin: f64) -> Vec<DevServer> {
    SERVERS
        .iter()
        .map(|server| DevServer {
            pid: server.pid,
            start_ms: server_start(server, origin),
            pgid: server.pid,
            name: server.name.to_string(),
            args: server.args.iter().map(|arg| arg.to_string()).collect(),
            ports: server.ports.to_vec(),
            bind: server.bind.clone(),
            cwd: server.cwd.to_string(),
            project: server.project.to_string(),
            branch: server.branch.map(str::to_string),
            launched_by: (server.launched_by)(),
            stale: server.stale,
            stop: StopTarget::Process {
                reason: "it has no job of its own".to_string(),
            },
        })
        .collect()
}

/// The servers' processes, owned by `uid`, as a fresh read of the process list would show them.
pub fn server_processes(origin: f64, uid: u32) -> Vec<ProcInfo> {
    SERVERS
        .iter()
        .map(|server| ProcInfo {
            pid: server.pid,
            ppid: 1,
            pgid: server.pid,
            uid,
            name: server.name.to_string(),
            start_ms: server_start(server, origin),
        })
        .collect()
}

pub fn snapshot(origin: f64, t: f64) -> AgentsSnapshot {
    AgentsSnapshot {
        sessions: SCRIPTS
            .iter()
            .map(|script| session(script, origin, t))
            .collect(),
        finished_today: FINISHED
            .iter()
            .map(|&(id, tool, project, minutes)| FinishedSession {
                id: id.to_string(),
                tool,
                project: project.to_string(),
                finished_at: origin - minutes * MINUTE,
            })
            .collect(),
        taken_at: origin + t * 1000.0,
        servers: servers(origin),
    }
}

struct TreeScript {
    repo: &'static str,
    name: &'static str,
    branch: Option<&'static str>,
    locked: bool,
    missing: bool,
    size_mb: u64,
    commit_h: f64,
    subject: &'static str,
    changes: Option<u32>,
    merged: Option<bool>,
}

const TREES: [TreeScript; 6] = [
    TreeScript {
        repo: "tidepool",
        name: "fix-tz-offsets",
        branch: Some("fix/tz-offsets"),
        locked: false,
        missing: false,
        size_mb: 412,
        commit_h: 0.6,
        subject: "fix: read offsets from the zone, not the host",
        changes: Some(3),
        merged: Some(false),
    },
    TreeScript {
        repo: "lumen-api",
        name: "feat-limiter",
        branch: Some("feat/limiter"),
        locked: false,
        missing: false,
        size_mb: 1_840,
        commit_h: 2.0,
        subject: "feat: token bucket per api key",
        changes: Some(0),
        merged: Some(false),
    },
    TreeScript {
        repo: "web",
        name: "chore-deps",
        branch: Some("chore/deps"),
        locked: false,
        missing: false,
        size_mb: 690,
        commit_h: 26.0,
        subject: "chore: bump the lockfile",
        changes: Some(0),
        merged: Some(true),
    },
    TreeScript {
        repo: "web",
        name: "release-2",
        branch: Some("release/2"),
        locked: true,
        missing: false,
        size_mb: 655,
        commit_h: 6.0 * 24.0,
        subject: "release: 2.0.0",
        changes: Some(0),
        merged: Some(true),
    },
    TreeScript {
        repo: "tidepool",
        name: "spike-canvas",
        branch: Some("spike/canvas"),
        locked: false,
        missing: true,
        size_mb: 0,
        commit_h: 11.0 * 24.0,
        subject: "spike: draw the chart on a canvas",
        changes: None,
        merged: None,
    },
    TreeScript {
        repo: "notes",
        name: "draft-q4",
        branch: Some("draft/q4"),
        locked: false,
        missing: false,
        size_mb: 38,
        commit_h: 3.0 * 24.0,
        subject: "docs: q4 planning draft",
        changes: Some(1),
        merged: Some(false),
    },
];

pub fn worktrees(origin: f64) -> Vec<Worktree> {
    TREES
        .iter()
        .map(|tree| {
            let path = format!("{HOME}/.worktrees/{}/{}", tree.repo, tree.name);
            let repo_root = format!("{HOME}/code/{}", tree.repo);
            Worktree {
                real_path: path.clone(),
                path,
                repo: tree.repo.to_string(),
                admin: format!("{repo_root}/.git/worktrees/{}", tree.name),
                repo_root,
                branch: tree.branch.map(str::to_string),
                default_branch: Some("main".to_string()),
                locked: tree.locked,
                missing: tree.missing,
                size_bytes: (!tree.missing).then_some(tree.size_mb * 1024 * 1024),
                measured_at: (!tree.missing).then_some(origin - 20.0 * MINUTE),
                last_commit: Some(LastCommit {
                    at_ms: origin - tree.commit_h * HOUR,
                    subject: tree.subject.to_string(),
                }),
                changes: tree.changes,
                merged: tree.merged,
                main: false,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_shows_up() {
        let states: Vec<AgentState> = snapshot(0.0, 0.0)
            .sessions
            .iter()
            .map(|session| session.state)
            .collect();
        for wanted in [
            AgentState::Approve,
            AgentState::YourTurn,
            AgentState::Working,
            AgentState::Stuck,
            AgentState::Idle,
        ] {
            let seen = (0..120).any(|t| {
                snapshot(0.0, f64::from(t))
                    .sessions
                    .iter()
                    .any(|session| session.state == wanted)
            });
            assert!(seen, "{wanted:?} in {states:?}");
        }
    }

    #[test]
    fn timelines_move_on_and_stay_in_order() {
        let early = snapshot(0.0, 0.0);
        let later = snapshot(0.0, 45.0);
        assert_ne!(early.sessions, later.sessions);
        for session in &later.sessions {
            assert!(!session.timeline.is_empty() && session.timeline.len() <= TIMELINE_KEPT);
            let ats: Vec<f64> = session.timeline.iter().map(|call| call.at).collect();
            assert!(
                ats.windows(2).all(|pair| pair[0] <= pair[1]),
                "{}",
                session.id
            );
            let (used, window) = session.context.expect("a context");
            assert!(used > 0.0 && used < window);
        }
    }

    #[test]
    fn a_stale_server_and_worktrees_of_every_kind() {
        let snapshot = snapshot(0.0, 0.0);
        assert!(snapshot.servers.iter().any(|server| server.stale));
        assert!(
            snapshot
                .servers
                .iter()
                .any(|server| server.launched_by == LaunchedBy::Orphaned)
        );
        let trees = worktrees(0.0);
        assert!(trees.iter().any(|tree| tree.changes.is_some_and(|n| n > 0)));
        assert!(trees.iter().any(|tree| tree.merged == Some(true)));
        assert!(trees.iter().any(|tree| tree.missing));
        assert!(trees.iter().any(|tree| tree.locked));
    }
}
