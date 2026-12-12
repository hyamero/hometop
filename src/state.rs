use crate::collectors::agents::model::{AgentSession, AgentState, AgentsSnapshot};
use crate::config::{Config, default_config};
use crate::core::greeting::Owner;
use crate::core::num::{js_sort_by, truthy};
use crate::core::types::{Limits, RollupEntry, ToolId};
use crate::keys::{Key, matches_shortcut};
use crate::menu::{menu_key, step_mood, stepped};
use crate::tabs::{TABS, TabId, TabSpec, box_ids};
use crate::view::summaries::SummaryCache;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, shown_fish};
use crate::wallpaper::fish::FishSetting;
use serde::{Deserialize, Deserializer};
use std::collections::{HashMap, HashSet};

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

#[derive(Clone, Debug, PartialEq, Deserialize)]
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
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pressure {
    Normal,
    Warn,
    Critical,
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
    /// The built-in scenes; the app appends the custom ones it finds.
    #[serde(skip, default = "builtin_scenes")]
    pub scenes: Vec<SceneInfo>,
    #[serde(default)]
    pub agents: Agents,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agents {
    pub snapshot: Option<AgentsSnapshot>,
    /// A session id, so the selection stays on a session as rows move.
    pub selected: Option<String>,
    /// The folder session paths show as `~`.
    #[serde(default)]
    pub home: String,
}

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
        scenes: builtin_scenes(),
        agents: Agents::default(),
    }
}

pub fn record_agents(state: &mut State, snapshot: AgentsSnapshot) {
    let old_row = state.agents.selected.as_ref().and_then(|id| {
        agent_order(state)
            .iter()
            .position(|session| &session.id == id)
    });
    state.agents.snapshot = Some(snapshot);
    let order = agent_order(state);
    let still_there = state
        .agents
        .selected
        .as_ref()
        .is_some_and(|id| order.iter().any(|session| &session.id == id));
    if still_there {
        return;
    }
    let successor = old_row.and_then(|row| order.get(row).or(order.last()));
    state.agents.selected = successor.map(|session| session.id.clone());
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

/// The row the Agents tab marks: the selected session's, or the first while none is selected.
fn selected_row(state: &State, order: &[&AgentSession]) -> usize {
    let selected = state.agents.selected.as_ref();
    order
        .iter()
        .position(|session| Some(&session.id) == selected)
        .unwrap_or(0)
}

pub fn selected_agent(state: &State) -> Option<&AgentSession> {
    let order = agent_order(state);
    order.get(selected_row(state, &order)).copied()
}

/// Whether the selection moved.
pub fn select_agent(state: &mut State, step: AgentStep) -> bool {
    let order = agent_order(state);
    let Some(last) = order.len().checked_sub(1) else {
        return false;
    };
    let current = selected_row(state, &order);
    let target = match step {
        AgentStep::First => 0,
        AgentStep::Last => last,
        AgentStep::Up => current.saturating_sub(1),
        AgentStep::Down => (current + 1).min(last),
    };
    select_agent_row(state, target)
}

/// Selects the session on `row` of `agent_order`; whether the selection moved.
pub fn select_agent_row(state: &mut State, row: usize) -> bool {
    let Some(id) = agent_order(state)
        .get(row)
        .map(|session| session.id.clone())
    else {
        return false;
    };
    let moved = state.agents.selected.as_ref() != Some(&id);
    state.agents.selected = Some(id);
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

/// Steps past any fish that looks the same as the one swimming now, so every press changes the pond.
pub fn next_fish(state: &mut State) -> bool {
    let Some(shown) = shown_fish(&state.config.wallpaper, &state.scenes) else {
        return false;
    };
    let mut wallpaper = state.config.wallpaper.clone();
    loop {
        wallpaper.fish = stepped(&FishSetting::ALL, &wallpaper.fish, 1);
        if shown_fish(&wallpaper, &state.scenes) != Some(shown) {
            break;
        }
    }
    state.config.wallpaper.fish = wallpaper.fish;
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
    if typed && key.text == "f" {
        return next_fish(state);
    }
    if typed && key.text == "d" {
        step_mood(state, 1);
        return true;
    }
    if typed && let Some(letter) = tab_letter(&key.text) {
        return set_tab(state, letter as i64);
    }
    if tab_spec(state).id == TabId::Ai {
        return agent_step(key).is_some_and(|step| select_agent(state, step));
    }
    if state.tab != 1 {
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
    use crate::wallpaper::fish::FishSetting;
    use crate::wallpaper::mood::MoodSetting;

    fn press(state: &mut State, shortcut: &str) -> bool {
        handle_key(state, &Key::press(shortcut))
    }

    #[test]
    fn fixture_state_loads() {
        let state = fixture_state();
        assert_eq!(state.tab, 0);
        assert!(!state.processes.is_empty());
        assert_eq!(state.now, 1796841720000.0);
        assert_eq!(
            state.detected,
            [ToolId::Claude, ToolId::Codex, ToolId::Copilot]
        );
        assert_eq!(state.scenes.len(), 7);
    }

    #[test]
    fn digit_toggles_box() {
        let mut state = fixture_state();
        assert!(press(&mut state, "2"));
        assert!(hidden_boxes(&state).contains("ai"));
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
    fn proc_keys_only_on_system_tab() {
        let mut state = fixture_state();
        assert!(!press(&mut state, "down"));
        assert!(!press(&mut state, "right"));
        assert!(!press(&mut state, "r"));
        assert_eq!(
            (state.proc_selected, state.proc_sort, state.proc_reverse),
            (0, ProcSort::Cpu, false)
        );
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
    fn next_fish_skips_lookalikes() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "lily".to_string();
        assert!(next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Goldfish);
        assert!(next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Medaka);
        state.config.wallpaper.fish = FishSetting::Mixed;
        assert!(next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Auto);
        state.config.wallpaper.fish = FishSetting::Axolotls;
        assert!(next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Mixed);
    }

    #[test]
    fn next_fish_does_nothing_without_a_pond() {
        let mut state = fixture_state();
        assert!(!next_fish(&mut state));
        assert!(!press(&mut state, "f"));
        state.config.wallpaper.scene = "none".to_string();
        assert!(!next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Auto);
    }

    #[test]
    fn next_fish_skips_a_pond_that_already_shows_it() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "shallows".to_string();
        assert!(next_fish(&mut state));
        assert_eq!(state.config.wallpaper.fish, FishSetting::Koi);
        state.config.wallpaper.fish = FishSetting::Auto;
        state.config.wallpaper.scene = "maple".to_string();
        press(&mut state, "f");
        assert_eq!(state.config.wallpaper.fish, FishSetting::Koi);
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
    fn copilot_needs_limits() {
        let mut state = fixture_state();
        state.limits.remove(&ToolId::Copilot);
        state.indexing = Some(Indexing { done: 0, total: 1 });
        assert!(!visible_tools(&state).contains(&ToolId::Copilot));
    }

    #[test]
    fn c_steps_scenes_skipping_none_and_is_case_sensitive() {
        let mut state = fixture_state();
        assert!(press(&mut state, "c"));
        assert_eq!(state.config.wallpaper.scene, "ridgeline");
        assert!(!press(&mut state, "C"));
        assert_eq!(state.config.wallpaper.scene, "ridgeline");
        state.config.wallpaper.scene = "maple".to_string();
        press(&mut state, "c");
        assert_eq!(state.config.wallpaper.scene, "nebula");
    }

    #[test]
    fn exact_c_is_case_sensitive() {
        let mut state = fixture_state();
        assert!(!press(&mut state, "C"));
        assert_eq!(state.config.wallpaper.scene, "nebula");
        assert!(!press(&mut state, "D"));
        assert_eq!(state.config.wallpaper.mood, MoodSetting::Auto);
    }

    #[test]
    fn ctrl_d_steps_mood() {
        let mut state = fixture_state();
        assert!(press(&mut state, "ctrl+d"));
        assert_eq!(state.config.wallpaper.mood, MoodSetting::Day);
        assert!(press(&mut state, "d"));
        assert_eq!(state.config.wallpaper.mood, MoodSetting::Night);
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
    fn initial_state_starts_on_the_overview() {
        let state = initial_state(5.0, Owner::default(), default_config());
        assert_eq!(
            (state.now, state.tab, state.menu.is_none(), state.quitting),
            (5.0, 0, true, false)
        );
        assert!(!shows_temps(&state));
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
    fn the_fixture_state_has_no_agents() {
        assert!(fixture_state().agents.snapshot.is_none());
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
        state.agents.selected = Some("claude:b".to_string());
        record_agents(
            &mut state,
            snapshot(vec![
                working("claude:a", 5.0),
                working("claude:d", 4.0),
                working("claude:c", 3.0),
                working("claude:b", 2.0),
            ]),
        );
        assert_eq!(state.agents.selected.as_deref(), Some("claude:b"));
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
        state.agents.selected = Some("claude:b".to_string());
        record_agents(
            &mut state,
            snapshot(vec![working("claude:a", 3.0), working("claude:c", 1.0)]),
        );
        assert_eq!(state.agents.selected.as_deref(), Some("claude:c"));
        state.agents.selected = Some("claude:c".to_string());
        record_agents(&mut state, snapshot(vec![working("claude:a", 3.0)]));
        assert_eq!(state.agents.selected.as_deref(), Some("claude:a"));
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
        assert_eq!(state.agents.selected.as_deref(), Some("claude:a"));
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
        assert_eq!(state.agents.selected.as_deref(), Some("claude:b"));
        assert!(!select_agent(&mut state, AgentStep::Down));
        assert_eq!(state.agents.selected.as_deref(), Some("claude:b"));
        assert!(select_agent(&mut state, AgentStep::First));
        assert!(select_agent(&mut state, AgentStep::Last));
        assert!(select_agent(&mut state, AgentStep::Up));
        assert_eq!(state.agents.selected.as_deref(), Some("claude:a"));
    }
}
