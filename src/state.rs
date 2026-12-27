use crate::actions::{ActionKey, Job, Notice, RemoveFlow, action_key, disarm_remove};
use crate::collectors::agents::model::{
    AgentSession, AgentState, AgentsSnapshot, DevServer, StopTarget,
};
use crate::collectors::agents::stop::{StopOutcome, StopRequest, narrowed};
use crate::collectors::worktrees::Worktree;
use crate::config::{Config, default_config};
use crate::core::greeting::Owner;
use crate::core::num::{js_sort_by, truthy};
use crate::core::platform::path_starts_with;
use crate::core::signal::{Signal, Target};
use crate::core::types::{Limits, RollupEntry, ToolId};
use crate::keys::{Key, matches_shortcut};
use crate::menu::{menu_key, stepped};
use crate::tabs::{AGENTS_BOX, TABS, TabId, TabSpec, box_ids};
use crate::view::summaries::SummaryCache;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes};
use serde::{Deserialize, Deserializer};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuPage {
    Main,
    Options,
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcSort {
    Cpu,
    Mem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct MenuState {
    pub page: MenuPage,
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub total: f64,
    pub used: f64,
    pub app: f64,
    pub wired: f64,
    pub compressed: f64,
    pub cached: f64,
    pub free: f64,
    pub swap_used: f64,
    pub swap_total: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Volume {
    pub mount: String,
    pub used: f64,
    pub size: f64,
    /// Bytes a second its disk read and wrote, once there are two readings to compare.
    #[serde(default)]
    pub io: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    #[serde(default)]
    pub minutes_left: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pressure {
    Normal,
    Warn,
    Critical,
}

/// One GPU's name and load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GpuLoad {
    pub name: String,
    pub load: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSample {
    pub at: f64,
    pub cpu_total: f64,
    pub cpu_cores: Vec<f64>,
    pub memory: Memory,
    pub disk: Volume,
    pub volumes: Vec<Volume>,
    pub net_in: f64,
    pub net_out: f64,
    pub battery: Option<Battery>,
    pub gpu: Option<f64>,
    pub pressure: Option<Pressure>,
    pub uptime: f64,
    #[serde(default)]
    pub cpu_name: Option<String>,
    /// The 1, 5 and 15 minute load averages.
    #[serde(default)]
    pub load: Option<[f64; 3]>,
    /// Each fan's rpm; empty on a Mac without fans.
    #[serde(default)]
    pub fans: Vec<f64>,
    /// Pages swapped in and out a second.
    #[serde(default)]
    pub swap_rate: f64,
    #[serde(default)]
    pub gpu_cores: Option<u32>,
    /// The GPU's clock while busy.
    #[serde(default)]
    pub gpu_mhz: Option<f64>,
    #[serde(default)]
    pub gpu_watts: Option<f64>,
    /// Each GPU by name, where the machine names them; `gpu` is the busiest one's load.
    #[serde(default)]
    pub gpus: Vec<GpuLoad>,
    /// Bytes a second read from and written to the volumes' disks.
    #[serde(default)]
    pub disk_read: Option<f64>,
    #[serde(default)]
    pub disk_write: Option<f64>,
    /// Bytes received and sent since boot.
    #[serde(default)]
    pub net_received: f64,
    #[serde(default)]
    pub net_sent: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Proc {
    pub pid: u32,
    pub cpu: f64,
    pub rss: f64,
    pub user: String,
    pub name: String,
    pub command: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct NetPoint {
    #[serde(rename = "in")]
    pub inbound: f64,
    #[serde(rename = "out")]
    pub outbound: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LimitsState {
    pub value: Option<Limits>,
    pub error: Option<String>,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLimits {
    pub at: f64,
    pub limits: Limits,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub entries: Vec<RollupEntry>,
    pub last_activity: HashMap<ToolId, f64>,
    pub codex_limits: Option<LogLimits>,
    #[serde(skip)]
    summaries: SummaryCache,
}

impl UsageSnapshot {
    pub fn new(
        entries: Vec<RollupEntry>,
        last_activity: HashMap<ToolId, f64>,
        codex_limits: Option<LogLimits>,
    ) -> UsageSnapshot {
        UsageSnapshot {
            entries,
            last_activity,
            codex_limits,
            summaries: SummaryCache::default(),
        }
    }

    pub fn summaries(&self) -> &SummaryCache {
        &self.summaries
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Indexing {
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CalendarDay {
    pub date: String,
    pub count: f64,
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Calendar {
    pub login: String,
    pub total: f64,
    pub days: Vec<CalendarDay>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Github {
    pub calendar: Option<Calendar>,
    pub at: f64,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct CpuTemps {
    pub mean: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Temps {
    pub cpu: Option<CpuTemps>,
    pub ssd: Option<f64>,
    pub battery: Option<f64>,
}

/// Config goes through `parse_config` so a state file reads exactly as a config file does.
fn config_from_json<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Config, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(crate::config::parse_config(
        &value.to_string(),
        default_config(),
    ))
}

fn jumps_to_terminals() -> bool {
    true
}

fn default_os_name() -> &'static str {
    "mac"
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Epoch ms.
    pub now: f64,
    pub tab: usize,
    pub system: Option<SystemSample>,
    pub cpu_history: Vec<f64>,
    pub gpu_history: Vec<f64>,
    pub mem_history: Vec<f64>,
    pub net_history: Vec<NetPoint>,
    /// Cached and free memory as percentages of the total, oldest first.
    #[serde(default)]
    pub cached_history: Vec<f64>,
    #[serde(default)]
    pub free_history: Vec<f64>,
    /// Bytes a second each volume's disk read and wrote, by mount point, oldest first.
    #[serde(default)]
    pub disk_io_history: HashMap<String, Vec<f64>>,
    /// The CPU's mean temperature, oldest first.
    #[serde(default)]
    pub cpu_temp_history: Vec<f64>,
    pub processes: Vec<Proc>,
    pub proc_sort: ProcSort,
    pub proc_offset: usize,
    pub proc_selected: usize,
    pub proc_reverse: bool,
    /// Recent CPU percentages by pid, oldest first.
    pub proc_history: HashMap<u32, Vec<f64>>,
    pub detected: Vec<ToolId>,
    pub limits: HashMap<ToolId, LimitsState>,
    pub usage: Option<UsageSnapshot>,
    pub usage_error: Option<String>,
    pub indexing: Option<Indexing>,
    pub github: Github,
    pub owner: Owner,
    #[serde(deserialize_with = "config_from_json")]
    pub config: Config,
    pub menu: Option<MenuState>,
    pub quitting: bool,
    pub temps: Option<Temps>,
    pub temps_readable: bool,
    /// The machine box's title; the app sets it from the OS it runs on.
    #[serde(skip, default = "default_os_name")]
    pub os_name: &'static str,
    /// Whether the agents tab can bring an agent's terminal forward; the app sets it per OS.
    #[serde(skip, default = "jumps_to_terminals")]
    pub jumps_to_terminals: bool,
    /// The built-in scenes; the app appends the custom ones it finds.
    #[serde(skip, default = "builtin_scenes")]
    pub scenes: Vec<SceneInfo>,
    #[serde(default)]
    pub agents: Agents,
    #[serde(default)]
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agents {
    pub snapshot: Option<AgentsSnapshot>,
    pub selected: Option<Selected>,
    #[serde(skip)]
    pub stop: Option<StopFlow>,
    /// Set by the confirming key; the loop takes it and signals.
    #[serde(skip)]
    pub stop_request: Option<StopRequest>,
    /// Filed by an action key; the loop takes it and runs it off the main thread.
    #[serde(skip)]
    pub job: Option<Job>,
    #[serde(skip)]
    pub notice: Option<Notice>,
    #[serde(skip)]
    pub remove: Option<RemoveFlow>,
    /// The folder session paths show as `~`.
    #[serde(default)]
    pub home: String,
}

/// What the Agents tab's cursor is on, by identity so it stays put as rows move.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Selected {
    Session(String),
    /// A server by pid and its first port, since Docker's rows share a pid.
    Server {
        pid: u32,
        port: u16,
    },
    Worktree {
        path: String,
    },
}

/// `Armed` and `Sent` carry the target shown when `x` was first pressed, which a later read may
/// only narrow.
#[derive(Clone, Debug, PartialEq)]
pub enum StopFlow {
    Armed {
        pid: u32,
        start_ms: f64,
        signal: Signal,
        at: f64,
        target: Target,
    },
    Sent {
        pid: u32,
        start_ms: f64,
        signal: Signal,
        at: f64,
        target: Target,
    },
    Note {
        pid: u32,
        start_ms: f64,
        text: String,
    },
}

pub const ARM_TIMEOUT_MS: f64 = 10_000.0;
pub const FORCE_AFTER_MS: f64 = 3_000.0;
pub const CONFIRM_AFTER_MS: f64 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStep {
    Up,
    Down,
    First,
    Last,
}

pub const HISTORY_LENGTH: usize = 120;
const PROC_HISTORY_LENGTH: usize = 20;
const RECENT_MS: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

pub fn push_history<T>(history: &mut Vec<T>, value: T) {
    history.push(value);
    let over = history.len().saturating_sub(HISTORY_LENGTH);
    history.drain(..over);
}

pub fn record_system(state: &mut State, sample: SystemSample) {
    push_history(&mut state.cpu_history, sample.cpu_total);
    if let Some(gpu) = sample.gpu {
        push_history(&mut state.gpu_history, gpu);
    }
    let memory = &sample.memory;
    let share = |bytes: f64| {
        if memory.total > 0.0 {
            bytes / memory.total * 100.0
        } else {
            0.0
        }
    };
    push_history(&mut state.mem_history, share(memory.used));
    push_history(&mut state.cached_history, share(memory.cached));
    push_history(&mut state.free_history, share(memory.free));
    push_history(
        &mut state.net_history,
        NetPoint {
            inbound: sample.net_in,
            outbound: sample.net_out,
        },
    );
    let mut disks = HashMap::new();
    for volume in &sample.volumes {
        let mut rates = state
            .disk_io_history
            .remove(&volume.mount)
            .unwrap_or_default();
        push_history(&mut rates, volume.io.unwrap_or(0.0));
        disks.insert(volume.mount.clone(), rates);
    }
    state.disk_io_history = disks;
    state.system = Some(sample);
}

pub fn record_temps(state: &mut State, reading: Option<Temps>) {
    if let Some(cpu) = reading.and_then(|temps| temps.cpu) {
        push_history(&mut state.cpu_temp_history, cpu.mean);
    }
    state.temps = reading;
}

pub fn record_processes(state: &mut State, processes: Vec<Proc>) {
    let mut history = HashMap::new();
    for proc in &processes {
        let mut samples = state.proc_history.remove(&proc.pid).unwrap_or_default();
        samples.push(proc.cpu);
        samples.drain(..samples.len().saturating_sub(PROC_HISTORY_LENGTH));
        history.insert(proc.pid, samples);
    }
    state.proc_history = history;
    state.proc_selected = state.proc_selected.min(processes.len().saturating_sub(1));
    state.processes = processes;
}

pub fn initial_state(now: f64, owner: Owner, config: Config) -> State {
    State {
        now,
        tab: 0,
        system: None,
        cpu_history: Vec::new(),
        gpu_history: Vec::new(),
        mem_history: Vec::new(),
        net_history: Vec::new(),
        cached_history: Vec::new(),
        free_history: Vec::new(),
        disk_io_history: HashMap::new(),
        cpu_temp_history: Vec::new(),
        processes: Vec::new(),
        proc_sort: ProcSort::Cpu,
        proc_offset: 0,
        proc_selected: 0,
        proc_reverse: false,
        proc_history: HashMap::new(),
        detected: Vec::new(),
        limits: HashMap::new(),
        usage: None,
        usage_error: None,
        indexing: None,
        github: Github {
            calendar: None,
            at: 0.0,
            error: None,
        },
        owner,
        config,
        menu: None,
        quitting: false,
        temps: None,
        temps_readable: false,
        os_name: default_os_name(),
        jumps_to_terminals: jumps_to_terminals(),
        scenes: builtin_scenes(),
        agents: Agents::default(),
        worktrees: Vec::new(),
    }
}

fn first_port(server: &DevServer) -> u16 {
    server.ports.first().copied().unwrap_or(0)
}

/// The row of `servers` that `selected` names: the one row with its pid, or of several (Docker's
/// share a pid) the one listening on its port.
fn selected_server_row(servers: &[&DevServer], selected: &Option<Selected>) -> Option<usize> {
    let Some(Selected::Server { pid, port }) = selected else {
        return None;
    };
    let rows: Vec<usize> = (0..servers.len())
        .filter(|&row| servers[row].pid == *pid)
        .collect();
    match rows[..] {
        [only] => Some(only),
        _ => rows
            .into_iter()
            .find(|&row| servers[row].ports.contains(port)),
    }
}

pub(crate) fn server_selection(server: &DevServer) -> Selected {
    Selected::Server {
        pid: server.pid,
        port: first_port(server),
    }
}

pub fn record_agents(state: &mut State, snapshot: AgentsSnapshot) {
    let old_session_row = match &state.agents.selected {
        Some(Selected::Session(id)) => agent_order(state)
            .iter()
            .position(|session| &session.id == id),
        _ => None,
    };
    let old_server_row = selected_server_row(&server_order(state), &state.agents.selected);
    state.agents.snapshot = Some(snapshot);
    keep_selection(state, old_session_row, old_server_row);
    drop_unbound_stop(state);
}

fn keep_selection(
    state: &mut State,
    old_session_row: Option<usize>,
    old_server_row: Option<usize>,
) {
    match state.agents.selected.clone() {
        Some(Selected::Session(id)) => {
            let order = agent_order(state);
            if order.iter().any(|session| session.id == id) {
                return;
            }
            let successor = old_session_row.and_then(|row| order.get(row).or(order.last()));
            state.agents.selected = successor.map(|session| Selected::Session(session.id.clone()));
        }
        Some(Selected::Server { .. }) => {
            let servers = server_order(state);
            if let Some(row) = selected_server_row(&servers, &state.agents.selected) {
                state.agents.selected = Some(server_selection(servers[row]));
                return;
            }
            let successor = old_server_row
                .and_then(|row| servers.get(row).or(servers.last()))
                .map(|server| server_selection(server));
            let last_session = agent_order(state)
                .last()
                .map(|session| Selected::Session(session.id.clone()));
            state.agents.selected = successor.or(last_session);
        }
        Some(Selected::Worktree { .. }) | None => {}
    }
}

fn same_start(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0
}

/// Whether `flow` is about `server`: the same pid and start.
fn flow_is_for(flow: &StopFlow, server: &DevServer) -> bool {
    let (StopFlow::Armed { pid, start_ms, .. }
    | StopFlow::Sent { pid, start_ms, .. }
    | StopFlow::Note { pid, start_ms, .. }) = flow;
    *pid == server.pid && same_start(*start_ms, server.start_ms)
}

fn drop_unbound_stop(state: &mut State) {
    let bound = match (&state.agents.stop, selected_server(state)) {
        (Some(flow), Some(server)) => flow_is_for(flow, server),
        _ => false,
    };
    if !bound {
        state.agents.stop = None;
    }
}

fn draw_group(state: AgentState) -> u8 {
    match state {
        AgentState::Approve | AgentState::YourTurn => 0,
        AgentState::Stuck => 1,
        AgentState::Working => 2,
        AgentState::Background => 3,
        AgentState::Idle => 4,
    }
}

/// Sessions in the order the tab draws them, without the unticked tools'.
pub fn agent_order(state: &State) -> Vec<&AgentSession> {
    let Some(snapshot) = &state.agents.snapshot else {
        return Vec::new();
    };
    let mut shown: Vec<&AgentSession> = snapshot
        .sessions
        .iter()
        .filter(|session| !state.config.unticked_tools.contains(&session.tool))
        .collect();
    shown.sort_by(|a, b| {
        let newest_first = matches!(a.state, AgentState::Working | AgentState::Idle);
        let by_age = if newest_first {
            b.state_since.total_cmp(&a.state_since)
        } else {
            a.state_since.total_cmp(&b.state_since)
        };
        draw_group(a.state).cmp(&draw_group(b.state)).then(by_age)
    });
    shown
}

pub fn needs_you(state: &State) -> usize {
    agent_order(state)
        .iter()
        .filter(|session| matches!(session.state, AgentState::Approve | AgentState::YourTurn))
        .count()
}

/// Dev servers in the order the tab draws them: stale first, then by first port.
pub fn server_order(state: &State) -> Vec<&DevServer> {
    let Some(snapshot) = &state.agents.snapshot else {
        return Vec::new();
    };
    let mut shown: Vec<&DevServer> = snapshot.servers.iter().collect();
    shown.sort_by_key(|server| (!server.stale, first_port(server), server.pid));
    shown
}

pub fn record_worktrees(state: &mut State, list: Vec<Worktree>) {
    let Some(Selected::Worktree { path }) = state.agents.selected.clone() else {
        state.worktrees = list;
        return;
    };
    let old_row = worktree_order(state)
        .iter()
        .position(|worktree| worktree.path == path);
    state.worktrees = list;
    let order = worktree_order(state);
    if order.iter().any(|worktree| worktree.path == path) {
        return;
    }
    let successor = old_row
        .and_then(|row| order.get(row).or(order.last()))
        .map(|worktree| Selected::Worktree {
            path: worktree.path.clone(),
        });
    let last_server = server_order(state)
        .last()
        .map(|server| server_selection(server));
    let last_session = agent_order(state)
        .last()
        .map(|session| Selected::Session(session.id.clone()));
    state.agents.selected = successor.or(last_server).or(last_session);
}

/// Worktrees in the order the tab draws them: missing ones (pure clutter), then the biggest,
/// the unmeasured last.
pub fn worktree_order(state: &State) -> Vec<&Worktree> {
    let mut shown: Vec<&Worktree> = state.worktrees.iter().collect();
    shown.sort_by(|a, b| {
        b.missing
            .cmp(&a.missing)
            .then(b.size_bytes.is_some().cmp(&a.size_bytes.is_some()))
            .then(b.size_bytes.cmp(&a.size_bytes))
            .then(a.path.cmp(&b.path))
    });
    shown
}

/// Something running inside a worktree, which removing it would pull the floor from under.
#[derive(Clone, Debug, PartialEq)]
pub enum Use {
    Agent { tool: ToolId, title: String },
    Server { port: u16 },
}

/// The sessions and servers whose folder is inside `worktree`. Sessions of unticked tools count
/// too: hiding a tool's rows must not make a worktree it works in look free to remove.
pub fn uses(state: &State, worktree: &Worktree) -> Vec<Use> {
    let inside = |cwd: &str| !worktree.path.is_empty() && is_inside(Path::new(cwd), worktree);
    let sessions = state
        .agents
        .snapshot
        .as_ref()
        .map_or(&[][..], |snapshot| &snapshot.sessions[..]);
    let agents = sessions
        .iter()
        .filter(|session| inside(&session.cwd))
        .map(|session| Use::Agent {
            tool: session.tool,
            title: session
                .title
                .clone()
                .unwrap_or_else(|| session.project.clone()),
        });
    let servers = server_order(state)
        .into_iter()
        .filter(|server| inside(&server.cwd))
        .flat_map(|server| server.ports.iter().map(|&port| Use::Server { port }));
    agents.chain(servers).collect()
}

fn is_inside(cwd: &Path, worktree: &Worktree) -> bool {
    path_starts_with(cwd, Path::new(&worktree.path))
        || path_starts_with(cwd, Path::new(&worktree.real_path))
}

/// The worktree `cwd` is inside: the deepest, as a worktree may sit inside another's folder.
pub fn worktree_of<'a>(state: &'a State, cwd: &str) -> Option<&'a Worktree> {
    let cwd = Path::new(cwd);
    state
        .worktrees
        .iter()
        .filter(|worktree| !worktree.path.is_empty() && is_inside(cwd, worktree))
        .max_by_key(|worktree| worktree.path.len())
}

/// The folders the worktrees poller starts from: where every session and server runs.
pub fn worktree_seeds(snapshot: &AgentsSnapshot) -> Vec<PathBuf> {
    let cwds = snapshot
        .sessions
        .iter()
        .map(|session| session.cwd.as_str())
        .chain(snapshot.servers.iter().map(|server| server.cwd.as_str()));
    let mut seeds: Vec<PathBuf> = Vec::new();
    for cwd in cwds.filter(|cwd| !cwd.is_empty()) {
        let seed = PathBuf::from(cwd);
        if !seeds.contains(&seed) {
            seeds.push(seed);
        }
    }
    seeds
}

pub fn agent_rows(state: &State) -> usize {
    agent_order(state).len() + server_order(state).len() + worktree_order(state).len()
}

/// The row the Agents tab marks: the selected one's, or the first while none is selected.
fn selected_row(state: &State) -> usize {
    let sessions = agent_order(state);
    match &state.agents.selected {
        Some(Selected::Session(id)) => sessions
            .iter()
            .position(|session| &session.id == id)
            .unwrap_or(0),
        Some(Selected::Server { .. }) => {
            selected_server_row(&server_order(state), &state.agents.selected)
                .map_or(0, |row| sessions.len() + row)
        }
        Some(Selected::Worktree { path }) => worktree_order(state)
            .iter()
            .position(|worktree| &worktree.path == path)
            .map_or(0, |row| sessions.len() + server_order(state).len() + row),
        None => 0,
    }
}

pub fn selected_agent(state: &State) -> Option<&AgentSession> {
    agent_order(state).get(selected_row(state)).copied()
}

pub fn selected_server(state: &State) -> Option<&DevServer> {
    let row = selected_row(state).checked_sub(agent_order(state).len())?;
    server_order(state).get(row).copied()
}

pub fn selected_worktree(state: &State) -> Option<&Worktree> {
    let before = agent_order(state).len() + server_order(state).len();
    let row = selected_row(state).checked_sub(before)?;
    worktree_order(state).get(row).copied()
}

/// Whether the selection moved.
pub fn select_agent(state: &mut State, step: AgentStep) -> bool {
    let Some(last) = agent_rows(state).checked_sub(1) else {
        return false;
    };
    let current = selected_row(state);
    let target = match step {
        AgentStep::First => 0,
        AgentStep::Last => last,
        AgentStep::Up => current.saturating_sub(1),
        AgentStep::Down => (current + 1).min(last),
    };
    select_agent_row(state, target)
}

/// Selects `row` of the sessions, then the servers, then the worktrees; whether the selection
/// moved.
pub fn select_agent_row(state: &mut State, row: usize) -> bool {
    let sessions = agent_order(state);
    let servers = server_order(state);
    let selected = match row.checked_sub(sessions.len()) {
        None => Selected::Session(sessions[row].id.clone()),
        Some(server_row) => match servers.get(server_row) {
            Some(server) => server_selection(server),
            None => match worktree_order(state).get(server_row - servers.len()) {
                Some(worktree) => Selected::Worktree {
                    path: worktree.path.clone(),
                },
                None => return false,
            },
        },
    };
    let moved = state.agents.selected.as_ref() != Some(&selected);
    state.agents.selected = Some(selected);
    if moved {
        state.agents.stop = None;
    }
    moved
}

fn agent_step(key: &Key) -> Option<AgentStep> {
    [
        ("up", AgentStep::Up),
        ("k", AgentStep::Up),
        ("down", AgentStep::Down),
        ("j", AgentStep::Down),
        ("home", AgentStep::First),
        ("end", AgentStep::Last),
    ]
    .into_iter()
    .find(|(shortcut, _)| matches_shortcut(key, shortcut))
    .map(|(_, step)| step)
}

/// Force needs a collector run at least `FORCE_AFTER_MS` after the signal that still lists the server.
fn force_offered(state: &State, sent_at: f64) -> bool {
    state
        .agents
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.taken_at - sent_at >= FORCE_AFTER_MS)
}

fn armed_and_live(flow: &Option<StopFlow>, now: f64) -> bool {
    matches!(flow, Some(StopFlow::Armed { at, .. }) if now - at < ARM_TIMEOUT_MS)
}

enum StopKey {
    Handled {
        redraw: bool,
    },
    /// Not the stop flow's; whether it disarmed on the way.
    Pass {
        disarmed: bool,
    },
}

/// Stopping happens under the agents table, so it is offered only while that box is shown.
pub fn stop_shown(state: &State) -> bool {
    !hidden_boxes(state).contains(AGENTS_BOX)
}

fn stop_key(state: &mut State, key: &Key) -> StopKey {
    if !stop_shown(state) {
        return StopKey::Pass {
            disarmed: disarm_stop(state),
        };
    }
    let Some(server) = selected_server(state) else {
        return StopKey::Pass { disarmed: false };
    };
    let selected = server_selection(server);
    let (pid, start_ms) = (server.pid, server.start_ms);
    let shown_target = match &server.stop {
        StopTarget::Job { pgid, .. } => Some(Target::Group(*pgid)),
        StopTarget::Process { .. } => Some(Target::Pid(pid)),
        StopTarget::Never => None,
    };
    let stopped_elsewhere = server.launched_by.stopped_elsewhere();
    let now = state.now;
    let own_flow = state
        .agents
        .stop
        .clone()
        .filter(|flow| flow_is_for(flow, server));
    if matches_shortcut(key, "x") {
        match own_flow {
            Some(StopFlow::Armed {
                signal, at, target, ..
            }) if now - at < ARM_TIMEOUT_MS => {
                if now - at < CONFIRM_AFTER_MS {
                    state.agents.stop = Some(StopFlow::Armed {
                        pid,
                        start_ms,
                        signal,
                        at: now,
                        target,
                    });
                    return StopKey::Handled { redraw: false };
                }
                let Some(target) = narrowed(&target, &server.stop, pid) else {
                    state.agents.stop = None;
                    return StopKey::Handled { redraw: true };
                };
                state.agents.stop_request = Some(StopRequest {
                    pid,
                    start_ms,
                    signal,
                    target: target.clone(),
                });
                state.agents.stop = Some(StopFlow::Sent {
                    pid,
                    start_ms,
                    signal,
                    at: now,
                    target,
                });
            }
            Some(StopFlow::Sent { at, target, .. }) => {
                if !force_offered(state, at) {
                    return StopKey::Handled { redraw: false };
                }
                state.agents.stop = Some(StopFlow::Armed {
                    pid,
                    start_ms,
                    signal: Signal::Kill,
                    at: now,
                    target,
                });
            }
            _ => {
                state.agents.selected = Some(selected);
                state.agents.stop = Some(match shown_target {
                    None => StopFlow::Note {
                        pid,
                        start_ms,
                        text: stopped_elsewhere.to_string(),
                    },
                    Some(target) => StopFlow::Armed {
                        pid,
                        start_ms,
                        signal: Signal::Term,
                        at: now,
                        target,
                    },
                });
            }
        }
        return StopKey::Handled { redraw: true };
    }
    let flow = state.agents.stop.clone();
    if !matches!(flow, Some(StopFlow::Armed { .. })) {
        return StopKey::Pass { disarmed: false };
    }
    state.agents.stop = None;
    if matches_shortcut(key, "escape") && armed_and_live(&flow, now) {
        return StopKey::Handled { redraw: true };
    }
    StopKey::Pass { disarmed: true }
}

/// Drops an armed stop; whether there was one.
pub fn disarm_stop(state: &mut State) -> bool {
    let armed = matches!(state.agents.stop, Some(StopFlow::Armed { .. }));
    if armed {
        state.agents.stop = None;
    }
    armed
}

/// What the detail view says about stopping the selected server, and whether it is amber.
pub fn stop_line(state: &State) -> Option<(String, bool)> {
    let server = selected_server(state)?;
    let flow = state
        .agents
        .stop
        .as_ref()
        .filter(|flow| flow_is_for(flow, server))?;
    match flow {
        StopFlow::Armed { at, target, .. } if state.now - at < ARM_TIMEOUT_MS => {
            let target = match narrowed(target, &server.stop, server.pid)? {
                Target::Group(_) => "its job",
                Target::Pid(_) => "this process",
            };
            Some((format!("stop {target}? x to confirm · esc to cancel"), true))
        }
        StopFlow::Armed { .. } => None,
        StopFlow::Sent { at, .. } if !force_offered(state, *at) => {
            Some(("stopping…".to_string(), false))
        }
        StopFlow::Sent { .. } => Some(("still running · x to force quit".to_string(), true)),
        StopFlow::Note { text, .. } => Some((text.clone(), false)),
    }
}

pub fn record_stop(state: &mut State, outcome: StopOutcome) {
    let Some(StopFlow::Sent {
        pid,
        start_ms,
        target,
        ..
    }) = state.agents.stop.clone()
    else {
        return;
    };
    state.agents.stop = Some(match outcome {
        StopOutcome::Sent { at, signal } => StopFlow::Sent {
            pid,
            start_ms,
            signal,
            at,
            target,
        },
        StopOutcome::AlreadyStopped => StopFlow::Note {
            pid,
            start_ms,
            text: "already stopped".to_string(),
        },
        StopOutcome::Failed(reason) => StopFlow::Note {
            pid,
            start_ms,
            text: format!("couldn't stop it: {reason}"),
        },
    });
}

/// The state the golden screens were recorded with (`tests/golden/fixture-state.json`).
pub fn fixture_state() -> State {
    serde_json::from_str(include_str!("../tests/golden/fixture-state.json"))
        .expect("fixture-state.json")
}

fn last_activity(state: &State, tool: ToolId) -> Option<f64> {
    state.usage.as_ref()?.last_activity.get(&tool).copied()
}

fn has_recent_usage(state: &State, tool: ToolId) -> bool {
    last_activity(state, tool).is_some_and(|last| state.now - last <= RECENT_MS)
}

fn registry_position(tool: ToolId) -> usize {
    ToolId::ALL
        .iter()
        .position(|candidate| *candidate == tool)
        .unwrap_or(0)
}

/// Busiest first, then registry order. A NaN activity difference falls through to registry order, as
/// JavaScript's `||` treats NaN as false and the golden screens were ordered that way.
fn busier_first(state: &State, a: ToolId, b: ToolId) -> f64 {
    let activity = |tool| last_activity(state, tool).unwrap_or(-1.0);
    let difference = activity(b) - activity(a);
    if truthy(difference) {
        difference
    } else {
        registry_position(a) as f64 - registry_position(b) as f64
    }
}

pub fn visible_tools(state: &State) -> Vec<ToolId> {
    let mut visible: Vec<ToolId> = state
        .detected
        .iter()
        .copied()
        .filter(|tool| {
            if state.config.unticked_tools.contains(tool) {
                return false;
            }
            let has_limits = state
                .limits
                .get(tool)
                .is_some_and(|limits| limits.value.is_some());
            if *tool == ToolId::Copilot {
                return has_limits;
            }
            has_limits || has_recent_usage(state, *tool) || state.indexing.is_some()
        })
        .collect();
    js_sort_by(&mut visible, |&a, &b| busier_first(state, a, b));
    visible
}

fn set_tab(state: &mut State, tab: i64) -> bool {
    let count = TABS.len() as i64;
    state.tab = (tab.rem_euclid(count)) as usize;
    true
}

pub fn tab_spec(state: &State) -> &'static TabSpec {
    TABS.get(state.tab).unwrap_or(&TABS[0])
}

pub fn hidden_boxes(state: &State) -> HashSet<&str> {
    state
        .config
        .hidden
        .get(tab_spec(state).id)
        .iter()
        .map(String::as_str)
        .collect()
}

/// Whether the tab on screen has the box `id` and the user hasn't hidden it.
pub fn shows_box(state: &State, id: &str) -> bool {
    let spec = tab_spec(state);
    spec.rows.iter().any(|row| row.contains(&id)) && !hidden_boxes(state).contains(id)
}

pub fn toggle_box(state: &mut State, id: &str) {
    let hidden = state.config.hidden.get_mut(tab_spec(state).id);
    if hidden.iter().any(|entry| entry == id) {
        hidden.retain(|entry| entry != id);
    } else {
        hidden.push(id.to_string());
    }
}

pub fn open_menu(state: &mut State, page: MenuPage) -> bool {
    state.menu = Some(MenuState { page, index: 0 });
    true
}

const PROC_SORTS: [ProcSort; 2] = [ProcSort::Cpu, ProcSort::Mem];

pub fn cycle_sort(state: &mut State, step: i64) -> bool {
    let count = PROC_SORTS.len() as i64;
    let index = PROC_SORTS
        .iter()
        .position(|sort| *sort == state.proc_sort)
        .unwrap_or(0) as i64;
    state.proc_sort = PROC_SORTS[((index + step + count) % count) as usize];
    state.proc_offset = 0;
    state.proc_selected = 0;
    true
}

pub fn next_scene(state: &mut State) -> bool {
    let ids: Vec<String> = state
        .scenes
        .iter()
        .map(|scene| scene.id.clone())
        .filter(|id| id != NO_SCENE_ID)
        .collect();
    state.config.wallpaper.scene = stepped(&ids, &state.config.wallpaper.scene, 1);
    true
}

fn tab_letter(text: &str) -> Option<usize> {
    TABS.iter().position(|tab| {
        tab.label
            .chars()
            .next()
            .is_some_and(|first| first.to_lowercase().to_string() == text)
    })
}

fn box_number(key: &Key) -> Option<usize> {
    let mut chars = key.text.chars();
    let digit = chars.next().filter(|_| chars.next().is_none())?;
    if key.name != "char" || digit == '0' {
        return None;
    }
    digit.to_digit(10).map(|number| number as usize)
}

fn last_process(state: &State) -> usize {
    state.processes.len().saturating_sub(1)
}

pub fn handle_key(state: &mut State, key: &Key) -> bool {
    if state.menu.is_some() {
        return menu_key(state, key);
    }
    if tab_spec(state).id == TabId::Ai {
        let disarmed = match stop_key(state, key) {
            StopKey::Handled { redraw } => return redraw,
            StopKey::Pass { disarmed } => disarmed,
        };
        if !stop_shown(state) {
            return plain_key(state, key) || disarmed | disarm_remove(state);
        }
        return match action_key(state, key) {
            ActionKey::Handled { redraw } => redraw || disarmed,
            ActionKey::Pass { disarmed: dropped } => plain_key(state, key) || disarmed || dropped,
        };
    }
    plain_key(state, key)
}

fn plain_key(state: &mut State, key: &Key) -> bool {
    if matches_shortcut(key, "shift+tab") {
        return set_tab(state, state.tab as i64 - 1);
    }
    if matches_shortcut(key, "tab") {
        return set_tab(state, state.tab as i64 + 1);
    }
    if matches_shortcut(key, "escape") || matches_shortcut(key, "m") {
        return open_menu(state, MenuPage::Main);
    }
    let typed = key.name == "char";
    if typed && (key.text == "?" || key.text == "h") {
        return open_menu(state, MenuPage::Help);
    }
    if let Some(number) = box_number(key) {
        let id = box_ids(state.tab).get(number - 1).copied();
        if let Some(id) = id {
            toggle_box(state, id);
        }
        return id.is_some();
    }
    if typed && key.text == "c" {
        return next_scene(state);
    }
    if typed && let Some(letter) = tab_letter(&key.text) {
        return set_tab(state, letter as i64);
    }
    if tab_spec(state).id == TabId::Ai {
        return agent_step(key).is_some_and(|step| select_agent(state, step));
    }
    if !shows_box(state, "proc") {
        return false;
    }
    if matches_shortcut(key, "left") {
        return cycle_sort(state, -1);
    }
    if matches_shortcut(key, "right") {
        return cycle_sort(state, 1);
    }
    if matches_shortcut(key, "down") {
        state.proc_selected = (state.proc_selected + 1).min(last_process(state));
        return true;
    }
    if matches_shortcut(key, "up") {
        state.proc_selected = state.proc_selected.saturating_sub(1);
        return true;
    }
    if typed && key.text == "r" {
        state.proc_reverse = !state.proc_reverse;
        return true;
    }
    false
}

pub fn shows_temps(state: &State) -> bool {
    state.config.temps.unwrap_or(state.temps_readable)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(state: &mut State, shortcut: &str) -> bool {
        handle_key(state, &Key::press(shortcut))
    }

    #[test]
    fn digit_toggles_box() {
        let mut state = fixture_state();
        assert!(press(&mut state, "2"));
        assert!(hidden_boxes(&state).contains("agents"));
        assert!(press(&mut state, "2"));
        assert!(hidden_boxes(&state).is_empty());
        assert!(!press(&mut state, "9"));
        assert!(press(&mut state, "5"));
        assert!(hidden_boxes(&state).contains("wallpaper"));
    }

    #[test]
    fn tab_wraps_backwards() {
        let mut state = fixture_state();
        assert!(press(&mut state, "shift+tab"));
        assert_eq!(state.tab, 2);
        assert!(press(&mut state, "tab"));
        assert_eq!(state.tab, 0);
        press(&mut state, "tab");
        assert_eq!(state.tab, 1);
    }

    #[test]
    fn letters_open_tabs() {
        let mut state = fixture_state();
        assert!(press(&mut state, "s"));
        assert_eq!(state.tab, 1);
        press(&mut state, "a");
        assert_eq!(state.tab, 2);
        press(&mut state, "o");
        assert_eq!(state.tab, 0);
        assert!(!press(&mut state, "S"));
        assert_eq!(state.tab, 0);
    }

    #[test]
    fn proc_keys_only_where_a_proc_box_shows() {
        let mut state = fixture_state();
        press(&mut state, "6");
        assert!(!press(&mut state, "down"));
        assert!(!press(&mut state, "right"));
        assert!(!press(&mut state, "r"));
        assert_eq!(
            (state.proc_selected, state.proc_sort, state.proc_reverse),
            (0, ProcSort::Cpu, false)
        );
        press(&mut state, "6");
        assert!(press(&mut state, "down"));
        assert_eq!(state.proc_selected, 1);
        press(&mut state, "up");
        press(&mut state, "s");
        assert!(press(&mut state, "down"));
        assert!(press(&mut state, "down"));
        assert_eq!(state.proc_selected, 2);
        assert!(press(&mut state, "up"));
        assert_eq!(state.proc_selected, 1);
        assert!(press(&mut state, "r"));
        assert!(state.proc_reverse);
        assert!(press(&mut state, "right"));
        assert_eq!((state.proc_sort, state.proc_selected), (ProcSort::Mem, 0));
        assert!(press(&mut state, "left"));
        assert_eq!(state.proc_sort, ProcSort::Cpu);
        assert!(!press(&mut state, "x"));
    }

    #[test]
    fn selection_stops_at_the_ends() {
        let mut state = fixture_state();
        press(&mut state, "s");
        press(&mut state, "up");
        assert_eq!(state.proc_selected, 0);
        for _ in 0..50 {
            press(&mut state, "down");
        }
        assert_eq!(state.proc_selected, state.processes.len() - 1);
    }

    #[test]
    fn visible_tools_sorted_by_activity() {
        let mut state = fixture_state();
        assert_eq!(
            visible_tools(&state),
            [ToolId::Claude, ToolId::Codex, ToolId::Copilot]
        );
        let usage = state.usage.as_mut().unwrap();
        usage.last_activity.insert(ToolId::Codex, 1796841500000.0);
        assert_eq!(
            visible_tools(&state),
            [ToolId::Codex, ToolId::Claude, ToolId::Copilot]
        );
    }

    #[test]
    fn visible_tools_drops_unticked_stale_and_limitless() {
        let mut state = fixture_state();
        state.config.unticked_tools = vec![ToolId::Codex];
        assert_eq!(visible_tools(&state), [ToolId::Claude, ToolId::Copilot]);
        state.config.unticked_tools.clear();
        state.limits.remove(&ToolId::Copilot);
        assert_eq!(visible_tools(&state), [ToolId::Claude, ToolId::Codex]);
        state.limits.remove(&ToolId::Codex);
        state.limits.remove(&ToolId::Claude);
        state.now += 31.0 * 24.0 * 60.0 * 60.0 * 1000.0;
        assert!(visible_tools(&state).is_empty());
        state.indexing = Some(Indexing { done: 1, total: 2 });
        assert_eq!(visible_tools(&state), [ToolId::Claude, ToolId::Codex]);
    }

    #[test]
    fn nan_activity_hides_a_tool_without_limits_and_sorts_by_registry() {
        let mut state = fixture_state();
        let codex_limits = state.limits.remove(&ToolId::Codex).unwrap();
        state
            .usage
            .as_mut()
            .unwrap()
            .last_activity
            .insert(ToolId::Codex, f64::NAN);
        assert_eq!(visible_tools(&state), [ToolId::Claude, ToolId::Copilot]);
        state.limits.insert(ToolId::Codex, codex_limits);
        state
            .usage
            .as_mut()
            .unwrap()
            .last_activity
            .insert(ToolId::Copilot, f64::NAN);
        assert_eq!(
            visible_tools(&state),
            [ToolId::Claude, ToolId::Codex, ToolId::Copilot]
        );
    }

    #[test]
    fn c_steps_scenes_skipping_none_and_is_case_sensitive() {
        let mut state = fixture_state();
        assert!(press(&mut state, "c"));
        assert_eq!(state.config.wallpaper.scene, "zip");
        assert!(!press(&mut state, "C"));
        assert_eq!(state.config.wallpaper.scene, "zip");
        state.config.wallpaper.scene = "big-one".to_string();
        press(&mut state, "c");
        assert_eq!(state.config.wallpaper.scene, "sandcastle");
    }

    #[test]
    fn d_no_longer_steps_a_mood() {
        let mut state = fixture_state();
        let config = state.config.clone();
        assert!(!press(&mut state, "d"));
        assert_eq!(state.config, config);
    }

    #[test]
    fn escape_m_and_help_keys_open_the_menu() {
        let mut state = fixture_state();
        assert!(press(&mut state, "escape"));
        assert_eq!(
            state.menu.as_ref().map(|menu| (menu.page, menu.index)),
            Some((MenuPage::Main, 0))
        );
        state.menu = None;
        press(&mut state, "M");
        assert_eq!(
            state.menu.as_ref().map(|menu| menu.page),
            Some(MenuPage::Main)
        );
        state.menu = None;
        press(&mut state, "?");
        assert_eq!(
            state.menu.as_ref().map(|menu| menu.page),
            Some(MenuPage::Help)
        );
        state.menu = None;
        press(&mut state, "h");
        assert_eq!(
            state.menu.as_ref().map(|menu| menu.page),
            Some(MenuPage::Help)
        );
    }

    #[test]
    fn a_system_sample_extends_each_history_and_forgets_gone_volumes() {
        let mut state = fixture_state();
        state.disk_io_history = HashMap::from([("/Volumes/Gone".into(), vec![1.0])]);
        let mut sample = state.system.clone().expect("a sample");
        sample.memory.total = 400.0;
        sample.memory.cached = 100.0;
        sample.memory.free = 50.0;
        sample.volumes[0].io = Some(2048.0);
        sample.volumes[1].io = None;
        let points = state.cpu_history.len();
        record_system(&mut state, sample.clone());
        assert_eq!(state.cpu_history.len(), points.min(HISTORY_LENGTH));
        assert_eq!(state.cached_history.last(), Some(&25.0));
        assert_eq!(state.free_history.last(), Some(&12.5));
        assert_eq!(state.disk_io_history["/System/Volumes/Data"], [2048.0]);
        assert_eq!(state.disk_io_history["/Volumes/Backup"], [0.0]);
        assert!(!state.disk_io_history.contains_key("/Volumes/Gone"));
        assert_eq!(state.system.as_ref(), Some(&sample));
        for _ in 0..HISTORY_LENGTH + 5 {
            record_system(&mut state, sample.clone());
        }
        assert_eq!(
            state.disk_io_history["/System/Volumes/Data"].len(),
            HISTORY_LENGTH
        );
        assert_eq!(state.cached_history.len(), HISTORY_LENGTH);
    }

    #[test]
    fn a_temperature_reading_extends_the_cpu_temperature_history() {
        let mut state = fixture_state();
        let reading = Temps {
            cpu: Some(CpuTemps {
                mean: 48.0,
                max: 55.0,
            }),
            ssd: None,
            battery: None,
        };
        record_temps(&mut state, Some(reading));
        record_temps(&mut state, None);
        assert_eq!(state.cpu_temp_history, [48.0]);
        assert_eq!(state.temps, None);
    }

    #[test]
    fn record_processes_keeps_twenty_samples_and_clamps_the_selection() {
        let mut state = fixture_state();
        state.proc_selected = 8;
        let mut procs = state.processes.clone();
        for round in 0..25 {
            procs[0].cpu = f64::from(round);
            record_processes(&mut state, procs.clone());
        }
        let history = &state.proc_history[&procs[0].pid];
        assert_eq!(history.len(), 20);
        assert_eq!(history[19], 24.0);
        procs.truncate(3);
        record_processes(&mut state, procs);
        assert_eq!(state.proc_selected, 2);
        record_processes(&mut state, Vec::new());
        assert_eq!(state.proc_selected, 0);
        assert!(state.proc_history.is_empty());
    }

    #[test]
    fn shows_temps_follows_the_machine_until_chosen() {
        let mut state = fixture_state();
        assert!(!shows_temps(&state));
        state.temps_readable = true;
        assert!(shows_temps(&state));
        state.config.temps = Some(false);
        assert!(!shows_temps(&state));
    }

    fn session(id: &str, tool: ToolId, state: AgentState, since: f64) -> AgentSession {
        AgentSession {
            id: id.to_string(),
            tool,
            project: "p".to_string(),
            cwd: "/p".to_string(),
            branch: None,
            title: None,
            model: None,
            state,
            state_since: since,
            doing: None,
            context: None,
            tokens: Default::default(),
            cost: None,
            started_at: 0.0,
            timeline: Vec::new(),
            timeline_hidden: false,
            pid: 0,
            start_ms: 0.0,
        }
    }

    fn snapshot(sessions: Vec<AgentSession>) -> AgentsSnapshot {
        AgentsSnapshot {
            sessions,
            finished_today: Vec::new(),
            taken_at: 0.0,
            servers: Vec::new(),
        }
    }

    fn ids(state: &State) -> Vec<&str> {
        agent_order(state).iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn sessions_are_drawn_by_group_then_age() {
        let mut state = fixture_state();
        record_agents(
            &mut state,
            snapshot(vec![
                session("claude:idle-old", ToolId::Claude, AgentState::Idle, 1.0),
                session("claude:idle-new", ToolId::Claude, AgentState::Idle, 2.0),
                session("claude:bg", ToolId::Claude, AgentState::Background, 3.0),
                session("claude:work-old", ToolId::Claude, AgentState::Working, 1.0),
                session("claude:work-new", ToolId::Claude, AgentState::Working, 2.0),
                session("claude:stuck-new", ToolId::Claude, AgentState::Stuck, 9.0),
                session("claude:stuck-old", ToolId::Claude, AgentState::Stuck, 4.0),
                session("claude:turn", ToolId::Claude, AgentState::YourTurn, 6.0),
                session("claude:ask", ToolId::Claude, AgentState::Approve, 5.0),
            ]),
        );
        assert_eq!(
            ids(&state),
            [
                "claude:ask",
                "claude:turn",
                "claude:stuck-old",
                "claude:stuck-new",
                "claude:work-new",
                "claude:work-old",
                "claude:bg",
                "claude:idle-new",
                "claude:idle-old",
            ]
        );
    }

    #[test]
    fn selection_follows_the_session_not_the_row() {
        let mut state = fixture_state();
        let working = |id: &str, since| session(id, ToolId::Claude, AgentState::Working, since);
        record_agents(
            &mut state,
            snapshot(vec![
                working("claude:a", 3.0),
                working("claude:b", 2.0),
                working("claude:c", 1.0),
            ]),
        );
        state.agents.selected = Some(Selected::Session("claude:b".to_string()));
        record_agents(
            &mut state,
            snapshot(vec![
                working("claude:a", 5.0),
                working("claude:d", 4.0),
                working("claude:c", 3.0),
                working("claude:b", 2.0),
            ]),
        );
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:b".to_string()))
        );
        assert_eq!(ids(&state)[3], "claude:b");
    }

    #[test]
    fn a_finished_selection_moves_to_the_next_row() {
        let mut state = fixture_state();
        let working = |id: &str, since| session(id, ToolId::Claude, AgentState::Working, since);
        record_agents(
            &mut state,
            snapshot(vec![
                working("claude:a", 3.0),
                working("claude:b", 2.0),
                working("claude:c", 1.0),
            ]),
        );
        state.agents.selected = Some(Selected::Session("claude:b".to_string()));
        record_agents(
            &mut state,
            snapshot(vec![working("claude:a", 3.0), working("claude:c", 1.0)]),
        );
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:c".to_string()))
        );
        state.agents.selected = Some(Selected::Session("claude:c".to_string()));
        record_agents(&mut state, snapshot(vec![working("claude:a", 3.0)]));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:a".to_string()))
        );
        record_agents(&mut state, snapshot(Vec::new()));
        assert_eq!(state.agents.selected, None);
    }

    #[test]
    fn unticked_tools_are_not_shown_or_counted() {
        let mut state = fixture_state();
        record_agents(
            &mut state,
            snapshot(vec![
                session("claude:a", ToolId::Claude, AgentState::Approve, 1.0),
                session("codex:a", ToolId::Codex, AgentState::Approve, 2.0),
            ]),
        );
        assert_eq!(needs_you(&state), 2);
        state.config.unticked_tools = vec![ToolId::Codex];
        assert_eq!(ids(&state), ["claude:a"]);
        assert_eq!(needs_you(&state), 1);
    }

    /// Docker Desktop's backend keeps the folder it was started from; on Windows its ports must
    /// not hold the worktree that happens to be.
    #[cfg(windows)]
    #[test]
    fn a_windows_forwarder_never_holds_a_worktree() {
        use crate::collectors::agents::servers::{Launches, Own, scan};
        use crate::core::procinfo::{Bind, FakeProcesses, Listener, ProcInfo};
        let docker = r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe";
        let wsl = r"C:\Program Files\WSL\wslrelay.exe";
        let mut fake = FakeProcesses::default();
        for (pid, exe, port) in [(100, docker, 5432), (101, wsl, 22)] {
            fake.procs.push(ProcInfo {
                pid,
                ppid: 1,
                pgid: pid,
                uid: 501,
                name: crate::core::platform::program_name(exe).to_string(),
                start_ms: 1.0,
            });
            fake.paths.insert(pid, exe.into());
            fake.cwds.insert(pid, r"C:\wt\a".into());
            fake.listeners.insert(
                pid,
                vec![Listener {
                    port,
                    bind: Bind::Loopback,
                }],
            );
        }
        let own = Own {
            pid: 9000,
            pgid: 9000,
            uid: 501,
        };
        let servers = scan(
            &fake,
            &fake.procs,
            &[],
            &HashSet::new(),
            std::path::Path::new(r"C:\Users\me"),
            &own,
            &mut Launches::default(),
        );
        assert_eq!(servers.len(), 2);
        assert!(servers.iter().all(|server| server.cwd.is_empty()
            && server.project.is_empty()
            && server.branch.is_none()));
        let state = with_servers(servers);
        assert_eq!(uses(&state, &worktree(r"C:\wt\a", None, false)), []);
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_worktree_is_in_use_whatever_the_case_of_the_agents_folder() {
        let mut state = fixture_state();
        let mut claude = session("claude:a", ToolId::Claude, AgentState::Working, 1.0);
        claude.cwd = r"c:\users\me\wt\feat\src".to_string();
        record_agents(&mut state, snapshot(vec![claude]));
        let feat = worktree(r"C:\Users\me\wt\feat", None, false);
        assert_eq!(uses(&state, &feat).len(), 1);
        state.worktrees = vec![feat.clone()];
        assert_eq!(
            worktree_of(&state, "c:/users/me/wt/feat").map(|found| &found.path),
            Some(&feat.path)
        );
        assert!(worktree_of(&state, r"C:\Users\me\wt\feature").is_none());
    }

    #[test]
    fn a_worktree_is_in_use_by_an_agent_of_an_unticked_tool() {
        let mut state = fixture_state();
        let mut codex = session("codex:a", ToolId::Codex, AgentState::Working, 1.0);
        codex.cwd = "/wt/a/src".to_string();
        record_agents(&mut state, snapshot(vec![codex]));
        state.config.unticked_tools = vec![ToolId::Codex];
        let worktree = worktree("/wt/a", None, false);
        assert!(matches!(
            uses(&state, &worktree).as_slice(),
            [Use::Agent {
                tool: ToolId::Codex,
                ..
            }]
        ));
    }

    #[test]
    fn needs_you_counts_approve_and_your_turn_only() {
        let mut state = fixture_state();
        let states = [
            AgentState::Approve,
            AgentState::YourTurn,
            AgentState::Stuck,
            AgentState::Working,
            AgentState::Idle,
            AgentState::Background,
        ];
        let sessions = states
            .iter()
            .enumerate()
            .map(|(i, s)| session(&format!("claude:{i}"), ToolId::Claude, *s, 0.0))
            .collect();
        record_agents(&mut state, snapshot(sessions));
        assert_eq!(needs_you(&state), 2);
    }

    #[test]
    fn with_nothing_selected_the_first_row_is_shown_and_steps_start_from_it() {
        let mut state = fixture_state();
        let working = |id: &str, since| session(id, ToolId::Claude, AgentState::Working, since);
        record_agents(
            &mut state,
            snapshot(vec![working("claude:a", 3.0), working("claude:b", 2.0)]),
        );
        assert_eq!(state.agents.selected, None);
        assert_eq!(
            selected_agent(&state).map(|s| s.id.as_str()),
            Some("claude:a")
        );
        assert!(select_agent(&mut state, AgentStep::Up));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:a".to_string()))
        );
        assert!(select_agent_row(&mut state, 1));
        assert_eq!(
            selected_agent(&state).map(|s| s.id.as_str()),
            Some("claude:b")
        );
        assert!(!select_agent_row(&mut state, 5));
    }

    #[test]
    fn selecting_steps_and_clamps_through_the_order() {
        let mut state = fixture_state();
        let working = |id: &str, since| session(id, ToolId::Claude, AgentState::Working, since);
        record_agents(
            &mut state,
            snapshot(vec![working("claude:a", 3.0), working("claude:b", 2.0)]),
        );
        assert!(select_agent(&mut state, AgentStep::Down));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:b".to_string()))
        );
        assert!(!select_agent(&mut state, AgentStep::Down));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:b".to_string()))
        );
        assert!(select_agent(&mut state, AgentStep::First));
        assert!(select_agent(&mut state, AgentStep::Last));
        assert!(select_agent(&mut state, AgentStep::Up));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:a".to_string()))
        );
    }

    fn server(pid: u32, port: u16, stale: bool, stop: StopTarget) -> DevServer {
        DevServer {
            pid,
            start_ms: 100.0,
            pgid: pid,
            name: "vite".to_string(),
            args: Vec::new(),
            ports: vec![port],
            bind: crate::core::procinfo::Bind::Loopback,
            cwd: "/p".to_string(),
            project: "p".to_string(),
            branch: None,
            launched_by: crate::collectors::agents::model::LaunchedBy::Terminal,
            stale,
            stop,
        }
    }

    fn alone() -> StopTarget {
        StopTarget::Process {
            reason: "alone".to_string(),
        }
    }

    fn with_servers(servers: Vec<DevServer>) -> State {
        let mut state = fixture_state();
        state.tab = 2;
        let mut agents = snapshot(vec![session(
            "claude:a",
            ToolId::Claude,
            AgentState::Working,
            1.0,
        )]);
        agents.servers = servers;
        record_agents(&mut state, agents);
        state
    }

    fn on_server(servers: Vec<DevServer>) -> State {
        let mut state = with_servers(servers);
        assert!(select_agent(&mut state, AgentStep::Last));
        state
    }

    fn confirm(state: &mut State) -> bool {
        state.now += CONFIRM_AFTER_MS;
        press(state, "x")
    }

    fn flow(state: &State) -> Option<&StopFlow> {
        state.agents.stop.as_ref()
    }

    #[test]
    fn the_cursor_runs_from_sessions_into_servers() {
        let mut state = with_servers(vec![
            server(3, 5173, false, alone()),
            server(2, 9000, true, alone()),
            server(4, 3000, false, alone()),
        ]);
        let order: Vec<u16> = server_order(&state).iter().map(|s| s.ports[0]).collect();
        assert_eq!(order, [9000, 3000, 5173]);
        assert_eq!(agent_rows(&state), 4);
        assert!(select_agent(&mut state, AgentStep::Down));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Server { pid: 2, port: 9000 })
        );
        assert!(selected_agent(&state).is_none());
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(2));
        assert!(select_agent(&mut state, AgentStep::Last));
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(3));
        assert!(!select_agent(&mut state, AgentStep::Down));
        assert!(select_agent(&mut state, AgentStep::Up));
        assert!(select_agent(&mut state, AgentStep::First));
        assert!(selected_agent(&state).is_some() && selected_server(&state).is_none());
        assert!(select_agent_row(&mut state, 2));
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(4));
        assert!(!select_agent_row(&mut state, 9));
    }

    #[test]
    fn none_selects_the_first_row() {
        let state = with_servers(vec![server(2, 9000, false, alone())]);
        assert_eq!(state.agents.selected, None);
        assert!(selected_agent(&state).is_some() && selected_server(&state).is_none());
        let mut only_servers = fixture_state();
        let mut agents = snapshot(Vec::new());
        agents.servers = vec![server(2, 9000, false, alone())];
        record_agents(&mut only_servers, agents);
        assert!(selected_agent(&only_servers).is_none());
        assert_eq!(selected_server(&only_servers).map(|s| s.pid), Some(2));
    }

    #[test]
    fn a_vanished_server_moves_the_cursor_and_disarms() {
        let mut state = on_server(vec![
            server(2, 3000, false, alone()),
            server(3, 4000, false, alone()),
        ]);
        select_agent(&mut state, AgentStep::Up);
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(2));
        press(&mut state, "x");
        assert!(flow(&state).is_some());
        let mut agents = state.agents.snapshot.clone().expect("snapshot");
        agents.servers.retain(|s| s.pid != 2);
        record_agents(&mut state, agents);
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(3));
        assert_eq!(flow(&state), None);
        let mut agents = state.agents.snapshot.clone().expect("snapshot");
        agents.servers.clear();
        record_agents(&mut state, agents);
        assert_eq!(
            state.agents.selected,
            Some(Selected::Session("claude:a".to_string()))
        );
    }

    #[test]
    fn a_replaced_server_disarms_and_drops_its_note() {
        for (case, target, has_note) in [
            ("an armed stop", alone(), false),
            ("a note when its pid is reused", StopTarget::Never, true),
        ] {
            let mut state = on_server(vec![server(2, 3000, false, target)]);
            press(&mut state, "x");
            if has_note {
                assert!(
                    matches!(flow(&state), Some(StopFlow::Note { .. })),
                    "{case}"
                );
            }
            let mut agents = state.agents.snapshot.clone().expect("snapshot");
            agents.servers[0].start_ms = 999.0;
            record_agents(&mut state, agents);
            assert_eq!(flow(&state), None, "{case}");
        }
    }

    #[test]
    fn the_selection_stays_on_a_server_whose_first_port_changes() {
        for ports in [vec![1000, 3000], vec![4000]] {
            let mut state = with_servers(vec![
                server(2, 3000, false, alone()),
                server(3, 3500, false, alone()),
            ]);
            assert!(select_agent_row(&mut state, 1));
            press(&mut state, "x");
            let mut agents = state.agents.snapshot.clone().expect("snapshot");
            agents.servers[0].ports = ports.clone();
            record_agents(&mut state, agents);
            assert_eq!(selected_server(&state).map(|s| s.pid), Some(2), "{ports:?}");
            assert!(
                matches!(flow(&state), Some(StopFlow::Armed { pid: 2, .. })),
                "{ports:?}"
            );
        }
    }

    #[test]
    fn docker_rows_sharing_a_pid_are_told_apart_by_port() {
        let mut docker = vec![
            server(7, 5432, false, StopTarget::Never),
            server(7, 6379, false, StopTarget::Never),
        ];
        let mut state = with_servers(docker.clone());
        assert!(select_agent_row(&mut state, 2));
        docker.push(server(7, 80, false, StopTarget::Never));
        let mut agents = state.agents.snapshot.clone().expect("snapshot");
        agents.servers = docker;
        record_agents(&mut state, agents);
        assert_eq!(selected_server(&state).map(|s| s.ports[0]), Some(6379));
    }

    #[test]
    fn x_arms_then_confirms_into_a_request() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        assert!(press(&mut state, "x"));
        assert!(matches!(
            flow(&state),
            Some(StopFlow::Armed {
                signal: Signal::Term,
                ..
            })
        ));
        assert_eq!(
            stop_line(&state),
            Some((
                "stop this process? x to confirm · esc to cancel".to_string(),
                true
            ))
        );
        assert!(state.agents.stop_request.is_none());
        assert!(confirm(&mut state));
        assert_eq!(
            state.agents.stop_request,
            Some(StopRequest {
                pid: 2,
                start_ms: 100.0,
                signal: Signal::Term,
                target: Target::Pid(2)
            })
        );
        assert_eq!(stop_line(&state), Some(("stopping…".to_string(), false)));
    }

    #[test]
    fn a_job_names_what_stops_with_it() {
        let job = StopTarget::Job {
            pgid: 2,
            names: vec!["vite".to_string(), "node".to_string()],
        };
        let mut state = on_server(vec![server(2, 3000, false, job)]);
        press(&mut state, "x");
        assert_eq!(
            stop_line(&state).map(|line| line.0),
            Some("stop its job? x to confirm · esc to cancel".to_string())
        );
    }

    #[test]
    fn the_confirm_sends_no_more_than_the_line_shows() {
        let job = StopTarget::Job {
            pgid: 2,
            names: vec!["vite".to_string()],
        };
        let mut state = on_server(vec![server(2, 3000, false, job)]);
        press(&mut state, "x");
        let snapshot = state.agents.snapshot.as_mut().expect("snapshot");
        snapshot.servers[0].stop = alone();
        assert_eq!(
            stop_line(&state).map(|line| line.0),
            Some("stop this process? x to confirm · esc to cancel".to_string())
        );
        confirm(&mut state);
        assert_eq!(
            state.agents.stop_request.map(|request| request.target),
            Some(Target::Pid(2))
        );
    }

    #[test]
    fn a_server_that_can_no_longer_be_stopped_sends_nothing_on_confirm() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        let snapshot = state.agents.snapshot.as_mut().expect("snapshot");
        snapshot.servers[0].stop = StopTarget::Never;
        confirm(&mut state);
        assert_eq!(state.agents.stop_request, None);
        assert_eq!(flow(&state), None);
    }

    #[test]
    fn a_process_armed_alone_still_reads_alone_once_it_leads_a_job() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        let snapshot = state.agents.snapshot.as_mut().expect("snapshot");
        snapshot.servers[0].stop = StopTarget::Job {
            pgid: 2,
            names: vec!["vite".to_string()],
        };
        assert_eq!(
            stop_line(&state).map(|line| line.0),
            Some("stop this process? x to confirm · esc to cancel".to_string())
        );
    }

    #[test]
    fn escape_disarms_without_opening_the_menu() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        assert!(press(&mut state, "escape"));
        assert_eq!(flow(&state), None);
        assert!(state.menu.is_none());
        assert!(press(&mut state, "escape"));
        assert!(state.menu.is_some());
    }

    #[test]
    fn another_key_disarms_and_still_acts() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        assert!(press(&mut state, "2"));
        assert_eq!(flow(&state), None);
        assert!(hidden_boxes(&state).contains("limits"));
    }

    #[test]
    fn an_arm_lapses_after_ten_seconds() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        state.now += ARM_TIMEOUT_MS;
        assert_eq!(stop_line(&state), None);
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_none());
        assert!(matches!(flow(&state), Some(StopFlow::Armed { .. })));
    }

    fn snapshot_taken_at(state: &mut State, taken_at: f64) {
        state.agents.snapshot.as_mut().expect("snapshot").taken_at = taken_at;
    }

    fn sent_server() -> (State, f64) {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        confirm(&mut state);
        state.agents.stop_request = None;
        let sent = state.now;
        (state, sent)
    }

    #[test]
    fn force_is_offered_after_three_seconds_and_waits_for_a_run_that_saw_it() {
        let (mut state, sent) = sent_server();
        state.now = sent + FORCE_AFTER_MS;
        snapshot_taken_at(&mut state, sent + FORCE_AFTER_MS - 1.0);
        assert!(!press(&mut state, "x"));
        assert!(matches!(flow(&state), Some(StopFlow::Sent { .. })));
        assert_eq!(stop_line(&state), Some(("stopping…".to_string(), false)));
        snapshot_taken_at(&mut state, sent + FORCE_AFTER_MS);
        assert_eq!(
            stop_line(&state),
            Some(("still running · x to force quit".to_string(), true))
        );
        assert!(press(&mut state, "x"));
        assert!(matches!(
            flow(&state),
            Some(StopFlow::Armed {
                signal: Signal::Kill,
                ..
            })
        ));
        confirm(&mut state);
        assert_eq!(
            state.agents.stop_request.map(|request| request.signal),
            Some(Signal::Kill)
        );

        let (mut state, sent) = sent_server();
        state.now = sent + 5_000.0;
        snapshot_taken_at(&mut state, sent + 2_000.0);
        assert!(!press(&mut state, "x"));
        assert!(matches!(flow(&state), Some(StopFlow::Sent { .. })));
        assert_eq!(stop_line(&state), Some(("stopping…".to_string(), false)));
        snapshot_taken_at(&mut state, sent + 3_000.0);
        assert!(press(&mut state, "x"));
        assert!(matches!(
            flow(&state),
            Some(StopFlow::Armed {
                signal: Signal::Kill,
                ..
            })
        ));
    }

    #[test]
    fn docker_cannot_be_armed() {
        let mut state = on_server(vec![server(2, 3000, false, StopTarget::Never)]);
        assert!(press(&mut state, "x"));
        assert_eq!(
            stop_line(&state),
            Some(("docker servers are stopped in docker".to_string(), false))
        );
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_none());
    }

    #[test]
    fn wsl_cannot_be_armed_and_says_so() {
        let wsl = DevServer {
            launched_by: crate::collectors::agents::model::LaunchedBy::Wsl,
            ..server(2, 22, false, StopTarget::Never)
        };
        let mut state = on_server(vec![wsl]);
        assert!(press(&mut state, "x"));
        assert_eq!(
            stop_line(&state),
            Some(("WSL servers are stopped in WSL".to_string(), false))
        );
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_none());
    }

    #[test]
    fn record_stop_notes_failures() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        confirm(&mut state);
        record_stop(&mut state, StopOutcome::Failed("denied".to_string()));
        assert_eq!(
            stop_line(&state),
            Some(("couldn't stop it: denied".to_string(), false))
        );
        press(&mut state, "x");
        confirm(&mut state);
        record_stop(&mut state, StopOutcome::AlreadyStopped);
        assert_eq!(
            stop_line(&state),
            Some(("already stopped".to_string(), false))
        );
        press(&mut state, "x");
        confirm(&mut state);
        record_stop(
            &mut state,
            StopOutcome::Sent {
                at: 5.0,
                signal: Signal::Term,
            },
        );
        assert!(matches!(flow(&state), Some(StopFlow::Sent { at, .. }) if *at == 5.0));
    }

    #[test]
    fn x_does_nothing_with_the_agents_box_hidden() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        toggle_box(&mut state, "agents");
        assert!(!press(&mut state, "x"));
        assert_eq!(flow(&state), None);
    }

    #[test]
    fn x_does_nothing_off_a_server() {
        let mut state = with_servers(vec![server(2, 3000, false, alone())]);
        assert!(!press(&mut state, "x"));
        assert_eq!(flow(&state), None);
    }

    #[test]
    fn a_reordered_list_does_not_confirm_on_another_server() {
        let mut state = fixture_state();
        state.tab = 2;
        let mut agents = snapshot(Vec::new());
        agents.servers = vec![server(2, 5000, false, alone())];
        record_agents(&mut state, agents.clone());
        press(&mut state, "x");
        agents.servers.push(server(3, 3000, false, alone()));
        record_agents(&mut state, agents);
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(2));
        confirm(&mut state);
        assert_eq!(
            state.agents.stop_request.map(|request| request.pid),
            Some(2)
        );
    }

    #[test]
    fn a_stopped_server_vanishing_leaves_no_flow_on_the_next() {
        let mut state = fixture_state();
        state.tab = 2;
        let mut agents = snapshot(Vec::new());
        agents.servers = vec![
            server(2, 3000, false, alone()),
            server(3, 5000, false, alone()),
        ];
        record_agents(&mut state, agents.clone());
        press(&mut state, "x");
        confirm(&mut state);
        state.agents.stop_request = None;
        agents.servers.remove(0);
        record_agents(&mut state, agents);
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(3));
        assert_eq!(stop_line(&state), None);
        state.now += FORCE_AFTER_MS;
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_none());
        assert!(matches!(
            flow(&state),
            Some(StopFlow::Armed {
                pid: 3,
                signal: Signal::Term,
                ..
            })
        ));
    }

    #[test]
    fn a_held_x_never_confirms() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        for _ in 0..125 {
            state.now += 40.0;
            press(&mut state, "x");
            assert!(state.agents.stop_request.is_none());
        }
        assert!(matches!(flow(&state), Some(StopFlow::Armed { .. })));
    }

    #[test]
    fn a_deliberate_second_x_confirms() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        state.now += 700.0;
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_some());
    }

    #[test]
    fn a_held_x_does_not_confirm() {
        let mut state = on_server(vec![server(2, 3000, false, alone())]);
        press(&mut state, "x");
        state.now += CONFIRM_AFTER_MS - 1.0;
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_none());
        state.now += CONFIRM_AFTER_MS;
        press(&mut state, "x");
        assert!(state.agents.stop_request.is_some());
    }

    pub(crate) fn worktree(path: &str, size: Option<u64>, missing: bool) -> Worktree {
        Worktree {
            path: path.to_string(),
            real_path: path.to_string(),
            repo: "r".to_string(),
            repo_root: "/r".to_string(),
            admin: format!("/r/.git/worktrees{path}"),
            branch: Some("feat/x".to_string()),
            default_branch: Some("main".to_string()),
            locked: false,
            missing,
            size_bytes: size,
            measured_at: size.map(|_| 0.0),
            last_commit: None,
            changes: None,
            merged: None,
            main: false,
        }
    }

    #[test]
    fn worktrees_are_ordered_missing_then_biggest() {
        let mut state = fixture_state();
        state.worktrees = vec![
            worktree("/b-unmeasured", None, false),
            worktree("/c-small", Some(5_000_000_000), false),
            worktree("/d-big", Some(19_000_000_000), false),
            worktree("/a-gone", None, true),
            worktree("/a-unmeasured", None, false),
        ];
        let order: Vec<&str> = worktree_order(&state)
            .iter()
            .map(|w| w.path.as_str())
            .collect();
        assert_eq!(
            order,
            [
                "/a-gone",
                "/d-big",
                "/c-small",
                "/a-unmeasured",
                "/b-unmeasured"
            ]
        );
    }

    #[test]
    fn seeds_include_every_tool_and_server() {
        let mut gemini = session("gemini:g", ToolId::Gemini, AgentState::Idle, 1.0);
        gemini.cwd = "/g".to_string();
        let mut twin = session("claude:t", ToolId::Claude, AgentState::Idle, 1.0);
        twin.cwd = "/g".to_string();
        let mut empty = session("codex:e", ToolId::Codex, AgentState::Idle, 1.0);
        empty.cwd = String::new();
        let mut agents = snapshot(vec![gemini, twin, empty]);
        let mut served = server(7, 3000, false, alone());
        served.cwd = "/s".to_string();
        agents.servers = vec![served];
        assert_eq!(
            worktree_seeds(&agents),
            [PathBuf::from("/g"), PathBuf::from("/s")]
        );
    }

    fn with_worktrees(paths: &[(&str, u64)]) -> State {
        let mut state = with_servers(vec![server(2, 9000, false, alone())]);
        let list = paths
            .iter()
            .map(|&(path, size)| worktree(path, Some(size), false))
            .collect();
        record_worktrees(&mut state, list);
        state
    }

    fn worktree_path(state: &State) -> Option<&str> {
        selected_worktree(state).map(|w| w.path.as_str())
    }

    #[test]
    fn the_cursor_runs_from_servers_into_worktrees() {
        let mut state = with_worktrees(&[("/small", 1), ("/big", 9)]);
        assert_eq!(agent_rows(&state), 4);
        assert!(select_agent_row(&mut state, 1));
        assert!(selected_server(&state).is_some());
        assert!(select_agent(&mut state, AgentStep::Down));
        assert_eq!(
            state.agents.selected,
            Some(Selected::Worktree {
                path: "/big".to_string()
            })
        );
        assert!(selected_server(&state).is_none() && selected_agent(&state).is_none());
        assert!(select_agent(&mut state, AgentStep::Down));
        assert_eq!(worktree_path(&state), Some("/small"));
        assert!(select_agent(&mut state, AgentStep::Up));
        assert!(select_agent(&mut state, AgentStep::Up));
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(2));
        assert_eq!(worktree_path(&state), None);
    }

    #[test]
    fn end_selects_the_last_worktree() {
        let mut state = with_worktrees(&[("/small", 1), ("/big", 9)]);
        assert!(select_agent(&mut state, AgentStep::Last));
        assert_eq!(worktree_path(&state), Some("/small"));
    }

    #[test]
    fn a_vanished_worktree_hands_the_cursor_on() {
        let mut state = with_worktrees(&[("/a", 3), ("/b", 2), ("/c", 1)]);
        assert!(select_agent_row(&mut state, 3));
        assert_eq!(worktree_path(&state), Some("/b"));
        record_worktrees(
            &mut state,
            vec![
                worktree("/a", Some(3), false),
                worktree("/c", Some(1), false),
            ],
        );
        assert_eq!(worktree_path(&state), Some("/c"));
        record_worktrees(&mut state, vec![worktree("/a", Some(3), false)]);
        assert_eq!(worktree_path(&state), Some("/a"));
        record_worktrees(&mut state, Vec::new());
        assert_eq!(selected_server(&state).map(|s| s.pid), Some(2));
    }

    #[test]
    fn a_selected_worktree_stays_put_as_sizes_reorder() {
        let mut state = with_worktrees(&[("/a", 3), ("/b", 2)]);
        assert!(select_agent_row(&mut state, 3));
        record_worktrees(
            &mut state,
            vec![
                worktree("/a", Some(1), false),
                worktree("/b", Some(5), false),
            ],
        );
        assert_eq!(worktree_path(&state), Some("/b"));
    }

    #[test]
    fn x_on_a_worktree_arms_its_removal_not_a_stop() {
        let mut state = with_worktrees(&[("/a", 3)]);
        state.worktrees[0].changes = Some(0);
        assert!(select_agent(&mut state, AgentStep::Last));
        assert!(press(&mut state, "x"));
        assert!(state.agents.stop.is_none());
        assert!(matches!(
            state.agents.remove,
            Some(crate::actions::RemoveFlow::Armed { .. })
        ));
    }

    mod stop_flow {
        use super::*;
        use crate::collectors::agents::model::LaunchedBy;
        use proptest::prelude::*;

        const PIDS: [u32; 4] = [2, 3, 4, 5];
        const PORTS: [u16; 4] = [3000, 5173, 8080, 9000];
        const CONFIRM_LINES: [(&str, bool); 2] = [
            ("stop its job? x to confirm · esc to cancel", true),
            ("stop this process? x to confirm · esc to cancel", false),
        ];

        #[derive(Clone, Debug)]
        enum Change {
            Vanish,
            Return,
            Job(u32),
            Alone,
            Never,
            PidReused,
            Port(u16),
        }

        #[derive(Clone, Debug)]
        enum Step {
            Key(&'static str),
            /// `x`, a pause, `x`: a deliberate confirm or a held key.
            Twice(f64),
            Wait(f64),
            Read(usize, Change),
            Outcome(u8),
        }

        fn stop_target() -> impl Strategy<Value = StopTarget> {
            prop_oneof![
                prop::sample::select(PIDS.to_vec()).prop_map(|pgid| StopTarget::Job {
                    pgid,
                    names: vec!["npm".to_string()],
                }),
                Just(alone()),
                Just(StopTarget::Never),
            ]
        }

        fn servers() -> impl Strategy<Value = Vec<DevServer>> {
            prop::collection::vec((any::<bool>(), stop_target()), 1..=4).prop_map(|specs| {
                specs
                    .into_iter()
                    .enumerate()
                    .map(|(at, (stale, stop))| {
                        let never = stop == StopTarget::Never;
                        let mut server = server(PIDS[at], PORTS[at], stale, stop);
                        if never {
                            server.launched_by = LaunchedBy::Docker;
                        }
                        server
                    })
                    .collect()
            })
        }

        fn step() -> impl Strategy<Value = Step> {
            let change = prop_oneof![
                Just(Change::Vanish),
                Just(Change::Return),
                prop::sample::select(PIDS.to_vec()).prop_map(Change::Job),
                Just(Change::Alone),
                Just(Change::Never),
                Just(Change::PidReused),
                prop::sample::select(PORTS.to_vec()).prop_map(Change::Port),
            ];
            let pause =
                prop::sample::select(vec![10.0, 300.0, 599.0, 600.0, 2_000.0, 3_000.0, 10_000.0]);
            prop_oneof![
                6 => prop::sample::select(vec![
                    "x", "x", "escape", "j", "k", "down", "up", "home", "end", "1", "a",
                ])
                .prop_map(Step::Key),
                4 => pause.clone().prop_map(Step::Twice),
                3 => pause.prop_map(Step::Wait),
                4 => (0..4_usize, change).prop_map(|(at, change)| Step::Read(at, change)),
                2 => (0..3_u8).prop_map(Step::Outcome),
            ]
        }

        /// The state, the servers the next read lists, and what earlier steps sent.
        struct Run {
            state: State,
            world: Vec<(DevServer, bool)>,
            last_x: Option<f64>,
            sent: Vec<(u32, f64, f64)>,
            last_read: f64,
        }

        impl Run {
            fn read(&mut self, at: usize, change: Change) {
                if let Some((server, listed)) = self.world.get_mut(at) {
                    match change {
                        Change::Vanish => *listed = false,
                        Change::Return => *listed = true,
                        Change::Job(pgid) => {
                            server.stop = StopTarget::Job {
                                pgid,
                                names: vec!["npm".to_string()],
                            };
                        }
                        Change::Alone => server.stop = alone(),
                        Change::Never => server.stop = StopTarget::Never,
                        Change::PidReused => server.start_ms += 5_000.0,
                        Change::Port(port) => server.ports = vec![port],
                    }
                }
                let mut snapshot = self.state.agents.snapshot.clone().expect("a snapshot");
                snapshot.servers = self
                    .world
                    .iter()
                    .filter(|(_, listed)| *listed)
                    .map(|(server, _)| server.clone())
                    .collect();
                snapshot.taken_at = self.state.now;
                self.last_read = self.state.now;
                record_agents(&mut self.state, snapshot);
            }

            /// Presses `key` and checks any stop it sends against what the screen showed.
            fn press(&mut self, key: &str) {
                let server = selected_server(&self.state).cloned();
                let line = stop_line(&self.state);
                let offered = stop_shown(&self.state);
                let gap = self.last_x.map(|at| self.state.now - at);
                if key == "x" {
                    self.last_x = Some(self.state.now);
                }
                press(&mut self.state, key);
                let Some(request) = self.state.agents.stop_request.take() else {
                    return;
                };
                assert_eq!(key, "x");
                assert!(offered, "sent with the session box hidden");
                assert!(
                    gap.is_some_and(|gap| gap >= CONFIRM_AFTER_MS),
                    "a held x sent, {gap:?}"
                );
                let server = server.expect("a server was shown");
                assert_eq!(request.pid, server.pid);
                assert!(same_start(request.start_ms, server.start_ms));
                let (line, _) = line.expect("a confirm line was shown");
                let job = CONFIRM_LINES
                    .iter()
                    .find(|(confirm, _)| *confirm == line)
                    .map(|(_, job)| *job);
                let wanted = match (&server.stop, job) {
                    (StopTarget::Never, _) | (_, None) => {
                        panic!("sent after {line:?} on {server:?}")
                    }
                    (StopTarget::Job { pgid, .. }, Some(true)) => Target::Group(*pgid),
                    (_, Some(true)) => panic!("its job, but {server:?}"),
                    (_, Some(false)) => Target::Pid(server.pid),
                };
                assert_eq!(request.target, wanted);
                if request.signal == Signal::Kill {
                    let seen_running = self.sent.iter().any(|&(pid, start, at)| {
                        pid == server.pid
                            && start == server.start_ms
                            && self.last_read - at >= FORCE_AFTER_MS
                    });
                    assert!(seen_running, "forced before a later read saw it running");
                }
                self.sent
                    .push((server.pid, server.start_ms, self.state.now));
            }

            fn assert_settled(&self) {
                let state = &self.state;
                if let Some(flow) = &state.agents.stop {
                    let server = selected_server(state);
                    assert!(
                        server.is_some_and(|server| flow_is_for(flow, server)),
                        "{flow:?} outlived its server {server:?}"
                    );
                }
                assert!(selected_row(state) < agent_rows(state).max(1));
            }
        }

        proptest! {
            #![proptest_config(crate::ui::arb::config(2048))]

            #[test]
            fn x_sends_only_what_its_line_offered_to_the_server_it_named(
                servers in servers(),
                steps in prop::collection::vec(step(), 1..40),
            ) {
                let mut state = on_server(servers.clone());
                state.now = 1_000_000.0;
                let mut run = Run {
                    state,
                    world: servers.into_iter().map(|server| (server, true)).collect(),
                    last_x: None,
                    sent: Vec::new(),
                    last_read: f64::NEG_INFINITY,
                };
                for step in steps {
                    match step {
                        Step::Key(key) => run.press(key),
                        Step::Twice(pause) => {
                            run.press("x");
                            run.state.now += pause;
                            run.press("x");
                        }
                        Step::Wait(ms) => run.state.now += ms,
                        Step::Read(at, change) => run.read(at, change),
                        Step::Outcome(kind) => {
                            let outcome = match kind {
                                0 => StopOutcome::Sent { at: run.state.now, signal: Signal::Term },
                                1 => StopOutcome::AlreadyStopped,
                                _ => StopOutcome::Failed("denied".to_string()),
                            };
                            record_stop(&mut run.state, outcome);
                        }
                    }
                    run.assert_settled();
                }
            }
        }
    }

    mod selection {
        use super::*;
        use proptest::prelude::*;

        const SESSIONS: [&str; 5] = ["claude:a", "codex:b", "gemini:c", "claude:d", "codex:e"];
        const STATES: [AgentState; 5] = [
            AgentState::Approve,
            AgentState::YourTurn,
            AgentState::Stuck,
            AgentState::Working,
            AgentState::Idle,
        ];

        #[derive(Clone, Debug)]
        enum Step {
            Sessions(Vec<(usize, usize, u8)>),
            Servers(Vec<(u32, u16)>),
            Worktrees(Vec<(usize, u8)>),
            Processes(usize),
            Move(AgentStep),
            Row(usize),
        }

        fn step() -> impl Strategy<Value = Step> {
            prop_oneof![
                prop::collection::vec((0..5_usize, 0..5_usize, 0..4_u8), 0..5)
                    .prop_map(Step::Sessions),
                prop::collection::vec(
                    (2..6_u32, prop::sample::select(vec![3000_u16, 5173, 8080])),
                    0..4
                )
                .prop_map(Step::Servers),
                prop::collection::vec((0..4_usize, 0..4_u8), 0..4).prop_map(Step::Worktrees),
                (0..6_usize).prop_map(Step::Processes),
                prop::sample::select(vec![
                    AgentStep::Up,
                    AgentStep::Down,
                    AgentStep::First,
                    AgentStep::Last
                ])
                .prop_map(Step::Move),
                (0..12_usize).prop_map(Step::Row),
            ]
        }

        /// Whether the item `selected` names is listed.
        fn listed(state: &State, selected: &Selected) -> bool {
            match selected {
                Selected::Session(id) => agent_order(state).iter().any(|session| &session.id == id),
                Selected::Server { pid, port } => {
                    let rows: Vec<_> = server_order(state)
                        .into_iter()
                        .filter(|server| server.pid == *pid)
                        .collect();
                    rows.len() == 1 || rows.iter().any(|server| server.ports.contains(port))
                }
                Selected::Worktree { path } => worktree_order(state)
                    .iter()
                    .any(|worktree| &worktree.path == path),
            }
        }

        proptest! {
            #![proptest_config(crate::ui::arb::config(1024))]

            #[test]
            fn the_cursor_keeps_its_item_and_otherwise_lands_on_a_listed_row(
                steps in prop::collection::vec(step(), 1..30),
            ) {
                let mut state = with_worktrees(&[("/w0", 1)]);
                for step in steps {
                    let before = state.agents.selected.clone();
                    let moved_on_purpose = matches!(step, Step::Move(_) | Step::Row(_));
                    match step {
                        Step::Sessions(list) => {
                            let mut snapshot = state.agents.snapshot.clone().expect("a snapshot");
                            snapshot.sessions = list
                                .into_iter()
                                .map(|(id, kind, since)| session(SESSIONS[id], ToolId::Claude, STATES[kind], f64::from(since)))
                                .collect();
                            snapshot.sessions.dedup_by(|a, b| a.id == b.id);
                            record_agents(&mut state, snapshot);
                        }
                        Step::Servers(list) => {
                            let mut snapshot = state.agents.snapshot.clone().expect("a snapshot");
                            snapshot.servers = list.into_iter().map(|(pid, port)| server(pid, port, false, alone())).collect();
                            record_agents(&mut state, snapshot);
                        }
                        Step::Worktrees(list) => {
                            let list = list
                                .into_iter()
                                .map(|(at, size)| worktree(&format!("/w{at}"), Some(u64::from(size)), size == 0))
                                .collect();
                            record_worktrees(&mut state, list);
                        }
                        Step::Processes(count) => {
                            let list = state.processes.iter().cycle().take(count).cloned().collect();
                            record_processes(&mut state, list);
                        }
                        Step::Move(step) => {
                            select_agent(&mut state, step);
                        }
                        Step::Row(row) => {
                            select_agent_row(&mut state, row);
                        }
                    }
                    let rows = agent_rows(&state);
                    prop_assert!(selected_row(&state) < rows.max(1));
                    prop_assert!(state.proc_selected < state.processes.len().max(1));
                    if let Some(before) = before.filter(|_| !moved_on_purpose) {
                        let still_there = listed(&state, &before);
                        if still_there && !matches!(before, Selected::Server { .. }) {
                            prop_assert_eq!(state.agents.selected.as_ref(), Some(&before));
                        }
                        if let (true, Selected::Server { pid, .. }) = (still_there, &before) {
                            prop_assert_eq!(selected_server(&state).map(|server| server.pid), Some(*pid));
                        }
                    }
                    if let Some(selected) = &state.agents.selected {
                        prop_assert!(listed(&state, selected), "{:?} is not listed", selected);
                    }
                }
            }
        }
    }
}
