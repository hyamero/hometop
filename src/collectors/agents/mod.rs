pub mod classify;
pub mod claude;
pub mod codex;
pub mod common;
pub mod gemini;
pub mod git;
pub mod model;
pub mod opencode;
pub mod servers;
pub mod stop;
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
use servers::{Launches, Own};

pub struct AgentsCollector {
    env: Env,
    procs: Box<dyn ProcessTable + Send>,
    claude: ClaudeTracker,
    codex: CodexTracker,
    opencode: OpencodeTracker,
    gemini: GeminiTracker,
    last_seen: HashMap<String, (ToolId, String)>,
    missed_once: HashMap<String, (ToolId, String)>,
    finished_today: Vec<FinishedSession>,
    launches: Launches,
    own: Own,
}

impl AgentsCollector {
    pub fn new(env: Env, procs: Box<dyn ProcessTable + Send>) -> AgentsCollector {
        AgentsCollector::with_own(env, procs, Own::current())
    }

    pub fn with_own(env: Env, procs: Box<dyn ProcessTable + Send>, own: Own) -> AgentsCollector {
        AgentsCollector {
            env,
            procs,
            claude: ClaudeTracker::default(),
            codex: CodexTracker::default(),
            opencode: OpencodeTracker::default(),
            gemini: GeminiTracker::default(),
            last_seen: HashMap::new(),
            missed_once: HashMap::new(),
            finished_today: Vec::new(),
            launches: Launches::default(),
            own,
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
        for session in &mut sessions {
            session.branch = git::branch(Path::new(&session.cwd));
        }
        self.finish_gone(&sessions, now);
        let seen = sessions
            .iter()
            .map(|session| session.id.clone())
            .chain(self.missed_once.keys().cloned())
            .collect();
        let servers = servers::scan(
            self.procs.as_ref(),
            &list,
            &sessions,
            &seen,
            &self.env.home,
            &self.own,
            &mut self.launches,
        );
        AgentsSnapshot {
            sessions,
            finished_today: self.finished_today.clone(),
            taken_at: now,
            servers,
        }
    }

    fn finish_gone(&mut self, sessions: &[AgentSession], now: f64) {
        let today = local_day(now);
        let current: HashSet<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        let mut gone: Vec<(String, (ToolId, String))> = self
            .missed_once
            .drain()
            .filter(|(id, _)| !current.contains(id.as_str()))
            .collect();
        gone.sort_by(|a, b| a.0.cmp(&b.0));
        self.finished_today.extend(
            gone.into_iter()
                .map(|(id, (tool, project))| FinishedSession {
                    id,
                    tool,
                    project,
                    finished_at: now,
                }),
        );
        self.finished_today.retain(|finished| {
            !current.contains(finished.id.as_str()) && local_day(finished.finished_at) == today
        });
        self.missed_once = self
            .last_seen
            .drain()
            .filter(|(id, _)| !current.contains(id.as_str()))
            .collect();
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
pub(crate) mod testing {
    use std::path::Path;
    use std::time::{Duration, UNIX_EPOCH};

    use crate::collectors::agents::model::AgentSession;
    use crate::core::procinfo::ProcInfo;

    /// `2026-12-11T12:39:15Z`, every fixture session's process start.
    pub const PROC_START: f64 = 1_796_992_755_000.0;

    pub fn claude_proc(pid: u32) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            name: "claude".to_string(),
            start_ms: PROC_START + 400.0,
            ..ProcInfo::default()
        }
    }

    pub fn proc(pid: u32, ppid: u32, name: &str, start_ms: f64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            name: name.to_string(),
            start_ms,
            ..ProcInfo::default()
        }
    }

    pub fn only(sessions: Vec<AgentSession>) -> AgentSession {
        assert_eq!(sessions.len(), 1, "{sessions:#?}");
        sessions.into_iter().next().unwrap()
    }

    pub fn set_mtime(path: &Path, ms: f64) {
        let file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(ms as u64))
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::LaunchedBy;
    use crate::collectors::agents::testing::{PROC_START, claude_proc};
    use crate::core::procinfo::{Bind, FakeProcesses, Listener, ProcInfo};
    use crate::core::test_dir;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
        let cwd = serde_json::to_string(cwd).unwrap();
        let file = format!(
            r#"{{"pid":{pid},"sessionId":"s{pid}","cwd":{cwd},"startedAt":{},"procStart":"Fri Dec 11 12:39:15 2026","status":"idle"}}"#,
            PROC_START + 600.0
        );
        fs::write(env.home.join(format!(".claude/sessions/{pid}.json")), file).unwrap();
    }

    /// A fake process table tests change between runs, counting its listings.
    struct Shared(Arc<std::sync::Mutex<FakeProcesses>>, Arc<AtomicUsize>);

    impl ProcessTable for Shared {
        fn list(&self) -> Vec<ProcInfo> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.lock().unwrap().list()
        }
        fn path(&self, pid: u32) -> Option<PathBuf> {
            self.0.lock().unwrap().path(pid)
        }
        fn args(&self, pid: u32) -> Vec<String> {
            self.0.lock().unwrap().args(pid)
        }
        fn cwd(&self, pid: u32) -> Option<PathBuf> {
            self.0.lock().unwrap().cwd(pid)
        }
        fn open_files(&self, pid: u32) -> Vec<PathBuf> {
            self.0.lock().unwrap().open_files(pid)
        }
        fn listening(&self, pid: u32) -> Vec<Listener> {
            self.0.lock().unwrap().listening(pid)
        }
    }

    fn shared_fake(
        fake: FakeProcesses,
    ) -> (
        Shared,
        Arc<std::sync::Mutex<FakeProcesses>>,
        Arc<AtomicUsize>,
    ) {
        let fake = Arc::new(std::sync::Mutex::new(fake));
        let calls = Arc::new(AtomicUsize::new(0));
        (Shared(Arc::clone(&fake), Arc::clone(&calls)), fake, calls)
    }

    fn shared(
        procs: &[ProcInfo],
    ) -> (
        Shared,
        Arc<std::sync::Mutex<FakeProcesses>>,
        Arc<AtomicUsize>,
    ) {
        shared_fake(FakeProcesses {
            procs: procs.to_vec(),
            ..FakeProcesses::default()
        })
    }

    const OWN: Own = Own {
        pid: 9000,
        pgid: 9000,
        uid: 501,
    };

    fn node_server(fake: &mut FakeProcesses, pid: u32, ppid: u32) {
        fake.procs.push(ProcInfo {
            pid,
            ppid,
            pgid: pid,
            uid: OWN.uid,
            name: "node".to_string(),
            start_ms: PROC_START + 500.0,
        });
        fake.paths.insert(pid, PathBuf::from("/usr/local/bin/node"));
        fake.args
            .insert(pid, vec!["node".to_string(), "/x/server.js".to_string()]);
        fake.listeners.insert(
            pid,
            vec![Listener {
                port: 3000,
                bind: Bind::Loopback,
            }],
        );
    }

    fn folder(env: &Env, path: &str) -> String {
        let dir = env.home.join(path);
        fs::create_dir_all(&dir).unwrap();
        dir.display().to_string()
    }

    #[test]
    fn a_session_that_ends_is_finished_today() {
        let env = home("agents-ends");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let (table, list, _) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        let first = collector.run(PROC_START + 60_000.0);
        assert_eq!(first.sessions.len(), 1);
        assert!(first.finished_today.is_empty());
        list.lock().unwrap().procs.clear();
        assert!(
            collector
                .run(PROC_START + 62_000.0)
                .finished_today
                .is_empty()
        );
        let second = collector.run(PROC_START + 64_000.0);
        assert!(second.sessions.is_empty());
        assert_eq!(second.finished_today.len(), 1);
        let done = &second.finished_today[0];
        assert_eq!(done.id, "claude:s101");
        assert_eq!(done.project, "hometop");
        assert_eq!(done.finished_at, PROC_START + 64_000.0);
        let third = collector.run(PROC_START + 66_000.0);
        assert_eq!(third.finished_today, second.finished_today);
    }

    #[test]
    fn one_missed_run_is_not_the_end_of_a_session() {
        let env = home("agents-blip");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let (table, list, _) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        let alive = list.lock().unwrap().procs.clone();
        list.lock().unwrap().procs.clear();
        collector.run(PROC_START + 62_000.0);
        list.lock().unwrap().procs = alive.clone();
        let back = collector.run(PROC_START + 64_000.0);
        assert_eq!(back.sessions.len(), 1);
        assert!(back.finished_today.is_empty());
        list.lock().unwrap().procs.clear();
        collector.run(PROC_START + 66_000.0);
        assert!(
            collector
                .run(PROC_START + 68_000.0)
                .finished_today
                .iter()
                .any(|done| done.id == "claude:s101")
        );
        list.lock().unwrap().procs = alive;
        collector.run(PROC_START + 70_000.0);
        list.lock().unwrap().procs.clear();
        collector.run(PROC_START + 72_000.0);
        let last = collector.run(PROC_START + 74_000.0);
        assert_eq!(last.finished_today.len(), 1);
    }

    #[test]
    fn sessions_that_end_together_are_listed_by_id() {
        let env = home("agents-order");
        for (pid, name) in [(103, "c"), (101, "a"), (102, "b")] {
            let cwd = folder(&env, &format!("p/{name}"));
            claude_session(&env, pid, &cwd);
        }
        let (table, list, _) = shared(&[claude_proc(101), claude_proc(102), claude_proc(103)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        list.lock().unwrap().procs.clear();
        collector.run(PROC_START + 62_000.0);
        let ids: Vec<String> = collector
            .run(PROC_START + 64_000.0)
            .finished_today
            .into_iter()
            .map(|done| done.id)
            .collect();
        assert_eq!(ids, ["claude:s101", "claude:s102", "claude:s103"]);
    }

    #[test]
    fn finished_sessions_are_dropped_at_midnight() {
        let env = home("agents-midnight");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let (table, list, _) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        list.lock().unwrap().procs.clear();
        collector.run(PROC_START + 62_000.0);
        assert_eq!(collector.run(PROC_START + 64_000.0).finished_today.len(), 1);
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
        let api = folder(&env, "work/api/web");
        let shop = folder(&env, "work/shop/web");
        let own = folder(&env, "work/hometop");
        claude_session(&env, 101, &api);
        claude_session(&env, 102, &shop);
        claude_session(&env, 103, &own);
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
    fn sessions_follow_their_branch() {
        let env = home("agents-branch");
        let repo = folder(&env, "repo");
        let head = env.home.join("repo/.git/HEAD");
        fs::create_dir_all(head.parent().unwrap()).unwrap();
        fs::write(&head, "ref: refs/heads/main\n").unwrap();
        claude_session(&env, 101, &repo);
        let table = FakeProcesses {
            procs: vec![claude_proc(101)],
            ..FakeProcesses::default()
        };
        let mut collector = AgentsCollector::new(env, Box::new(table));
        let sessions = collector.run(PROC_START + 60_000.0).sessions;
        assert_eq!(sessions[0].branch.as_deref(), Some("main"));
        fs::write(&head, "ref: refs/heads/other\n").unwrap();
        let sessions = collector.run(PROC_START + 62_000.0).sessions;
        assert_eq!(sessions[0].branch.as_deref(), Some("other"));
    }

    #[test]
    fn one_process_listing_per_run() {
        let env = home("agents-listing");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let (table, _, calls) = shared(&[claude_proc(101)]);
        let mut collector = AgentsCollector::new(env, Box::new(table));
        collector.run(PROC_START + 60_000.0);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        collector.run(PROC_START + 62_000.0);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn the_launch_memory_survives_between_runs() {
        let env = home("agents-launch-memory");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let mut fake = FakeProcesses::default();
        fake.procs.push(claude_proc(101));
        node_server(&mut fake, 300, 101);
        let (table, shared, _) = shared_fake(fake);
        let mut collector = AgentsCollector::with_own(env, Box::new(table), OWN);
        let first = collector.run(PROC_START + 60_000.0);
        assert!(matches!(
            first.servers[0].launched_by,
            LaunchedBy::Agent { .. }
        ));
        {
            let mut fake = shared.lock().unwrap();
            fake.procs.retain(|proc| proc.pid != 101);
            fake.procs.iter_mut().for_each(|proc| proc.ppid = 1);
        }
        collector.run(PROC_START + 62_000.0);
        let third = collector.run(PROC_START + 64_000.0);
        assert!(matches!(
            third.servers[0].launched_by,
            LaunchedBy::AgentEnded { .. }
        ));
    }

    #[test]
    fn a_session_missing_one_run_keeps_its_servers_linked() {
        let env = home("agents-launch-blip");
        let cwd = folder(&env, "p/hometop");
        claude_session(&env, 101, &cwd);
        let mut fake = FakeProcesses::default();
        fake.procs.push(claude_proc(101));
        node_server(&mut fake, 300, 101);
        let (table, shared, _) = shared_fake(fake);
        let mut collector = AgentsCollector::with_own(env, Box::new(table), OWN);
        collector.run(PROC_START + 60_000.0);
        let agent = shared.lock().unwrap().procs[0].clone();
        {
            let mut fake = shared.lock().unwrap();
            fake.procs.retain(|proc| proc.pid != 101);
            fake.procs.iter_mut().for_each(|proc| proc.ppid = 1);
        }
        let blip = collector.run(PROC_START + 62_000.0);
        assert!(blip.sessions.is_empty());
        assert_eq!(
            blip.servers[0].launched_by,
            LaunchedBy::Agent {
                session: "claude:s101".into(),
                tool: ToolId::Claude
            }
        );
        assert!(!blip.servers[0].stale);
        shared.lock().unwrap().procs.insert(0, agent);
        let back = collector.run(PROC_START + 64_000.0);
        assert!(matches!(
            back.servers[0].launched_by,
            LaunchedBy::Agent { .. }
        ));
        shared.lock().unwrap().procs.retain(|proc| proc.pid != 101);
        collector.run(PROC_START + 66_000.0);
        let ended = collector.run(PROC_START + 68_000.0);
        assert!(matches!(
            ended.servers[0].launched_by,
            LaunchedBy::AgentEnded { .. }
        ));
    }
}
