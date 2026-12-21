use super::classify::{Pending, Signals, classify};
use super::common::{
    Calls, Lenient, add, finite_time, fresh_child_since, innermost, project_name, title,
};
use super::model::{APPROVAL_GRACE_MS, AgentSession, Outcome, ToolCall};
use super::tail::LogTail;
use crate::core::paths::{Env, canonical};
use crate::core::procinfo::{ProcInfo, ProcessTable};
use crate::core::sha256::sha256_hex;
use crate::core::types::{TokenCounts, ToolId, UsageRecord};
use crate::logs::scan::{FileStats, stat_file};
use crate::prices::price_for;
use crate::providers::FileState;
use crate::providers::gemini::{parse_gemini_document, parse_gemini_line, tmp_dir};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const ENTRY_POINT: &str = "gemini-cli/dist/index.js";

/// Follows the Gemini CLI sessions that are running through the newest chat in each process's
/// project folder, `tmp/<sha256 of the cwd>/chats/`.
#[derive(Default)]
pub struct GeminiTracker {
    chats: HashMap<PathBuf, Tracked>,
}

impl GeminiTracker {
    pub fn sessions(
        &mut self,
        env: &Env,
        procs: &dyn ProcessTable,
        list: &[ProcInfo],
        now: f64,
    ) -> Vec<AgentSession> {
        let tmp = tmp_dir(env);
        let running = innermost(
            list.iter()
                .filter(|proc| proc.name == "node" || proc.name == "gemini")
                .filter_map(|proc| {
                    let cwd = procs.cwd(proc.pid)?;
                    runs_gemini(proc, &procs.args(proc.pid), &cwd).then_some((proc, cwd))
                })
                .collect(),
        );
        let mut sessions = Vec::new();
        let mut seen = HashSet::new();
        for (proc, cwd) in running {
            let chats = tmp.join(project_hash(&cwd)).join("chats");
            let Some(path) = newest_chat(&chats, proc.start_ms) else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let tracked = self
                .chats
                .entry(path)
                .or_insert_with_key(|path| Tracked::new(path.clone()));
            tracked.refresh();
            sessions.push(tracked.session(proc, &cwd, list, now));
        }
        self.chats.retain(|path, _| seen.contains(path));
        sessions
    }
}

/// The name of a project's folder under `tmp`: the sha256 of its cwd.
#[cfg(unix)]
fn project_hash(cwd: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    sha256_hex(cwd.as_os_str().as_bytes())
}

/// The name of a project's folder under `tmp`: the sha256 of its cwd's UTF-8, exactly as the
/// process reports it, case and separators kept.
#[cfg(windows)]
fn project_hash(cwd: &Path) -> String {
    sha256_hex(cwd.to_string_lossy().as_bytes())
}

/// Only the program a process runs counts: a `gemini` binary, or the script `node` is given,
/// which is the first argument after the interpreter that isn't an option.
fn runs_gemini(proc: &ProcInfo, args: &[String], cwd: &Path) -> bool {
    match proc.name.as_str() {
        "gemini" => args.first().is_some_and(|program| is_named_gemini(program)),
        "node" => args
            .iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|script| is_gemini_script(script, cwd)),
        _ => false,
    }
}

fn is_named_gemini(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .is_some_and(|name| name == "gemini")
}

/// npm installs `gemini` as a link to the CLI's entry point, and node is handed the link.
fn is_gemini_script(script: &str, cwd: &Path) -> bool {
    Path::new(script).ends_with(ENTRY_POINT)
        || is_named_gemini(script)
            && canonical(&cwd.join(script)).is_ok_and(|real| real.ends_with(ENTRY_POINT))
}

fn is_chat(name: &str) -> bool {
    name.starts_with("session-") && (name.ends_with(".jsonl") || name.ends_with(".json"))
}

/// A chat last written before `started_ms` belongs to an earlier run in the same folder.
fn newest_chat(chats: &Path, started_ms: f64) -> Option<PathBuf> {
    fs::read_dir(chats)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if !is_chat(path.file_name()?.to_str()?) {
                return None;
            }
            let stats = stat_file(path.to_str()?)?;
            (stats.mtime_ms >= started_ms).then_some((stats.mtime_ms, path))
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, path)| path)
}

/// Chats Gemini writes one record per line, appended as it goes; older ones are a single
/// document rewritten whole.
enum Source {
    Log(LogTail),
    Document {
        path: PathBuf,
        seen: Option<FileStats>,
    },
}

struct Tracked {
    source: Source,
    chat: Chat,
    read_once: bool,
    /// Whether the latest refresh found the chat had grown since the one before.
    growing: bool,
    grew_at: Option<f64>,
}

impl Tracked {
    fn new(path: PathBuf) -> Tracked {
        let chat = Chat::new(&path);
        let source = if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            Source::Log(LogTail::new(path))
        } else {
            Source::Document { path, seen: None }
        };
        Tracked {
            source,
            chat,
            read_once: false,
            growing: false,
            grew_at: None,
        }
    }

    fn refresh(&mut self) {
        let grew = match &mut self.source {
            Source::Log(tail) => {
                let Ok(lines) = tail.read_lines() else {
                    self.growing = false;
                    return;
                };
                if lines.restarted() {
                    self.chat = self.chat.restarted();
                }
                let mut grew = false;
                for line in lines {
                    self.chat.apply_line(&line);
                    grew = true;
                }
                self.grew_at = tail.grew_at();
                grew
            }
            Source::Document { path, seen } => {
                let stats = path.to_str().and_then(stat_file);
                let chat = stats
                    .filter(|stats| Some(*stats) != *seen)
                    .and_then(|_| fs::read_to_string(&*path).ok())
                    .and_then(|text| self.chat.restarted().read_document(&text));
                if let Some(chat) = chat {
                    *seen = stats;
                    self.chat = chat;
                    self.grew_at = stats.map(|stats| stats.mtime_ms);
                    true
                } else {
                    false
                }
            }
        };
        self.growing = grew && self.read_once;
        self.read_once = true;
    }

    fn session(&self, proc: &ProcInfo, cwd: &Path, list: &[ProcInfo], now: f64) -> AgentSession {
        let chat = &self.chat;
        let started_at = chat.started_at.unwrap_or(proc.start_ms);
        let last = chat.turns.last();
        let turn_done = !self.growing && last.is_none_or(|turn| turn.ends_turn);
        let since = last.map_or(started_at, |turn| turn.at);
        let pending = chat.calls.pending().filter(|_| !turn_done);
        let child = pending.and_then(|call| fresh_child_since(list, proc.pid, call.at));
        let signals = Signals {
            turn_done,
            since,
            pending: pending.filter(|_| child.is_some()).map(|call| Pending {
                at: call.at,
                grace: APPROVAL_GRACE_MS,
                can_prompt: false,
                auto_allowed: false,
            }),
            fresh_child_since: child,
            last_growth: self.grew_at.map_or(since, |grew| grew.max(since)),
            interactive: true,
            says_waiting: None,
        };
        let (state, state_since) = classify(&signals, now);
        let cwd = cwd.to_string_lossy().into_owned();
        AgentSession {
            id: format!("gemini:{}", chat.id),
            tool: ToolId::Gemini,
            project: project_name(&cwd),
            cwd,
            branch: None,
            title: chat.title.clone(),
            model: chat.model.clone(),
            state,
            state_since,
            doing: pending.cloned(),
            context: None,
            tokens: chat.tokens,
            cost: chat.cost,
            started_at,
            timeline: chat.calls.timeline(),
            timeline_hidden: false,
            pid: proc.pid,
            start_ms: proc.start_ms,
        }
    }
}

/// A chat line: the session's header, a message (repeated with the same id as it is updated),
/// or a `$rewindTo` that drops the messages from the one named on.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    session_id: Option<String>,
    start_time: Option<String>,
    id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    content: Option<Lenient<Content>>,
    model: Option<String>,
    tool_calls: Option<Lenient<Vec<Lenient<GeminiCall>>>>,
    #[serde(rename = "$rewindTo")]
    rewind_to: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    session_id: Option<String>,
    start_time: Option<String>,
    messages: Option<Lenient<Vec<Lenient<Record>>>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Value>),
}

impl Content {
    fn title(self) -> Option<String> {
        match self {
            Content::Text(text) => title(&text),
            Content::Parts(parts) => parts
                .iter()
                .filter_map(|part| part.get("text")?.as_str())
                .find_map(title),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiCall {
    id: Option<String>,
    name: Option<String>,
    display_name: Option<String>,
    description: Option<String>,
    status: Option<String>,
    timestamp: Option<String>,
}

impl GeminiCall {
    fn outcome(&self) -> Outcome {
        match self.status.as_deref() {
            Some("success") => Outcome::Done { took_ms: None },
            Some("error" | "cancelled") => Outcome::Failed,
            _ => Outcome::Pending,
        }
    }
}

/// A user or model message, in chat order.
struct Turn {
    id: String,
    at: f64,
    /// A model reply that asked for no tools, or whose tools were cancelled, hands the turn back.
    ends_turn: bool,
}

struct Chat {
    usage: FileState,
    id: String,
    started_at: Option<f64>,
    title: Option<String>,
    model: Option<String>,
    turns: Vec<Turn>,
    calls: Calls,
    counted: HashSet<String>,
    tokens: TokenCounts,
    cost: Option<f64>,
}

impl Chat {
    fn new(path: &Path) -> Chat {
        Chat {
            usage: FileState::new(path.to_string_lossy()),
            id: path
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned()),
            started_at: None,
            title: None,
            model: None,
            turns: Vec::new(),
            calls: Calls::default(),
            counted: HashSet::new(),
            tokens: TokenCounts::default(),
            cost: None,
        }
    }

    fn restarted(&self) -> Chat {
        Chat::new(Path::new(&self.usage.path))
    }

    fn apply_line(&mut self, line: &str) {
        if let Some(record) = parse_gemini_line(line, &mut self.usage) {
            self.count(record);
        }
        if let Ok(record) = serde_json::from_str::<Record>(line) {
            self.apply(record);
        }
    }

    /// The chat a whole document holds; `None` when it doesn't parse, as when it is caught
    /// mid-rewrite.
    fn read_document(mut self, text: &str) -> Option<Chat> {
        let document = serde_json::from_str::<Document>(text).ok()?;
        for record in parse_gemini_document(text, &self.usage) {
            self.count(record);
        }
        self.on_header(document.session_id, document.start_time.as_deref());
        let messages = document.messages.and_then(Lenient::value);
        for record in messages.into_iter().flatten().filter_map(Lenient::value) {
            self.apply(record);
        }
        Some(self)
    }

    fn count(&mut self, record: UsageRecord) {
        if record
            .dedup_key
            .is_some_and(|key| !self.counted.insert(key))
        {
            return;
        }
        add(&mut self.tokens, &record.counts);
        if let Some(price) = price_for(&record.model) {
            self.cost = Some(self.cost.unwrap_or(0.0) + price.cost(&record.counts));
        }
    }

    fn on_header(&mut self, session_id: Option<String>, start_time: Option<&str>) {
        if let Some(id) = session_id {
            self.id = id;
        }
        if let Some(started_at) = finite_time(start_time) {
            self.started_at = Some(started_at);
        }
    }

    fn apply(&mut self, record: Record) {
        self.on_header(record.session_id, record.start_time.as_deref());
        if let Some(target) = record.rewind_to {
            if let Some(index) = self.turns.iter().position(|turn| turn.id == target) {
                self.turns.truncate(index);
            }
            return;
        }
        let (Some(id), Some(at)) = (record.id, finite_time(record.timestamp.as_deref())) else {
            return;
        };
        let from_model = match record.kind.as_deref() {
            Some("gemini") => true,
            Some("user") => false,
            _ => return,
        };
        if from_model {
            self.model = record.model.or(self.model.take());
        } else if self.title.is_none() {
            self.title = record
                .content
                .and_then(Lenient::value)
                .and_then(Content::title);
        }
        let calls: Vec<GeminiCall> = record
            .tool_calls
            .and_then(Lenient::value)
            .unwrap_or_default()
            .into_iter()
            .filter_map(Lenient::value)
            .collect();
        let cancelled = calls
            .iter()
            .any(|call| call.status.as_deref() == Some("cancelled"));
        let ends_turn = from_model && (calls.is_empty() || cancelled);
        for call in calls {
            self.on_call(call);
        }
        let turn = Turn { id, at, ends_turn };
        match self.turns.iter_mut().find(|known| known.id == turn.id) {
            Some(known) => *known = turn,
            None => self.turns.push(turn),
        }
    }

    fn on_call(&mut self, call: GeminiCall) {
        let outcome = call.outcome();
        let Some(id) = call.id else {
            return;
        };
        if let Some(known) = self.calls.get_mut(&id) {
            known.outcome = outcome;
            return;
        }
        let (Some(name), Some(at)) = (
            call.display_name.or(call.name),
            finite_time(call.timestamp.as_deref()),
        ) else {
            return;
        };
        self.calls.start(
            id,
            ToolCall {
                at,
                name,
                arg: call
                    .description
                    .as_deref()
                    .and_then(|description| description.lines().next())
                    .map(str::to_string),
                outcome,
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
    use crate::providers::gemini::tmp_dir;
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, UNIX_EPOCH};

    const HOMETOP_HASH: &str = "dcd6d4895d4f6808b249cac0abcffad0f6db34b849b495b4839ab40be73747ea";
    const API_HASH: &str = "e2f2514ba068c40359b3b0c2b7170908adb65a8f5db16a2f178278e78e21d43e";
    /// `2026-12-11T12:30:00Z`, before every fixture chat was written.
    const PROC_START: f64 = 1_796_992_200_000.0;
    const LAUNCHER: u32 = 600;
    const GEMINI: u32 = 601;

    fn at(timestamp: &str) -> f64 {
        js_date_parse(timestamp)
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/gemini")
            .join(name)
    }

    fn home(tag: &str) -> Env {
        let dir = test_dir(tag);
        Env {
            home: dir.clone(),
            path: String::new(),
            cache_home: dir.join(".cache"),
            data_home: dir.join(".local/share"),
            vars: HashMap::new(),
        }
    }

    /// Copies `fixture` into the chats folder named `hash` as `session-<name>`, last written at `mtime`.
    fn chat(env: &Env, hash: &str, fixture_name: &str, name: &str, mtime: &str) -> PathBuf {
        let dir = tmp_dir(env).join(hash).join("chats");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("session-{name}"));
        fs::copy(fixture(fixture_name), &path).unwrap();
        set_mtime(&path, at(mtime));
        path
    }

    fn set_mtime(path: &Path, ms: f64) {
        let file = fs::OpenOptions::new().append(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(ms as u64))
            .unwrap();
    }

    fn append(path: &Path, line: &Value, mtime: f64) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(file, "{line}").unwrap();
        drop(file);
        set_mtime(path, mtime);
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

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// The `gemini` launcher and the node process it relaunches with a larger heap, both in `cwd`.
    fn gemini(cwd: &str) -> FakeProcesses {
        FakeProcesses {
            procs: vec![
                proc(LAUNCHER, 1, "node", PROC_START),
                proc(GEMINI, LAUNCHER, "node", PROC_START + 300.0),
            ],
            args: HashMap::from([
                (
                    LAUNCHER,
                    args(&[
                        "node",
                        "/opt/homebrew/lib/node_modules/@google/gemini-cli/dist/index.js",
                    ]),
                ),
                (
                    GEMINI,
                    args(&[
                        "/opt/homebrew/bin/node",
                        "--max-old-space-size=8192",
                        "/opt/homebrew/lib/node_modules/@google/gemini-cli/dist/index.js",
                    ]),
                ),
            ]),
            cwds: HashMap::from([(LAUNCHER, PathBuf::from(cwd)), (GEMINI, PathBuf::from(cwd))]),
            ..FakeProcesses::default()
        }
    }

    fn poll(
        tracker: &mut GeminiTracker,
        env: &Env,
        procs: &FakeProcesses,
        now: f64,
    ) -> Vec<AgentSession> {
        tracker.sessions(env, procs, &procs.procs, now)
    }

    fn read(env: &Env, procs: &FakeProcesses, now: f64) -> Vec<AgentSession> {
        poll(&mut GeminiTracker::default(), env, procs, now)
    }

    fn only(sessions: Vec<AgentSession>) -> AgentSession {
        assert_eq!(sessions.len(), 1, "{sessions:#?}");
        sessions.into_iter().next().unwrap()
    }

    #[test]
    fn a_gemini_reply_is_your_turn() {
        let env = home("gemini-reply");
        chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let replied = at("2026-12-11T12:39:50Z");
        let session = only(read(&env, &gemini("/p/hometop"), replied + 60_000.0));
        assert_eq!(session.id, "gemini:5e1f0000-0000-4000-8000-000000000001");
        assert_eq!(session.tool, ToolId::Gemini);
        assert_eq!(session.pid, GEMINI);
        assert_eq!(session.start_ms, PROC_START + 300.0);
        assert_eq!(session.project, "hometop");
        assert_eq!(session.cwd, "/p/hometop");
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::YourTurn, replied)
        );
        assert_eq!(session.started_at, at("2026-12-11T12:39:20Z"));
        assert_eq!(
            session.title.as_deref(),
            Some("Tidy the README headings and the links i")
        );
        assert_eq!(session.model.as_deref(), Some("gemini-2.5-pro"));
        assert_eq!(session.context, None);
        let counts = TokenCounts {
            input: 4_000.0,
            output: 280.0,
            cache_write: 0.0,
            cache_read: 3_000.0,
            reasoning: 40.0,
        };
        assert_eq!(session.tokens, counts);
        let price = price_for("gemini-2.5-pro").unwrap();
        let first = TokenCounts {
            input: 2_000.0,
            output: 50.0,
            cache_write: 0.0,
            cache_read: 1_000.0,
            reasoning: 10.0,
        };
        let second = TokenCounts {
            input: 2_000.0,
            output: 230.0,
            cache_write: 0.0,
            cache_read: 2_000.0,
            reasoning: 30.0,
        };
        assert_eq!(session.cost, Some(price.cost(&first) + price.cost(&second)));
        assert!(!session.timeline_hidden);
        assert_eq!(
            session.timeline,
            [
                ToolCall {
                    at: at("2026-12-11T12:39:36Z"),
                    name: "ReadFile".to_string(),
                    arg: Some("README.md".to_string()),
                    outcome: Outcome::Done { took_ms: None },
                },
                ToolCall {
                    at: at("2026-12-11T12:39:37Z"),
                    name: "Shell".to_string(),
                    arg: Some("ls docs".to_string()),
                    outcome: Outcome::Failed,
                },
            ]
        );
    }

    #[test]
    fn a_gemini_user_message_is_working() {
        let env = home("gemini-asking");
        chat(
            &env,
            HOMETOP_HASH,
            "asking.jsonl",
            "asking.jsonl",
            "2026-12-11T12:41:00Z",
        );
        let asked = at("2026-12-11T12:41:00Z");
        let procs = gemini("/p/hometop");
        let session = only(read(&env, &procs, asked + 299_999.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, asked)
        );
        assert_eq!(session.title.as_deref(), Some("Sort the changelog"));
        assert!(session.timeline.is_empty());
        let silent = only(read(&env, &procs, asked + 300_000.0));
        assert_eq!(
            (silent.state, silent.state_since),
            (AgentState::Stuck, asked)
        );
    }

    #[test]
    fn gemini_chats_are_found_by_the_cwd_hash() {
        let env = home("gemini-hash");
        chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "older.jsonl",
            "2026-12-11T12:39:51Z",
        );
        chat(
            &env,
            HOMETOP_HASH,
            "asking.jsonl",
            "newer.jsonl",
            "2026-12-11T12:41:00Z",
        );
        chat(
            &env,
            API_HASH,
            "legacy.json",
            "legacy.json",
            "2026-12-11T12:31:00Z",
        );
        chat(
            &env,
            "0000",
            "reply.jsonl",
            "elsewhere.jsonl",
            "2026-12-11T12:50:00Z",
        );
        let mut procs = gemini("/p/hometop");
        procs.procs.push(proc(700, 1, "node", PROC_START));
        procs.args.insert(
            700,
            args(&[
                "node",
                "/usr/local/lib/node_modules/@google/gemini-cli/dist/index.js",
            ]),
        );
        procs.cwds.insert(700, PathBuf::from("/p/api-gateway"));
        procs.procs.push(proc(701, 1, "node", PROC_START));
        procs.args.insert(701, args(&["node", "/srv/server.js"]));
        procs.cwds.insert(701, PathBuf::from("/p/elsewhere"));

        let now = at("2026-12-11T12:41:01Z");
        let sessions = read(&env, &procs, now);
        let found: Vec<(&str, AgentState)> = sessions
            .iter()
            .map(|session| (session.id.as_str(), session.state))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "gemini:5e1f0000-0000-4000-8000-000000000002",
                    AgentState::Working
                ),
                (
                    "gemini:5e1f0000-0000-4000-8000-000000000003",
                    AgentState::YourTurn
                ),
            ]
        );
        let legacy = &sessions[1];
        assert_eq!(legacy.state_since, at("2026-12-11T12:30:40Z"));
        assert_eq!(legacy.title.as_deref(), Some("Explain the gateway config"));
        assert_eq!(legacy.tokens.cache_read, 500.0);
    }

    #[test]
    fn a_new_process_waits_for_a_chat_of_its_own() {
        let env = home("gemini-new-process");
        chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let started = at("2026-12-11T12:45:00Z");
        let mut procs = gemini("/p/hometop");
        for proc in &mut procs.procs {
            proc.start_ms = started;
        }
        assert_eq!(read(&env, &procs, started + 1_000.0), []);

        chat(
            &env,
            HOMETOP_HASH,
            "asking.jsonl",
            "asking.jsonl",
            "2026-12-11T12:45:02Z",
        );
        let session = only(read(&env, &procs, started + 3_000.0));
        assert_eq!(session.id, "gemini:5e1f0000-0000-4000-8000-000000000002");
    }

    #[cfg(windows)]
    #[test]
    fn windows_hashes_the_cwd_exactly_as_the_process_reports_it() {
        let cwd = r"C:\Users\me\Proj";
        let hash = project_hash(Path::new(cwd));
        assert_eq!(hash, sha256_hex(cwd.as_bytes()));
        assert_ne!(hash, sha256_hex(cwd.to_lowercase().as_bytes()));
        assert_ne!(hash, sha256_hex(cwd.replace('\\', "/").as_bytes()));
    }

    /// Gemini on Windows as npm runs it (not installed on the PC: the Unix chain with Windows
    /// names): `node.exe …\@google\gemini-cli\dist\index.js` under PowerShell in Rex, relaunching
    /// itself with a larger heap.
    #[cfg(windows)]
    #[test]
    fn a_windows_gemini_is_found_by_its_hashed_folder() {
        let env = home("gemini-windows");
        let cwd = r"C:\Users\me\proj";
        chat(
            &env,
            &sha256_hex(cwd.as_bytes()),
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let node = r"C:\Program Files\nodejs\node.exe";
        let script =
            r"C:\Users\me\AppData\Roaming\npm\node_modules\@google\gemini-cli\dist\index.js";
        let procs = FakeProcesses {
            procs: vec![
                proc(31352, 1, "rex", PROC_START - 60_000.0),
                proc(47952, 31352, "powershell", PROC_START - 30_000.0),
                proc(LAUNCHER, 47952, "node", PROC_START),
                proc(GEMINI, LAUNCHER, "node", PROC_START + 300.0),
            ],
            args: HashMap::from([
                (LAUNCHER, args(&[node, script])),
                (GEMINI, args(&[node, "--max-old-space-size=8192", script])),
            ]),
            cwds: HashMap::from([(LAUNCHER, PathBuf::from(cwd)), (GEMINI, PathBuf::from(cwd))]),
            ..FakeProcesses::default()
        };
        let session = only(read(&env, &procs, at("2026-12-11T12:41:00Z")));
        assert_eq!(session.id, "gemini:5e1f0000-0000-4000-8000-000000000001");
        assert_eq!(session.pid, GEMINI);
        assert_eq!(session.project, "proj");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_program_a_process_runs_makes_it_gemini() {
        let env = home("gemini-program");
        chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let entry = env
            .home
            .join("lib/node_modules/@google/gemini-cli/dist/index.js");
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(&entry, "").unwrap();
        let installed = env.home.join("bin/gemini");
        fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&entry, &installed).unwrap();
        let local = env.home.join("tools/models/gemini");
        fs::create_dir_all(local.parent().unwrap()).unwrap();
        fs::write(&local, "").unwrap();
        let installed = installed.to_str().unwrap();
        let cases: [(&str, &[&str], bool); 8] = [
            (
                "node",
                &["node", "/srv/app.js", "--provider", "gemini"],
                false,
            ),
            ("node", &["node", "tools/models/gemini"], false),
            ("node", &["node", local.to_str().unwrap()], false),
            (
                "node",
                &["node", "/srv/app.js", "/x/gemini-cli/dist/index.js"],
                false,
            ),
            (
                "node",
                &["node", "--no-warnings", "/x/gemini-cli/dist/index.js"],
                true,
            ),
            ("node", &["node", installed, "--model", "x"], true),
            ("gemini", &["gemini"], true),
            (
                "gemini",
                &["/opt/homebrew/bin/gemini", "--model", "x"],
                true,
            ),
        ];
        for (name, words, is_gemini) in cases {
            let procs = FakeProcesses {
                procs: vec![proc(900, 1, name, PROC_START)],
                args: HashMap::from([(900, args(words))]),
                cwds: HashMap::from([(900, PathBuf::from("/p/hometop"))]),
                ..FakeProcesses::default()
            };
            let found = read(&env, &procs, at("2026-12-11T12:40:00Z")).len();
            assert_eq!(found, usize::from(is_gemini), "{name} {words:?}");
        }
    }

    #[test]
    fn a_legacy_chat_caught_mid_rewrite_keeps_what_it_had() {
        let env = home("gemini-torn");
        let path = chat(
            &env,
            API_HASH,
            "legacy.json",
            "legacy.json",
            "2026-12-11T12:31:00Z",
        );
        let procs = gemini("/p/api-gateway");
        let mut tracker = GeminiTracker::default();
        let now = at("2026-12-11T12:35:00Z");
        let before = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(before.state, AgentState::YourTurn);

        let whole = fs::read_to_string(fixture("legacy.json")).unwrap();
        fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        set_mtime(&path, now - 2_000.0);
        let torn = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(
            (torn.state, torn.state_since),
            (before.state, before.state_since)
        );
        assert_eq!(torn.title, before.title);
        assert_eq!(torn.tokens, before.tokens);

        let mut document: Value = serde_json::from_str(&whole).unwrap();
        document["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": "u-2", "timestamp": "2026-12-11T12:34:00.000Z", "type": "user", "content": "And the timeouts?" }));
        fs::write(&path, document.to_string()).unwrap();
        set_mtime(&path, now - 1_000.0);
        let rewritten = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(rewritten.state, AgentState::Working);
        assert_eq!(rewritten.title, before.title);
        assert_eq!(rewritten.tokens, before.tokens);
        let settled = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(
            (settled.state, settled.state_since),
            (AgentState::Working, now - 1_000.0)
        );
    }

    #[test]
    fn a_growing_chat_is_working() {
        let env = home("gemini-growing");
        let path = chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let procs = gemini("/p/hometop");
        let mut tracker = GeminiTracker::default();
        let now = at("2026-12-11T12:40:30Z");
        assert_eq!(
            only(poll(&mut tracker, &env, &procs, now)).state,
            AgentState::YourTurn
        );

        let update = json!({ "id": "g-2", "timestamp": "2026-12-11T12:39:50.000Z", "type": "gemini",
                             "content": "Done, and more.", "model": "gemini-2.5-pro" });
        append(&path, &update, now - 1_000.0);
        let growing = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(
            (growing.state, growing.state_since),
            (AgentState::Working, now - 1_000.0)
        );
        assert_eq!(growing.tokens.input, 4_000.0);
        assert_eq!(
            only(poll(&mut tracker, &env, &procs, now)).state,
            AgentState::YourTurn
        );
    }

    #[test]
    fn a_reply_that_calls_tools_keeps_the_turn() {
        let env = home("gemini-tools");
        let path = chat(
            &env,
            HOMETOP_HASH,
            "reply.jsonl",
            "reply.jsonl",
            "2026-12-11T12:39:51Z",
        );
        let mut procs = gemini("/p/hometop");
        let mut tracker = GeminiTracker::default();
        let called = at("2026-12-11T12:40:00Z");
        let calling = json!({ "id": "g-3", "timestamp": "2026-12-11T12:40:00.000Z", "type": "gemini", "content": "",
            "model": "gemini-2.5-pro", "toolCalls": [{ "id": "run_shell_command-3", "name": "run_shell_command",
            "args": { "command": "cargo test" }, "status": "executing", "timestamp": "2026-12-11T12:40:00.000Z",
            "displayName": "Shell", "description": "cargo test" }] });
        append(&path, &calling, called);
        poll(&mut tracker, &env, &procs, called);

        let silent = only(poll(&mut tracker, &env, &procs, called + 300_000.0));
        assert_eq!(silent.state, AgentState::Stuck);
        assert_eq!(
            silent.doing.as_ref().map(|call| call.name.as_str()),
            Some("Shell")
        );

        procs.procs.push(proc(800, GEMINI, "bash", called + 200.0));
        let running = only(poll(&mut tracker, &env, &procs, called + 300_000.0));
        assert_eq!(
            (running.state, running.state_since),
            (AgentState::Working, called + 200.0)
        );
        assert_eq!(running.timeline[2].outcome, Outcome::Pending);
    }

    #[test]
    fn a_rewind_drops_the_messages_after_it() {
        let env = home("gemini-rewind");
        let path = chat(
            &env,
            HOMETOP_HASH,
            "asking.jsonl",
            "asking.jsonl",
            "2026-12-11T12:41:00Z",
        );
        let mut tracker = GeminiTracker::default();
        let procs = gemini("/p/hometop");
        let now = at("2026-12-11T12:42:00Z");
        assert_eq!(
            only(poll(&mut tracker, &env, &procs, now)).state,
            AgentState::Working
        );
        append(&path, &json!({ "$rewindTo": "u-2" }), now - 30_000.0);
        poll(&mut tracker, &env, &procs, now);
        let rewound = only(poll(&mut tracker, &env, &procs, now));
        assert_eq!(
            (rewound.state, rewound.state_since),
            (AgentState::YourTurn, at("2026-12-11T12:40:20Z"))
        );
    }
}
