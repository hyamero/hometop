//! What the golden-screen tests share: the fixture state, scenarios and the golden generator's patch and key handling.

use hometop::collectors::agents::model::AgentsSnapshot;
use hometop::collectors::worktrees::Worktree;
use hometop::keys::Key;
use hometop::state::{CpuTemps, MenuPage, MenuState, State, Temps, visible_tools};
use hometop::wallpaper::mood::MoodSetting;
use serde::Deserialize;
use std::collections::HashMap;

const SCENARIOS: &str = include_str!("../golden/scenarios.json");
const RUST_SCENARIOS: &str = include_str!("../golden/rust/scenarios.json");
const KEY_NAMES: [&str; 11] = [
    "tab",
    "shift+tab",
    "escape",
    "enter",
    "up",
    "down",
    "left",
    "right",
    "space",
    "home",
    "end",
];

pub fn load_fixture_state() -> State {
    hometop::state::fixture_state()
}

/// The key tui produces for `name` on a legacy terminal; panics on a name the generator would refuse.
pub fn key(name: &str) -> Key {
    assert!(
        KEY_NAMES.contains(&name) || name.chars().count() == 1,
        "unknown key {name}"
    );
    Key::press(name)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuPatch {
    pub page: MenuPage,
    pub index: usize,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Patch {
    pub tab: Option<usize>,
    pub hidden: Option<HashMap<String, Vec<String>>>,
    pub scene: Option<String>,
    pub mood: Option<MoodSetting>,
    pub menu: Option<MenuPatch>,
    pub now_offset_ms: Option<f64>,
    pub tweak: Option<String>,
    /// A snapshot in `tests/fixtures/agents/snapshots`, by file name without `.json`.
    pub agents: Option<String>,
    /// A list in `tests/fixtures/worktrees`, by file name without `.json`.
    pub worktrees: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    pub columns: u16,
    pub rows: u16,
    pub patch: Option<Patch>,
    #[serde(default)]
    pub keys: Vec<String>,
    pub hover: Option<(u16, u16)>,
    pub click: Option<(u16, u16)>,
    pub frames: Option<u32>,
}

/// The 0.1.0 scenarios, then the ones the Rust app added.
pub fn scenarios() -> Vec<Scenario> {
    let mut all: Vec<Scenario> = serde_json::from_str(SCENARIOS).expect("scenarios.json");
    all.extend(serde_json::from_str::<Vec<Scenario>>(RUST_SCENARIOS).expect("rust/scenarios.json"));
    all
}

/// A Mac that reports its CPU, SSD and battery temperatures.
fn sensors(state: &mut State) {
    state.temps = Some(Temps {
        cpu: Some(CpuTemps {
            mean: 58.0,
            max: 63.0,
        }),
        ssd: Some(41.0),
        battery: Some(33.0),
    });
    state.cpu_temp_history = (0..120)
        .map(|step| 54.0 + 4.0 * (f64::from(step) / 9.0).sin())
        .collect();
}

fn limit_red_95(state: &mut State) {
    let tool = visible_tools(state)
        .first()
        .copied()
        .expect("limit-red-95: no visible tool with a limit window");
    let window = state
        .limits
        .get_mut(&tool)
        .and_then(|limits| limits.value.as_mut())
        .and_then(|limits| limits.windows.first_mut())
        .expect("limit-red-95: no visible tool with a limit window");
    window.used_percent = 95.0;
}

fn hidden_list<'a>(state: &'a mut State, tab: &str) -> &'a mut Vec<String> {
    let config = &mut state.config.hidden;
    match tab {
        "overview" => &mut config.overview,
        "system" => &mut config.system,
        "ai" => &mut config.ai,
        other => panic!("unknown tab {other}"),
    }
}

fn agents_snapshot(name: &str) -> AgentsSnapshot {
    let path = format!(
        "{}/tests/fixtures/agents/snapshots/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&source).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn worktrees(name: &str) -> Vec<Worktree> {
    let path = format!(
        "{}/tests/fixtures/worktrees/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&source).unwrap_or_else(|error| panic!("{path}: {error}"))
}

pub fn apply_patch(state: &mut State, patch: &Patch) {
    if let Some(tab) = patch.tab {
        state.tab = tab;
    }
    for (tab, ids) in patch.hidden.iter().flatten() {
        *hidden_list(state, tab) = ids.clone();
    }
    if let Some(scene) = &patch.scene {
        state.config.wallpaper.scene = scene.clone();
    }
    if let Some(mood) = patch.mood {
        state.config.wallpaper.mood = mood;
    }
    if let Some(menu) = &patch.menu {
        state.menu = Some(MenuState {
            page: menu.page,
            index: menu.index,
        });
    }
    if let Some(offset) = patch.now_offset_ms {
        state.now += offset;
    }
    if let Some(name) = &patch.agents {
        state.agents.snapshot = Some(agents_snapshot(name));
    }
    if let Some(name) = &patch.worktrees {
        state.worktrees = worktrees(name);
    }
    match patch.tweak.as_deref() {
        None => {}
        Some("limit-red-95") => limit_red_95(state),
        Some("sensors") => sensors(state),
        Some(other) => panic!("unknown tweak {other}"),
    }
}
