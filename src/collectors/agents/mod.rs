pub mod classify;
pub mod claude;
pub mod codex;
pub mod common;
pub mod gemini;
pub mod git;
pub mod model;
pub mod opencode;
pub mod tail;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::core::paths::Env;
use crate::core::procinfo::ProcessTable;
use crate::core::time::local_day;
use crate::core::types::ToolId;
use claude::ClaudeTracker;
use codex::CodexTracker;
use common::project_name;
use gemini::GeminiTracker;
use model::{AgentSession, AgentsSnapshot, FinishedSession};
use opencode::OpencodeTracker;

pub struct AgentsCollector {
    env: Env,
    procs: Box<dyn ProcessTable + Send>,
    claude: ClaudeTracker,
    codex: CodexTracker,
    opencode: OpencodeTracker,
    gemini: GeminiTracker,
    branches: HashMap<String, Option<String>>,
    last_seen: HashMap<String, (ToolId, String)>,
    finished_today: Vec<FinishedSession>,
}

impl AgentsCollector {
    pub fn new(env: Env, procs: Box<dyn ProcessTable + Send>) -> AgentsCollector {
        AgentsCollector {
            env,
            procs,
            claude: ClaudeTracker::default(),
            codex: CodexTracker::default(),
            opencode: OpencodeTracker::default(),
            gemini: GeminiTracker::default(),
            branches: HashMap::new(),
            last_seen: HashMap::new(),
            finished_today: Vec::new(),
        }
    }

    pub fn run(&mut self, now: f64) -> AgentsSnapshot {
        let list = self.procs.list();
        let procs = self.procs.as_ref();
        let mut sessions = self.claude.sessions(&self.env, procs, &list, now);
        sessions.extend(self.codex.sessions(&self.env, procs, &list, now));
        sessions.extend(self.opencode.sessions(&self.env, procs, &list, now));
        sessions.extend(self.gemini.sessions(&self.env, procs, &list, now));
        name_projects(&mut sessions);
        self.attach_branches(&mut sessions);
        self.finish_gone(&sessions, now);
        AgentsSnapshot {
            sessions,
            finished_today: self.finished_today.clone(),
            taken_at: now,
        }
    }

    fn attach_branches(&mut self, sessions: &mut [AgentSession]) {
        let ids: HashSet<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        self.branches.retain(|id, _| ids.contains(id.as_str()));
        for session in sessions {
            session.branch = self
                .branches
                .entry(session.id.clone())
                .or_insert_with(|| git::branch(Path::new(&session.cwd)))
                .clone();
        }
    }

    fn finish_gone(&mut self, sessions: &[AgentSession], now: f64) {
        let today = local_day(now);
        let current: HashSet<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        for (id, (tool, project)) in &self.last_seen {
            if !current.contains(id.as_str()) {
                self.finished_today.push(FinishedSession {
                    id: id.clone(),
                    tool: *tool,
                    project: project.clone(),
                    finished_at: now,
                });
            }
        }
        self.finished_today.retain(|finished| {
            !current.contains(finished.id.as_str()) && local_day(finished.finished_at) == today
        });
        self.last_seen = sessions
            .iter()
            .map(|session| (session.id.clone(), (session.tool, session.project.clone())))
            .collect();
    }
}

/// A folder name two sessions in different folders share is shown with its parent.
fn name_projects(sessions: &mut [AgentSession]) {
    let mut folders: HashMap<String, HashSet<String>> = HashMap::new();
    for session in sessions.iter() {
        folders
            .entry(session.project.clone())
            .or_default()
            .insert(session.cwd.clone());
    }
    for session in sessions {
        if folders[&session.project].len() > 1 {
            session.project = with_parent(&session.cwd);
        }
    }
}

fn with_parent(cwd: &str) -> String {
    let path = Path::new(cwd);
    match path.parent().filter(|parent| parent.file_name().is_some()) {
        Some(parent) => format!(
            "{}/{}",
            project_name(&parent.to_string_lossy()),
            project_name(cwd)
        ),
        None => project_name(cwd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::procinfo::{FakeProcesses, ProcInfo};
    use crate::core::test_dir;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const PROC_START: f64 = 1_796_992_755_000.0;
    const DAY_MS: f64 = 86_400_000.0;

    fn home(tag: &str) -> Env {
        let dir = test_dir(tag);
        fs::create_dir_all(dir.join(".claude/sessions")).unwrap();
        Env {
            home: dir.clone(),
            path: String::new(),
            cache_home: dir.join(".cache"),
            data_home: dir.join(".local/share"),
            vars: HashMap::new(),
        }
    }

    fn claude_session(env: &Env, pid: u32, cwd: &str) {
        let file = format!(
            r#"{{"pid":{pid},"sessionId":"s{pid}","cwd":"{cwd}","startedAt":{},"procStart":"Fri Dec 11 12:39:15 2026","status":"idle"}}"#,
            PROC_START + 600.0
        );
        fs::write(env.home.join(format!(".claude/sessions/{pid}.json")), file).unwrap();
    }

    fn claude_proc(pid: u32) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            name: "claude".to_string(),
            start_ms: PROC_START + 400.0,
        }
    }

    struct Shared(Arc<std::sync::Mutex<Vec<ProcInfo>>>, Arc<AtomicUsize>);

    impl ProcessTable for Shared {
        fn list(&self) -> Vec<ProcInfo> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.lock().unwrap().clone()
        }
        fn path(&self, _: u32) -> Option<PathBuf> {
            None
        }
        fn args(&self, _: u32) -> Vec<String> {
            Vec::new()
        }
        fn cwd(&self, _: u32) -> Option<PathBuf> {
            None
        }
        fn open_files(&self, _: u32) -> Vec<PathBuf> {
            Vec::new()
        }
    }

    fn shared(
        procs: &[ProcInfo],
    ) -> (
        Shared,
        Arc<std::sync::Mutex<Vec<ProcInfo>>>,
        Arc<AtomicUsize>,
    ) {
        let list = Arc::new(std::sync::Mutex::new(procs.to_vec()));
        let calls = Arc::new(AtomicUsize::new(0));
        (Shared(Arc::clone(&list), Arc::clone(&calls)), list, calls)
    }

    #[test]
    fn a_session_that_ends_is_finished_today() {
        let env = home("agents-ends");
        claude_session(&env, 101, "/p/hometop");
        let (table, list, _) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        let first = collector.run(PROC_START + 60_000.0);
        assert_eq!(first.sessions.len(), 1);
        assert!(first.finished_today.is_empty());
        list.lock().unwrap().clear();
        let second = collector.run(PROC_START + 62_000.0);
        assert!(second.sessions.is_empty());
        assert_eq!(second.finished_today.len(), 1);
        let done = &second.finished_today[0];
        assert_eq!(done.id, "claude:s101");
        assert_eq!(done.project, "hometop");
        assert_eq!(done.finished_at, PROC_START + 62_000.0);
        let third = collector.run(PROC_START + 64_000.0);
        assert_eq!(third.finished_today, second.finished_today);
    }

    #[test]
    fn finished_sessions_are_dropped_at_midnight() {
        let env = home("agents-midnight");
        claude_session(&env, 101, "/p/hometop");
        let (table, list, _) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        list.lock().unwrap().clear();
        assert_eq!(collector.run(PROC_START + 62_000.0).finished_today.len(), 1);
        assert!(
            collector
                .run(PROC_START + 2.0 * DAY_MS)
                .finished_today
                .is_empty()
        );
    }

    #[test]
    fn two_sessions_in_same_named_folders_show_their_parent() {
        let env = home("agents-projects");
        claude_session(&env, 101, "/work/api/web");
        claude_session(&env, 102, "/work/shop/web");
        claude_session(&env, 103, "/work/hometop");
        let table = FakeProcesses {
            procs: vec![claude_proc(101), claude_proc(102), claude_proc(103)],
            ..FakeProcesses::default()
        };
        let mut collector = AgentsCollector::new(env, Box::new(table));
        let mut projects: Vec<String> = collector
            .run(PROC_START + 60_000.0)
            .sessions
            .into_iter()
            .map(|session| session.project)
            .collect();
        projects.sort();
        assert_eq!(projects, ["api/web", "hometop", "shop/web"]);
    }

    #[test]
    fn sessions_carry_their_branch() {
        let env = home("agents-branch");
        let repo = env.home.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        claude_session(&env, 101, &repo.display().to_string());
        let table = FakeProcesses {
            procs: vec![claude_proc(101)],
            ..FakeProcesses::default()
        };
        let mut collector = AgentsCollector::new(env, Box::new(table));
        let sessions = collector.run(PROC_START + 60_000.0).sessions;
        assert_eq!(sessions[0].branch.as_deref(), Some("main"));
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
        let sessions = collector.run(PROC_START + 62_000.0).sessions;
        assert_eq!(sessions[0].branch.as_deref(), Some("main"));
    }

    #[test]
    fn one_process_listing_per_run() {
        let env = home("agents-listing");
        claude_session(&env, 101, "/p/hometop");
        let (table, _, calls) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        collector.run(PROC_START + 62_000.0);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }
}
