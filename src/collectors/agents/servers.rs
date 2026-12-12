use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::common::project_name;
use super::git;
use super::model::{AgentSession, DevServer, LaunchedBy, StopTarget};
use crate::core::procinfo::{Bind, ProcInfo, ProcessTable};
use crate::core::types::ToolId;
use crate::ui::text::printable;

const SYSTEM_PREFIXES: [&str; 4] = ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/"];
const AGENT_CLIS: [&str; 4] = ["claude", "codex", "opencode", "gemini"];
const SHELLS: [&str; 8] = ["sh", "bash", "zsh", "fish", "dash", "nu", "tcsh", "ksh"];
const TERMINAL_HOSTS: [&str; 5] = ["tmux", "screen", "zellij", "sshd", "login"];
const RUNTIMES: [&str; 5] = ["node", "bun", "deno", "ruby", "php"];
const APP_MARKER: &str = ".app/Contents/";
const DOCKER_MARKER: &str = "/Docker.app/";
const ELSEWHERE: &str = "its group is led elsewhere";

/// The ids hometop signals around: its own process, group and user.
pub struct Own {
    pub pid: u32,
    pub pgid: u32,
    pub uid: u32,
}

impl Own {
    pub fn current() -> Own {
        // SAFETY: these calls take no arguments and cannot fail.
        unsafe {
            Own {
                pid: libc::getpid() as u32,
                pgid: libc::getpgrp() as u32,
                uid: libc::getuid(),
            }
        }
    }
}

/// Servers seen under an agent, by process and start, with that agent's session id, tool and
/// the name to show once it has ended.
#[derive(Default)]
pub struct Launches(HashMap<(u32, i64), (String, ToolId, String)>);

pub fn scan(
    procs: &dyn ProcessTable,
    list: &[ProcInfo],
    sessions: &[AgentSession],
    home: &Path,
    own: &Own,
    launches: &mut Launches,
) -> Vec<DevServer> {
    let alive: HashSet<(u32, i64)> = list.iter().map(launch_key).collect();
    launches.0.retain(|key, _| alive.contains(key));
    let table = Table::of(list);
    let agent_pids: HashSet<u32> = sessions.iter().map(|session| session.pid).collect();

    let mut servers = Vec::new();
    for proc in list {
        if proc.uid != own.uid || proc.pid == own.pid || agent_pids.contains(&proc.pid) {
            continue;
        }
        let Some(exe) = procs.path(proc.pid) else {
            continue;
        };
        if is_hidden(&exe, home) {
            continue;
        }
        let listeners = procs.listening(proc.pid);
        if listeners.is_empty() {
            continue;
        }
        let cwd = procs.cwd(proc.pid).unwrap_or_default();
        let root = git::root(&cwd);
        let project = project_name(&root.as_deref().unwrap_or(&cwd).to_string_lossy());
        let branch = git::branch(&cwd);
        let cwd = cwd.to_string_lossy().into_owned();
        let base = DevServer {
            pid: proc.pid,
            start_ms: proc.start_ms,
            pgid: proc.pgid,
            name: String::new(),
            args: Vec::new(),
            ports: Vec::new(),
            bind: Bind::Loopback,
            cwd,
            project,
            branch,
            launched_by: LaunchedBy::Docker,
            stale: false,
            stop: StopTarget::Never,
        };

        if is_docker(&exe) {
            servers.extend(listeners.into_iter().map(|listener| DevServer {
                name: "docker".into(),
                ports: vec![listener.port],
                bind: listener.bind,
                ..base.clone()
            }));
            continue;
        }

        let args = procs.args(proc.pid);
        let mut ports: Vec<u16> = listeners.iter().map(|listener| listener.port).collect();
        ports.sort_unstable();
        let bind = listeners
            .into_iter()
            .map(|listener| listener.bind)
            .max_by_key(reach)
            .unwrap_or(Bind::Loopback);
        let launched_by = launched_by(procs, &table.by_pid, proc, sessions, launches);
        let stale = match launched_by {
            LaunchedBy::AgentEnded { .. } => true,
            LaunchedBy::Orphaned => git::root(Path::new(&base.cwd)).is_some(),
            _ => false,
        };
        servers.push(DevServer {
            name: server_name(&exe, &args),
            args,
            ports,
            bind,
            launched_by,
            stale,
            stop: stop_in(procs, &table, proc.pid, &agent_pids, home, own),
            ..base
        });
    }
    servers
}

fn reach(bind: &Bind) -> u8 {
    match bind {
        Bind::Loopback => 0,
        Bind::Other(_) => 1,
        Bind::All => 2,
    }
}

fn launch_key(proc: &ProcInfo) -> (u32, i64) {
    (proc.pid, proc.start_ms as i64)
}

fn is_docker(exe: &Path) -> bool {
    exe.to_string_lossy().contains(DOCKER_MARKER)
}

fn in_app_bundle(exe: &Path) -> bool {
    exe.to_string_lossy().contains(APP_MARKER)
}

fn is_agent_cli(exe: &Path, home: &Path) -> bool {
    let named = exe
        .file_name()
        .is_some_and(|name| AGENT_CLIS.iter().any(|cli| name == *cli));
    named || exe.starts_with(home.join(".local/share/claude/versions"))
}

fn is_hidden(exe: &Path, home: &Path) -> bool {
    let text = exe.to_string_lossy();
    SYSTEM_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
        || (in_app_bundle(exe) && !is_docker(exe))
        || is_agent_cli(exe, home)
}

/// The processes above `proc`, nearest first, up to pid 1, a process not listed, or a loop.
fn ancestors<'a>(by_pid: &HashMap<u32, &'a ProcInfo>, proc: &ProcInfo) -> Vec<&'a ProcInfo> {
    let mut seen = HashSet::from([proc.pid]);
    let mut chain = Vec::new();
    let mut next = proc.ppid;
    while next > 1 && seen.insert(next) {
        let Some(&parent) = by_pid.get(&next) else {
            break;
        };
        chain.push(parent);
        next = parent.ppid;
    }
    chain
}

fn launched_by(
    procs: &dyn ProcessTable,
    by_pid: &HashMap<u32, &ProcInfo>,
    server: &ProcInfo,
    sessions: &[AgentSession],
    launches: &mut Launches,
) -> LaunchedBy {
    let chain = ancestors(by_pid, server);
    let key = launch_key(server);
    let owner = chain
        .iter()
        .find_map(|ancestor| sessions.iter().find(|session| session.pid == ancestor.pid));
    if let Some(session) = owner {
        let shown = session
            .title
            .clone()
            .unwrap_or_else(|| session.project.clone());
        launches
            .0
            .insert(key, (session.id.clone(), session.tool, shown));
        return LaunchedBy::Agent {
            session: session.id.clone(),
            tool: session.tool,
        };
    }
    if let Some((id, tool, name)) = launches.0.get(&key) {
        return if sessions.iter().any(|session| &session.id == id) {
            LaunchedBy::Agent {
                session: id.clone(),
                tool: *tool,
            }
        } else {
            LaunchedBy::AgentEnded { name: name.clone() }
        };
    }
    let in_terminal = chain.iter().any(|ancestor| {
        is_shell(ancestor)
            || TERMINAL_HOSTS.contains(&ancestor.name.as_str())
            || procs
                .path(ancestor.pid)
                .is_some_and(|exe| in_app_bundle(&exe))
    });
    if in_terminal {
        LaunchedBy::Terminal
    } else {
        LaunchedBy::Orphaned
    }
}

fn is_shell(proc: &ProcInfo) -> bool {
    SHELLS.contains(&proc.name.as_str())
}

/// The listed processes by pid, and by process group with each group's members in pid order.
struct Table<'a> {
    by_pid: HashMap<u32, &'a ProcInfo>,
    groups: HashMap<u32, Vec<&'a ProcInfo>>,
}

impl<'a> Table<'a> {
    fn of(list: &'a [ProcInfo]) -> Table<'a> {
        let mut groups: HashMap<u32, Vec<&ProcInfo>> = HashMap::new();
        for proc in list {
            groups.entry(proc.pgid).or_default().push(proc);
        }
        groups
            .values_mut()
            .for_each(|members| members.sort_by_key(|proc| proc.pid));
        Table {
            by_pid: list.iter().map(|proc| (proc.pid, proc)).collect(),
            groups,
        }
    }
}

/// What stopping `server` would signal: its whole process group when that group is only the
/// job the server belongs to, else just the server.
pub fn stop_target(
    procs: &dyn ProcessTable,
    list: &[ProcInfo],
    server: u32,
    agent_pids: &HashSet<u32>,
    home: &Path,
    own: &Own,
) -> StopTarget {
    stop_in(procs, &Table::of(list), server, agent_pids, home, own)
}

fn stop_in(
    procs: &dyn ProcessTable,
    table: &Table,
    server: u32,
    agent_pids: &HashSet<u32>,
    home: &Path,
    own: &Own,
) -> StopTarget {
    let process = |reason: &str| StopTarget::Process {
        reason: reason.into(),
    };
    let Some(&target) = table.by_pid.get(&server) else {
        return process(ELSEWHERE);
    };
    if procs.path(server).is_some_and(|exe| is_docker(&exe)) {
        return StopTarget::Never;
    }
    let pgid = target.pgid;
    if pgid <= 1 {
        return process(ELSEWHERE);
    }
    if pgid == own.pgid {
        return process("its group holds hometop");
    }

    let members = table.groups.get(&pgid).map_or(&[][..], Vec::as_slice);
    for member in members {
        if member.pid == own.pid {
            return process("its group holds hometop");
        }
        if is_shell(member) {
            return process("its group holds a shell");
        }
        if agent_pids.contains(&member.pid) {
            return process("its group holds an agent");
        }
    }
    let mut names = Vec::new();
    let mut unreadable = false;
    for member in members {
        let Some(exe) = procs.path(member.pid) else {
            unreadable = true;
            continue;
        };
        if is_agent_cli(&exe, home) {
            return process("its group holds an agent");
        }
        if in_app_bundle(&exe) {
            return process("its group holds an app");
        }
        names.push(server_name(&exe, &procs.args(member.pid)));
    }
    if unreadable {
        return process("its group holds a process hometop can't read");
    }

    let led_by_server_or_ancestor = pgid == server
        || ancestors(&table.by_pid, target)
            .iter()
            .any(|ancestor| ancestor.pid == pgid);
    let leader_listed = members.iter().any(|member| member.pid == pgid);
    if !(led_by_server_or_ancestor && leader_listed) {
        return process(ELSEWHERE);
    }
    StopTarget::Job { pgid, names }
}

/// A short, recognisable name: the tool a runtime runs (`next dev`, `vite`) or the program.
pub fn server_name(exe: &Path, args: &[String]) -> String {
    let file = exe
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let rest = args.get(1..).unwrap_or_default();
    let is_python = file.starts_with("python");
    let (name, after) = if is_python && let Some(at) = rest.iter().position(|arg| arg == "-m") {
        match rest.get(at + 1) {
            Some(module) => (module.clone(), at + 2),
            None => (file, rest.len()),
        }
    } else if is_python || RUNTIMES.contains(&file.as_str()) {
        match rest.iter().position(|arg| !arg.starts_with('-')) {
            Some(at) => (script_name(&rest[at]), at + 1),
            None => (file, rest.len()),
        }
    } else {
        (file, 0)
    };
    let subcommand = rest.get(after).filter(|arg| is_subcommand(arg));
    let full = match subcommand {
        Some(arg) => format!("{name} {arg}"),
        None => name,
    };
    printable(&full).into_owned()
}

fn script_name(script: &str) -> String {
    match script.rsplit_once("node_modules/") {
        Some((_, inside)) => package_of(inside),
        None => script.rsplit('/').next().unwrap_or(script).to_string(),
    }
}

fn package_of(inside: &str) -> String {
    let mut parts = inside.split('/');
    let first = parts.next().unwrap_or_default();
    let second = parts.next().unwrap_or_default();
    if first == ".bin" {
        second.to_string()
    } else if first.starts_with('@') {
        format!("{first}/{second}")
    } else {
        first.to_string()
    }
}

fn is_subcommand(arg: &str) -> bool {
    let mut chars = arg.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == ':' || ch == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::AgentState;
    use crate::core::procinfo::{Bind, FakeProcesses, Listener};
    use crate::core::test_dir;
    use std::fs;
    use std::path::PathBuf;

    const HOME: &str = "/home/test";
    const OWN: Own = Own {
        pid: 9000,
        pgid: 9000,
        uid: 501,
    };

    fn home() -> PathBuf {
        PathBuf::from(HOME)
    }

    fn add(fake: &mut FakeProcesses, pid: u32, ppid: u32, pgid: u32, exe: &str, args: &[&str]) {
        let name = exe.rsplit('/').next().unwrap().to_string();
        fake.procs.push(ProcInfo {
            pid,
            ppid,
            pgid,
            uid: 501,
            name,
            start_ms: pid as f64 * 10.0,
        });
        fake.paths.insert(pid, PathBuf::from(exe));
        fake.args
            .insert(pid, args.iter().map(|arg| arg.to_string()).collect());
    }

    fn listen(fake: &mut FakeProcesses, pid: u32, ports: &[u16]) {
        let listeners = ports
            .iter()
            .map(|&port| Listener {
                port,
                bind: Bind::Loopback,
            })
            .collect();
        fake.listeners.insert(pid, listeners);
    }

    fn session(pid: u32, title: Option<&str>) -> AgentSession {
        AgentSession {
            id: format!("claude:s{pid}"),
            tool: ToolId::Claude,
            project: "proj".into(),
            cwd: "/".into(),
            branch: None,
            title: title.map(String::from),
            model: None,
            state: AgentState::Idle,
            state_since: 0.0,
            doing: None,
            context: None,
            tokens: Default::default(),
            cost: None,
            started_at: 0.0,
            timeline: Vec::new(),
            timeline_hidden: false,
            pid,
            start_ms: pid as f64 * 10.0,
        }
    }

    fn run(
        fake: &FakeProcesses,
        sessions: &[AgentSession],
        launches: &mut Launches,
    ) -> Vec<DevServer> {
        scan(fake, &fake.procs, sessions, &home(), &OWN, launches)
    }

    fn scan_once(fake: &FakeProcesses, sessions: &[AgentSession]) -> Vec<DevServer> {
        run(fake, sessions, &mut Launches::default())
    }

    fn agents(sessions: &[AgentSession]) -> HashSet<u32> {
        sessions.iter().map(|session| session.pid).collect()
    }

    fn stop(fake: &FakeProcesses, server: u32, sessions: &[AgentSession]) -> StopTarget {
        stop_target(fake, &fake.procs, server, &agents(sessions), &home(), &OWN)
    }

    fn process(reason: &str) -> StopTarget {
        StopTarget::Process {
            reason: reason.into(),
        }
    }

    #[test]
    fn system_services_apps_and_agents_are_hidden() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 10, 1, 10, "/usr/libexec/rapportd", &["rapportd"]);
        add(
            &mut fake,
            11,
            1,
            11,
            "/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter",
            &["ControlCenter"],
        );
        add(
            &mut fake,
            12,
            1,
            12,
            "/Applications/Spotify.app/Contents/MacOS/Spotify",
            &["Spotify"],
        );
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(
            &mut fake,
            13,
            1,
            13,
            "/home/test/.local/share/claude/versions/2.1.340",
            &["claude"],
        );
        for pid in [10, 11, 12, 13, 100] {
            listen(&mut fake, pid, &[5000 + pid as u16]);
        }
        assert!(scan_once(&fake, &[session(100, None)]).is_empty());
    }

    #[test]
    fn docker_gets_a_row_per_port_and_is_never_stoppable() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            50,
            1,
            50,
            "/Applications/Docker.app/Contents/MacOS/com.docker.backend",
            &["backend"],
        );
        listen(&mut fake, 50, &[54321, 54322]);
        let servers = scan_once(&fake, &[]);
        assert_eq!(servers.len(), 2);
        for (server, port) in servers.iter().zip([54321, 54322]) {
            assert_eq!(server.name, "docker");
            assert_eq!(server.ports, vec![port]);
            assert_eq!(server.stop, StopTarget::Never);
            assert_eq!(server.launched_by, LaunchedBy::Docker);
            assert!(!server.stale);
        }
    }

    #[test]
    fn server_name_reads_runtimes_and_tools() {
        let name = |exe: &str, args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            server_name(Path::new(exe), &args)
        };
        let node = "/usr/local/bin/node";
        assert_eq!(
            name(node, &["node", "/x/node_modules/next/dist/bin/next", "dev"]),
            "next dev"
        );
        assert_eq!(name(node, &["node", "/x/node_modules/.bin/vite"]), "vite");
        assert_eq!(
            name(
                "/usr/bin/python3",
                &["python3", "-m", "http.server", "8080"]
            ),
            "http.server"
        );
        assert_eq!(
            name("/opt/homebrew/bin/hugo", &["hugo", "server"]),
            "hugo server"
        );
        assert_eq!(
            name(node, &["node", "/x/node_modules/@scope/cli/bin.js"]),
            "@scope/cli"
        );
        assert_eq!(
            name(node, &["node", "--inspect", "/x/app/server.js"]),
            "server.js"
        );
        assert_eq!(name(node, &["node"]), "node");
        assert_eq!(name(node, &["node", "/x/server.js", "8080"]), "server.js");
    }

    #[test]
    fn a_server_under_an_agent_is_linked_to_it() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(&mut fake, 101, 100, 100, "/bin/zsh", &["zsh"]);
        add(
            &mut fake,
            102,
            101,
            102,
            "/usr/local/bin/node",
            &["node", "/x/server.js"],
        );
        listen(&mut fake, 102, &[3000]);
        let servers = scan_once(&fake, &[session(100, None)]);
        assert_eq!(servers.len(), 1);
        assert_eq!(
            servers[0].launched_by,
            LaunchedBy::Agent {
                session: "claude:s100".into(),
                tool: ToolId::Claude
            }
        );
        assert!(!servers[0].stale);
    }

    #[test]
    fn a_server_outliving_its_agent_is_stale() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(
            &mut fake,
            102,
            100,
            102,
            "/usr/local/bin/node",
            &["node", "/x/server.js"],
        );
        listen(&mut fake, 102, &[3000]);
        let mut launches = Launches::default();
        run(&fake, &[session(100, Some("Fix login"))], &mut launches);

        fake.procs.retain(|proc| proc.pid != 100);
        fake.procs.iter_mut().for_each(|proc| proc.ppid = 1);
        let servers = run(&fake, &[], &mut launches);
        assert_eq!(
            servers[0].launched_by,
            LaunchedBy::AgentEnded {
                name: "Fix login".into()
            }
        );
        assert!(servers[0].stale);
    }

    #[test]
    fn launch_records_are_dropped_with_their_process() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(
            &mut fake,
            102,
            100,
            102,
            "/usr/local/bin/node",
            &["node", "/x/server.js"],
        );
        listen(&mut fake, 102, &[3000]);
        let mut launches = Launches::default();
        run(&fake, &[session(100, None)], &mut launches);
        assert_eq!(launches.0.len(), 1);
        fake.procs.retain(|proc| proc.pid != 102);
        run(&fake, &[], &mut launches);
        assert!(launches.0.is_empty());
    }

    #[test]
    fn an_orphan_in_a_repo_is_stale_and_one_from_root_is_not() {
        let repo = test_dir("servers-repo");
        fs::create_dir(repo.join(".git")).unwrap();
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            200,
            1,
            200,
            "/usr/local/bin/node",
            &["node", "/x/a.js"],
        );
        add(
            &mut fake,
            201,
            1,
            201,
            "/usr/local/bin/node",
            &["node", "/x/b.js"],
        );
        listen(&mut fake, 200, &[3000]);
        listen(&mut fake, 201, &[3001]);
        fake.cwds.insert(200, repo.clone());
        fake.cwds.insert(201, PathBuf::from("/"));
        let servers = scan_once(&fake, &[]);
        assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
        assert!(servers[0].stale);
        assert_eq!(
            servers[0].project,
            repo.file_name().unwrap().to_string_lossy()
        );
        assert_eq!(servers[1].launched_by, LaunchedBy::Orphaned);
        assert!(!servers[1].stale);
        fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn a_server_under_a_terminal_is_not_stale() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            300,
            1,
            300,
            "/Applications/Ghostty.app/Contents/MacOS/ghostty",
            &["ghostty"],
        );
        add(&mut fake, 301, 300, 301, "/bin/zsh", &["zsh"]);
        add(
            &mut fake,
            302,
            301,
            302,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        listen(&mut fake, 302, &[3000]);
        let servers = scan_once(&fake, &[]);
        assert_eq!(servers[0].launched_by, LaunchedBy::Terminal);
        assert!(!servers[0].stale);
    }

    #[test]
    fn other_users_processes_are_skipped_without_reading_their_fds() {
        struct Guarded(FakeProcesses);
        impl ProcessTable for Guarded {
            fn list(&self) -> Vec<ProcInfo> {
                self.0.list()
            }
            fn path(&self, pid: u32) -> Option<PathBuf> {
                self.0.path(pid)
            }
            fn args(&self, pid: u32) -> Vec<String> {
                self.0.args(pid)
            }
            fn cwd(&self, pid: u32) -> Option<PathBuf> {
                self.0.cwd(pid)
            }
            fn open_files(&self, pid: u32) -> Vec<PathBuf> {
                assert_ne!(pid, 400);
                self.0.open_files(pid)
            }
            fn listening(&self, pid: u32) -> Vec<Listener> {
                assert!(pid != 400 && pid != OWN.pid, "read fds of {pid}");
                self.0.listening(pid)
            }
        }
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            400,
            1,
            400,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        fake.procs[0].uid = 0;
        add(
            &mut fake,
            OWN.pid,
            1,
            OWN.pgid,
            "/usr/local/bin/hometop",
            &["hometop"],
        );
        add(
            &mut fake,
            401,
            1,
            401,
            "/usr/local/bin/node",
            &["node", "/x/t.js"],
        );
        listen(&mut fake, 401, &[3000]);
        let guarded = Guarded(fake);
        let servers = scan(
            &guarded,
            &guarded.0.procs,
            &[],
            &home(),
            &OWN,
            &mut Launches::default(),
        );
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].pid, 401);
    }

    #[test]
    fn a_terminal_job_is_stopped_as_a_job() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 200, 1, 200, "/bin/zsh", &["zsh"]);
        add(
            &mut fake,
            201,
            200,
            201,
            "/usr/local/bin/npm",
            &["npm", "run", "dev"],
        );
        add(
            &mut fake,
            202,
            201,
            201,
            "/usr/local/bin/node",
            &["node", "/x/server.js"],
        );
        assert_eq!(
            stop(&fake, 202, &[]),
            StopTarget::Job {
                pgid: 201,
                names: vec!["npm run".into(), "server.js".into()]
            }
        );
    }

    #[test]
    fn a_group_holding_an_agent_falls_back_to_the_pid() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(
            &mut fake,
            102,
            100,
            100,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(
            stop(&fake, 102, &[session(100, None)]),
            process("its group holds an agent")
        );
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/x/claude", &["claude"]);
        add(
            &mut fake,
            102,
            100,
            100,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 102, &[]), process("its group holds an agent"));
    }

    #[test]
    fn a_group_holding_a_shell_falls_back_to_the_pid() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 200, 1, 200, "/bin/zsh", &["zsh"]);
        add(
            &mut fake,
            202,
            200,
            200,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 202, &[]), process("its group holds a shell"));
    }

    #[test]
    fn a_group_holding_an_app_falls_back_to_the_pid() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            200,
            1,
            200,
            "/Applications/Ghostty.app/Contents/MacOS/ghostty",
            &["ghostty"],
        );
        add(
            &mut fake,
            202,
            200,
            200,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 202, &[]), process("its group holds an app"));
    }

    #[test]
    fn a_group_led_elsewhere_falls_back_to_the_pid() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 300, 1, 300, "/usr/local/bin/make", &["make"]);
        add(
            &mut fake,
            302,
            1,
            300,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 302, &[]), process("its group is led elsewhere"));
    }

    #[test]
    fn a_group_whose_leader_is_gone_is_led_elsewhere() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            302,
            1,
            300,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 302, &[]), process("its group is led elsewhere"));
    }

    #[test]
    fn a_member_in_another_branch_of_the_group_is_still_checked() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 201, 1, 201, "/usr/local/bin/npm", &["npm"]);
        add(
            &mut fake,
            202,
            201,
            201,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        add(&mut fake, 203, 1, 201, "/bin/bash", &["bash"]);
        assert_eq!(stop(&fake, 202, &[]), process("its group holds a shell"));
    }

    #[test]
    fn hometops_own_group_is_never_signalled() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            OWN.pid,
            1,
            OWN.pgid,
            "/usr/local/bin/hometop",
            &["hometop"],
        );
        add(
            &mut fake,
            9001,
            OWN.pid,
            OWN.pgid,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 9001, &[]), process("its group holds hometop"));

        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            500,
            1,
            500,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        add(
            &mut fake,
            OWN.pid,
            500,
            500,
            "/usr/local/bin/hometop",
            &["hometop"],
        );
        assert_eq!(stop(&fake, 500, &[]), process("its group holds hometop"));
    }

    #[test]
    fn the_system_groups_are_never_signalled() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            600,
            1,
            1,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        add(
            &mut fake,
            601,
            1,
            0,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        assert_eq!(stop(&fake, 600, &[]), process("its group is led elsewhere"));
        assert_eq!(stop(&fake, 601, &[]), process("its group is led elsewhere"));
    }

    #[test]
    fn a_ppid_cycle_ends_the_walk() {
        let mut fake = FakeProcesses::default();
        add(
            &mut fake,
            700,
            701,
            700,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        add(&mut fake, 701, 700, 701, "/opt/x/odd", &["odd"]);
        listen(&mut fake, 700, &[3000]);
        assert_eq!(scan_once(&fake, &[])[0].launched_by, LaunchedBy::Orphaned);
        assert_eq!(
            stop(&fake, 700, &[]),
            StopTarget::Job {
                pgid: 700,
                names: vec!["s.js".into()]
            }
        );
    }

    #[test]
    fn an_unreadable_member_says_so() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 201, 1, 201, "/usr/local/bin/npm", &["npm"]);
        add(
            &mut fake,
            202,
            201,
            201,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        fake.paths.remove(&201);
        assert_eq!(
            stop(&fake, 202, &[]),
            process("its group holds a process hometop can't read")
        );
    }

    #[test]
    fn a_shell_is_reported_even_beside_an_unreadable_member() {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 201, 1, 201, "/usr/local/bin/npm", &["npm"]);
        add(
            &mut fake,
            202,
            201,
            201,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        add(&mut fake, 203, 201, 201, "/bin/zsh", &["zsh"]);
        fake.paths.remove(&201);
        assert_eq!(stop(&fake, 202, &[]), process("its group holds a shell"));
    }

    #[test]
    fn a_backgrounded_server_of_a_live_agent_stays_linked() {
        let repo = test_dir("servers-bg");
        fs::create_dir(repo.join(".git")).unwrap();
        let mut fake = FakeProcesses::default();
        add(&mut fake, 100, 1, 100, "/opt/tool/odd", &["odd"]);
        add(&mut fake, 101, 100, 100, "/bin/zsh", &["zsh"]);
        add(
            &mut fake,
            102,
            101,
            102,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        listen(&mut fake, 102, &[3000]);
        fake.cwds.insert(102, repo.clone());
        let sessions = [session(100, None)];
        let mut launches = Launches::default();
        run(&fake, &sessions, &mut launches);

        fake.procs.retain(|proc| proc.pid != 101);
        fake.procs
            .iter_mut()
            .find(|proc| proc.pid == 102)
            .unwrap()
            .ppid = 1;
        let servers = run(&fake, &sessions, &mut launches);
        assert_eq!(
            servers[0].launched_by,
            LaunchedBy::Agent {
                session: "claude:s100".into(),
                tool: ToolId::Claude
            }
        );
        assert!(!servers[0].stale);
        fs::remove_dir_all(repo).unwrap();
    }
}
