use super::classify::{Pending, Signals, classify};
use super::common::{Calls, Lenient, add, done, fresh_child_since, project_name};
use super::model::{
    APPROVAL_GRACE_MS, AgentSession, IN_PROCESS_APPROVAL_GRACE_MS, Outcome, ToolCall,
};
use super::tail::LogTail;
use crate::core::json::total_tokens;
use crate::core::paths::Env;
use crate::core::procinfo::{ProcInfo, ProcessTable};
use crate::core::time::{MONTHS, WEEKDAYS, days_from_civil, filetime_ms, js_date_parse};
use crate::core::types::{TokenCounts, ToolId};
use crate::prices::price_for;
use crate::providers::claude::{claude_dir, usage_counts};
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const TRANSCRIPT_RECHECK_MS: f64 = 30_000.0;
/// `procStart` has whole seconds; the process table has milliseconds.
const PROC_START_TOLERANCE_MS: f64 = 1_000.0;
/// What a session file without a usable `procStart` may run as on Windows: the native binary,
/// or node running the npm package.
const WINDOWS_SESSION_NAMES: [&str; 2] = ["claude", "node"];
const WINDOW: f64 = 200_000.0;
const LARGE_WINDOW: f64 = 1_000_000.0;
const PARSED_TYPES: [&str; 5] = ["assistant", "user", "system", "ai-title", "permission-mode"];
const EDIT_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

/// Follows the Claude sessions that are running, reading each transcript only where it grew.
#[derive(Default)]
pub struct ClaudeTracker {
    tracked: HashMap<String, Tracked>,
}

impl ClaudeTracker {
    pub fn sessions(
        &mut self,
        env: &Env,
        _procs: &dyn ProcessTable,
        list: &[ProcInfo],
        now: f64,
    ) -> Vec<AgentSession> {
        let dir = claude_dir(env);
        let projects = dir.join("projects");
        let mut sessions = Vec::new();
        let mut seen = HashSet::new();
        for path in list_session_files(&dir.join("sessions")) {
            let Some(file) = read_session_file(&path) else {
                continue;
            };
            let Some(proc) = running_proc(&file, list) else {
                continue;
            };
            if !seen.insert(file.session_id.clone()) {
                continue;
            }
            let tracked = self.tracked.entry(file.session_id.clone()).or_default();
            tracked.refresh(&projects, &file, now);
            sessions.push(tracked.session(&file, proc, list, now));
        }
        self.tracked.retain(|id, _| seen.contains(id));
        sessions
    }
}

/// The session files in `dir`, named `<pid>.json`. Nothing else in the directory is opened or
/// stat'ed: it also holds `<pid>.<hash>.key` secrets.
pub fn list_session_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_session_file_name))
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

fn is_session_file_name(name: &str) -> bool {
    name.strip_suffix(".json")
        .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A session file's `procStart` as epoch ms: on Unix a `ctime`-style time in UTC such as
/// `"Fri Dec 11 12:39:15 2026"`, on Windows the process's creation FILETIME in decimal.
pub fn parse_proc_start(text: &str) -> Option<f64> {
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.parse().ok().map(filetime_ms).filter(|&ms| ms > 0.0);
    }
    let [weekday, month, day, time, year] = text.split_whitespace().collect::<Vec<_>>()[..] else {
        return None;
    };
    if !WEEKDAYS.contains(&weekday) {
        return None;
    }
    let month = MONTHS.iter().position(|name| *name == month)? as u32 + 1;
    let day: u32 = day.parse().ok().filter(|day| (1..=31).contains(day))?;
    let year: i64 = year.parse().ok()?;
    let [hours, minutes, seconds] = time.split(':').collect::<Vec<_>>()[..] else {
        return None;
    };
    let hours: i64 = hours.parse().ok().filter(|hours| *hours < 24)?;
    let minutes: i64 = minutes.parse().ok().filter(|minutes| *minutes < 60)?;
    let seconds: i64 = seconds.parse().ok().filter(|seconds| *seconds < 61)?;
    let day_seconds = days_from_civil(year, month, day) * 86_400;
    Some(((day_seconds + hours * 3_600 + minutes * 60 + seconds) * 1_000) as f64)
}

pub fn can_prompt(tool: &str) -> bool {
    runs_in_process(tool) || tool == "Bash" || EDIT_TOOLS.contains(&tool)
}

fn runs_in_process(tool: &str) -> bool {
    tool == "WebFetch" || tool.starts_with("mcp__")
}

fn approval_grace(tool: &str) -> f64 {
    if runs_in_process(tool) {
        IN_PROCESS_APPROVAL_GRACE_MS
    } else {
        APPROVAL_GRACE_MS
    }
}

fn auto_allowed(permission_mode: Option<&str>, tool: &str) -> bool {
    match permission_mode {
        Some("bypassPermissions") => true,
        Some("acceptEdits") => EDIT_TOOLS.contains(&tool),
        _ => false,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionFile {
    pid: u32,
    session_id: String,
    #[serde(default)]
    proc_start: Option<String>,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    started_at: f64,
    #[serde(default)]
    status: String,
    status_updated_at: Option<f64>,
    /// Releases that write `waitingFor`, even as null, keep `status` at `waiting` while a prompt
    /// is open, so their status settles approval.
    #[serde(rename = "waitingFor", default, deserialize_with = "is_present")]
    reports_waits: bool,
    name: Option<String>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    entrypoint: String,
}

impl SessionFile {
    fn interactive(&self) -> bool {
        self.kind == "interactive" && self.entrypoint != "sdk-cli"
    }

    fn status_since(&self) -> f64 {
        self.status_updated_at.unwrap_or(self.started_at)
    }

    fn says_waiting(&self) -> Option<bool> {
        self.reports_waits.then(|| self.status == "waiting")
    }
}

fn is_present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(deserializer).map(|_| true)
}

fn read_session_file(path: &Path) -> Option<SessionFile> {
    let file: SessionFile = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    is_safe_id(&file.session_id).then_some(file)
}

/// Ids become file names, so they may not climb out of their directory.
fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The live process behind the file: its pid still has the start time the file recorded, so it is not a later process given the same number.
fn running_proc<'a>(file: &SessionFile, list: &'a [ProcInfo]) -> Option<&'a ProcInfo> {
    running_proc_on(cfg!(windows), file, list)
}

/// Without a `procStart` it can read, Windows settles for a Claude process with the file's pid
/// that started before the session did.
fn running_proc_on<'a>(
    windows: bool,
    file: &SessionFile,
    list: &'a [ProcInfo],
) -> Option<&'a ProcInfo> {
    let with_pid = || list.iter().filter(|proc| proc.pid == file.pid);
    match file.proc_start.as_deref().and_then(parse_proc_start) {
        Some(started) => {
            with_pid().find(|proc| (proc.start_ms - started).abs() <= PROC_START_TOLERANCE_MS)
        }
        None if windows => with_pid().find(|proc| {
            WINDOWS_SESSION_NAMES.contains(&proc.name.as_str()) && proc.start_ms <= file.started_at
        }),
        None => None,
    }
}

enum Lookup {
    Found { tail: LogTail, subagents: PathBuf },
    Missing { checked_at: f64 },
}

struct Tracked {
    lookup: Lookup,
    transcript: Transcript,
}

impl Default for Tracked {
    fn default() -> Tracked {
        Tracked {
            lookup: Lookup::Missing {
                checked_at: f64::NEG_INFINITY,
            },
            transcript: Transcript::default(),
        }
    }
}

impl Tracked {
    fn refresh(&mut self, projects: &Path, file: &SessionFile, now: f64) {
        if let Lookup::Missing { checked_at } = self.lookup {
            if now - checked_at < TRANSCRIPT_RECHECK_MS {
                return;
            }
            let Some(path) = find_transcript(projects, &file.session_id) else {
                self.lookup = Lookup::Missing { checked_at: now };
                return;
            };
            self.lookup = Lookup::Found {
                subagents: path.with_extension("").join("subagents"),
                tail: LogTail::new(path),
            };
        }
        let Lookup::Found { tail, subagents } = &mut self.lookup else {
            return;
        };
        let Ok(lines) = tail.read_lines() else {
            return;
        };
        if lines.restarted() {
            self.transcript = Transcript::default();
        }
        let cwd = Path::new(&file.cwd);
        for line in lines {
            self.transcript.apply(&line, cwd, subagents);
        }
    }

    fn grew_at(&self) -> Option<f64> {
        match &self.lookup {
            Lookup::Found { tail, .. } => tail.grew_at(),
            Lookup::Missing { .. } => None,
        }
    }

    fn session(
        &self,
        file: &SessionFile,
        proc: &ProcInfo,
        list: &[ProcInfo],
        now: f64,
    ) -> AgentSession {
        let transcript = &self.transcript;
        let pending = transcript.calls.pending();
        let signals = Signals {
            turn_done: file.status == "idle",
            since: file.status_since(),
            pending: pending.map(|call| Pending {
                at: call.at,
                grace: approval_grace(&call.name),
                can_prompt: can_prompt(&call.name),
                auto_allowed: auto_allowed(transcript.permission_mode.as_deref(), &call.name),
            }),
            fresh_child_since: pending.and_then(|call| fresh_child_since(list, file.pid, call.at)),
            last_growth: self
                .grew_at()
                .map_or(file.status_since(), |grew| grew.max(file.status_since())),
            interactive: file.interactive(),
            says_waiting: file.says_waiting(),
        };
        let (state, state_since) = classify(&signals, now);
        AgentSession {
            id: format!("claude:{}", file.session_id),
            tool: ToolId::Claude,
            project: project_name(&file.cwd),
            cwd: file.cwd.clone(),
            branch: transcript.branch.clone(),
            title: file
                .name
                .clone()
                .filter(|name| !name.is_empty())
                .or_else(|| transcript.title.clone()),
            model: transcript.model.clone(),
            state,
            state_since,
            doing: pending.filter(|_| !signals.turn_done).cloned(),
            context: transcript.context,
            tokens: transcript.tokens,
            cost: transcript.cost,
            started_at: file.started_at,
            timeline: transcript.calls.timeline(),
            timeline_hidden: false,
            pid: proc.pid,
            start_ms: proc.start_ms,
        }
    }
}

/// `projects/<slug>/<sessionId>.jsonl`; the slug rule isn't documented, so every project is tried.
fn find_transcript(projects: &Path, session_id: &str) -> Option<PathBuf> {
    let name = format!("{session_id}.jsonl");
    fs::read_dir(projects)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(&name))
        .find(|path| path.is_file())
}

/// Content blocks and the message envelope nest their own `type` inside a line.
const BLOCK_TYPES: [&str; 11] = [
    "message",
    "text",
    "thinking",
    "redacted_thinking",
    "tool_use",
    "tool_result",
    "server_tool_use",
    "web_search_tool_result",
    "image",
    "document",
    "base64",
];

/// The `type` of a transcript line worth parsing, read without parsing it: the first
/// `"type":"…"` that isn't a content block. A nested record type can still come first, so
/// parsing confirms the top-level one.
fn parsed_type(line: &str) -> Option<&str> {
    const KEY: &str = r#""type":""#;
    let kind = line
        .match_indices(KEY)
        .filter_map(|(at, _)| {
            let rest = &line[at + KEY.len()..];
            Some(&rest[..rest.find('"')?])
        })
        .find(|kind| !BLOCK_TYPES.contains(kind))?;
    PARSED_TYPES.contains(&kind).then_some(kind)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    git_branch: Option<String>,
    message: Option<Message>,
    subtype: Option<String>,
    ai_title: Option<String>,
    permission_mode: Option<String>,
    tool_use_result: Option<Lenient<ToolUseResult>>,
}

impl Entry {
    fn at(&self) -> f64 {
        self.timestamp.as_deref().map_or(f64::NAN, js_date_parse)
    }

    fn items(&mut self) -> Vec<Item> {
        self.message
            .as_mut()
            .and_then(|message| message.content.take())
            .and_then(Lenient::value)
            .unwrap_or_default()
            .into_iter()
            .filter_map(Lenient::value)
            .collect()
    }
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Map<String, Value>>,
    content: Option<Lenient<Vec<Lenient<Item>>>>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    name: Option<String>,
    input: Option<Lenient<Input>>,
    tool_use_id: Option<String>,
    is_error: Option<bool>,
}

/// The tool arguments shown as a call's main argument; the rest of `input` is skipped.
#[derive(Deserialize)]
struct Input {
    command: Option<String>,
    file_path: Option<String>,
    url: Option<String>,
    pattern: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolUseResult {
    agent_id: Option<String>,
}

#[derive(Default)]
struct Transcript {
    seen_messages: HashSet<String>,
    tokens: TokenCounts,
    cost: Option<f64>,
    model: Option<String>,
    context: Option<(f64, f64)>,
    title: Option<String>,
    branch: Option<String>,
    permission_mode: Option<String>,
    calls: Calls,
}

impl Transcript {
    fn apply(&mut self, line: &str, cwd: &Path, subagents: &Path) {
        if parsed_type(line).is_none() {
            return;
        }
        let Ok(mut entry) = serde_json::from_str::<Entry>(line) else {
            return;
        };
        match entry.kind.as_str() {
            "assistant" => self.on_assistant(&mut entry, cwd),
            "user" => self.on_user(&mut entry, subagents),
            "system" if entry.subtype.as_deref() == Some("compact_boundary") => {
                self.context = None;
            }
            "ai-title" => self.title = entry.ai_title.filter(|title| !title.is_empty()),
            "permission-mode" => self.permission_mode = entry.permission_mode,
            _ => {}
        }
    }

    fn on_assistant(&mut self, entry: &mut Entry, cwd: &Path) {
        if let Some(branch) = entry.git_branch.take() {
            self.branch = Some(branch);
        }
        let at = entry.at();
        for item in entry.items() {
            let (Some(id), Some(name)) = (item.id, item.name) else {
                continue;
            };
            if item.kind != "tool_use" {
                continue;
            }
            let arg = item
                .input
                .and_then(Lenient::value)
                .and_then(|input| main_arg(&name, input, cwd));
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
        if let Some(message) = entry.message.take() {
            self.count(message);
        }
    }

    fn count(&mut self, message: Message) {
        let Some(usage) = message.usage else {
            return;
        };
        let counts = usage_counts(&usage);
        if total_tokens(&counts) == 0.0 {
            return;
        }
        let used = counts.input + counts.cache_read + counts.cache_write;
        let large = message
            .model
            .as_deref()
            .is_some_and(|model| model.ends_with("[1m]"))
            || used > WINDOW;
        self.context = Some((used, if large { LARGE_WINDOW } else { WINDOW }));
        let first_time = message.id.is_none_or(|id| self.seen_messages.insert(id));
        if first_time {
            add(&mut self.tokens, &counts);
            if let Some(price) = message.model.as_deref().and_then(price_for) {
                self.cost = Some(self.cost.unwrap_or(0.0) + price.cost(&counts));
            }
        }
        if message.model.is_some() {
            self.model = message.model;
        }
    }

    fn on_user(&mut self, entry: &mut Entry, subagents: &Path) {
        if let Some(branch) = entry.git_branch.take() {
            self.branch = Some(branch);
        }
        let at = entry.at();
        let agent_id = entry
            .tool_use_result
            .take()
            .and_then(Lenient::value)
            .and_then(|result| result.agent_id)
            .filter(|id| is_safe_id(id));
        for item in entry.items() {
            if item.kind != "tool_result" {
                continue;
            }
            let Some(call) = item
                .tool_use_id
                .as_deref()
                .and_then(|id| self.calls.get_mut(id))
            else {
                continue;
            };
            call.outcome = if item.is_error == Some(true) {
                Outcome::Failed
            } else if matches!(call.name.as_str(), "Task" | "Agent") {
                Outcome::Subagent {
                    calls: agent_id.as_ref().and_then(|id| {
                        subagent_calls(&subagents.join(format!("agent-{id}.jsonl")))
                    }),
                }
            } else {
                done(call.at, at)
            };
        }
    }
}

fn main_arg(tool: &str, input: Input, cwd: &Path) -> Option<String> {
    match tool {
        "Bash" => input
            .command
            .and_then(|command| command.lines().next().map(str::to_string)),
        "Edit" | "Write" | "Read" => input
            .file_path
            .map(|path| relative_or_file_name(&path, cwd)),
        "WebFetch" => input.url,
        "Grep" | "Glob" => input.pattern,
        "Task" | "Agent" => input.description,
        _ => None,
    }
}

fn relative_or_file_name(path: &str, cwd: &Path) -> String {
    let path = Path::new(path);
    match path.strip_prefix(cwd) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.display().to_string(),
        _ => path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
    }
}

fn subagent_calls(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    let calls = text
        .lines()
        .filter(|line| parsed_type(line) == Some("assistant"))
        .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
        .filter(|entry| entry.kind == "assistant")
        .flat_map(|mut entry| entry.items())
        .filter(|item| item.kind == "tool_use")
        .count();
    u32::try_from(calls).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::{AgentState, Outcome, ToolCall};
    use crate::core::procinfo::FakeProcesses;
    use crate::core::test_dir;
    use crate::core::types::TokenCounts;
    use crate::prices::price_for;
    use crate::providers::claude::claude_dir;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::fs;

    /// `"Fri Dec 11 12:39:15 2026"`, every fixture session's `procStart`.
    const PROC_START: f64 = 1_796_992_755_000.0;
    /// `2026-12-11T12:41:10Z`, when the pending fixtures call their tool.
    const PENDING_AT: f64 = 1_796_992_870_000.0;
    /// The idle fixture's `statusUpdatedAt`.
    const IDLE_SINCE: f64 = 1_796_992_806_000.0;

    fn fixture(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/claude")
            .join(rel)
    }

    struct Home {
        env: Env,
        claude: PathBuf,
    }

    impl Home {
        fn new(tag: &str) -> Home {
            Home::with_vars(tag, |_| HashMap::new(), ".claude")
        }

        fn with_vars(
            tag: &str,
            vars: impl FnOnce(&Path) -> HashMap<String, String>,
            claude: &str,
        ) -> Home {
            let dir = test_dir(tag);
            let env = Env {
                home: dir.clone(),
                path: String::new(),
                cache_home: dir.join(".cache"),
                data_home: dir.join(".local/share"),
                vars: vars(&dir),
            };
            let claude = dir.join(claude);
            fs::create_dir_all(claude.join("sessions")).unwrap();
            fs::create_dir_all(claude.join("projects/-p-hometop")).unwrap();
            Home { env, claude }
        }

        fn session(&self, pid: u32, overrides: Value) {
            let text = fs::read_to_string(fixture(&format!("sessions/{pid}.json"))).unwrap();
            let mut session: Value = serde_json::from_str(&text).unwrap();
            for (key, value) in overrides.as_object().unwrap() {
                session[key] = value.clone();
            }
            fs::write(
                self.claude.join(format!("sessions/{pid}.json")),
                session.to_string(),
            )
            .unwrap();
        }

        fn transcript_path(&self, name: &str) -> PathBuf {
            self.claude
                .join(format!("projects/-p-hometop/{name}.jsonl"))
        }

        fn transcript(&self, name: &str) -> PathBuf {
            let target = self.transcript_path(name);
            fs::copy(
                fixture(&format!("projects/-p-hometop/{name}.jsonl")),
                &target,
            )
            .unwrap();
            let subagents = fixture(&format!("projects/-p-hometop/{name}/subagents"));
            if subagents.is_dir() {
                let into = self
                    .claude
                    .join(format!("projects/-p-hometop/{name}/subagents"));
                fs::create_dir_all(&into).unwrap();
                for entry in fs::read_dir(subagents).unwrap() {
                    let entry = entry.unwrap();
                    fs::copy(entry.path(), into.join(entry.file_name())).unwrap();
                }
            }
            target
        }

        fn write_transcript(&self, name: &str, lines: &[String]) {
            fs::write(self.transcript_path(name), lines.join("\n") + "\n").unwrap();
        }

        fn append(&self, name: &str, line: &str) {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .append(true)
                .open(self.transcript_path(name))
                .unwrap();
            writeln!(file, "{line}").unwrap();
        }
    }

    fn claude_proc(pid: u32) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            name: "claude".to_string(),
            start_ms: PROC_START + 400.0,
            ..ProcInfo::default()
        }
    }

    fn child(pid: u32, ppid: u32, start_ms: f64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            name: "child".to_string(),
            start_ms,
            ..ProcInfo::default()
        }
    }

    fn poll(
        tracker: &mut ClaudeTracker,
        home: &Home,
        list: &[ProcInfo],
        now: f64,
    ) -> Vec<AgentSession> {
        let procs = FakeProcesses {
            procs: list.to_vec(),
            ..FakeProcesses::default()
        };
        tracker.sessions(&home.env, &procs, list, now)
    }

    fn read(home: &Home, list: &[ProcInfo], now: f64) -> Vec<AgentSession> {
        poll(&mut ClaudeTracker::default(), home, list, now)
    }

    fn only(sessions: Vec<AgentSession>) -> AgentSession {
        assert_eq!(sessions.len(), 1, "{sessions:#?}");
        sessions.into_iter().next().unwrap()
    }

    fn assistant(id: &str, model: &str, usage: Value) -> String {
        json!({
            "parentUuid": null, "type": "assistant",
            "message": { "id": id, "type": "message", "role": "assistant", "model": model,
                         "content": [{ "type": "text", "text": "synthetic" }], "usage": usage },
            "timestamp": "2026-12-11T12:42:00.000Z", "sessionId": "idle"
        })
        .to_string()
    }

    fn call(at: &str, name: &str, arg: Option<&str>, outcome: Outcome) -> ToolCall {
        ToolCall {
            at: crate::core::time::js_date_parse(at),
            name: name.to_string(),
            arg: arg.map(str::to_string),
            outcome,
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_lister_never_opens_a_key_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir("claude-key");
        fs::write(dir.join("101.json"), "{}").unwrap();
        let key = dir.join("101.abcdef.key");
        fs::write(&key, "secret").unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o000)).unwrap();
        fs::write(dir.join("notes.txt"), "").unwrap();
        fs::write(dir.join("x101.json"), "{}").unwrap();
        fs::write(dir.join(".json"), "{}").unwrap();
        assert_eq!(list_session_files(&dir), [dir.join("101.json")]);
    }

    #[test]
    fn proc_start_is_read_as_utc() {
        assert_eq!(
            parse_proc_start("Fri Dec 11 12:39:15 2026"),
            Some(1_796_992_755_000.0)
        );
        assert_eq!(
            parse_proc_start("Fri Dec  4 02:03:04 2026"),
            Some(1_796_349_784_000.0)
        );
        assert_eq!(parse_proc_start("nope"), None);
        assert_eq!(parse_proc_start("Fri Dex 11 12:39:15 2026"), None);
        assert_eq!(parse_proc_start("Fri Dec 11 24:39:15 2026"), None);
    }

    #[test]
    fn a_windows_proc_start_is_a_filetime() {
        let at = parse_proc_start("134423040175942929").unwrap();
        let expected = crate::core::time::js_date_parse("2026-12-21T05:20:17.594Z");
        assert!((at - expected).abs() < 1.0, "{at} vs {expected}");
        assert_eq!(parse_proc_start("0"), None);
        assert_eq!(parse_proc_start("-134423040175942929"), None);
        assert_eq!(parse_proc_start("99999999999999999999999"), None);
    }

    fn session_file(pid: u32, proc_start: Option<&str>, started_at: f64) -> SessionFile {
        let mut file = json!({ "pid": pid, "sessionId": "s", "startedAt": started_at });
        if let Some(proc_start) = proc_start {
            file["procStart"] = json!(proc_start);
        }
        serde_json::from_value(file).unwrap()
    }

    #[test]
    fn a_file_without_proc_start_matches_only_under_the_windows_rule() {
        let started_at = PROC_START + 3_000.0;
        let list = [
            claude_proc(101),
            ProcInfo {
                name: "node".into(),
                ..claude_proc(102)
            },
            ProcInfo {
                name: "bash".into(),
                ..claude_proc(103)
            },
            ProcInfo {
                start_ms: started_at + 1.0,
                ..claude_proc(104)
            },
        ];
        let found = |pid: u32, proc_start: Option<&str>, windows: bool| {
            running_proc_on(windows, &session_file(pid, proc_start, started_at), &list)
                .map(|proc| proc.pid)
        };
        assert_eq!(found(101, None, true), Some(101));
        assert_eq!(found(102, None, true), Some(102));
        assert_eq!(found(101, Some("not a time"), true), Some(101));
        assert_eq!(found(103, None, true), None);
        assert_eq!(found(104, None, true), None);
        assert_eq!(found(999, None, true), None);
        assert_eq!(found(101, None, false), None);
        assert_eq!(found(101, Some("not a time"), false), None);
        let reused = Some("Fri Dec 11 12:39:25 2026");
        assert_eq!(found(101, reused, true), None);
        assert_eq!(
            found(101, Some("Fri Dec 11 12:39:15 2026"), false),
            Some(101)
        );
    }

    /// The two sessions on a Windows PC, from `samples-sanitised.txt`: native `claude.exe` under
    /// `rex.exe`, and under `powershell.exe` in `rex.exe`, each with a `claude.exe rg
    /// --ant-search-server` child that has no session file of its own.
    #[test]
    fn windows_sessions_are_found_under_rex_and_powershell() {
        let home = Home::new("claude-windows");
        let at = crate::core::time::js_date_parse;
        let proc = |pid: u32, ppid: u32, name: &str, start: &str| ProcInfo {
            pid,
            ppid,
            name: name.to_string(),
            start_ms: at(start),
            ..ProcInfo::default()
        };
        let list = [
            proc(31352, 1, "rex", "2026-12-21T05:19:37.694Z"),
            proc(22676, 31352, "claude", "2026-12-21T05:20:17.594Z"),
            proc(13636, 22676, "claude", "2026-12-21T05:20:22.139Z"),
            proc(47952, 31352, "powershell", "2026-12-21T05:26:08.125Z"),
            proc(29024, 47952, "claude", "2026-12-21T05:27:54.571Z"),
            proc(23884, 29024, "claude", "2026-12-21T05:27:56.616Z"),
        ];
        for (pid, proc_start, started_at, cwd) in [
            (
                22676,
                "134423040175942929",
                1_797_830_421_253.0,
                r"C:\Users\me\AppData\Roaming\rex",
            ),
            (
                29024,
                "134423044745719452",
                1_797_830_876_348.0,
                r"C:\Users\me\Documents\projects\personal",
            ),
        ] {
            let file = json!({
                "pid": pid, "sessionId": format!("s{pid}"), "procStart": proc_start,
                "startedAt": started_at, "cwd": cwd, "kind": "interactive", "status": "idle",
            });
            fs::write(
                home.claude.join(format!("sessions/{pid}.json")),
                file.to_string(),
            )
            .unwrap();
        }
        let sessions = read(&home, &list, at("2026-12-21T05:30:00Z"));
        let found: Vec<(&str, u32, &str)> = sessions
            .iter()
            .map(|session| (session.id.as_str(), session.pid, session.cwd.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("claude:s22676", 22676, r"C:\Users\me\AppData\Roaming\rex"),
                (
                    "claude:s29024",
                    29024,
                    r"C:\Users\me\Documents\projects\personal"
                ),
            ]
        );
    }

    #[test]
    fn a_reused_pid_is_not_a_session() {
        let home = Home::new("claude-reused");
        home.session(101, json!({}));
        home.transcript("idle");
        let reused = ProcInfo {
            start_ms: PROC_START + 5_000.0,
            ..claude_proc(101)
        };
        assert_eq!(read(&home, &[reused], IDLE_SINCE), []);
        assert_eq!(read(&home, &[claude_proc(999)], IDLE_SINCE), []);
        let a_second_late = ProcInfo {
            start_ms: PROC_START + 1_000.0,
            ..claude_proc(101)
        };
        assert_eq!(read(&home, &[a_second_late], IDLE_SINCE).len(), 1);
    }

    #[test]
    fn an_idle_session_is_your_turn() {
        let home = Home::new("claude-idle");
        home.session(101, json!({}));
        home.transcript("idle");
        let session = only(read(&home, &[claude_proc(101)], IDLE_SINCE + 60_000.0));
        assert_eq!(session.id, "claude:idle");
        assert_eq!(session.tool, ToolId::Claude);
        assert_eq!(session.pid, 101);
        assert_eq!(session.start_ms, PROC_START + 400.0);
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::YourTurn, IDLE_SINCE)
        );
        assert_eq!(session.project, "hometop");
        assert_eq!(session.cwd, "/p/hometop");
        assert_eq!(session.branch.as_deref(), Some("feat/fixtures"));
        assert_eq!(session.title.as_deref(), Some("Tidy the fixtures"));
        assert_eq!(session.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(session.started_at, 1_796_992_755_600.0);
        assert_eq!(session.doing, None);
        assert_eq!(session.context, Some((21_302.0, 200_000.0)));
        assert_eq!(
            session.timeline,
            [
                call(
                    "2026-12-11T12:40:02Z",
                    "Read",
                    Some("src/main.rs"),
                    Outcome::Done {
                        took_ms: Some(1_500.0)
                    }
                ),
                call(
                    "2026-12-11T12:40:04Z",
                    "Grep",
                    Some("fn main"),
                    Outcome::Failed
                ),
                call(
                    "2026-12-11T12:40:04Z",
                    "Read",
                    Some("notes.md"),
                    Outcome::Done {
                        took_ms: Some(300.0)
                    }
                ),
            ]
        );
    }

    #[test]
    fn a_named_session_keeps_its_name_as_the_title() {
        let home = Home::new("claude-named");
        home.session(101, json!({ "name": "fix the fixtures" }));
        home.transcript("idle");
        let session = only(read(&home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!(session.title.as_deref(), Some("fix the fixtures"));
    }

    #[test]
    fn a_pending_bash_without_a_fresh_child_waits_for_approval() {
        let home = Home::new("claude-approve");
        home.session(102, json!({}));
        home.transcript("pending-bash");
        let list = [
            claude_proc(102),
            child(900, 102, PROC_START + 1_000.0),
            child(901, 102, PENDING_AT - 600.0),
            child(902, 1, PENDING_AT + 100.0),
        ];
        let session = only(read(&home, &list, PENDING_AT + 3_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Approve, PENDING_AT)
        );
        assert_eq!(
            session.doing,
            Some(call(
                "2026-12-11T12:41:10Z",
                "Bash",
                Some("cargo test --quiet"),
                Outcome::Pending
            ))
        );
        let in_grace = only(read(&home, &list, PENDING_AT + 2_999.0));
        assert_eq!(in_grace.state, AgentState::Working);
    }

    #[test]
    fn a_pending_bash_with_a_fresh_child_is_working() {
        let home = Home::new("claude-running");
        home.session(102, json!({}));
        home.transcript("pending-bash");
        let list = [claude_proc(102), child(901, 102, PENDING_AT - 400.0)];
        let session = only(read(&home, &list, PENDING_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, PENDING_AT - 400.0)
        );
        assert_eq!(
            session.doing.map(|doing| doing.name).as_deref(),
            Some("Bash")
        );
    }

    #[test]
    fn a_pending_read_never_waits_for_approval() {
        let home = Home::new("claude-read");
        home.session(102, json!({ "sessionId": "pending-read" }));
        home.transcript("pending-read");
        let session = only(read(&home, &[claude_proc(102)], PENDING_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, PENDING_AT)
        );
        assert_eq!(
            session.doing.and_then(|doing| doing.arg).as_deref(),
            Some("Cargo.toml")
        );
    }

    #[test]
    fn permission_modes_decide_whether_a_pending_tool_waits_for_approval() {
        let mode = |mode: &str| {
            let home = Home::new("claude-mode");
            home.session(102, json!({}));
            home.transcript("pending-bash");
            home.append(
                "pending-bash",
                &json!({ "type": "permission-mode", "permissionMode": mode, "sessionId": "pending-bash" })
                    .to_string(),
            );
            only(read(&home, &[claude_proc(102)], PENDING_AT + 60_000.0)).state
        };
        assert_eq!(mode("bypassPermissions"), AgentState::Working);
        assert_eq!(mode("acceptEdits"), AgentState::Approve);
        assert_eq!(mode("default"), AgentState::Approve);

        let home = Home::new("claude-accept-edits");
        home.session(101, json!({ "status": "busy" }));
        home.write_transcript(
            "idle",
            &[
                json!({ "type": "permission-mode", "permissionMode": "acceptEdits" }).to_string(),
                json!({ "type": "assistant", "timestamp": "2026-12-11T12:41:10Z",
                        "message": { "id": "m", "content": [{ "type": "tool_use", "id": "t", "name": "Write",
                                     "input": { "file_path": "/p/hometop/a.rs", "content": "synthetic" } }] } })
                .to_string(),
            ],
        );
        let session = only(read(&home, &[claude_proc(101)], PENDING_AT + 60_000.0));
        assert_eq!(session.state, AgentState::Working);
        assert_eq!(
            session.doing.and_then(|doing| doing.arg).as_deref(),
            Some("a.rs")
        );
    }

    #[test]
    fn compaction_resets_the_context() {
        let home = Home::new("claude-compact");
        home.session(104, json!({}));
        home.transcript("compacted");
        let mut tracker = ClaudeTracker::default();
        let now = PENDING_AT + 60_000.0;
        let before = only(poll(&mut tracker, &home, &[claude_proc(104)], now));
        assert_eq!(before.context, None);
        assert_eq!(before.model.as_deref(), Some("claude-opus-5-5"));
        home.append(
            "compacted",
            &assistant(
                "msg_c2",
                "claude-opus-5-5",
                json!({ "input_tokens": 5, "cache_creation_input_tokens": 2000, "cache_read_input_tokens": 3000, "output_tokens": 10 }),
            ),
        );
        let after = only(poll(&mut tracker, &home, &[claude_proc(104)], now));
        assert_eq!(after.context, Some((5_005.0, 200_000.0)));
    }

    #[test]
    fn tokens_count_each_message_once() {
        let home = Home::new("claude-tokens");
        home.session(101, json!({}));
        home.transcript("idle");
        let expected = TokenCounts {
            input: 15.0,
            output: 120.0,
            cache_write: 1_300.0,
            cache_read: 62_200.0,
            reasoning: 5.0,
        };
        let mut tracker = ClaudeTracker::default();
        let first = only(poll(&mut tracker, &home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!(first.tokens, expected);
        let price = price_for("claude-opus-5-5").unwrap();
        assert_eq!(first.cost, Some(price.cost(&expected)));

        let again = only(poll(&mut tracker, &home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!(again.tokens, expected);
        let text = fs::read_to_string(home.transcript_path("idle")).unwrap();
        let repeated = text.lines().find(|line| line.contains("msg_i3")).unwrap();
        home.append("idle", repeated);
        let repeated = only(poll(&mut tracker, &home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!(repeated.tokens, expected);
    }

    #[test]
    fn a_one_million_model_gets_the_large_window() {
        let window = |model: &str, cache_read: u64| {
            let home = Home::new("claude-window");
            home.session(101, json!({}));
            home.write_transcript(
                "idle",
                &[assistant(
                    "m",
                    model,
                    json!({ "input_tokens": 10, "cache_read_input_tokens": cache_read, "output_tokens": 1 }),
                )],
            );
            only(read(&home, &[claude_proc(101)], IDLE_SINCE)).context
        };
        assert_eq!(
            window("claude-opus-5-5[1m]", 1_000),
            Some((1_010.0, 1_000_000.0))
        );
        assert_eq!(
            window("claude-opus-5-5", 200_000),
            Some((200_010.0, 1_000_000.0))
        );
        assert_eq!(
            window("claude-opus-5-5", 199_990),
            Some((200_000.0, 200_000.0))
        );
    }

    #[test]
    fn a_session_without_a_transcript_is_still_listed() {
        let home = Home::new("claude-no-transcript");
        home.session(101, json!({}));
        let mut tracker = ClaudeTracker::default();
        let session = only(poll(&mut tracker, &home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!(session.state, AgentState::YourTurn);
        assert_eq!(session.context, None);
        assert_eq!(session.tokens, TokenCounts::default());
        assert_eq!(session.timeline, []);
        assert_eq!(session.title, None);

        home.transcript("idle");
        let soon = only(poll(
            &mut tracker,
            &home,
            &[claude_proc(101)],
            IDLE_SINCE + 29_999.0,
        ));
        assert_eq!(soon.title, None);
        let rechecked = only(poll(
            &mut tracker,
            &home,
            &[claude_proc(101)],
            IDLE_SINCE + 30_000.0,
        ));
        assert_eq!(rechecked.title.as_deref(), Some("Tidy the fixtures"));
    }

    #[test]
    fn large_non_message_lines_are_not_deserialised() {
        let home = Home::new("claude-large");
        home.session(101, json!({}));
        let usage = json!({ "input_tokens": 1, "output_tokens": 2 });
        let big = format!(
            r#"{{"type":"api-request","params":{{"messages":[{{"type":"assistant","message":{{"id":"fake","usage":{{"input_tokens":1000}}}}}}]}},"tail":"{}"}}"#,
            "x".repeat(5 * 1024 * 1024)
        );
        assert_eq!(parsed_type(&big), None);
        home.write_transcript(
            "idle",
            &[
                assistant("m1", "claude-opus-5-5", usage.clone()),
                big,
                assistant("m2", "claude-opus-5-5", usage),
            ],
        );
        let session = only(read(&home, &[claude_proc(101)], IDLE_SINCE));
        assert_eq!((session.tokens.input, session.tokens.output), (2.0, 4.0));
    }

    #[test]
    fn a_message_line_is_parsed_wherever_its_type_key_sits() {
        assert_eq!(
            parsed_type(r#"{"parentUuid":null,"type":"assistant","message":{"type":"message"}}"#),
            Some("assistant")
        );
        assert_eq!(
            parsed_type(r#"{"message":{"type":"message"},"type":"assistant"}"#),
            Some("assistant")
        );
        assert_eq!(
            parsed_type(r#"{"type":"permission-mode","permissionMode":"default"}"#),
            Some("permission-mode")
        );
        assert_eq!(
            parsed_type(r#"{"type":"attachment","attachment":{"type":"user"}}"#),
            None
        );
        assert_eq!(
            parsed_type(r#"{"parentUuid":null,"type":"attachment","attachment":{"type":"user"}}"#),
            None
        );
        assert_eq!(
            parsed_type(r#"{"type":"api-request","params":{"type":"assistant"}}"#),
            None
        );
    }

    #[test]
    fn sdk_and_background_sessions_are_background() {
        let home = Home::new("claude-background");
        home.session(103, json!({}));
        home.session(104, json!({}));
        home.transcript("subagent");
        home.transcript("compacted");
        let sessions = read(&home, &[claude_proc(103), claude_proc(104)], PENDING_AT);
        let states: Vec<(&str, AgentState)> = sessions
            .iter()
            .map(|session| (session.id.as_str(), session.state))
            .collect();
        assert_eq!(
            states,
            [
                ("claude:subagent", AgentState::Background),
                ("claude:compacted", AgentState::Background)
            ]
        );
    }

    #[test]
    fn a_finished_subagent_counts_its_calls() {
        let home = Home::new("claude-subagent");
        home.session(103, json!({}));
        home.transcript("subagent");
        let session = only(read(&home, &[claude_proc(103)], PENDING_AT));
        assert_eq!(
            session.timeline,
            [
                call(
                    "2026-12-11T12:44:05Z",
                    "Agent",
                    Some("Survey the tests"),
                    Outcome::Subagent { calls: Some(3) }
                ),
                call(
                    "2026-12-11T12:45:10Z",
                    "Task",
                    Some("Check the docs"),
                    Outcome::Subagent { calls: None }
                ),
            ]
        );
    }

    #[test]
    fn a_progress_line_nesting_an_assistant_is_not_a_subagent_call() {
        let home = Home::new("claude-progress");
        home.session(103, json!({}));
        home.transcript("subagent");
        let progress = r#"{"parentUuid":"sa3","data":{"message":{"type":"assistant","message":{"content":[{"type":"tool_use","id":"p1","name":"Bash","input":{}}]}}},"type":"progress"}"#;
        let agent = home
            .claude
            .join("projects/-p-hometop/subagent/subagents/agent-a1b2c3.jsonl");
        let text = fs::read_to_string(&agent).unwrap();
        fs::write(&agent, format!("{text}{progress}\n")).unwrap();
        let session = only(read(&home, &[claude_proc(103)], PENDING_AT));
        assert_eq!(
            session.timeline[0].outcome,
            Outcome::Subagent { calls: Some(3) }
        );
    }

    fn pending_call(tag: &str, name: &str, input: Value) -> Home {
        let home = Home::new(tag);
        home.session(101, json!({ "status": "busy" }));
        home.write_transcript(
            "idle",
            &[json!({ "type": "assistant", "timestamp": "2026-12-11T12:41:10Z",
                      "message": { "id": "m", "content": [{ "type": "tool_use", "id": "t", "name": name, "input": input }] } })
            .to_string()],
        );
        home
    }

    #[test]
    fn a_waiting_session_file_waits_for_approval_whatever_the_call() {
        let home = pending_call(
            "claude-reported-waiting",
            "Task",
            json!({ "description": "Survey the tests" }),
        );
        let asked = PENDING_AT + 1_000.0;
        home.session(
            101,
            json!({ "status": "waiting", "waitingFor": "input needed", "statusUpdatedAt": asked }),
        );
        let session = only(read(&home, &[claude_proc(101)], asked + 500.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Approve, asked)
        );
        assert_eq!(
            session.doing,
            Some(call(
                "2026-12-11T12:41:10Z",
                "Task",
                Some("Survey the tests"),
                Outcome::Pending
            ))
        );
    }

    #[test]
    fn a_busy_session_file_that_reports_waits_never_waits_for_approval() {
        let home = pending_call("claude-reported-busy", "mcp__x__run", json!({}));
        home.session(101, json!({ "status": "busy", "waitingFor": null }));
        let session = only(read(&home, &[claude_proc(101)], PENDING_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, PENDING_AT)
        );
    }

    #[test]
    fn a_session_file_without_waiting_for_reads_the_transcript() {
        let home = pending_call("claude-unreported", "mcp__x__run", json!({}));
        let session = only(read(&home, &[claude_proc(101)], PENDING_AT + 60_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Approve, PENDING_AT)
        );
    }

    #[test]
    fn a_tool_with_an_unusual_input_still_waits_for_approval() {
        let home = pending_call(
            "claude-odd-input",
            "mcp__x__run",
            json!({ "command": ["ls"] }),
        );
        let session = only(read(&home, &[claude_proc(101)], PENDING_AT + 20_000.0));
        assert_eq!(session.state, AgentState::Approve);
        assert_eq!(
            session.doing,
            Some(call(
                "2026-12-11T12:41:10Z",
                "mcp__x__run",
                None,
                Outcome::Pending
            ))
        );
    }

    #[test]
    fn in_process_tools_get_a_longer_approval_grace() {
        let home = pending_call(
            "claude-webfetch",
            "WebFetch",
            json!({ "url": "https://example.com" }),
        );
        let state = |now: f64| only(read(&home, &[claude_proc(101)], now)).state;
        assert_eq!(state(PENDING_AT + 19_999.0), AgentState::Working);
        assert_eq!(state(PENDING_AT + 20_000.0), AgentState::Approve);

        let home = pending_call("claude-bash-grace", "Bash", json!({ "command": "ls" }));
        let state = |now: f64| only(read(&home, &[claude_proc(101)], now)).state;
        assert_eq!(state(PENDING_AT + 2_999.0), AgentState::Working);
        assert_eq!(state(PENDING_AT + 3_000.0), AgentState::Approve);
    }

    #[test]
    fn only_prompting_tools_can_prompt() {
        for tool in [
            "Bash",
            "Edit",
            "MultiEdit",
            "Write",
            "NotebookEdit",
            "WebFetch",
            "mcp__x__y",
        ] {
            assert!(can_prompt(tool), "{tool}");
        }
        for tool in [
            "Task",
            "Agent",
            "Read",
            "Grep",
            "Glob",
            "WebSearch",
            "TodoWrite",
            "mcp",
        ] {
            assert!(!can_prompt(tool), "{tool}");
        }
    }

    #[test]
    fn claude_config_dir_moves_the_sessions_dir() {
        let home = Home::with_vars(
            "claude-config-dir",
            |dir| {
                HashMap::from([(
                    "CLAUDE_CONFIG_DIR".to_string(),
                    dir.join("config").display().to_string(),
                )])
            },
            "config",
        );
        home.session(101, json!({}));
        home.transcript("idle");
        let default_dir = home.env.home.join(".claude/sessions");
        fs::create_dir_all(&default_dir).unwrap();
        fs::copy(fixture("sessions/102.json"), default_dir.join("102.json")).unwrap();

        assert_eq!(claude_dir(&home.env), home.claude);
        let sessions = read(&home, &[claude_proc(101), claude_proc(102)], IDLE_SINCE);
        assert_eq!(only(sessions).title.as_deref(), Some("Tidy the fixtures"));

        let empty = Env {
            vars: HashMap::from([("CLAUDE_CONFIG_DIR".to_string(), String::new())]),
            ..home.env.clone()
        };
        assert_eq!(claude_dir(&empty), home.env.home.join(".claude"));
    }
}
