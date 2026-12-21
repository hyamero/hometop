use super::classify::{Pending, Signals, classify};
use super::common::{Lenient, add, fresh_child_since, innermost, project_name};
use super::model::{APPROVAL_GRACE_MS, AgentSession};
use crate::core::paths::{Env, canonical};
use crate::core::platform::same_path;
use crate::core::procinfo::{ProcInfo, ProcessTable};
use crate::core::types::{TokenCounts, ToolId};
use crate::prices::price_for;
use crate::providers::opencode::{
    ReadOnlyDb, SessionMessage, database_path, open_read_only, read_session_messages, to_record,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// OpenCode ends a step that called tools and starts another for their results, so the turn goes on.
const CALLED_TOOLS: &str = "tool-calls";

/// Follows the OpenCode session running in each `opencode` process's folder. Only the `message`
/// table is read: tool calls live in `part`, so the timeline stays hidden and nothing asks for
/// approval.
#[derive(Default)]
pub struct OpencodeTracker {
    since: f64,
    threads: HashMap<String, Thread>,
}

impl OpencodeTracker {
    pub fn sessions(
        &mut self,
        env: &Env,
        procs: &dyn ProcessTable,
        list: &[ProcInfo],
        now: f64,
    ) -> Vec<AgentSession> {
        let running = innermost(
            list.iter()
                .filter(|proc| proc.name == "opencode")
                .filter_map(|proc| Some((proc, procs.cwd(proc.pid)?)))
                .collect(),
        );
        if running.is_empty() {
            return Vec::new();
        }
        if let Ok(db) = open_read_only(&database_path(env)) {
            self.read_from(&db);
        }
        let mut seen = HashSet::new();
        running
            .into_iter()
            .filter_map(|(proc, cwd)| {
                let (id, thread) = self.latest_in(&cwd, proc.start_ms)?;
                seen.insert(id)
                    .then(|| thread.session(id, proc, &cwd, list, now))
            })
            .collect()
    }

    fn read_from(&mut self, db: &ReadOnlyDb) {
        let read = read_session_messages(db, self.since);
        for row in &read.rows {
            self.threads
                .entry(row.session_id.clone())
                .or_default()
                .apply(row);
        }
        self.since = read.next;
    }

    /// A session last updated before `started_ms` belongs to an earlier run in the same folder.
    fn latest_in(&self, cwd: &Path, started_ms: f64) -> Option<(&str, &Thread)> {
        self.threads
            .iter()
            .filter(|(_, thread)| thread.is_in(cwd) && thread.updated_at >= started_ms)
            .max_by(|(_, a), (_, b)| a.updated_at.total_cmp(&b.updated_at))
            .map(|(id, thread)| (id.as_str(), thread))
    }
}

#[derive(Deserialize)]
struct Message {
    role: Option<String>,
    time: Option<Lenient<Times>>,
    path: Option<Lenient<MessagePath>>,
    #[serde(rename = "modelID")]
    model_id: Option<Lenient<String>>,
    finish: Option<Lenient<String>>,
    summary: Option<Lenient<Summary>>,
}

#[derive(Deserialize)]
struct Times {
    created: Option<Lenient<f64>>,
    completed: Option<Lenient<f64>>,
}

#[derive(Deserialize)]
struct MessagePath {
    cwd: Option<Lenient<String>>,
}

#[derive(Deserialize)]
struct Summary {
    title: Option<Lenient<String>>,
}

/// Where a session stands after its latest message.
struct Step {
    id: String,
    created: f64,
    /// When the reply finished, if it is a reply that ended the turn.
    done_at: Option<f64>,
}

/// A value from the message created at the given time.
type Dated<T> = Option<(f64, T)>;

fn keep_latest<T>(slot: &mut Dated<T>, at: f64, value: T) -> bool {
    let newer = slot.as_ref().is_none_or(|(known, _)| at >= *known);
    if newer {
        *slot = Some((at, value));
    }
    newer
}

fn keep_earliest<T>(slot: &mut Dated<T>, at: f64, value: T) {
    if slot.as_ref().is_none_or(|(known, _)| at < *known) {
        *slot = Some((at, value));
    }
}

#[derive(Default)]
struct Thread {
    cwd: Dated<String>,
    /// `cwd` with symlinks resolved, as the process table reports a process's folder.
    real_cwd: Option<PathBuf>,
    title: Dated<String>,
    model: Dated<String>,
    started_at: Option<f64>,
    updated_at: f64,
    latest: Option<Step>,
    counted: HashSet<String>,
    tokens: TokenCounts,
    cost: Option<f64>,
}

impl Thread {
    fn apply(&mut self, row: &SessionMessage) {
        if row.updated.is_finite() {
            self.updated_at = self.updated_at.max(row.updated);
        }
        self.count(row);
        let Ok(message) = serde_json::from_str::<Message>(&row.data) else {
            return;
        };
        let Some(Times { created, completed }) = message.time.and_then(Lenient::value) else {
            return;
        };
        let finite = |time: Option<Lenient<f64>>| {
            time.and_then(Lenient::value)
                .filter(|time| time.is_finite())
        };
        let Some(created) = finite(created) else {
            return;
        };
        self.started_at = Some(
            self.started_at
                .map_or(created, |started| started.min(created)),
        );
        if let Some(cwd) = message
            .path
            .and_then(Lenient::value)
            .and_then(|path| path.cwd)
            .and_then(Lenient::value)
        {
            let moved = self.cwd.as_ref().is_none_or(|(_, known)| *known != cwd);
            if keep_latest(&mut self.cwd, created, cwd) && moved {
                self.real_cwd = self
                    .cwd
                    .as_ref()
                    .and_then(|(_, cwd)| canonical(Path::new(cwd)).ok());
            }
        }
        let assistant = message.role.as_deref() == Some("assistant");
        if assistant {
            if let Some(model) = message.model_id.and_then(Lenient::value) {
                keep_latest(&mut self.model, created, model);
            }
        } else if let Some(title) = message
            .summary
            .and_then(Lenient::value)
            .and_then(|summary| summary.title)
            .and_then(Lenient::value)
            .filter(|title| !title.trim().is_empty())
        {
            keep_earliest(&mut self.title, created, title);
        }
        let called_tools = message.finish.and_then(Lenient::value).as_deref() == Some(CALLED_TOOLS);
        let step = Step {
            id: row.id.clone(),
            created,
            done_at: finite(completed).filter(|_| assistant && !called_tools),
        };
        let is_latest = self
            .latest
            .as_ref()
            .is_none_or(|latest| latest.id == step.id || created >= latest.created);
        if is_latest {
            self.latest = Some(step);
        }
    }

    fn is_in(&self, cwd: &Path) -> bool {
        self.cwd
            .as_ref()
            .is_some_and(|(_, known)| same_path(Path::new(known), cwd))
            || self
                .real_cwd
                .as_deref()
                .is_some_and(|real| same_path(real, cwd))
    }

    fn count(&mut self, row: &SessionMessage) {
        let key = format!("opencode:{}", row.id);
        if self.counted.contains(&key) {
            return;
        }
        let Some(record) = to_record(&row.data, key.clone()) else {
            return;
        };
        self.counted.insert(key);
        add(&mut self.tokens, &record.counts);
        if let Some(price) = price_for(&record.model) {
            self.cost = Some(self.cost.unwrap_or(0.0) + price.cost(&record.counts));
        }
    }

    fn session(
        &self,
        id: &str,
        proc: &ProcInfo,
        cwd: &Path,
        list: &[ProcInfo],
        now: f64,
    ) -> AgentSession {
        let started_at = self.started_at.unwrap_or(proc.start_ms);
        let step_at = self.latest.as_ref().map_or(started_at, |step| step.created);
        let done_at = self.latest.as_ref().and_then(|step| step.done_at);
        let child = done_at
            .is_none()
            .then(|| fresh_child_since(list, proc.pid, step_at))
            .flatten();
        let since = done_at.unwrap_or(step_at);
        let signals = Signals {
            turn_done: done_at.is_some(),
            since,
            pending: child.map(|_| Pending {
                at: step_at,
                grace: APPROVAL_GRACE_MS,
                can_prompt: false,
                auto_allowed: false,
            }),
            fresh_child_since: child,
            last_growth: self.updated_at.max(since),
            interactive: true,
            says_waiting: None,
        };
        let (state, state_since) = classify(&signals, now);
        let cwd = cwd.to_string_lossy().into_owned();
        AgentSession {
            id: format!("opencode:{id}"),
            tool: ToolId::Opencode,
            project: project_name(&cwd),
            cwd,
            branch: None,
            title: self.title.as_ref().map(|(_, title)| title.clone()),
            model: self.model.as_ref().map(|(_, model)| model.clone()),
            state,
            state_since,
            doing: None,
            context: None,
            tokens: self.tokens,
            cost: self.cost,
            started_at,
            timeline: Vec::new(),
            timeline_hidden: true,
            pid: proc.pid,
            start_ms: proc.start_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::AgentState;
    use crate::core::procinfo::FakeProcesses;
    use crate::core::test_dir;
    use crate::core::types::{TokenCounts, ToolId};
    use crate::prices::price_for;
    use crate::providers::opencode::{database_path, open_read_only};
    use rusqlite::{Connection, params};
    use serde_json::json;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    const PROC_START: f64 = 1_796_992_755_000.0;
    /// `msg_h3`, the unfinished assistant message, was created then and last updated at `HOMETOP_UPDATED`.
    const HOMETOP_STEP: f64 = 1_796_992_790_100.0;
    const HOMETOP_UPDATED: f64 = 1_796_992_800_000.0;
    /// When `msg_a2` completed.
    const API_COMPLETED: f64 = 1_796_992_866_000.0;
    const OPENCODE: u32 = 400;

    fn home(tag: &str) -> Env {
        let dir = test_dir(tag);
        let env = Env {
            home: dir.clone(),
            path: String::new(),
            cache_home: dir.join(".cache"),
            data_home: dir.join(".local/share"),
            vars: HashMap::new(),
        };
        let db = database_path(&env);
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        Connection::open(&db)
            .unwrap()
            .execute_batch(include_str!("../../../tests/fixtures/agents/opencode.sql"))
            .unwrap();
        env
    }

    fn writable(env: &Env) -> Connection {
        Connection::open(database_path(env)).unwrap()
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

    fn opencode(cwd: &str) -> FakeProcesses {
        FakeProcesses {
            procs: vec![proc(OPENCODE, 1, "opencode", PROC_START)],
            cwds: HashMap::from([(OPENCODE, PathBuf::from(cwd))]),
            ..FakeProcesses::default()
        }
    }

    fn poll(
        tracker: &mut OpencodeTracker,
        env: &Env,
        procs: &FakeProcesses,
        now: f64,
    ) -> Vec<AgentSession> {
        tracker.sessions(env, procs, &procs.procs, now)
    }

    fn read(env: &Env, procs: &FakeProcesses, now: f64) -> Vec<AgentSession> {
        poll(&mut OpencodeTracker::default(), env, procs, now)
    }

    fn only(sessions: Vec<AgentSession>) -> AgentSession {
        assert_eq!(sessions.len(), 1, "{sessions:#?}");
        sessions.into_iter().next().unwrap()
    }

    fn insert(env: &Env, id: &str, session: &str, updated: f64, data: &serde_json::Value) {
        writable(env)
            .execute(
                "INSERT OR REPLACE INTO message VALUES (?, ?, ?, ?, ?)",
                params![
                    id,
                    session,
                    updated as i64,
                    updated as i64,
                    data.to_string()
                ],
            )
            .unwrap();
    }

    fn assistant(
        cwd: &str,
        created: f64,
        completed: Option<f64>,
        finish: Option<&str>,
    ) -> serde_json::Value {
        let mut data = json!({
            "role": "assistant",
            "path": { "cwd": cwd, "root": cwd },
            "tokens": { "input": 100, "output": 10, "reasoning": 0, "cache": { "read": 0, "write": 0 } },
            "modelID": "claude-sonnet-4-5",
            "providerID": "anthropic",
            "time": { "created": created },
        });
        if let Some(completed) = completed {
            data["time"]["completed"] = json!(completed);
        }
        if let Some(finish) = finish {
            data["finish"] = json!(finish);
        }
        data
    }

    #[test]
    fn an_unfinished_assistant_message_is_working() {
        let env = home("oc-working");
        let procs = opencode("/p/hometop");
        let session = only(read(&env, &procs, HOMETOP_UPDATED + 299_999.0));
        assert_eq!(session.id, "opencode:ses_hometop");
        assert_eq!(session.tool, ToolId::Opencode);
        assert_eq!(session.project, "hometop");
        assert_eq!(session.cwd, "/p/hometop");
        assert_eq!(session.title.as_deref(), Some("Draw the agents tab"));
        assert_eq!(session.model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(session.started_at, 1_796_992_760_000.0);
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, HOMETOP_UPDATED)
        );
        let silent = only(read(&env, &procs, HOMETOP_UPDATED + 300_000.0));
        assert_eq!(silent.state, AgentState::Stuck);
    }

    #[test]
    fn a_running_tool_keeps_a_silent_step_working() {
        let env = home("oc-child");
        let mut procs = opencode("/p/hometop");
        procs.procs.push(proc(
            401,
            OPENCODE,
            "typescript-language-server",
            PROC_START + 100.0,
        ));
        procs
            .procs
            .push(proc(402, OPENCODE, "bash", HOMETOP_STEP + 2_000.0));
        let session = only(read(&env, &procs, HOMETOP_UPDATED + 600_000.0));
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, HOMETOP_STEP + 2_000.0)
        );
        assert_eq!(session.doing, None);
    }

    #[test]
    fn a_completed_message_is_your_turn() {
        let env = home("oc-done");
        let session = only(read(
            &env,
            &opencode("/p/api-gateway"),
            API_COMPLETED + 60_000.0,
        ));
        assert_eq!(session.id, "opencode:ses_api");
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::YourTurn, API_COMPLETED)
        );
        assert_eq!(session.title.as_deref(), Some("Retire the old routes"));
        assert_eq!(session.model.as_deref(), Some("gpt-5"));
        assert_eq!(session.context, None);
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
    }

    #[test]
    fn a_step_that_ends_in_tool_calls_keeps_working() {
        let env = home("oc-tool-calls");
        let at = API_COMPLETED + 1_000.0;
        insert(
            &env,
            "msg_a3",
            "ses_api",
            at + 5_000.0,
            &assistant("/p/api-gateway", at, Some(at + 5_000.0), Some("tool-calls")),
        );
        let session = only(read(&env, &opencode("/p/api-gateway"), at + 10_000.0));
        assert_eq!(session.pid, OPENCODE);
        assert_eq!(session.start_ms, PROC_START);
        assert_eq!(
            (session.state, session.state_since),
            (AgentState::Working, at + 5_000.0)
        );
    }

    #[test]
    fn a_new_prompt_is_working_until_the_reply_completes() {
        let env = home("oc-cursor");
        let procs = opencode("/p/api-gateway");
        let mut tracker = OpencodeTracker::default();
        assert_eq!(
            only(poll(&mut tracker, &env, &procs, API_COMPLETED)).state,
            AgentState::YourTurn
        );

        let asked = API_COMPLETED + 10_000.0;
        insert(
            &env,
            "msg_a3",
            "ses_api",
            asked,
            &json!({ "role": "user", "time": { "created": asked } }),
        );
        let waiting = only(poll(&mut tracker, &env, &procs, asked + 1_000.0));
        assert_eq!(
            (waiting.state, waiting.state_since),
            (AgentState::Working, asked)
        );

        let replied = asked + 20_000.0;
        let step = asked + 1_000.0;
        insert(
            &env,
            "msg_a4",
            "ses_api",
            step,
            &assistant("/p/api-gateway", step, None, None),
        );
        let streaming = only(poll(&mut tracker, &env, &procs, step + 1_000.0));
        assert_eq!(
            (streaming.state, streaming.state_since),
            (AgentState::Working, step)
        );
        assert_eq!(streaming.tokens.input, 5_000.0);

        let reply = assistant("/p/api-gateway", step, Some(replied), Some("stop"));
        insert(&env, "msg_a4", "ses_api", replied, &reply);
        let done = only(poll(&mut tracker, &env, &procs, replied + 1_000.0));
        assert_eq!(
            (done.state, done.state_since),
            (AgentState::YourTurn, replied)
        );
        assert_eq!(done.tokens.input, 5_100.0);
        assert_eq!(done.model.as_deref(), Some("claude-sonnet-4-5"));

        insert(&env, "msg_a4", "ses_api", replied + 500.0, &reply);
        let touched = only(poll(&mut tracker, &env, &procs, replied + 1_000.0));
        assert_eq!(touched.tokens.input, 5_100.0);
    }

    #[test]
    fn opencode_sessions_hide_their_timeline() {
        let env = home("oc-hidden");
        let procs = opencode("/p/hometop");
        for now in [HOMETOP_UPDATED + 3_000.0, HOMETOP_UPDATED + 60_000.0] {
            let session = only(read(&env, &procs, now));
            assert!(session.timeline_hidden);
            assert!(session.timeline.is_empty());
            assert_eq!(session.doing, None);
            assert_ne!(session.state, AgentState::Approve);
        }
    }

    #[test]
    fn processes_match_the_latest_session_in_their_folder() {
        let env = home("oc-match");
        let mut procs = opencode("/p/hometop");
        procs.procs.push(proc(500, 1, "node", PROC_START));
        procs.cwds.insert(500, PathBuf::from("/p/api-gateway"));
        procs.procs.push(proc(501, 1, "opencode", PROC_START));
        procs.cwds.insert(501, PathBuf::from("/p/nowhere"));
        procs
            .procs
            .push(proc(502, OPENCODE, "opencode", PROC_START + 50.0));
        procs.cwds.insert(502, PathBuf::from("/p/hometop"));
        let sessions = read(&env, &procs, HOMETOP_UPDATED);
        let ids: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        assert_eq!(ids, ["opencode:ses_hometop"]);
    }

    /// OpenCode on Windows as npm runs it (not installed on the PC: the Unix chain with Windows
    /// names): `node.exe …\opencode-ai\bin\opencode` under PowerShell in Rex, starting the native
    /// `opencode.exe`, whose folder Windows may report in another case.
    #[test]
    fn a_windows_session_is_found_under_its_native_process() {
        let env = home("oc-windows");
        let cwd = r"C:\Users\me\proj";
        let at = HOMETOP_UPDATED + 1_000.0;
        insert(
            &env,
            "msg_w1",
            "ses_windows",
            at,
            &assistant(cwd, at, None, None),
        );
        let proc_cwd = if cfg!(windows) {
            r"c:\users\me\proj"
        } else {
            cwd
        };
        let procs = FakeProcesses {
            procs: vec![
                proc(31352, 1, "rex", PROC_START - 60_000.0),
                proc(47952, 31352, "powershell", PROC_START - 30_000.0),
                proc(399, 47952, "node", PROC_START - 500.0),
                proc(OPENCODE, 399, "opencode", PROC_START),
            ],
            cwds: HashMap::from([
                (399, PathBuf::from(proc_cwd)),
                (OPENCODE, PathBuf::from(proc_cwd)),
            ]),
            ..FakeProcesses::default()
        };
        let session = only(read(&env, &procs, at + 1_000.0));
        assert_eq!(session.id, "opencode:ses_windows");
        assert_eq!(session.pid, OPENCODE);
    }

    #[test]
    fn a_new_process_waits_for_a_session_of_its_own() {
        let env = home("oc-new-process");
        let started = API_COMPLETED + 60_000.0;
        let mut procs = opencode("/p/hometop");
        procs.procs[0].start_ms = started;
        let mut tracker = OpencodeTracker::default();
        assert_eq!(poll(&mut tracker, &env, &procs, started + 1_000.0), []);

        let asked = started + 2_000.0;
        insert(
            &env,
            "msg_n1",
            "ses_new",
            asked,
            &assistant("/p/hometop", asked, None, None),
        );
        let session = only(poll(&mut tracker, &env, &procs, asked + 1_000.0));
        assert_eq!(session.id, "opencode:ses_new");
    }

    #[cfg(unix)]
    #[test]
    fn a_session_in_a_symlinked_folder_matches_the_real_folder() {
        let env = home("oc-symlink");
        let real = env.home.join("real");
        fs::create_dir_all(&real).unwrap();
        let link = env.home.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let at = HOMETOP_UPDATED + 1_000.0;
        let link = link.to_str().unwrap();
        insert(
            &env,
            "msg_l1",
            "ses_link",
            at,
            &assistant(link, at, None, None),
        );
        let procs = opencode(canonical(&real).unwrap().to_str().unwrap());
        let session = only(read(&env, &procs, at + 1_000.0));
        assert_eq!(session.id, "opencode:ses_link");
    }

    #[test]
    fn the_tracker_reads_a_db_that_also_holds_credentials() {
        let env = home("oc-credentials");
        let rows: i64 = writable(&env)
            .query_row("SELECT count(*) FROM credential", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 2);

        let mut db = open_read_only(&database_path(&env)).unwrap();
        let tables = db.watch_reads();
        let mut tracker = OpencodeTracker::default();
        tracker.read_from(&db);
        let tables = tables.lock().unwrap().clone();
        assert!(!tables.is_empty());
        assert!(tables.iter().all(|table| table == "message"), "{tables:?}");

        let session = only(poll(
            &mut tracker,
            &env,
            &opencode("/p/api-gateway"),
            API_COMPLETED,
        ));
        assert_eq!(session.id, "opencode:ses_api");
    }

    #[test]
    fn without_an_opencode_process_the_database_is_not_opened() {
        let env = home("oc-no-process");
        fs::remove_file(database_path(&env)).unwrap();
        let mut tracker = OpencodeTracker::default();
        assert!(poll(&mut tracker, &env, &FakeProcesses::default(), API_COMPLETED).is_empty());
        assert!(!database_path(&env).exists());
        assert!(poll(&mut tracker, &env, &opencode("/p/hometop"), API_COMPLETED).is_empty());
    }
}
