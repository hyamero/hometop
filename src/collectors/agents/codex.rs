use super::classify::{Pending, Signals, classify};
use super::common::{
    Calls, Lenient, add, done, finite_time, fresh_child_since, project_name, title,
};
use super::model::{
    APPROVAL_GRACE_MS, AgentSession, IN_PROCESS_APPROVAL_GRACE_MS, Outcome, ToolCall,
};
use super::tail::LogTail;
use crate::core::paths::{Env, canonical};
use crate::core::platform::same_path;
use crate::core::procinfo::{ProcInfo, ProcessTable};
use crate::core::time::{day_offset, local_day};
use crate::core::types::{TokenCounts, ToolId};
use crate::prices::price_for;
use crate::providers::FileState;
use crate::providers::codex::{codex_home, parse_codex_line};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Calls that run a command in a child process; any other call runs inside Codex.
const SHELL_TOOLS: [&str; 5] = [
    "shell",
    "shell_command",
    "local_shell",
    "exec_command",
    "apply_patch",
];
/// A rollout's `session_meta` is written just after Codex starts; clocks and the process table's
/// rounding may put it a little before.
const ROLLOUT_START_SLACK_MS: f64 = 2_000.0;

/// Follows the Codex sessions that are running through the rollout each process holds open.
#[derive(Default)]
pub struct CodexTracker {
    tracked: HashMap<PathBuf, Tracked>,
    index: Option<SessionIndex>,
    metas: HashMap<PathBuf, MetaRead>,
}

/// A rollout's `session_meta`, or the length a file had when it had none: Codex may not have
/// written that line yet, so the file is read again once its length changes.
enum MetaRead {
    Found(RolloutMeta),
    Missing { len: u64 },
}

impl CodexTracker {
    pub fn sessions(
        &mut self,
        env: &Env,
        procs: &dyn ProcessTable,
        list: &[ProcInfo],
        now: f64,
    ) -> Vec<AgentSession> {
        let home = codex_home(env);
        let roots = rollout_roots(&home.join("sessions"));
        let (mut found, unmatched) = rollout_holders(procs, list, &roots);
        if !unmatched.is_empty() {
            let metas = self.rollout_metas(&home.join("sessions"), now);
            let free: Vec<RolloutMeta> = metas
                .into_iter()
                .filter(|meta| !found.iter().any(|(path, _)| *path == meta.path))
                .collect();
            found.extend(by_folder(&unmatched, &free));
        }
        let index = self
            .index
            .get_or_insert_with(|| SessionIndex::new(home.join("session_index.jsonl")));
        index.refresh();
        let mut sessions = Vec::new();
        let mut seen = HashSet::new();
        for (path, proc) in found {
            seen.insert(path.clone());
            let tracked = self
                .tracked
                .entry(path)
                .or_insert_with_key(|path| Tracked::new(path.clone()));
            tracked.refresh();
            sessions.push(tracked.session(proc, list, &index.names, now));
        }
        self.tracked.retain(|path, _| seen.contains(path));
        sessions
    }

    /// The `session_meta` of each rollout in today's and yesterday's folders, read once per
    /// rollout; a file without one is read again when its length changes.
    fn rollout_metas(&mut self, sessions: &Path, now: f64) -> Vec<RolloutMeta> {
        let files: Vec<(PathBuf, u64)> = day_folders(sessions, &local_day(now))
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                Some((entry.path(), entry.metadata().ok()?.len()))
            })
            .filter(|(path, _)| {
                path.extension()
                    .is_some_and(|extension| extension == "jsonl")
            })
            .collect();
        self.metas
            .retain(|path, _| files.iter().any(|(listed, _)| listed == path));
        files
            .into_iter()
            .filter_map(|(path, len)| {
                let unread = match self.metas.get(&path) {
                    Some(MetaRead::Found(_)) => false,
                    Some(MetaRead::Missing { len: read_at }) => *read_at != len,
                    None => true,
                };
                if unread {
                    let read =
                        read_meta(path.clone()).map_or(MetaRead::Missing { len }, MetaRead::Found);
                    self.metas.insert(path.clone(), read);
                }
                match self.metas.get(&path)? {
                    MetaRead::Found(meta) => Some(meta.clone()),
                    MetaRead::Missing { .. } => None,
                }
            })
            .collect()
    }
}

/// `sessions/YYYY/MM/DD/` for the local day `today` (`YYYY-MM-DD`) and the day before: Codex
/// files each rollout under the local day it started.
fn day_folders(sessions: &Path, today: &str) -> [PathBuf; 2] {
    let folder = |day: &str| {
        day.split('-')
            .fold(sessions.to_path_buf(), |folder, part| folder.join(part))
    };
    [folder(today), folder(&day_offset(today, -1))]
}

/// A rollout's folder and start, from its first line.
#[derive(Clone)]
pub(crate) struct RolloutMeta {
    path: PathBuf,
    cwd: String,
    started_ms: f64,
}

fn read_meta(path: PathBuf) -> Option<RolloutMeta> {
    let mut first = String::new();
    BufReader::new(fs::File::open(&path).ok()?)
        .read_line(&mut first)
        .ok()?;
    if !matches!(kind(&first)?, Kind::SessionMeta) {
        return None;
    }
    let line: Line = serde_json::from_str(&first).ok()?;
    let payload = line.payload?;
    let started_ms = finite_time(payload.timestamp.as_deref())
        .or_else(|| finite_time(line.timestamp.as_deref()))?;
    Some(RolloutMeta {
        path,
        cwd: payload.cwd?,
        started_ms,
    })
}

/// For Codex processes whose open files can't be listed, each takes the newest unclaimed rollout
/// in its folder that started with it or after. The latest-started process chooses first, so
/// processes sharing a folder take its rollouts in start order: a native binary takes the rollout
/// from the wrapper that started it, and a Codex child started mid-session leaves it to its parent.
fn by_folder<'a>(
    running: &[(&'a ProcInfo, PathBuf)],
    rollouts: &[RolloutMeta],
) -> Vec<(PathBuf, &'a ProcInfo)> {
    let mut latest_first: Vec<&(&ProcInfo, PathBuf)> = running.iter().collect();
    latest_first.sort_by(|(a, _), (b, _)| b.start_ms.total_cmp(&a.start_ms));
    let mut taken: HashSet<&Path> = HashSet::new();
    let mut found = Vec::new();
    for (proc, cwd) in latest_first {
        let newest = rollouts
            .iter()
            .filter(|meta| !taken.contains(meta.path.as_path()))
            .filter(|meta| same_path(Path::new(&meta.cwd), cwd))
            .filter(|meta| meta.started_ms >= proc.start_ms - ROLLOUT_START_SLACK_MS)
            .max_by(|a, b| a.started_ms.total_cmp(&b.started_ms));
        if let Some(meta) = newest {
            taken.insert(&meta.path);
            found.push((meta.path.clone(), *proc));
        }
    }
    found
}

/// libproc reports an open file by its resolved path, so a symlinked home is matched both ways.
fn rollout_roots(sessions: &Path) -> Vec<PathBuf> {
    let mut roots = vec![sessions.to_path_buf()];
    roots.extend(canonical(sessions).ok().filter(|real| real != sessions));
    roots
}

fn is_codex(proc: &ProcInfo) -> bool {
    proc.name == "codex"
}

/// Codex processes whose open files can't be listed (Windows lists none), with their folders.
type Unmatched<'a> = Vec<(&'a ProcInfo, PathBuf)>;

/// Each open rollout and the Codex process that runs its session, and the Codex processes whose
/// open files can't be listed. The npm wrapper and the native binary it starts can both hold the
/// rollout, so the holder with no holder below it wins.
fn rollout_holders<'a>(
    procs: &dyn ProcessTable,
    list: &'a [ProcInfo],
    roots: &[PathBuf],
) -> (Vec<(PathBuf, &'a ProcInfo)>, Unmatched<'a>) {
    let mut holders: Vec<(PathBuf, Vec<&ProcInfo>)> = Vec::new();
    let mut unmatched = Vec::new();
    for proc in list.iter().filter(|proc| is_codex(proc)) {
        let files = procs.open_files(proc.pid);
        if files.is_empty() {
            unmatched.extend(procs.cwd(proc.pid).map(|cwd| (proc, cwd)));
            continue;
        }
        let Some(path) = open_rollout(files, roots) else {
            continue;
        };
        match holders.iter_mut().find(|(known, _)| *known == path) {
            Some((_, pids)) => pids.push(proc),
            None => holders.push((path, vec![proc])),
        }
    }
    let by_pid: HashMap<u32, &ProcInfo> = list.iter().map(|proc| (proc.pid, proc)).collect();
    let is_above = |proc: &ProcInfo, below: &ProcInfo| {
        std::iter::successors(by_pid.get(&below.ppid).copied(), |above| {
            by_pid.get(&above.ppid).copied()
        })
        .take(list.len())
        .any(|above| above.pid == proc.pid)
    };
    let held = holders
        .into_iter()
        .filter_map(|(path, pids)| {
            let deepest = pids
                .iter()
                .copied()
                .find(|proc| !pids.iter().any(|other| is_above(proc, other)))?;
            Some((path, deepest))
        })
        .collect();
    (held, unmatched)
}

fn open_rollout(files: Vec<PathBuf>, roots: &[PathBuf]) -> Option<PathBuf> {
    files.into_iter().find(|path| {
        path.extension()
            .is_some_and(|extension| extension == "jsonl")
            && roots.iter().any(|root| path.starts_with(root))
    })
}

fn approval_grace(tool: &str) -> f64 {
    if SHELL_TOOLS.contains(&tool) {
        APPROVAL_GRACE_MS
    } else {
        IN_PROCESS_APPROVAL_GRACE_MS
    }
}

/// `session_index.jsonl`: one line per rename, so a session's latest line names it.
struct SessionIndex {
    tail: LogTail,
    names: HashMap<String, String>,
}

#[derive(Deserialize)]
struct IndexEntry {
    id: String,
    thread_name: Option<String>,
}

impl SessionIndex {
    fn new(path: PathBuf) -> SessionIndex {
        SessionIndex {
            tail: LogTail::new(path),
            names: HashMap::new(),
        }
    }

    fn refresh(&mut self) {
        let Ok(lines) = self.tail.read_lines() else {
            return;
        };
        if lines.restarted() {
            self.names.clear();
        }
        for line in lines {
            let Ok(entry) = serde_json::from_str::<IndexEntry>(&line) else {
                continue;
            };
            if let Some(name) = entry.thread_name.filter(|name| !name.trim().is_empty()) {
                self.names.insert(entry.id, name);
            }
        }
    }
}

struct Tracked {
    tail: LogTail,
    rollout: Rollout,
}

impl Tracked {
    fn new(path: PathBuf) -> Tracked {
        Tracked {
            rollout: Rollout::new(&path),
            tail: LogTail::new(path),
        }
    }

    fn refresh(&mut self) {
        let Ok(lines) = self.tail.read_lines() else {
            return;
        };
        if lines.restarted() {
            self.rollout = Rollout::new(Path::new(&self.rollout.usage.path));
        }
        for line in lines {
            self.rollout.apply(&line);
        }
    }

    fn session(
        &self,
        proc: &ProcInfo,
        list: &[ProcInfo],
        names: &HashMap<String, String>,
        now: f64,
    ) -> AgentSession {
        let rollout = &self.rollout;
        let pending = rollout.calls.pending();
        let started_at = rollout.started_at.unwrap_or(proc.start_ms);
        let since = rollout.turn_changed_at.unwrap_or(started_at);
        let turn_done = !rollout.busy;
        let signals = Signals {
            turn_done,
            since,
            pending: pending.map(|call| Pending {
                at: call.at,
                grace: approval_grace(&call.name),
                can_prompt: true,
                auto_allowed: false,
            }),
            fresh_child_since: pending.and_then(|call| fresh_child_since(list, proc.pid, call.at)),
            last_growth: self.tail.grew_at().map_or(since, |grew| grew.max(since)),
            interactive: true,
            says_waiting: None,
        };
        let (state, state_since) = classify(&signals, now);
        let id = rollout.id.clone().unwrap_or_else(|| {
            Path::new(&rollout.usage.path)
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
        });
        let cwd = rollout.cwd.clone().unwrap_or_default();
        AgentSession {
            title: names.get(&id).cloned().or_else(|| rollout.prompt.clone()),
            id: format!("codex:{id}"),
            tool: ToolId::Codex,
            project: project_name(&cwd),
            cwd,
            branch: rollout.branch.clone(),
            model: rollout.usage.model.clone(),
            state,
            state_since,
            doing: pending.filter(|_| !turn_done).cloned(),
            context: rollout.context,
            tokens: rollout.tokens,
            cost: rollout.cost,
            started_at,
            timeline: rollout.calls.timeline(),
            timeline_hidden: false,
            pid: proc.pid,
            start_ms: proc.start_ms,
        }
    }
}

enum Kind {
    SessionMeta,
    TurnContext,
    TurnStarted,
    TurnEnded,
    TokenCount,
    UserMessage,
    Message,
    Call,
    Output,
}

/// Only a line's `type` and its payload's `type`; everything else is skipped unread.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type")]
    kind: String,
    payload: Option<PayloadHead>,
}

#[derive(Deserialize)]
struct PayloadHead {
    #[serde(rename = "type")]
    kind: Option<String>,
}

fn kind(line: &str) -> Option<Kind> {
    let head: Head = serde_json::from_str(line).ok()?;
    let payload = head.payload.and_then(|payload| payload.kind);
    Some(match (head.kind.as_str(), payload.as_deref()) {
        ("session_meta", _) => Kind::SessionMeta,
        ("turn_context", _) => Kind::TurnContext,
        ("event_msg", Some("task_started")) => Kind::TurnStarted,
        ("event_msg", Some("task_complete" | "turn_aborted")) => Kind::TurnEnded,
        ("event_msg", Some("token_count")) => Kind::TokenCount,
        ("event_msg", Some("user_message")) => Kind::UserMessage,
        ("response_item", Some("message")) => Kind::Message,
        ("response_item", Some("function_call" | "custom_tool_call")) => Kind::Call,
        ("response_item", Some("function_call_output" | "custom_tool_call_output")) => Kind::Output,
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    id: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    git: Option<Lenient<Git>>,
    call_id: Option<String>,
    name: Option<String>,
    arguments: Option<Lenient<String>>,
    role: Option<String>,
    content: Option<Lenient<Vec<Lenient<Part>>>>,
    message: Option<Lenient<String>>,
    info: Option<Lenient<Info>>,
    output: Option<Lenient<String>>,
}

/// Shell calls record their result as JSON inside the `output` string, with the exit code in
/// its metadata; other calls' output is plain text.
#[derive(Deserialize)]
struct ShellOutput {
    metadata: Option<Lenient<ShellMetadata>>,
}

#[derive(Deserialize)]
struct ShellMetadata {
    exit_code: Option<Lenient<i64>>,
}

fn exit_code(output: &str) -> Option<i64> {
    let output: ShellOutput = serde_json::from_str(output).ok()?;
    output.metadata?.value()?.exit_code?.value()
}

#[derive(Deserialize)]
struct Git {
    branch: Option<String>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Info {
    last_token_usage: Option<Usage>,
    model_context_window: Option<f64>,
}

#[derive(Deserialize)]
struct Usage {
    total_tokens: Option<f64>,
    input_tokens: Option<f64>,
    output_tokens: Option<f64>,
}

impl Info {
    fn context(self) -> Option<(f64, f64)> {
        let usage = self.last_token_usage?;
        let used = usage.total_tokens.unwrap_or_else(|| {
            usage.input_tokens.unwrap_or(0.0) + usage.output_tokens.unwrap_or(0.0)
        });
        Some((used, self.model_context_window?))
    }
}

#[derive(Deserialize)]
struct Arguments {
    command: Option<Lenient<Command>>,
    cmd: Option<Lenient<String>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Words(Vec<String>),
    Line(String),
}

/// The first line of the command a shell call runs; `bash -lc <script>` shows the script.
fn command_line(arguments: &str) -> Option<String> {
    let arguments: Arguments = serde_json::from_str(arguments).ok()?;
    let command = match arguments.command.and_then(Lenient::value) {
        Some(Command::Line(line)) => line,
        Some(Command::Words(words)) => match &words[..] {
            [_, flag, script] if flag == "-lc" || flag == "-c" => script.clone(),
            _ => words.join(" "),
        },
        None => arguments.cmd.and_then(Lenient::value)?,
    };
    command.lines().next().map(str::to_string)
}

/// Codex also sends its own context as user messages: tagged blocks such as
/// `<environment_context>` and headed ones such as `# AGENTS.md instructions`.
fn is_injected(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('<') || text.starts_with("# ")
}

struct Rollout {
    usage: FileState,
    counted: HashSet<String>,
    id: Option<String>,
    started_at: Option<f64>,
    cwd: Option<String>,
    branch: Option<String>,
    prompt: Option<String>,
    busy: bool,
    turn_changed_at: Option<f64>,
    last_line_at: Option<f64>,
    context: Option<(f64, f64)>,
    tokens: TokenCounts,
    cost: Option<f64>,
    calls: Calls,
}

impl Rollout {
    fn new(path: &Path) -> Rollout {
        Rollout {
            usage: FileState::new(path.to_string_lossy()),
            counted: HashSet::new(),
            id: None,
            started_at: None,
            cwd: None,
            branch: None,
            prompt: None,
            busy: false,
            turn_changed_at: None,
            last_line_at: None,
            context: None,
            tokens: TokenCounts::default(),
            cost: None,
            calls: Calls::default(),
        }
    }

    fn apply(&mut self, line: &str) {
        let Some(kind) = kind(line) else {
            return;
        };
        if matches!(kind, Kind::UserMessage | Kind::Message) && self.prompt.is_some() {
            return;
        }
        let Ok(Line {
            timestamp,
            payload: Some(payload),
        }) = serde_json::from_str::<Line>(line)
        else {
            return;
        };
        let at = finite_time(timestamp.as_deref()).or(self.last_line_at);
        self.last_line_at = at;
        match kind {
            Kind::SessionMeta => self.on_session_meta(payload),
            Kind::TurnContext => {
                parse_codex_line(line, &mut self.usage);
                if payload.cwd.is_some() {
                    self.cwd = payload.cwd;
                }
            }
            Kind::TurnStarted => {
                self.busy = true;
                self.turn_changed_at = at.or(self.turn_changed_at);
            }
            Kind::TurnEnded => {
                self.busy = false;
                self.turn_changed_at = at.or(self.turn_changed_at);
                self.calls.settle_pending(&Outcome::Failed);
            }
            Kind::TokenCount => self.on_token_count(line, payload),
            Kind::UserMessage => {
                self.prompt = payload
                    .message
                    .and_then(Lenient::value)
                    .as_deref()
                    .and_then(title);
            }
            Kind::Message => self.on_message(payload),
            Kind::Call => {
                if let Some(at) = at {
                    self.on_call(at, payload);
                }
            }
            Kind::Output => {
                let failed = payload
                    .output
                    .and_then(Lenient::value)
                    .and_then(|output| exit_code(&output))
                    .is_some_and(|code| code != 0);
                let call = payload
                    .call_id
                    .as_deref()
                    .and_then(|id| self.calls.get_mut(id));
                if let (Some(call), Some(at)) = (call, at) {
                    call.outcome = if failed {
                        Outcome::Failed
                    } else {
                        done(call.at, at)
                    };
                }
            }
        }
    }

    fn on_session_meta(&mut self, payload: Payload) {
        self.id = payload.id;
        self.started_at = finite_time(payload.timestamp.as_deref());
        self.cwd = payload.cwd;
        self.branch = payload
            .git
            .and_then(Lenient::value)
            .and_then(|git| git.branch);
    }

    fn on_token_count(&mut self, line: &str, payload: Payload) {
        if let Some(record) = parse_codex_line(line, &mut self.usage) {
            let first_time = record.dedup_key.is_none_or(|key| self.counted.insert(key));
            if first_time {
                add(&mut self.tokens, &record.counts);
                if let Some(price) = price_for(&record.model) {
                    self.cost = Some(self.cost.unwrap_or(0.0) + price.cost(&record.counts));
                }
            }
        }
        if let Some(context) = payload
            .info
            .and_then(Lenient::value)
            .and_then(Info::context)
        {
            self.context = Some(context);
        }
    }

    fn on_message(&mut self, payload: Payload) {
        if payload.role.as_deref() != Some("user") {
            return;
        }
        self.prompt = payload
            .content
            .and_then(Lenient::value)
            .unwrap_or_default()
            .into_iter()
            .filter_map(Lenient::value)
            .filter(|part| part.kind == "input_text")
            .filter_map(|part| part.text)
            .find(|text| !is_injected(text))
            .and_then(|text| title(&text));
    }

    fn on_call(&mut self, at: f64, payload: Payload) {
        let (Some(id), Some(name)) = (payload.call_id, payload.name) else {
            return;
        };
        let arg = payload
            .arguments
            .and_then(Lenient::value)
            .and_then(|arguments| command_line(&arguments));
        self.calls.start(
            id,
            ToolCall {
                at,
                name,
                arg,
                outcome: Outcome::Pending,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::{AgentState, Outcome, ToolCall};
    use crate::core::procinfo::FakeProcesses;
    use crate::core::test_dir;
    use crate::core::time::js_date_parse;
    use crate::core::types::{TokenCounts, ToolId};
    use crate::prices::price_for;
    use crate::providers::UsageSource;
    use crate::providers::codex::{PROVIDER, codex_home};
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, UNIX_EPOCH};

    /// `2026-12-11T12:39:15Z`.
    const PROC_START: f64 = 1_796_992_755_000.0;
    /// Every fixture's `session_meta` timestamp.
    const STARTED_AT: f64 = 1_796_992_755_600.0;
    /// `2026-12-11T12:41:10Z`, when the pending fixture calls `shell`.
    const PENDING_AT: f64 = 1_796_992_870_000.0;
    /// `2026-12-11T12:41:06Z`, the complete fixture's `task_complete`.
    const COMPLETED_AT: f64 = 1_796_992_866_000.0;
    /// `2026-12-11T12:40:12Z`, the working fixture's last line.
    const WORKING_LAST: f64 = 1_796_992_812_000.0;
    const WRAPPER: u32 = 300;
    const CODEX: u32 = 301;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/codex")
            .join(name)
    }

    fn id(n: u8) -> String {
        format!("0193c0de-0000-7000-8000-0000000000{n:02x}")
    }

    struct Home {
        env: Env,
        codex: PathBuf,
    }

    impl Home {
        fn new(tag: &str) -> Home {
            Home::with_vars(tag, |_| HashMap::new(), ".codex")
        }

        fn with_vars(
            tag: &str,
            vars: impl FnOnce(&Path) -> HashMap<String, String>,
            codex: &str,
        ) -> Home {
            let dir = test_dir(tag);
            let env = Env {
                home: dir.clone(),
                path: String::new(),
                cache_home: dir.join(".cache"),
                data_home: dir.join(".local/share"),
                vars: vars(&dir),
            };
            let codex = dir.join(codex);
            fs::create_dir_all(codex.join("sessions/2026/12/11")).unwrap();
            Home { env, codex }
        }

        fn rollout(&self, name: &str) -> PathBuf {
            let target = self.codex.join(format!(
                "sessions/2026/12/11/rollout-2026-12-11T12-39-15-{name}.jsonl"
            ));
            fs::copy(fixture(&format!("{name}.jsonl")), &target).unwrap();
            target
        }

        fn index(&self) {
            fs::copy(
                fixture("session_index.jsonl"),
                self.codex.join("session_index.jsonl"),
            )
            .unwrap();
        }
    }

    fn append(path: &Path, line: &Value) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(file, "{line}").unwrap();
    }

    fn set_mtime(path: &Path, ms: f64) {
        let file = fs::OpenOptions::new().append(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(ms as u64))
            .unwrap();
    }

    fn proc(pid: u32, ppid: u32, name: &str, start_ms: f64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            name: name.to_string(),
            start_ms,
            ..ProcInfo::default()
        }
    }

    /// The npm wrapper and the native binary it starts, which holds `rollout` open.
    fn codex(rollout: &Path) -> (Vec<ProcInfo>, HashMap<u32, Vec<PathBuf>>) {
        (
            vec![
                proc(WRAPPER, 1, "codex", PROC_START),
                proc(CODEX, WRAPPER, "codex", PROC_START + 400.0),
            ],
            HashMap::from([(CODEX, vec![rollout.to_path_buf()])]),
        )
    }

    fn poll(
        tracker: &mut CodexTracker,
        home: &Home,
        (list, files): &(Vec<ProcInfo>, HashMap<u32, Vec<PathBuf>>),
        now: f64,
    ) -> Vec<AgentSession> {
        let procs = FakeProcesses {
            procs: list.clone(),
            files: files.clone(),
            ..FakeProcesses::default()
        };
        tracker.sessions(&home.env, &procs, list, now)
    }

    fn read(
        home: &Home,
        procs: &(Vec<ProcInfo>, HashMap<u32, Vec<PathBuf>>),
        now: f64,
    ) -> Vec<AgentSession> {
        poll(&mut CodexTracker::default(), home, procs, now)
    }

    fn only(sessions: Vec<AgentSession>) -> AgentSession {
        assert_eq!(sessions.len(), 1, "{sessions:#?}");
        sessions.into_iter().next().unwrap()
    }

    fn call(at: &str, name: &str, arg: Option<&str>, outcome: Outcome) -> ToolCall {
        ToolCall {
            at: js_date_parse(at),
            name: name.to_string(),
            arg: arg.map(str::to_string),
            outcome,
        }
    }

    fn line(at: &str, kind: &str, payload: Value) -> Value {
        json!({ "timestamp": at, "type": kind, "payload": payload })
    }

    #[test]
    fn a_codex_process_is_matched_to_its_open_rollout() {
        let home = Home::new("codex-match");
        let rollout = home.rollout("working");
        let elsewhere = home.env.home.join("elsewhere.jsonl");
        fs::copy(fixture("complete.jsonl"), &elsewhere).unwrap();
        let (mut list, mut files) = codex(&rollout);
        files.insert(
            CODEX,
            vec![
                home.codex.join("log/codex-tui.log"),
                home.codex.join("sessions/2026/12/11/notes.json"),
                rollout.clone(),
                home.rollout("complete"),
            ],
        );
        list.push(proc(400, 1, "codex", PROC_START));
        files.insert(400, vec![elsewhere]);
        list.push(proc(500, 1, "node", PROC_START));
        files.insert(500, vec![home.rollout("pending-call")]);

        let session = only(read(&home, &(list, files), WORKING_LAST));
        assert_eq!(session.id, format!("codex:{}", id(1)));
        assert_eq!(session.tool, ToolId::Codex);
        assert_eq!(session.project, "hometop");
        assert_eq!(session.cwd, "/p/hometop");
        assert_eq!(session.branch.as_deref(), Some("feat/codex"));
        assert_eq!(session.model.as_deref(), Some("gpt-5"));
        assert_eq!(session.started_at, STARTED_AT);
        assert_eq!(
            session.timeline,
            [
                call(
                    "2026-12-11T12:40:05Z",
                    "shell",
                    Some("cargo test --quiet"),
                    Outcome::Done {
                        took_ms: Some(2_500.0)
                    }
                ),
                call(
                    "2026-12-11T12:40:10Z",
                    "apply_patch",
                    None,
                    Outcome::Done {
                        took_ms: Some(1_000.0)
                    }
                ),
            ]
        );
    }

    /// The temp dir is behind macOS's `/var` symlink; Linux's `/tmp` has none to resolve.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_rollout_open_by_its_resolved_path_is_matched() {
        let home = Home::new("codex-resolved");
        let resolved = canonical(&home.rollout("complete")).unwrap();
        assert!(!resolved.starts_with(&home.codex));
        let session = only(read(&home, &codex(&resolved), COMPLETED_AT));
        assert_eq!(session.id, format!("codex:{}", id(3)));
        assert_eq!(session.pid, CODEX);
        assert_eq!(session.start_ms, PROC_START + 400.0);
    }

    #[test]
    fn a_started_task_is_working() {
        let home = Home::new("codex-working");
        let rollout = home.rollout("working");
        set_mtime(&rollout, WORKING_LAST);
        let procs = codex(&rollout);
        let session = only(read(&home, &procs, WORKING_LAST + 299_999.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, WORKING_LAST)
        );
        assert_eq!(session.doing, None);
        let silent = only(read(&home, &procs, WORKING_LAST + 300_000.0));
        assert_eq!(silent.state, AgentState::Stuck);
    }

    #[test]
    fn a_completed_task_is_your_turn() {
        let home = Home::new("codex-complete");
        let procs = codex(&home.rollout("complete"));
        let session = only(read(&home, &procs, COMPLETED_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::YourTurn, COMPLETED_AT)
        );
        assert_eq!(session.project, "api-gateway");
        assert_eq!(session.doing, None);
        let counts = TokenCounts {
            input: 5_000.0,
            output: 120.0,
            cache_write: 0.0,
            cache_read: 4_000.0,
            reasoning: 20.0,
        };
        assert_eq!(session.tokens, counts);
        assert_eq!(
            session.cost,
            Some(price_for("gpt-5").unwrap().cost(&counts))
        );
        assert_eq!(
            session.timeline,
            [call(
                "2026-12-11T12:41:02Z",
                "exec_command",
                Some("rg old_route"),
                Outcome::Done {
                    took_ms: Some(1_000.0)
                }
            )]
        );
    }

    #[test]
    fn a_call_without_output_and_no_child_waits_for_approval() {
        let home = Home::new("codex-approve");
        let (mut list, files) = codex(&home.rollout("pending-call"));
        list.push(proc(900, CODEX, "node", PROC_START + 1_000.0));
        list.push(proc(901, WRAPPER, "sh", PENDING_AT + 100.0));
        let procs = (list, files);
        let session = only(read(&home, &procs, PENDING_AT + 3_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Approve, PENDING_AT)
        );
        assert_eq!(
            session.doing,
            Some(call(
                "2026-12-11T12:41:10Z",
                "shell",
                Some("cargo test --quiet"),
                Outcome::Pending
            ))
        );
        let in_grace = only(read(&home, &procs, PENDING_AT + 2_999.0));
        assert_eq!(in_grace.state, AgentState::Working);
    }

    #[test]
    fn a_call_with_a_fresh_child_is_working() {
        let home = Home::new("codex-running");
        let (mut list, files) = codex(&home.rollout("pending-call"));
        list.push(proc(901, CODEX, "bash", PENDING_AT - 400.0));
        let session = only(read(&home, &(list, files), PENDING_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, PENDING_AT - 400.0)
        );
    }

    #[test]
    fn calls_that_are_not_shell_commands_get_the_longer_grace() {
        for (kind, name) in [
            ("function_call", "list_issues"),
            ("custom_tool_call", "exec"),
        ] {
            let home = Home::new("codex-in-process");
            let rollout = home.rollout("working");
            append(
                &rollout,
                &line(
                    "2026-12-11T12:41:10Z",
                    "response_item",
                    json!({ "type": kind, "name": name, "arguments": "{}", "input": "synthetic", "call_id": "call_9" }),
                ),
            );
            let procs = codex(&rollout);
            let state = |now: f64| only(read(&home, &procs, now)).state;
            assert_eq!(state(PENDING_AT + 19_999.0), AgentState::Working, "{name}");
            assert_eq!(state(PENDING_AT + 20_000.0), AgentState::Approve, "{name}");
        }
    }

    #[test]
    fn the_deepest_codex_holding_a_rollout_is_the_session() {
        let home = Home::new("codex-holders");
        let rollout = home.rollout("pending-call");
        let (mut list, mut files) = codex(&rollout);
        files.insert(WRAPPER, vec![rollout.clone()]);
        list.push(proc(901, WRAPPER, "sh", PENDING_AT + 100.0));
        let procs = (list, files);
        let session = only(read(&home, &procs, PENDING_AT + 3_000.0));
        assert_eq!(session.state, AgentState::Approve);

        let (mut list, files) = procs;
        list.push(proc(902, CODEX, "bash", PENDING_AT + 200.0));
        let running = only(read(&home, &(list, files), PENDING_AT + 3_000.0));
        assert_eq!(
            (running.state, running.state_since),
            (AgentState::Working, PENDING_AT + 200.0)
        );
    }

    #[test]
    fn a_codex_child_without_a_rollout_does_not_hide_its_parent() {
        let home = Home::new("codex-child");
        let (mut list, files) = codex(&home.rollout("complete"));
        list.push(proc(302, CODEX, "codex", PENDING_AT));
        let session = only(read(&home, &(list, files), COMPLETED_AT));
        assert_eq!(session.id, format!("codex:{}", id(3)));
    }

    #[test]
    fn lines_without_a_usable_time_never_date_the_session() {
        let home = Home::new("codex-bad-time");
        let rollout = home
            .codex
            .join("sessions/2026/12/11/rollout-bad-time.jsonl");
        let lines = [
            line(
                "garbage",
                "session_meta",
                json!({ "id": id(4), "timestamp": "not a time", "cwd": "/p/hometop" }),
            ),
            line(
                "2026-12-11T12:41:00Z",
                "event_msg",
                json!({ "type": "task_started" }),
            ),
            line(
                "garbage",
                "response_item",
                json!({ "type": "function_call", "name": "shell", "arguments": "{}", "call_id": "call_1" }),
            ),
        ];
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        fs::write(&rollout, text.join("\n") + "\n").unwrap();
        let started = js_date_parse("2026-12-11T12:41:00Z");
        let procs = codex(&rollout);
        let mut tracker = CodexTracker::default();

        let waiting = only(poll(&mut tracker, &home, &procs, started + 3_000.0));
        assert_eq!(waiting.started_at, PROC_START + 400.0);
        assert_eq!(
            (waiting.state, waiting.state_since),
            (AgentState::Approve, started)
        );

        append(
            &rollout,
            &line("garbage", "event_msg", json!({ "type": "task_complete" })),
        );
        let done = only(poll(&mut tracker, &home, &procs, started + 60_000.0));
        assert_eq!(
            (done.state, done.state_since),
            (AgentState::YourTurn, started)
        );
    }

    #[test]
    fn a_non_zero_exit_code_fails_the_call() {
        let outcome = |tag: &str, output: &str| {
            let home = Home::new(tag);
            let rollout = home.rollout("pending-call");
            append(
                &rollout,
                &line(
                    "2026-12-11T12:41:12Z",
                    "response_item",
                    json!({ "type": "function_call_output", "call_id": "call_1", "output": output }),
                ),
            );
            let session = only(read(&home, &codex(&rollout), PENDING_AT + 60_000.0));
            session.timeline[0].outcome.clone()
        };
        let exited = |code: i32| {
            json!({ "output": "synthetic\n", "metadata": { "exit_code": code, "duration_seconds": 1.9 } })
                .to_string()
        };
        assert_eq!(outcome("codex-exit-1", &exited(1)), Outcome::Failed);
        let done = Outcome::Done {
            took_ms: Some(2_000.0),
        };
        assert_eq!(outcome("codex-exit-0", &exited(0)), done);
        assert_eq!(outcome("codex-no-exit", "synthetic"), done);
    }

    #[test]
    fn an_aborted_turn_leaves_no_call_waiting() {
        let home = Home::new("codex-aborted");
        let rollout = home.rollout("pending-call");
        let mut tracker = CodexTracker::default();
        let procs = codex(&rollout);
        append(
            &rollout,
            &line(
                "2026-12-11T12:41:20Z",
                "event_msg",
                json!({ "type": "turn_aborted", "reason": "interrupted" }),
            ),
        );
        let aborted = only(poll(&mut tracker, &home, &procs, PENDING_AT + 60_000.0));
        assert_eq!(
            (aborted.state, aborted.state_since),
            (AgentState::YourTurn, PENDING_AT + 10_000.0)
        );
        append(
            &rollout,
            &line(
                "2026-12-11T12:42:00Z",
                "event_msg",
                json!({ "type": "task_started" }),
            ),
        );
        set_mtime(&rollout, PENDING_AT + 50_000.0);
        let next = only(poll(&mut tracker, &home, &procs, PENDING_AT + 60_000.0));
        assert_eq!(next.state, AgentState::Working);
        assert_eq!(next.doing, None);
        assert_eq!(next.timeline[0].outcome, Outcome::Failed);
    }

    #[test]
    fn context_comes_from_the_last_token_count() {
        let home = Home::new("codex-context");
        let rollout = home.rollout("working");
        let mut tracker = CodexTracker::default();
        let procs = codex(&rollout);
        let session = only(poll(&mut tracker, &home, &procs, WORKING_LAST));
        assert_eq!(session.context, Some((13_200.0, 258_400.0)));
        assert_eq!(
            session.tokens,
            TokenCounts {
                input: 7_000.0,
                output: 500.0,
                cache_write: 0.0,
                cache_read: 18_000.0,
                reasoning: 150.0,
            }
        );

        append(
            &rollout,
            &line(
                "2026-12-11T12:40:20Z",
                "event_msg",
                json!({ "type": "token_count", "info": null, "rate_limits": null }),
            ),
        );
        let no_info = only(poll(&mut tracker, &home, &procs, WORKING_LAST));
        assert_eq!(no_info.context, Some((13_200.0, 258_400.0)));

        append(
            &rollout,
            &line(
                "2026-12-11T12:40:30Z",
                "event_msg",
                json!({ "type": "token_count", "info": {
                    "last_token_usage": { "input_tokens": 20_000, "cached_input_tokens": 5_000, "output_tokens": 10 },
                    "model_context_window": 400_000 } }),
            ),
        );
        let without_total = only(poll(&mut tracker, &home, &procs, WORKING_LAST));
        assert_eq!(without_total.context, Some((20_010.0, 400_000.0)));
    }

    #[test]
    fn the_index_names_the_session_and_without_one_the_first_prompt_does() {
        let home = Home::new("codex-prompt");
        let complete = only(read(&home, &codex(&home.rollout("complete")), COMPLETED_AT));
        assert_eq!(complete.title.as_deref(), Some("Rename the old routes"));

        home.index();
        let indexed = only(read(&home, &codex(&home.rollout("complete")), COMPLETED_AT));
        assert_eq!(indexed.title.as_deref(), Some("Retire the old routes"));
        let working = only(read(&home, &codex(&home.rollout("working")), WORKING_LAST));
        assert_eq!(
            working.title.as_deref(),
            Some("Make every Codex fixture read from one s")
        );
    }

    #[test]
    fn codex_home_moves_the_sessions_dir() {
        let home = Home::with_vars(
            "codex-home",
            |dir| {
                HashMap::from([(
                    "CODEX_HOME".to_string(),
                    dir.join("elsewhere").display().to_string(),
                )])
            },
            "elsewhere",
        );
        assert_eq!(codex_home(&home.env), home.codex);
        home.index();
        let moved = home.rollout("complete");
        let default_dir = home.env.home.join(".codex/sessions");
        fs::create_dir_all(&default_dir).unwrap();
        let stale = default_dir.join("rollout-old.jsonl");
        fs::copy(fixture("working.jsonl"), &stale).unwrap();

        let (list, mut files) = codex(&moved);
        files.insert(CODEX, vec![stale, moved]);
        let session = only(read(&home, &(list, files), COMPLETED_AT));
        assert_eq!(session.id, format!("codex:{}", id(3)));
        assert_eq!(session.title.as_deref(), Some("Retire the old routes"));

        match PROVIDER.usage {
            Some(UsageSource::Jsonl { roots, .. }) => {
                assert_eq!(roots(&home.env), [home.codex.join("sessions")]);
            }
            other => panic!("{other:?}"),
        }
        let empty = Env {
            vars: HashMap::from([("CODEX_HOME".to_string(), String::new())]),
            ..home.env.clone()
        };
        assert_eq!(codex_home(&empty), home.env.home.join(".codex"));
    }

    fn meta(name: &str, cwd: &str, started_ms: f64) -> RolloutMeta {
        RolloutMeta {
            path: PathBuf::from(name),
            cwd: cwd.to_string(),
            started_ms,
        }
    }

    fn matched(running: &[(&ProcInfo, PathBuf)], rollouts: &[RolloutMeta]) -> Vec<(String, u32)> {
        let mut found: Vec<(String, u32)> = by_folder(running, rollouts)
            .into_iter()
            .map(|(path, proc)| (path.display().to_string(), proc.pid))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn processes_in_different_folders_take_their_folders_newest_rollout() {
        let api = proc(1, 0, "codex", PROC_START);
        let web = proc(2, 0, "codex", PROC_START);
        let running = [
            (&api, PathBuf::from("/p/api")),
            (&web, PathBuf::from("/p/web")),
        ];
        let rollouts = [
            meta("api-old", "/p/api", PROC_START + 1_000.0),
            meta("api-new", "/p/api", PROC_START + 5_000.0),
            meta("web", "/p/web", PROC_START + 2_000.0),
            meta("elsewhere", "/p/other", PROC_START + 9_000.0),
        ];
        assert_eq!(
            matched(&running, &rollouts),
            [("api-new".to_string(), 1), ("web".to_string(), 2)]
        );
    }

    #[test]
    fn a_rollout_older_than_its_process_is_skipped() {
        let codex = proc(1, 0, "codex", PROC_START);
        let running = [(&codex, PathBuf::from("/p/api"))];
        let rollouts = [
            meta("earlier-run", "/p/api", PROC_START - 2_001.0),
            meta("just-before", "/p/api", PROC_START - 1_500.0),
        ];
        assert_eq!(
            matched(&running, &rollouts),
            [("just-before".to_string(), 1)]
        );
        assert_eq!(matched(&running, &rollouts[..1]), []);
    }

    #[test]
    fn two_processes_in_one_folder_take_the_two_newest_in_start_order() {
        let first = proc(1, 0, "codex", PROC_START);
        let second = proc(2, 0, "codex", PROC_START + 60_000.0);
        let running = [
            (&second, PathBuf::from("/p/api")),
            (&first, PathBuf::from("/p/api")),
        ];
        let rollouts = [
            meta("oldest", "/p/api", PROC_START + 1_000.0),
            meta("middle", "/p/api", PROC_START + 30_000.0),
            meta("newest", "/p/api", PROC_START + 61_000.0),
        ];
        assert_eq!(
            matched(&running, &rollouts),
            [("middle".to_string(), 1), ("newest".to_string(), 2)]
        );
    }

    #[test]
    fn rollouts_are_looked_for_in_todays_and_yesterdays_folders() {
        let sessions = Path::new("/h/.codex/sessions");
        assert_eq!(
            day_folders(sessions, "2027-01-01"),
            [sessions.join("2027/01/01"), sessions.join("2026/12/31")]
        );
        assert_eq!(
            day_folders(sessions, "2026-03-01"),
            [sessions.join("2026/03/01"), sessions.join("2026/02/28")]
        );
    }

    /// Codex on Windows as npm runs it (no sample on the PC: the Unix chain with Windows names):
    /// `node.exe …\@openai\codex\bin\codex.js` under PowerShell in Rex, starting `codex.exe`.
    /// Windows lists no open files, so the session is found by its folder.
    #[test]
    fn a_codex_holding_no_rollout_is_matched_by_its_folder() {
        let home = Home::new("codex-folder");
        let cwd = r"C:\Users\me";
        let folder = home
            .codex
            .join("sessions")
            .join(crate::core::time::local_day(COMPLETED_AT).replace('-', "/"));
        fs::create_dir_all(&folder).unwrap();
        let rollout = folder.join(format!("rollout-2026-12-11T12-39-15-{}.jsonl", id(3)));
        let text = fs::read_to_string(fixture("complete.jsonl"))
            .unwrap()
            .replace(
                r#""cwd":"/p/api-gateway""#,
                &format!(r#""cwd":{}"#, json!(cwd)),
            );
        fs::write(&rollout, text).unwrap();
        let stray = folder.join("notes.jsonl");
        fs::write(&stray, "not json\n").unwrap();

        let proc_cwd = if cfg!(windows) { r"c:\users\me\" } else { cwd };
        let list = vec![
            proc(31352, 1, "rex", PROC_START - 60_000.0),
            proc(47952, 31352, "powershell", PROC_START - 30_000.0),
            proc(WRAPPER, 47952, "node", PROC_START),
            proc(CODEX, WRAPPER, "codex", PROC_START + 400.0),
        ];
        let procs = FakeProcesses {
            procs: list.clone(),
            cwds: HashMap::from([
                (WRAPPER, PathBuf::from(proc_cwd)),
                (CODEX, PathBuf::from(proc_cwd)),
            ]),
            ..FakeProcesses::default()
        };
        let mut tracker = CodexTracker::default();
        let session = only(tracker.sessions(&home.env, &procs, &list, COMPLETED_AT));
        assert_eq!(session.id, format!("codex:{}", id(3)));
        assert_eq!(session.pid, CODEX);
        assert_eq!(session.cwd, cwd);
        assert_eq!(session.started_at, STARTED_AT);

        let later = proc(302, 47952, "codex", COMPLETED_AT + 60_000.0);
        let mut list = list;
        list.push(later);
        let procs = FakeProcesses {
            procs: list.clone(),
            cwds: HashMap::from([
                (CODEX, PathBuf::from(proc_cwd)),
                (302, PathBuf::from(proc_cwd)),
            ]),
            ..FakeProcesses::default()
        };
        let sessions = tracker.sessions(&home.env, &procs, &list, COMPLETED_AT + 61_000.0);
        assert_eq!(only(sessions).pid, CODEX);
    }

    /// A rollout in the folder Codex files under the local day of `now`, with its cwd set to `cwd`.
    fn dated_rollout(home: &Home, now: f64, cwd: &str) -> PathBuf {
        let folder = home
            .codex
            .join("sessions")
            .join(crate::core::time::local_day(now).replace('-', "/"));
        fs::create_dir_all(&folder).unwrap();
        let rollout = folder.join(format!("rollout-2026-12-11T12-39-15-{}.jsonl", id(3)));
        let text = fs::read_to_string(fixture("complete.jsonl"))
            .unwrap()
            .replace(
                r#""cwd":"/p/api-gateway""#,
                &format!(r#""cwd":{}"#, json!(cwd)),
            );
        fs::write(&rollout, text).unwrap();
        rollout
    }

    #[test]
    fn a_codex_with_readable_open_files_gets_no_folder_match() {
        let home = Home::new("codex-open-files");
        dated_rollout(&home, COMPLETED_AT, "/p/api-gateway");
        let list = vec![proc(400, 1, "codex", PROC_START)];
        let procs = FakeProcesses {
            procs: list.clone(),
            files: HashMap::from([(400, vec![home.env.home.join("elsewhere.jsonl")])]),
            cwds: HashMap::from([(400, PathBuf::from("/p/api-gateway"))]),
            ..FakeProcesses::default()
        };
        let mut tracker = CodexTracker::default();
        assert!(
            tracker
                .sessions(&home.env, &procs, &list, COMPLETED_AT)
                .is_empty()
        );
    }

    #[test]
    fn without_open_files_a_codex_keeps_its_rollout_while_it_runs_a_codex_child() {
        let home = Home::new("codex-child-folder");
        dated_rollout(&home, COMPLETED_AT, "/p/api-gateway");
        let list = vec![
            proc(CODEX, 1, "codex", PROC_START + 400.0),
            proc(302, CODEX, "codex", COMPLETED_AT),
        ];
        let cwd = PathBuf::from("/p/api-gateway");
        let procs = FakeProcesses {
            procs: list.clone(),
            cwds: HashMap::from([(CODEX, cwd.clone()), (302, cwd)]),
            ..FakeProcesses::default()
        };
        let mut tracker = CodexTracker::default();
        let session = only(tracker.sessions(&home.env, &procs, &list, COMPLETED_AT + 1_000.0));
        assert_eq!(session.pid, CODEX);
    }

    #[test]
    fn without_open_files_the_native_codex_wins_over_a_codex_named_wrapper() {
        let home = Home::new("codex-wrapper-folder");
        dated_rollout(&home, COMPLETED_AT, "/p/api-gateway");
        let (list, _) = codex(Path::new("unused"));
        let cwd = PathBuf::from("/p/api-gateway");
        let procs = FakeProcesses {
            procs: list.clone(),
            cwds: HashMap::from([(WRAPPER, cwd.clone()), (CODEX, cwd)]),
            ..FakeProcesses::default()
        };
        let mut tracker = CodexTracker::default();
        let session = only(tracker.sessions(&home.env, &procs, &list, COMPLETED_AT));
        assert_eq!(session.pid, CODEX);
    }

    fn first_line(path: &Path) -> String {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_rollout_first_seen_unwritten_is_read_again_once_its_first_line_is() {
        let home = Home::new("codex-meta-late");
        let rollout = dated_rollout(&home, COMPLETED_AT, "/p/api-gateway");
        let meta = first_line(&rollout);
        let sessions = home.codex.join("sessions");
        let mut tracker = CodexTracker::default();
        fs::write(&rollout, "").unwrap();
        assert!(tracker.rollout_metas(&sessions, COMPLETED_AT).is_empty());
        fs::write(&rollout, &meta[..meta.len() / 2]).unwrap();
        assert!(tracker.rollout_metas(&sessions, COMPLETED_AT).is_empty());
        fs::write(&rollout, format!("{meta}\n")).unwrap();
        assert_eq!(tracker.rollout_metas(&sessions, COMPLETED_AT).len(), 1);
    }

    #[test]
    fn a_jsonl_that_is_no_rollout_is_read_once_while_its_length_holds() {
        let home = Home::new("codex-meta-cache");
        let rollout = dated_rollout(&home, COMPLETED_AT, "/p/api-gateway");
        let meta = first_line(&rollout);
        let notes = rollout.with_file_name("notes.jsonl");
        fs::write(&notes, format!("{}\n", "x".repeat(meta.len()))).unwrap();
        let sessions = home.codex.join("sessions");
        let mut tracker = CodexTracker::default();
        assert_eq!(tracker.rollout_metas(&sessions, COMPLETED_AT).len(), 1);
        fs::write(&notes, format!("{meta}\n")).unwrap();
        assert_eq!(tracker.rollout_metas(&sessions, COMPLETED_AT).len(), 1);
        fs::write(&notes, format!("{meta}\n\n")).unwrap();
        assert_eq!(tracker.rollout_metas(&sessions, COMPLETED_AT).len(), 2);
        fs::remove_file(&notes).unwrap();
        tracker.rollout_metas(&sessions, COMPLETED_AT);
        assert!(!tracker.metas.contains_key(&notes));
    }
}
