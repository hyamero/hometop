use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::common::project_name;
use super::git;
use super::model::{AgentSession, DevServer, LaunchedBy, StopTarget};
use crate::core::platform::{
    is_desktop_app, is_docker, is_shell_name, is_system, is_terminal_name, is_wsl, program_name,
    program_name_on, without_exe,
};
use crate::core::procinfo::{Bind, ProcInfo, ProcessTable, own_ids};
use crate::core::types::ToolId;
use crate::ui::text::printable;

const AGENT_CLIS: [&str; 4] = ["claude", "codex", "opencode", "gemini"];
const AGENT_PACKAGES: [&str; 4] = [
    "@anthropic-ai/claude-code",
    "@google/gemini-cli",
    "@openai/codex",
    "opencode-ai",
];
const RUNTIMES: [&str; 5] = ["node", "bun", "deno", "ruby", "php"];
const ELSEWHERE: &str = "its group is led elsewhere";

/// The ids hometop signals around: its own process, group and user.
pub struct Own {
    pub pid: u32,
    pub pgid: u32,
    pub uid: u32,
}

impl Own {
    pub fn current() -> Own {
        let (pid, pgid, uid) = own_ids();
        Own { pid, pgid, uid }
    }
}

/// Servers seen under an agent, by process and start, with that agent's session id, tool and
/// the name to show once it has ended.
#[derive(Default)]
pub struct Launches(HashMap<(u32, i64), (String, ToolId, String)>);

/// `seen` holds the ids of `sessions` and of any session missing from this run only, whose
/// servers stay linked to it rather than read as outliving it.
pub fn scan(
    procs: &dyn ProcessTable,
    list: &[ProcInfo],
    sessions: &[AgentSession],
    seen: &HashSet<String>,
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
        let exe = procs
            .path(proc.pid)
            .unwrap_or_else(|| PathBuf::from(&proc.name));
        if is_hidden(&exe, home) {
            continue;
        }
        let listeners = procs.listening(proc.pid);
        if listeners.is_empty() {
            continue;
        }
        let runner = forwarder(&exe);
        let Place {
            cwd,
            project,
            branch,
            root,
        } = place(cfg!(windows), runner.is_some(), || procs.cwd(proc.pid));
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

        if let Some((runner, name)) = runner {
            servers.extend(listeners.into_iter().map(|listener| DevServer {
                name: name.into(),
                ports: vec![listener.port],
                bind: listener.bind,
                launched_by: runner.clone(),
                ..base.clone()
            }));
            continue;
        }

        let chain = ancestors(&table.by_pid, proc);
        if started_by_app(procs, &chain, &agent_pids, home) {
            continue;
        }
        let args = procs.args(proc.pid);
        if runs_agent_cli(&exe, &args) {
            continue;
        }
        let mut ports: Vec<u16> = listeners.iter().map(|listener| listener.port).collect();
        ports.sort_unstable();
        let bind = listeners
            .into_iter()
            .map(|listener| listener.bind)
            .max_by_key(Bind::reach)
            .unwrap_or(Bind::Loopback);
        let launched_by = launched_by(&chain, proc, sessions, seen, launches);
        let stale = match launched_by {
            LaunchedBy::AgentEnded { .. } => true,
            LaunchedBy::Orphaned => root.as_deref().is_some_and(|root| is_own_repo(root, home)),
            _ => false,
        };
        servers.push(DevServer {
            name: server_name(&exe, &args),
            args: shown_args_on(cfg!(windows), args),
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

/// Where a listener runs: its folder, the name shown for it (its repo's, else the folder's), the
/// repo's branch and root.
struct Place {
    cwd: String,
    project: String,
    branch: Option<String>,
    root: Option<PathBuf>,
}

/// On Windows Docker's and WSL's backends keep the folder they were started from, which is not
/// where their servers run, so a forwarder's row has no place and its folder isn't read.
fn place(windows: bool, forwarded: bool, cwd: impl FnOnce() -> Option<PathBuf>) -> Place {
    if windows && forwarded {
        return Place {
            cwd: String::new(),
            project: String::new(),
            branch: None,
            root: None,
        };
    }
    let cwd = cwd().unwrap_or_default();
    let (root, branch) =
        git::repo(&cwd).map_or((None, None), |repo| (Some(repo.root), repo.branch));
    Place {
        project: project_name(&root.as_deref().unwrap_or(&cwd).to_string_lossy()),
        cwd: cwd.to_string_lossy().into_owned(),
        branch,
        root,
    }
}

/// A repo below home and outside its dot folders: services and tools keep theirs elsewhere, so an
/// orphan anywhere else is not the user's forgotten server.
fn is_own_repo(root: &Path, home: &Path) -> bool {
    root.strip_prefix(home).is_ok_and(|inside| {
        let mut parts = inside.components().peekable();
        parts.peek().is_some()
            && parts.all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
    })
}

fn launch_key(proc: &ProcInfo) -> (u32, i64) {
    (proc.pid, proc.start_ms as i64)
}

/// Docker's and WSL's port forwarders, listed by who runs them and stopped only there.
pub fn forwarder(exe: &Path) -> Option<(LaunchedBy, &'static str)> {
    if is_docker(exe) {
        Some((LaunchedBy::Docker, "docker"))
    } else if is_wsl(exe) {
        Some((LaunchedBy::Wsl, "wsl"))
    } else {
        None
    }
}

fn is_agent_cli(exe: &Path, home: &Path) -> bool {
    AGENT_CLIS.contains(&program_name(&exe.to_string_lossy()))
        || exe.starts_with(home.join(".local/share/claude/versions"))
}

fn is_hidden(exe: &Path, home: &Path) -> bool {
    is_system(exe) || is_app(exe, home) || is_agent_cli(exe, home)
}

fn is_app(exe: &Path, home: &Path) -> bool {
    is_desktop_app(exe, home) && !is_docker(exe)
}

fn is_terminal(proc: &ProcInfo) -> bool {
    is_terminal_name(&proc.name)
}

/// An app met above a listener before any shell, terminal host or agent started it itself: the
/// listener is one of its helpers, not a server someone ran. An agent CLI counts even while its
/// session is missing from this run.
fn started_by_app(
    procs: &dyn ProcessTable,
    chain: &[&ProcInfo],
    agent_pids: &HashSet<u32>,
    home: &Path,
) -> bool {
    for ancestor in chain {
        if agent_pids.contains(&ancestor.pid) || is_terminal(ancestor) {
            return false;
        }
        let Some(exe) = procs.path(ancestor.pid) else {
            continue;
        };
        if is_agent_cli(&exe, home) || runs_agent_cli(&exe, &procs.args(ancestor.pid)) {
            return false;
        }
        if is_app(&exe, home) {
            return true;
        }
    }
    false
}

/// The processes above `proc`, nearest first, up to pid 1, a process not listed, a parent that
/// is not really the child's, or a loop.
fn ancestors<'a>(by_pid: &HashMap<u32, &'a ProcInfo>, proc: &ProcInfo) -> Vec<&'a ProcInfo> {
    let mut seen = HashSet::from([proc.pid]);
    let mut chain = Vec::new();
    let mut child = proc;
    while child.ppid > 1 && seen.insert(child.ppid) {
        let Some(&parent) = by_pid.get(&child.ppid) else {
            break;
        };
        if !is_parent_of(parent, child) {
            break;
        }
        chain.push(parent);
        child = parent;
    }
    chain
}

/// Windows never reparents an orphan, so its parent id can name a later process.
#[cfg(windows)]
fn is_parent_of(parent: &ProcInfo, child: &ProcInfo) -> bool {
    crate::core::procinfo::windows_parse::links_to_parent(child, parent)
}

/// Unix hands an orphan to init or a subreaper, so its parent id is always its parent.
#[cfg(not(windows))]
fn is_parent_of(_parent: &ProcInfo, _child: &ProcInfo) -> bool {
    true
}

fn launched_by(
    chain: &[&ProcInfo],
    server: &ProcInfo,
    sessions: &[AgentSession],
    seen: &HashSet<String>,
    launches: &mut Launches,
) -> LaunchedBy {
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
        return if seen.contains(id) {
            LaunchedBy::Agent {
                session: id.clone(),
                tool: *tool,
            }
        } else {
            LaunchedBy::AgentEnded { name: name.clone() }
        };
    }
    if chain.iter().any(|ancestor| is_terminal(ancestor)) {
        LaunchedBy::Terminal
    } else {
        LaunchedBy::Orphaned
    }
}

fn is_shell(proc: &ProcInfo) -> bool {
    is_shell_name(&proc.name)
}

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
    if procs
        .path(server)
        .is_some_and(|exe| forwarder(&exe).is_some())
    {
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
        let args = procs.args(member.pid);
        if is_agent_cli(&exe, home) || runs_agent_cli(&exe, &args) {
            return process("its group holds an agent");
        }
        if is_desktop_app(&exe, home) {
            return process("its group holds an app");
        }
        names.push(server_name(&exe, &args));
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
    server_name_on(cfg!(windows), exe, args)
}

fn server_name_on(windows: bool, exe: &Path, args: &[String]) -> String {
    let args = slashed_on(windows, args);
    let (name, after) = program(windows, exe, &args);
    let subcommand = args
        .get(1..)
        .unwrap_or_default()
        .get(after)
        .filter(|arg| is_subcommand(arg));
    let full = match subcommand {
        Some(arg) => format!("{name} {arg}"),
        None => name,
    };
    printable(&full).into_owned()
}

/// The command as shown: on Windows the program's path reads as its name (`node devserver.js`),
/// as a command run from `PATH` reads on Unix.
fn shown_args_on(windows: bool, mut args: Vec<String>) -> Vec<String> {
    if let Some(first) = args.first_mut().filter(|_| windows) {
        *first = program_name_on(true, first).to_string();
    }
    args
}

/// Windows' `\` read as `/`, so a script's path splits as it does on Unix.
fn slashed_on(windows: bool, args: &[String]) -> Cow<'_, [String]> {
    if windows {
        Cow::Owned(args.iter().map(|arg| arg.replace('\\', "/")).collect())
    } else {
        Cow::Borrowed(args)
    }
}

/// An agent CLI run by a runtime, such as `node …/node_modules/@openai/codex/bin/codex.js`, or
/// one that titled itself after the agent.
fn runs_agent_cli(exe: &Path, args: &[String]) -> bool {
    runs_agent_cli_on(cfg!(windows), exe, args)
}

fn runs_agent_cli_on(windows: bool, exe: &Path, args: &[String]) -> bool {
    let args = slashed_on(windows, args);
    let is_agent = |name: &str| AGENT_CLIS.contains(&name) || AGENT_PACKAGES.contains(&name);
    let title = args.first().map(|first| {
        let name = script_name(first);
        if windows {
            without_exe(&name).to_string()
        } else {
            name
        }
    });
    is_agent(&program(windows, exe, &args).0)
        || title.is_some_and(|title| is_agent(&title))
        || args
            .iter()
            .filter_map(|arg| arg.rsplit_once("node_modules/"))
            .any(|(_, inside)| is_agent(&package_of(inside)))
}

/// What `exe` runs, and the index in `args[1..]` just after the part that names it.
fn program(windows: bool, exe: &Path, args: &[String]) -> (String, usize) {
    let file = program_name_on(windows, &exe.to_string_lossy()).to_string();
    let rest = args.get(1..).unwrap_or_default();
    let is_python = file.to_ascii_lowercase().starts_with("python");
    if !is_python && !RUNTIMES.contains(&file.as_str()) {
        return (file, 0);
    }
    let named_at = rest
        .iter()
        .position(|arg| !arg.starts_with('-') || (is_python && arg == "-m"));
    match named_at {
        Some(at) if rest[at] == "-m" => match rest.get(at + 1) {
            Some(module) => (module.clone(), at + 2),
            None => (file, rest.len()),
        },
        Some(at) => (script_name(&rest[at]), at + 1),
        None => (file, rest.len()),
    }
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
mod tests;
