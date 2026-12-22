//! The fixtures are macOS paths; tests whose verdict turns on what an OS counts as an app, a
//! system service or Docker run on macOS only, and `core::platform` tests the Linux rules.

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

fn run(fake: &FakeProcesses, sessions: &[AgentSession], launches: &mut Launches) -> Vec<DevServer> {
    let seen = sessions.iter().map(|session| session.id.clone()).collect();
    scan(fake, &fake.procs, sessions, &seen, &home(), &OWN, launches)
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

#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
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
    let python = "/usr/bin/python3";
    assert_eq!(name(python, &["python3", "app.py", "-m", "x"]), "app.py");
    assert_eq!(
        name(python, &["python3", "-u", "-m", "http.server"]),
        "http.server"
    );
}

#[test]
fn a_server_whose_program_was_deleted_is_still_listed() {
    let mut fake = FakeProcesses::default();
    add(&mut fake, 301, 1, 301, "/bin/zsh", &["zsh"]);
    add(
        &mut fake,
        302,
        301,
        302,
        "/x/target/debug/api",
        &["/x/target/debug/api", "serve"],
    );
    fake.paths.remove(&302);
    listen(&mut fake, 302, &[8080]);
    let servers = scan_once(&fake, &[]);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "api serve");
    assert_eq!(servers[0].launched_by, LaunchedBy::Terminal);
    assert_eq!(
        servers[0].stop,
        process("its group holds a process hometop can't read")
    );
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

fn scan_from(fake: &FakeProcesses, home: &Path) -> Vec<DevServer> {
    let seen = HashSet::new();
    scan(
        fake,
        &fake.procs,
        &[],
        &seen,
        home,
        &OWN,
        &mut Launches::default(),
    )
}

/// An orphaned node server listening on 3000 from `cwd`.
fn orphan_in(cwd: &Path) -> FakeProcesses {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        200,
        1,
        200,
        "/usr/local/bin/node",
        &["node", "/x/a.js"],
    );
    listen(&mut fake, 200, &[3000]);
    fake.cwds.insert(200, cwd.to_path_buf());
    fake
}

fn repo_at(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir.join(".git")).unwrap();
    dir.to_path_buf()
}

#[test]
fn an_orphan_in_a_repo_is_stale_and_one_from_root_is_not() {
    let home = test_dir("servers-repo");
    let repo = repo_at(&home.join("code/app"));
    let mut fake = orphan_in(&repo);
    add(
        &mut fake,
        201,
        1,
        201,
        "/usr/local/bin/node",
        &["node", "/x/b.js"],
    );
    listen(&mut fake, 201, &[3001]);
    fake.cwds.insert(201, PathBuf::from("/"));
    let servers = scan_from(&fake, &home);
    assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
    assert!(servers[0].stale);
    assert_eq!(servers[0].project, "app");
    assert_eq!(servers[1].launched_by, LaunchedBy::Orphaned);
    assert!(!servers[1].stale);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_brew_service_is_not_stale() {
    let home = test_dir("servers-brew-home");
    let brew = test_dir("servers-brew");
    repo_at(&brew.join("opt/homebrew"));
    let var = brew.join("opt/homebrew/var");
    fs::create_dir_all(&var).unwrap();
    let servers = scan_from(&orphan_in(&var), &home);
    assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
    assert!(!servers[0].stale);
    fs::remove_dir_all(home).unwrap();
    fs::remove_dir_all(brew).unwrap();
}

#[test]
fn an_orphan_in_a_dot_folder_repo_is_not_stale() {
    let home = test_dir("servers-dot-home");
    let repo = repo_at(&home.join(".cache/tool"));
    let inside = repo.join("run");
    fs::create_dir_all(&inside).unwrap();
    let servers = scan_from(&orphan_in(&inside), &home);
    assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
    assert!(!servers[0].stale);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_orphan_in_a_repo_at_home_itself_is_not_stale() {
    let home = repo_at(&test_dir("servers-home-repo"));
    let servers = scan_from(&orphan_in(&home), &home);
    assert!(!servers[0].stale);
    fs::remove_dir_all(home).unwrap();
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
        &HashSet::new(),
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

#[cfg(windows)]
#[test]
fn windows_shells_and_terminal_hosts_start_terminal_jobs() {
    for host in [
        "cmd",
        "powershell",
        "pwsh",
        "WindowsTerminal",
        "OpenConsole",
        "conhost",
        "explorer",
        "rex",
    ] {
        let mut fake = FakeProcesses::default();
        add(&mut fake, 300, 1, 300, &format!("/x/{host}"), &[host]);
        add(
            &mut fake,
            302,
            300,
            302,
            "/usr/local/bin/node",
            &["node", "/x/s.js"],
        );
        listen(&mut fake, 302, &[3000]);
        let servers = scan_once(&fake, &[]);
        assert_eq!(servers[0].launched_by, LaunchedBy::Terminal, "{host}");
    }
}

#[cfg(windows)]
#[test]
fn a_group_holding_powershell_falls_back_to_the_pid() {
    let mut fake = FakeProcesses::default();
    add(&mut fake, 200, 1, 200, "/x/powershell", &["powershell"]);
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

#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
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

const PYTHON_ORG: &str =
    "/Library/Frameworks/Python.framework/Versions/3.12/Resources/Python.app/Contents/MacOS/Python";
const CLT_PYTHON: &str = "/Library/Developer/CommandLineTools/Library/Frameworks/Python3.framework/Versions/3.9/Resources/Python.app/Contents/MacOS/Python";

#[test]
fn framework_python_is_a_dev_server() {
    let mut fake = FakeProcesses::default();
    for (pid, exe) in [(200, PYTHON_ORG), (201, CLT_PYTHON)] {
        add(
            &mut fake,
            pid,
            1,
            pid,
            exe,
            &["/usr/bin/python3", "-m", "http.server", "8080"],
        );
        listen(&mut fake, pid, &[8000 + pid as u16]);
    }
    let servers = scan_once(&fake, &[]);
    let names: Vec<(u32, &str)> = servers
        .iter()
        .map(|server| (server.pid, server.name.as_str()))
        .collect();
    assert_eq!(names, [(200, "http.server"), (201, "http.server")]);
}

#[test]
fn framework_python_in_a_group_is_not_an_app_veto() {
    let mut fake = FakeProcesses::default();
    add(&mut fake, 200, 1, 200, "/bin/zsh", &["zsh"]);
    add(
        &mut fake,
        201,
        200,
        201,
        CLT_PYTHON,
        &["python3", "manage.py", "runserver"],
    );
    add(
        &mut fake,
        202,
        201,
        201,
        PYTHON_ORG,
        &["python3", "-m", "http.server"],
    );
    assert_eq!(
        stop(&fake, 202, &[]),
        StopTarget::Job {
            pgid: 201,
            names: vec!["manage.py runserver".into(), "http.server".into()]
        }
    );
}

#[cfg(target_os = "macos")]
#[test]
fn an_app_helper_is_hidden() {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        300,
        1,
        300,
        "/Applications/Raycast.app/Contents/MacOS/Raycast",
        &["Raycast"],
    );
    add(
        &mut fake,
        301,
        300,
        301,
        "/usr/local/bin/node",
        &["node", "/x/extension.js"],
    );
    listen(&mut fake, 301, &[7265]);
    assert!(scan_once(&fake, &[]).is_empty());
}

#[test]
fn a_server_from_an_ide_terminal_is_listed() {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        300,
        1,
        300,
        "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper.app/Contents/MacOS/Code Helper",
        &["Code Helper"],
    );
    add(&mut fake, 301, 300, 301, "/bin/zsh", &["zsh"]);
    add(
        &mut fake,
        302,
        301,
        302,
        "/usr/local/bin/node",
        &["node", "/x/server.js"],
    );
    listen(&mut fake, 302, &[3000]);
    let servers = scan_once(&fake, &[]);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].launched_by, LaunchedBy::Terminal);
}

#[test]
fn a_node_run_agent_cli_is_hidden() {
    let mut fake = FakeProcesses::default();
    let node = "/opt/homebrew/bin/node";
    let agents: [(u32, &[&str]); 6] = [
        (
            300,
            &[
                "node",
                "/opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/cli.js",
            ],
        ),
        (301, &["node", "/opt/homebrew/bin/gemini"]),
        (
            302,
            &[
                "node",
                "--no-warnings",
                "/x/node_modules/@google/gemini-cli/dist/index.js",
            ],
        ),
        (303, &["node", "/x/node_modules/@openai/codex/bin/codex.js"]),
        (304, &["node", "/x/node_modules/opencode-ai/bin/opencode"]),
        (
            305,
            &["node", "/x/node_modules/.bin/claude", "mcp", "serve"],
        ),
    ];
    for (pid, args) in agents {
        add(&mut fake, pid, 1, pid, node, args);
        listen(&mut fake, pid, &[4000 + pid as u16]);
    }
    assert!(scan_once(&fake, &[]).is_empty());
}

#[test]
fn a_node_run_agent_known_by_its_title_is_hidden() {
    let mut fake = FakeProcesses::default();
    add(&mut fake, 310, 1, 310, "/usr/bin/node", &["claude"]);
    listen(&mut fake, 310, &[4310]);
    assert!(scan_once(&fake, &[]).is_empty());
}

#[test]
fn a_group_holding_a_node_run_agent_is_not_a_job() {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        100,
        1,
        100,
        "/opt/homebrew/bin/node",
        &["node", "/x/node_modules/@openai/codex/bin/codex.js"],
    );
    add(
        &mut fake,
        102,
        100,
        100,
        "/usr/local/bin/node",
        &["node", "/x/server.js"],
    );
    assert_eq!(stop(&fake, 102, &[]), process("its group holds an agent"));
}

#[test]
fn a_reused_pid_does_not_inherit_a_launch_record() {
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
    let reused = fake.procs.iter_mut().find(|proc| proc.pid == 102).unwrap();
    reused.ppid = 1;
    reused.start_ms += 60_000.0;
    let servers = run(&fake, &[], &mut launches);
    assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
    assert!(!servers[0].stale);
}

#[cfg(target_os = "macos")]
#[test]
fn a_service_in_a_framework_inside_an_app_is_hidden() {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        310,
        1,
        310,
        "/Applications/Foo.app/Contents/Frameworks/Bar.framework/Versions/A/XPCServices/Sync.xpc/Contents/MacOS/Sync",
        &["Sync"],
    );
    listen(&mut fake, 310, &[49152]);
    assert!(scan_once(&fake, &[]).is_empty());
}

#[test]
fn an_agents_server_stays_listed_while_its_session_misses_a_run() {
    let mut fake = FakeProcesses::default();
    add(
        &mut fake,
        400,
        1,
        400,
        "/Applications/Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin)",
        &["Code Helper (Plugin)"],
    );
    add(
        &mut fake,
        401,
        400,
        401,
        "/home/test/.local/share/claude/versions/2.1.340",
        &["claude"],
    );
    add(
        &mut fake,
        402,
        401,
        402,
        "/usr/local/bin/node",
        &["node", "/x/s.js"],
    );
    listen(&mut fake, 402, &[3000]);
    let mut launches = Launches::default();
    let agent = session(401, None);
    assert_eq!(
        run(&fake, std::slice::from_ref(&agent), &mut launches).len(),
        1
    );
    let seen = HashSet::from([agent.id.clone()]);
    let missed = scan(&fake, &fake.procs, &[], &seen, &home(), &OWN, &mut launches);
    assert_eq!(missed.len(), 1);
    assert_eq!(
        missed[0].launched_by,
        LaunchedBy::Agent {
            session: agent.id,
            tool: ToolId::Claude
        }
    );
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn windows_names_a_runtime_by_its_script_and_a_program_without_exe() {
    let node = Path::new(r"C:\Program Files\nodejs\node.exe");
    let name = |exe: &Path, args: &[&str]| server_name_on(true, exe, &words(args));
    assert_eq!(
        name(node, &[r"C:\Program Files\nodejs\node.exe", "devserver.js"]),
        "devserver.js"
    );
    assert_eq!(
        name(
            node,
            &["node", r"C:\x\node_modules\next\dist\bin\next", "dev"]
        ),
        "next dev"
    );
    assert_eq!(
        name(Path::new(r"C:\tools\hugo.exe"), &["hugo", "server"]),
        "hugo server"
    );
    assert_eq!(
        name(
            Path::new(r"C:\Python313\python.exe"),
            &["python", "-m", "http.server"]
        ),
        "http.server"
    );
}

#[test]
fn windows_shows_a_servers_program_by_name_but_unix_keeps_it() {
    let full = words(&[r"C:\Program Files\nodejs\node.exe", "devserver.js"]);
    assert_eq!(shown_args_on(true, full.clone()), ["node", "devserver.js"]);
    assert_eq!(
        shown_args_on(true, words(&["Spotify.exe", "--autostart"])),
        ["Spotify", "--autostart"]
    );
    assert_eq!(shown_args_on(false, full.clone()), full);
    assert_eq!(shown_args_on(true, Vec::new()), Vec::<String>::new());
}

#[test]
fn windows_agent_clis_run_by_node_or_native_are_agents() {
    let node = Path::new(r"C:\Program Files\nodejs\node.exe");
    let npm = r"C:\Users\me\AppData\Roaming\npm\node_modules";
    for script in [
        format!(r"{npm}\@openai\codex\bin\codex.js"),
        format!(r"{npm}\@google\gemini-cli\dist\index.js"),
        format!(r"{npm}\opencode-ai\bin\opencode"),
    ] {
        assert!(
            runs_agent_cli_on(true, node, &words(&["node", &script])),
            "{script}"
        );
        assert!(
            !runs_agent_cli_on(false, node, &words(&["node", &script])),
            "{script}"
        );
    }
    let titled = |windows: bool| {
        runs_agent_cli_on(
            windows,
            Path::new("/usr/bin/node"),
            &words(&["/x/node_modules/@scope/claude"]),
        )
    };
    assert!(!titled(false));
    assert!(!titled(true));
    assert!(runs_agent_cli_on(
        true,
        Path::new("/usr/bin/node"),
        &words(&[r"C:\Users\me\.local\bin\claude.exe"]),
    ));
    let claude = Path::new(r"C:\Users\me\.local\bin\claude.exe");
    assert!(runs_agent_cli_on(
        true,
        claude,
        &words(&["rg", "--ant-search-server"])
    ));
    assert!(!runs_agent_cli_on(
        true,
        node,
        &words(&[r"C:\Program Files\nodejs\node.exe", "devserver.js"])
    ));
}

/// A process as the Windows process table lists it: named without `.exe`, with its full path.
#[cfg(windows)]
fn add_windows(fake: &mut FakeProcesses, pid: u32, ppid: u32, exe: &str, args: &[&str]) {
    fake.procs.push(ProcInfo {
        pid,
        ppid,
        pgid: pid,
        uid: 501,
        name: crate::core::platform::program_name(exe).to_string(),
        start_ms: pid as f64 * 10.0,
    });
    fake.paths.insert(pid, PathBuf::from(exe));
    fake.args.insert(pid, words(args));
}

/// What the live AI tab showed on a Windows PC: apps, Docker and WSL beside one dev server.
#[cfg(windows)]
#[test]
fn windows_apps_docker_and_wsl_are_told_from_a_dev_server() {
    let dir = test_dir("servers-windows-smoke");
    let discord = dir.join(r"AppData\Local\Discord\app-1.0.9275");
    fs::create_dir_all(discord.join("resources")).unwrap();
    fs::write(discord.join("icudtl.dat"), "").unwrap();
    fs::write(discord.join(r"resources\app.asar"), "").unwrap();
    let discord = discord.join("Discord.exe");
    let discord = discord.to_str().unwrap();
    let raycast = r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\Raycast.exe";
    let spotify = r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.314.3042.0_x64__zpdnekdrzrea0\Spotify.exe";
    let docker = r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe";
    let wsl = r"C:\Program Files\WSL\wslrelay.exe";
    let node = r"C:\Program Files\nodejs\node.exe";

    let mut fake = FakeProcesses::default();
    add_windows(
        &mut fake,
        31352,
        1,
        r"C:\Users\me\.cargo\bin\rex.exe",
        &["rex"],
    );
    add_windows(&mut fake, 100, 1, discord, &[discord]);
    add_windows(&mut fake, 101, 1, raycast, &[raycast]);
    add_windows(&mut fake, 102, 1, spotify, &["Spotify.exe", "--autostart"]);
    add_windows(&mut fake, 103, 1, docker, &[docker]);
    add_windows(&mut fake, 104, 1, wsl, &[wsl, "--vm-id", "x"]);
    add_windows(&mut fake, 31360, 31352, node, &[node, "devserver.js"]);
    for pid in 100..=103 {
        listen(&mut fake, pid, &[6000 + pid as u16]);
    }
    listen(&mut fake, 104, &[22, 11434]);
    listen(&mut fake, 31360, &[3000]);

    let servers = scan_once(&fake, &[]);
    let rows: Vec<(&str, &[u16], &LaunchedBy)> = servers
        .iter()
        .map(|server| (server.name.as_str(), &server.ports[..], &server.launched_by))
        .collect();
    assert_eq!(
        rows,
        [
            ("docker", &[6103][..], &LaunchedBy::Docker),
            ("wsl", &[22][..], &LaunchedBy::Wsl),
            ("wsl", &[11434][..], &LaunchedBy::Wsl),
            ("devserver.js", &[3000][..], &LaunchedBy::Terminal),
        ]
    );
    assert_eq!(servers[3].args, ["node", "devserver.js"]);
    for server in &servers[..3] {
        assert_eq!(server.stop, StopTarget::Never, "{}", server.name);
    }
    assert_eq!(stop(&fake, 104, &[]), StopTarget::Never);
    assert_ne!(servers[3].stop, StopTarget::Never);
}

#[cfg(windows)]
#[test]
fn windows_claude_and_its_search_helper_are_not_servers() {
    let claude = r"C:\Users\me\.local\bin\claude.exe";
    let mut fake = FakeProcesses::default();
    add_windows(&mut fake, 22676, 1, claude, &[claude, "--", "<prompt>"]);
    add_windows(
        &mut fake,
        13636,
        22676,
        claude,
        &["rg", "--ant-search-server"],
    );
    listen(&mut fake, 22676, &[51000]);
    listen(&mut fake, 13636, &[51001]);
    assert!(scan_once(&fake, &[]).is_empty());
}

#[test]
fn only_windows_forwarders_keep_their_launch_folder_off_their_rows() {
    let dir = repo_at(&test_dir("servers-forwarder-place").join("hometop"));
    fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let unread = || -> Option<PathBuf> { panic!("a Windows forwarder's folder is never read") };
    let empty = place(true, true, unread);
    assert_eq!(
        (
            empty.cwd.as_str(),
            empty.project.as_str(),
            empty.branch,
            empty.root
        ),
        ("", "", None, None)
    );
    for (windows, forwarded) in [(false, true), (true, false), (false, false)] {
        let kept = place(windows, forwarded, || Some(dir.clone()));
        assert_eq!(kept.cwd, dir.to_string_lossy(), "{windows} {forwarded}");
        assert_eq!(kept.project, "hometop");
        assert_eq!(kept.branch.as_deref(), Some("main"));
        assert_eq!(kept.root.as_deref(), Some(dir.as_path()));
    }
}

/// Windows never reparents an orphan, so its parent id can name a later process.
#[cfg(windows)]
#[test]
fn windows_a_server_whose_parent_id_was_reused_is_orphaned() {
    let node = r"C:\Program Files\nodejs\node.exe";
    let claude = r"C:\Users\me\.local\bin\claude.exe";
    let mut fake = FakeProcesses::default();
    add_windows(&mut fake, 300, 101, node, &[node, "server.js"]);
    add_windows(&mut fake, 101, 1, claude, &[claude]);
    fake.procs[1].start_ms = fake.procs[0].start_ms + 60_000.0;
    listen(&mut fake, 300, &[3000]);
    let servers = scan_once(&fake, &[session(101, None)]);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].launched_by, LaunchedBy::Orphaned);
}

mod props {
    use super::*;
    use proptest::prelude::*;

    fn procs() -> impl Strategy<Value = Vec<ProcInfo>> {
        prop::collection::vec(
            (
                0u32..10,
                prop_oneof![Just(0.0), (1u32..5).prop_map(f64::from)],
            ),
            0..10,
        )
        .prop_map(|rows| {
            rows.into_iter()
                .enumerate()
                .map(|(pid, (ppid, start_ms))| ProcInfo {
                    pid: pid as u32,
                    ppid,
                    pgid: pid as u32,
                    uid: 501,
                    name: "node".into(),
                    start_ms,
                })
                .collect()
        })
    }

    proptest! {
        #[test]
        fn a_launcher_walk_climbs_real_parents_once_each_as_far_as_they_go(list in procs()) {
            let by_pid: HashMap<u32, &ProcInfo> = list.iter().map(|proc| (proc.pid, proc)).collect();
            for proc in &list {
                let chain = ancestors(&by_pid, proc);
                let mut seen = HashSet::from([proc.pid]);
                let mut child = proc;
                for parent in &chain {
                    prop_assert!(seen.insert(parent.pid), "{} twice", parent.pid);
                    prop_assert!(child.ppid > 1 && parent.pid == child.ppid && is_parent_of(parent, child));
                    child = parent;
                }
                let next = by_pid.get(&child.ppid);
                let goes_on = child.ppid > 1
                    && !seen.contains(&child.ppid)
                    && next.is_some_and(|parent| is_parent_of(parent, child));
                prop_assert!(!goes_on, "the walk from {} stopped early at {}", proc.pid, child.pid);
            }
        }
    }
}
