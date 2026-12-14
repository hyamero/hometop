//! The menu drawn over a dimmed dashboard: the main page, the options and the help.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::num::{pad_end, pad_start};
use crate::menu::{MAIN_ITEMS, option_rows};
use crate::state::{MenuPage, State};
use crate::ui::draw::Ink;
use crate::ui::layout::center;
use crate::ui::text::{text, truncate, width_of, wrap};
use crate::view::banner::{draw_logo, logo_size};
use crate::view::clicks::{Action, Clicks};
use crate::view::dim::dim_screen;
use crate::view::frame::{BoxTitle, draw_box_frame};
use crate::view::palette::{Inks, PANEL};
use crate::view::pixels::Pixels;

const LOGO_WORD: &str = "hometop";
const BACKDROP_DIM: f64 = 0.6;

pub fn menu_top(screen_rows: i32, box_rows: i32) -> i32 {
    1.max((screen_rows - box_rows).div_euclid(3))
}

const HELP_ROWS: [(&str, &str); 14] = [
    ("tab  shift+tab", "Switch tab"),
    ("o  s  a", "Open Overview, System or Agents"),
    ("1 … 7", "Hide or show a box"),
    ("⋯", "A box with no room right now"),
    ("m  esc", "Open or close this menu"),
    ("?  h", "Show this help"),
    ("c  f  d", "Next wallpaper place, fish, mood"),
    ("↑  ↓  j  k", "Select a process, agent or row"),
    ("x", "Stop a dev server (x again to confirm)"),
    ("r", "Reverse the process order"),
    ("←  →", "Change the process sort"),
    ("q  ctrl+c", "Quit"),
    ("mouse", "Click tabs, buttons and hint entries;"),
    ("", "hover charts and contribution days"),
];

const MAIN_FOOTER: &str = "↑↓ select   enter open   esc close";
const OPTIONS_FOOTER: &str = "↑↓ select   enter toggle   ←→ change   esc back";
const HELP_FOOTER: &str = "esc back";

/// A rect from signed cell coordinates; a negative size is nothing.
fn rect_of(x: i32, y: i32, columns: i32, rows: i32) -> Rect {
    let cell = |value: i32| value.clamp(0, i32::from(u16::MAX)) as u16;
    Rect::new(cell(x), cell(y), cell(columns), cell(rows))
}

struct Menu<'a> {
    buf: &'a mut Buffer,
    clicks: &'a mut Clicks,
    look: &'a Inks,
}

impl Menu<'_> {
    fn overlay(&mut self, columns: i32, rows: i32, name: &str, footer: &str) -> Rect {
        let screen = self.buf.area;
        let centred = center(
            screen,
            columns.min(i32::from(screen.width) - 2),
            rows.min(i32::from(screen.height) - 2),
        );
        let top = menu_top(i32::from(screen.height), i32::from(centred.height));
        let outer = rect_of(
            i32::from(centred.x),
            top,
            i32::from(centred.width),
            i32::from(centred.height),
        );
        let title = BoxTitle {
            name,
            border: Some(self.look.menu_border),
            ..BoxTitle::default()
        };
        let inner = draw_box_frame(self.buf, outer, &title, self.look, self.clicks).rect;
        let footer_y = i32::from(outer.y) + i32::from(outer.height) - 1;
        let footer_text = format!(" {footer} ");
        let footer_width = i32::from(width_of(&footer_text));
        if footer_width + 4 <= i32::from(outer.width) {
            let x = i32::from(outer.x) + i32::from(outer.width) - 2 - footer_width;
            text(self.buf, x, footer_y, &footer_text, &self.look.faint, None);
        }
        inner
    }

    fn centered(&mut self, rect: Rect, y: i32, value: &str, ink: &Ink) -> i32 {
        let spare = i32::from(rect.width) - i32::from(width_of(value));
        let x = i32::from(rect.x) + spare.div_euclid(2).max(0);
        text(self.buf, x, y, value, ink, Some(rect));
        x
    }

    fn main(&mut self, pixels: &mut Pixels, state: &State) {
        let (_, logo_rows) = logo_size(LOGO_WORD, 44);
        let inner = self.overlay(
            50,
            logo_rows + MAIN_ITEMS.len() as i32 * 2 + 4,
            "menu",
            MAIN_FOOTER,
        );
        let logo = rect_of(
            i32::from(inner.x),
            i32::from(inner.y),
            i32::from(inner.width),
            logo_rows,
        );
        draw_logo(self.buf, pixels, logo, LOGO_WORD, PANEL);
        let selected = state.menu.map_or(0, |menu| menu.index);
        for (index, item) in MAIN_ITEMS.iter().enumerate() {
            let y = i32::from(inner.y) + logo_rows + 1 + index as i32 * 2;
            if y >= i32::from(inner.y) + i32::from(inner.height) {
                continue;
            }
            let active = index == selected;
            let label = if active {
                format!("▸ {} ◂", item.label)
            } else {
                format!("  {}  ", item.label)
            };
            let (body, hotkey) = if active {
                (&self.look.selected, &self.look.selected_hotkey)
            } else {
                (&self.look.plain, &self.look.hotkey)
            };
            let x = self.centered(inner, y, &label, body);
            let initial: String = item.label.chars().take(1).collect();
            text(self.buf, x + 2, y, &initial, hotkey, None);
            self.clicks.on_cells(
                x,
                y,
                i32::from(width_of(&label)),
                1,
                Action::MenuItem(index),
            );
        }
    }

    fn options(&mut self, state: &State) {
        let rows = option_rows(state);
        let mut sections: Vec<&str> = rows.iter().map(|row| row.section).collect();
        sections.dedup();
        let inner = self.overlay(
            76,
            rows.len() as i32 + sections.len() as i32 * 2 + 1,
            "options",
            OPTIONS_FOOTER,
        );
        let (inner_x, inner_y) = (i32::from(inner.x), i32::from(inner.y));
        let inner_columns = i32::from(inner.width);
        let inner_rows = i32::from(inner.height);
        let list_width = 34.min(inner_columns.div_euclid(2));
        let selected = state.menu.map_or(0, |menu| menu.index);
        let mut headings: Vec<(i32, &str)> = Vec::new();
        let mut lines: Vec<i32> = Vec::new();
        let mut line = -1;
        for (index, row) in rows.iter().enumerate() {
            let previous = index.checked_sub(1).map(|before| rows[before].section);
            if Some(row.section) != previous {
                line += if index == 0 { 1 } else { 2 };
                headings.push((line, row.section));
            }
            line += 1;
            lines.push(line);
        }
        let scroll = 0.max(lines.get(selected).copied().unwrap_or(0) - (inner_rows - 1));
        let row_at =
            |at: i32| (at >= scroll && at - scroll < inner_rows).then(|| inner_y + at - scroll);
        for (at, section) in headings {
            if let Some(y) = row_at(at) {
                text(self.buf, inner_x, y, section, &self.look.muted, Some(inner));
            }
        }
        for (index, row) in rows.iter().enumerate() {
            let Some(y) = row_at(lines[index]) else {
                continue;
            };
            let active = index == selected;
            let value = if row.value.is_empty() {
                String::new()
            } else {
                let room = list_width - i32::from(width_of(&row.label)) - 3;
                pad_start(&row.value, room.max(0) as usize, " ")
            };
            let entry = format!(" {} {value}", row.label);
            let ink = if active {
                &self.look.selected
            } else {
                &self.look.plain
            };
            let padded = pad_end(&entry, list_width as usize, " ");
            text(
                self.buf,
                inner_x,
                y,
                &truncate(&padded, list_width),
                ink,
                None,
            );
            self.clicks
                .on_cells(inner_x, y, list_width, 1, Action::OptionPress(index));
        }
        let description = rows.get(selected).map_or(&[][..], |row| &row.description);
        let pane_x = inner_x + list_width + 3;
        let pane_columns = inner_columns - list_width - 3;
        let pane = rect_of(pane_x, inner_y, pane_columns, inner_rows);
        let mut y = inner_y;
        for (index, paragraph) in description.iter().enumerate() {
            let ink = if index == 0 {
                &self.look.bold
            } else {
                &self.look.muted
            };
            for wrapped in wrap(paragraph, pane_columns) {
                text(self.buf, pane_x, y, &wrapped, ink, Some(pane));
                y += 1;
            }
            y += 1;
        }
    }

    fn help(&mut self) {
        let inner = self.overlay(64, HELP_ROWS.len() as i32 + 4, "help", HELP_FOOTER);
        let widest = HELP_ROWS
            .iter()
            .map(|(key, _)| i32::from(width_of(key)))
            .max()
            .unwrap_or(0);
        let key_width = widest + 2;
        for (index, (key, description)) in HELP_ROWS.iter().enumerate() {
            let y = i32::from(inner.y) + index as i32;
            if y >= i32::from(inner.y) + i32::from(inner.height) {
                continue;
            }
            let key_x = i32::from(inner.x) + key_width - 2 - i32::from(width_of(key));
            text(self.buf, key_x, y, key, &self.look.hotkey, Some(inner));
            let description_x = i32::from(inner.x) + key_width;
            text(
                self.buf,
                description_x,
                y,
                description,
                &self.look.plain,
                Some(inner),
            );
        }
    }
}

pub fn draw_menu(
    buf: &mut Buffer,
    pixels: &mut Pixels,
    clicks: &mut Clicks,
    state: &State,
    look: &Inks,
) {
    let Some(menu) = state.menu else {
        return;
    };
    clicks.on(buf.area, Action::Swallow);
    dim_screen(buf, BACKDROP_DIM);
    let mut view = Menu { buf, clicks, look };
    match menu.page {
        MenuPage::Main => view.main(pixels, state),
        MenuPage::Options => view.options(state),
        MenuPage::Help => view.help(),
    }
}

#[cfg(test)]
mod tests {
    use crate::menu::option_rows;
    use crate::state::{MenuPage, fixture_state};
    use crate::view::testing::App;
    use crate::wallpaper::fish::FishSetting;
    use crate::wallpaper::mood::MoodSetting;

    fn open(columns: u16, rows: u16) -> App {
        App::open(fixture_state(), columns, rows)
    }

    fn open_row(app: &mut App, label: &str) {
        app.press("m");
        app.press("o");
        let index = option_rows(&app.state)
            .iter()
            .position(|row| row.label == label)
            .expect("an options row");
        for _ in 0..index {
            app.press("down");
        }
    }

    fn contains(screen: &str, pattern: &[&str]) -> bool {
        pattern.iter().all(|piece| screen.contains(piece))
    }

    /// `label` followed by spaces and then `value`, as the options list draws a row.
    fn shows_row(screen: &str, label: &str, value: &str) -> bool {
        screen.lines().any(|line| {
            line.find(label).is_some_and(|at| {
                let rest = line[at + label.len()..].trim_start_matches(' ');
                rest.starts_with(value) && line[at + label.len()..].starts_with(' ')
            })
        })
    }

    #[test]
    fn m_opens_the_menu_and_o_opens_its_options() {
        let mut app = open(80, 24);
        app.press("m");
        assert!(contains(&app.text(), &["Options", "Help", "Quit"]));
        app.press("o");
        assert!(contains(&app.text(), &["Codex", "Update interval"]));
    }

    #[test]
    fn unticking_a_tool_hides_it_everywhere_once_the_menu_closes() {
        let mut app = open(120, 40);
        assert!(app.text().contains("Codex"));
        app.press("m");
        app.press("o");
        let codex = app
            .state
            .detected
            .iter()
            .position(|tool| tool.display_name() == "Codex")
            .expect("codex detected");
        for _ in 0..codex {
            app.press("down");
        }
        app.press("enter");
        assert!(app.text().contains("☐ Codex"));
        app.press("escape");
        app.press("escape");
        assert!(app.state.menu.is_none());
        assert!(!app.text().contains("Codex"));
    }

    #[test]
    fn the_help_page_lists_every_key() {
        let mut app = open(80, 24);
        app.press("?");
        assert!(contains(
            &app.text(),
            &["Hide or show a box", "Change the process sort", "⋯"]
        ));
    }

    #[test]
    fn the_interval_row_is_listed_below_the_tools() {
        let mut app = open(80, 24);
        app.press("m");
        app.press("o");
        for _ in 0..=app.state.detected.len() {
            app.press("down");
        }
        assert!(app.text().contains("Update interval"));
    }

    #[test]
    fn hovering_a_chart_under_the_open_menu_draws_no_tip_over_it() {
        let mut state = fixture_state();
        state.tab = 2;
        let mut app = App::open(state, 120, 40);
        app.press("m");
        app.hover(80, 20);
        assert!(!app.text().contains("total"));
    }

    #[test]
    fn the_menu_sits_in_the_upper_third_of_the_screen() {
        let mut app = open(100, 40);
        app.press("m");
        let lines = app.screen();
        let top = lines
            .iter()
            .position(|line| line.find("╭─┤menu├").is_some_and(|at| at > 0))
            .expect("the menu top");
        let bottom = lines
            .iter()
            .rposition(|line| line.contains("esc close"))
            .expect("the footer");
        let box_rows = (bottom - top + 1) as i32;
        assert!(top as i32 <= (40 - box_rows) / 3, "menu top {top}");
        assert!(top >= 1);
    }

    #[test]
    fn the_menu_dims_the_dashboard_behind_it() {
        let mut app = open(100, 40);
        let brightness = |color: u32| (color >> 16) + ((color >> 8) & 255) + (color & 255);
        let before = app.fg(4, 2).expect("a colour");
        app.press("m");
        let after = app.fg(4, 2).expect("a colour");
        assert!(brightness(after) < brightness(before));
        assert!(brightness(after) > 0);
    }

    #[test]
    fn the_options_list_the_wallpaper_scene_fish_and_mood() {
        let mut app = open(100, 40);
        app.press("m");
        app.press("o");
        let screen = app.text();
        assert!(screen.contains("Wallpaper"));
        assert!(shows_row(&screen, "Scene", "◂ Nebula ▸"), "{screen}");
        assert!(shows_row(&screen, "Fish", "◂ Auto ▸"));
        assert!(shows_row(&screen, "Mood", "◂ Auto ▸"));
    }

    #[test]
    fn on_a_pond_the_fish_row_names_the_ponds_own_fish() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "lily".to_string();
        let mut app = App::open(state, 100, 40);
        app.press("m");
        app.press("o");
        let screen = app.text();
        assert!(shows_row(&screen, "Scene", "◂ Lily cover ▸"));
        assert!(shows_row(&screen, "Fish", "◂ Auto · koi ▸"));
    }

    #[test]
    fn stepping_the_scene_redraws_its_name() {
        let mut app = open(100, 40);
        open_row(&mut app, "Scene");
        app.press("right");
        app.press("left");
        app.press("left");
        assert_eq!(app.state.config.wallpaper.scene, "none");
        assert!(app.text().contains("◂ None ▸"));
    }

    #[test]
    fn the_fish_row_redraws_each_fish() {
        let mut app = open(100, 40);
        open_row(&mut app, "Fish");
        app.press("right");
        assert_eq!(app.state.config.wallpaper.fish, FishSetting::Koi);
        assert!(shows_row(&app.text(), "Fish", "◂ Koi ▸"));
    }

    #[test]
    fn the_mood_row_redraws_each_mood() {
        let mut app = open(100, 40);
        open_row(&mut app, "Mood");
        app.press("right");
        assert_eq!(app.state.config.wallpaper.mood, MoodSetting::Day);
        assert!(shows_row(&app.text(), "Mood", "◂ Day ▸"));
    }

    #[test]
    fn a_short_terminal_scrolls_the_options_to_keep_the_chosen_row_in_view() {
        let mut app = open(60, 16);
        open_row(&mut app, "Mood");
        assert!(shows_row(&app.text(), "Mood", "◂ Auto ▸"), "{}", app.text());
    }

    #[test]
    fn the_temperature_row_redraws_its_tick() {
        let mut state = fixture_state();
        state.temps_readable = true;
        let mut app = App::open(state, 80, 24);
        app.press("m");
        app.press("o");
        assert!(app.text().contains("✓ Show temperatures"));
        for _ in 0..app.state.detected.len() {
            app.press("down");
        }
        app.press("enter");
        assert!(app.text().contains("☐ Show temperatures"));
    }

    #[test]
    fn clicking_an_item_opens_its_page_and_clicking_a_row_selects_and_presses_it() {
        let mut app = open(80, 24);
        app.press("m");
        let (x, y) = app.find("Help").expect("Help");
        assert!(app.ui.click(x, y, &mut app.state));
        assert_eq!(app.state.menu.map(|menu| menu.page), Some(MenuPage::Help));
        app.press("escape");
        app.press("o");
        let (x, y) = app.find("Update interval").expect("interval row");
        assert!(app.ui.click(x, y, &mut app.state));
        assert_eq!(app.state.config.interval_ms.ms(), 5000);
        assert_eq!(
            app.state.menu.map(|menu| menu.index),
            Some(app.state.detected.len() + 1)
        );
    }

    #[test]
    fn a_click_beside_the_menu_does_nothing() {
        let mut app = open(80, 24);
        app.press("m");
        assert!(app.ui.click(1, 1, &mut app.state));
        assert!(app.state.menu.is_some());
        assert_eq!(app.state.tab, 0);
    }

    #[test]
    fn a_negative_pad_width_adds_no_padding() {
        let width = 3i32 - 10;
        assert_eq!(
            crate::core::num::pad_start("ab", width.max(0) as usize, " "),
            "ab"
        );
    }
}
