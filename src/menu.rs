use crate::config::Interval;
use crate::core::types::ToolId;
use crate::keys::{Key, matches_shortcut};
use crate::state::{MenuPage, MenuState, State, shows_temps};
use crate::wallpaper::catalog::{scene_choices, shown_fish};
use crate::wallpaper::fish::FishSetting;
use crate::wallpaper::mood::MoodSetting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainTarget {
    Page(MenuPage),
    Quit,
}

pub struct MainItem {
    pub target: MainTarget,
    pub label: &'static str,
    pub hotkey: &'static str,
}

pub const MAIN_ITEMS: [MainItem; 3] = [
    MainItem {
        target: MainTarget::Page(MenuPage::Options),
        label: "Options",
        hotkey: "o",
    },
    MainItem {
        target: MainTarget::Page(MenuPage::Help),
        label: "Help",
        hotkey: "h",
    },
    MainItem {
        target: MainTarget::Quit,
        label: "Quit",
        hotkey: "q",
    },
];

/// What pressing or stepping an options row does to the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionAction {
    ToggleTool(ToolId),
    ToggleTemps,
    Interval,
    Scene,
    Fish,
    Mood,
}

#[derive(Clone, Debug)]
pub struct OptionRow {
    pub section: &'static str,
    pub label: String,
    pub value: String,
    /// A headline, then paragraphs; the menu wraps them to fit.
    pub description: Vec<String>,
    pub press: OptionAction,
    pub step: Option<OptionAction>,
}

pub fn tick_mark(on: bool) -> &'static str {
    if on { "✓" } else { "☐" }
}

pub fn stepped<T: PartialEq + Clone>(list: &[T], current: &T, direction: i64) -> T {
    let count = list.len() as i64;
    if count == 0 {
        return current.clone();
    }
    let index = list.iter().position(|entry| entry == current).unwrap_or(0) as i64;
    list[((index + direction + count) % count) as usize].clone()
}

fn toggle_tool(state: &mut State, tool: ToolId) {
    let unticked = &mut state.config.unticked_tools;
    if unticked.contains(&tool) {
        unticked.retain(|entry| *entry != tool);
    } else {
        unticked.push(tool);
    }
}

fn step_interval(state: &mut State, direction: i64) {
    state.config.interval_ms = stepped(&Interval::ALL, &state.config.interval_ms, direction);
}

fn step_scene(state: &mut State, direction: i64) {
    let ids: Vec<String> = scene_choices(&state.scenes)
        .into_iter()
        .map(|scene| scene.id)
        .collect();
    state.config.wallpaper.scene = stepped(&ids, &state.config.wallpaper.scene, direction);
}

fn step_fish(state: &mut State, direction: i64) {
    state.config.wallpaper.fish =
        stepped(&FishSetting::ALL, &state.config.wallpaper.fish, direction);
}

fn fish_name(state: &State) -> String {
    let wallpaper = &state.config.wallpaper;
    if wallpaper.fish != FishSetting::Auto {
        return capitalize(wallpaper.fish.as_str());
    }
    match shown_fish(wallpaper, &state.scenes) {
        Some(shown) => format!("Auto · {}", shown.as_str()),
        None => "Auto".to_string(),
    }
}

pub fn step_mood(state: &mut State, direction: i64) {
    state.config.wallpaper.mood =
        stepped(&MoodSetting::ALL, &state.config.wallpaper.mood, direction);
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn choice(value: &str) -> String {
    format!("◂ {value} ▸")
}

pub fn apply(state: &mut State, action: OptionAction, direction: i64) {
    match action {
        OptionAction::ToggleTool(tool) => toggle_tool(state, tool),
        OptionAction::ToggleTemps => state.config.temps = Some(!shows_temps(state)),
        OptionAction::Interval => step_interval(state, direction),
        OptionAction::Scene => step_scene(state, direction),
        OptionAction::Fish => step_fish(state, direction),
        OptionAction::Mood => step_mood(state, direction),
    }
}

fn paragraphs(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_string()).collect()
}

pub fn option_rows(state: &State) -> Vec<OptionRow> {
    let mut rows: Vec<OptionRow> = state
        .detected
        .iter()
        .map(|&tool| {
            let name = tool.display_name();
            OptionRow {
                section: "AI tools",
                label: format!(
                    "{} {name}",
                    tick_mark(!state.config.unticked_tools.contains(&tool))
                ),
                value: String::new(),
                description: vec![
                    format!("Show {name} on the Overview and Agents tabs."),
                    "Unticked tools are hidden everywhere, and hometop stops checking their plan limits.".to_string(),
                ],
                press: OptionAction::ToggleTool(tool),
                step: None,
            }
        })
        .collect();
    let scene_name = scene_choices(&state.scenes)
        .into_iter()
        .find(|scene| scene.id == state.config.wallpaper.scene)
        .map_or_else(|| state.config.wallpaper.scene.clone(), |scene| scene.name);
    rows.push(OptionRow {
        section: "System",
        label: format!("{} Show temperatures", tick_mark(shows_temps(state))),
        value: String::new(),
        description: paragraphs(&[
            "Read CPU, SSD and battery temperatures.",
            "Needs the Xcode command-line tools, never sudo. Hidden when they are unavailable.",
        ]),
        press: OptionAction::ToggleTemps,
        step: None,
    });
    rows.push(OptionRow {
        section: "System",
        label: "Update interval".to_string(),
        value: choice(&format!("{} s", state.config.interval_ms.ms() / 1000)),
        description: paragraphs(&[
            "How often system stats refresh.",
            "Use ← and → to change it.",
        ]),
        press: OptionAction::Interval,
        step: Some(OptionAction::Interval),
    });
    rows.push(OptionRow {
        section: "Wallpaper",
        label: "Scene".to_string(),
        value: choice(&scene_name),
        description: paragraphs(&[
            "The place the pond shows in the spare rows.",
            "The wallpaper fills rows no box needs, above github on the Overview. Your own scripts in ~/.config/hometop/wallpapers appear here too.",
        ]),
        press: OptionAction::Scene,
        step: Some(OptionAction::Scene),
    });
    rows.push(OptionRow {
        section: "Wallpaper",
        label: "Fish".to_string(),
        value: choice(&fish_name(state)),
        description: paragraphs(&[
            "What swims in a pond.",
            "Auto lets each pond keep its own: koi under the lilies, a mix in the shallows, ducks by the maple bridge. Any other choice follows you from pond to pond.",
        ]),
        press: OptionAction::Fish,
        step: Some(OptionAction::Fish),
    });
    rows.push(OptionRow {
        section: "Wallpaper",
        label: "Mood".to_string(),
        value: choice(&capitalize(state.config.wallpaper.mood.as_str())),
        description: paragraphs(&[
            "The light and weather over the wallpaper.",
            "Auto follows your clock, fading through dawn and dusk. Day and night hold the light; rain keeps the clock's light and adds rain, or snow on the ridgeline.",
        ]),
        press: OptionAction::Mood,
        step: Some(OptionAction::Mood),
    });
    rows
}

fn move_index(state: &mut State, count: usize, step: i64) {
    if let Some(menu) = &mut state.menu {
        menu.index = ((menu.index as i64 + step + count as i64) % count as i64) as usize;
    }
}

pub fn choose_main(state: &mut State, target: MainTarget) {
    match target {
        MainTarget::Quit => state.quitting = true,
        MainTarget::Page(page) => state.menu = Some(MenuState { page, index: 0 }),
    }
}

pub fn menu_key(state: &mut State, key: &Key) -> bool {
    let Some(menu) = state.menu else {
        return false;
    };
    if matches_shortcut(key, "escape") {
        state.menu = match menu.page {
            MenuPage::Main => None,
            _ => Some(MenuState {
                page: MenuPage::Main,
                index: 0,
            }),
        };
        return true;
    }
    if matches_shortcut(key, "m") {
        state.menu = None;
        return true;
    }
    match menu.page {
        MenuPage::Main => {
            let typed = key.name == "char";
            if let Some(item) = MAIN_ITEMS
                .iter()
                .find(|item| typed && item.hotkey == key.text)
            {
                choose_main(state, item.target);
            }
            if matches_shortcut(key, "up") {
                move_index(state, MAIN_ITEMS.len(), -1);
            }
            if matches_shortcut(key, "down") {
                move_index(state, MAIN_ITEMS.len(), 1);
            }
            if matches_shortcut(key, "enter")
                && let Some(selected) = MAIN_ITEMS.get(menu.index)
            {
                choose_main(state, selected.target);
            }
        }
        MenuPage::Options => {
            let rows = option_rows(state);
            let row = rows.get(menu.index);
            if matches_shortcut(key, "up") {
                move_index(state, rows.len(), -1);
            }
            if matches_shortcut(key, "down") {
                move_index(state, rows.len(), 1);
            }
            if (matches_shortcut(key, "enter") || matches_shortcut(key, "space"))
                && let Some(row) = row
            {
                apply(state, row.press, 1);
            }
            if matches_shortcut(key, "left")
                && let Some(action) = row.and_then(|row| row.step)
            {
                apply(state, action, -1);
            }
            if matches_shortcut(key, "right")
                && let Some(action) = row.and_then(|row| row.step)
            {
                apply(state, action, 1);
            }
        }
        MenuPage::Help => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::ToolId;
    use crate::state::{MenuPage, fixture_state, handle_key};
    use crate::wallpaper::fish::FishSetting;
    use crate::wallpaper::mood::MoodSetting;

    fn press(state: &mut State, keys: &[&str]) {
        for name in keys {
            handle_key(state, &Key::press(name));
        }
    }

    fn page(state: &State) -> Option<MenuPage> {
        state.menu.as_ref().map(|menu| menu.page)
    }

    fn row_index(state: &State, label: &str) -> usize {
        option_rows(state)
            .iter()
            .position(|row| row.label == label)
            .expect("row")
    }

    fn open_row(state: &mut State, label: &str) {
        press(state, &["m", "o"]);
        for _ in 0..row_index(state, label) {
            press(state, &["down"]);
        }
    }

    fn value_of(state: &State, label: &str) -> String {
        option_rows(state)[row_index(state, label)].value.clone()
    }

    #[test]
    fn m_opens_the_menu_and_o_opens_its_options() {
        let mut state = fixture_state();
        press(&mut state, &["m"]);
        assert_eq!(page(&state), Some(MenuPage::Main));
        press(&mut state, &["o"]);
        assert_eq!(page(&state), Some(MenuPage::Options));
    }

    #[test]
    fn unticking_a_tool_with_enter() {
        let mut state = fixture_state();
        press(&mut state, &["m", "o"]);
        let codex = state
            .detected
            .iter()
            .position(|tool| *tool == ToolId::Codex)
            .unwrap();
        for _ in 0..codex {
            press(&mut state, &["down"]);
        }
        press(&mut state, &["enter"]);
        assert_eq!(state.config.unticked_tools, [ToolId::Codex]);
        assert_eq!(option_rows(&state)[codex].label, "☐ Codex");
        press(&mut state, &["escape", "escape"]);
        assert!(state.menu.is_none());
    }

    #[test]
    fn keys_go_to_the_menu_not_the_boxes_beneath_it() {
        let mut state = fixture_state();
        press(&mut state, &["m", "2", "tab"]);
        assert!(state.config.hidden.overview.is_empty());
        assert_eq!(state.tab, 0);
    }

    #[test]
    fn the_interval_row_cycles_with_left_and_right() {
        let mut state = fixture_state();
        press(&mut state, &["m", "o"]);
        for _ in 0..=state.detected.len() {
            press(&mut state, &["down"]);
        }
        assert_eq!(value_of(&state, "Update interval"), "◂ 2 s ▸");
        press(&mut state, &["right"]);
        assert_eq!(state.config.interval_ms.ms(), 5000);
        press(&mut state, &["right"]);
        assert_eq!(state.config.interval_ms.ms(), 1000);
        press(&mut state, &["left"]);
        assert_eq!(state.config.interval_ms.ms(), 5000);
    }

    #[test]
    fn q_in_the_menu_quits() {
        let mut state = fixture_state();
        press(&mut state, &["m", "q"]);
        assert!(state.quitting);
    }

    #[test]
    fn escape_steps_back_from_a_page_to_the_menu_then_closes_it() {
        let mut state = fixture_state();
        press(&mut state, &["m", "h"]);
        assert_eq!(page(&state), Some(MenuPage::Help));
        press(&mut state, &["escape"]);
        assert_eq!(page(&state), Some(MenuPage::Main));
        press(&mut state, &["escape"]);
        assert!(state.menu.is_none());
    }

    #[test]
    fn space_ticks_a_tool_again() {
        let mut state = fixture_state();
        state.config.unticked_tools = vec![ToolId::Claude];
        press(&mut state, &["m", "o", "space"]);
        assert!(state.config.unticked_tools.is_empty());
    }

    #[test]
    fn m_closes_the_menu_from_any_page() {
        let mut state = fixture_state();
        press(&mut state, &["m", "h", "m"]);
        assert!(state.menu.is_none());
    }

    #[test]
    fn the_temperature_tick_follows_the_machine_until_the_user_picks() {
        let mut state = fixture_state();
        state.temps_readable = true;
        assert_eq!(
            option_rows(&state)[state.detected.len()].label,
            "✓ Show temperatures"
        );
        open_row(&mut state, "✓ Show temperatures");
        press(&mut state, &["enter"]);
        assert_eq!(state.config.temps, Some(false));
        assert_eq!(
            option_rows(&state)[state.detected.len()].label,
            "☐ Show temperatures"
        );
    }

    #[test]
    fn the_options_list_the_wallpaper_scene_fish_and_mood() {
        let state = fixture_state();
        assert_eq!(value_of(&state, "Scene"), "◂ Nebula ▸");
        assert_eq!(value_of(&state, "Fish"), "◂ Auto ▸");
        assert_eq!(value_of(&state, "Mood"), "◂ Auto ▸");
        let sections: Vec<&str> = option_rows(&state).iter().map(|row| row.section).collect();
        assert_eq!(&sections[sections.len() - 3..], ["Wallpaper"; 3]);
    }

    #[test]
    fn on_a_pond_the_fish_row_names_the_ponds_own_fish() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "lily".to_string();
        assert_eq!(value_of(&state, "Scene"), "◂ Lily cover ▸");
        assert_eq!(value_of(&state, "Fish"), "◂ Auto · koi ▸");
    }

    #[test]
    fn left_and_right_step_through_the_scenes_and_wrap() {
        let mut state = fixture_state();
        open_row(&mut state, "Scene");
        press(&mut state, &["right"]);
        assert_eq!(state.config.wallpaper.scene, "ridgeline");
        press(&mut state, &["left", "left"]);
        assert_eq!(state.config.wallpaper.scene, "none");
        assert_eq!(value_of(&state, "Scene"), "◂ None ▸");
        press(&mut state, &["left"]);
        assert_eq!(state.config.wallpaper.scene, "maple");
    }

    #[test]
    fn the_fish_row_steps_through_every_fish_auto_included() {
        let mut state = fixture_state();
        open_row(&mut state, "Fish");
        press(&mut state, &["right"]);
        assert_eq!(state.config.wallpaper.fish, FishSetting::Koi);
        assert_eq!(value_of(&state, "Fish"), "◂ Koi ▸");
        press(&mut state, &["right"]);
        assert_eq!(state.config.wallpaper.fish, FishSetting::Goldfish);
        press(&mut state, &["left", "left", "left"]);
        assert_eq!(state.config.wallpaper.fish, FishSetting::Mixed);
    }

    #[test]
    fn the_mood_steps_auto_day_night_rain() {
        let mut state = fixture_state();
        open_row(&mut state, "Mood");
        let seen: Vec<MoodSetting> = (0..4)
            .map(|_| {
                press(&mut state, &["right"]);
                state.config.wallpaper.mood
            })
            .collect();
        assert_eq!(
            seen,
            [
                MoodSetting::Day,
                MoodSetting::Night,
                MoodSetting::Rain,
                MoodSetting::Auto
            ]
        );
    }

    #[test]
    fn enter_on_a_step_row_steps_forward() {
        let mut state = fixture_state();
        open_row(&mut state, "Mood");
        press(&mut state, &["enter"]);
        assert_eq!(state.config.wallpaper.mood, MoodSetting::Day);
    }

    #[test]
    fn main_menu_moves_with_arrows_and_enter() {
        let mut state = fixture_state();
        press(&mut state, &["m", "down", "enter"]);
        assert_eq!(page(&state), Some(MenuPage::Help));
        press(&mut state, &["escape", "up", "up"]);
        assert_eq!(state.menu.as_ref().unwrap().index, 1);
        press(&mut state, &["up"]);
        press(&mut state, &["up"]);
        assert_eq!(state.menu.as_ref().unwrap().index, 2);
        press(&mut state, &["enter"]);
        assert!(state.quitting);
    }

    #[test]
    fn stepped_wraps_and_starts_from_the_front_when_absent() {
        assert_eq!(stepped(&[1, 2, 3], &3, 1), 1);
        assert_eq!(stepped(&[1, 2, 3], &1, -1), 3);
        assert_eq!(stepped(&[1, 2, 3], &9, 1), 2);
        assert_eq!(stepped(&[] as &[i32], &9, 1), 9);
    }

    #[test]
    fn step_mood_goes_around() {
        let mut state = fixture_state();
        step_mood(&mut state, -1);
        assert_eq!(state.config.wallpaper.mood, MoodSetting::Rain);
    }
}
