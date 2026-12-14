//! The menu drawn over a dimmed dashboard: the title screen, the options and the help.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::VERSION;
use crate::core::color::mix;
use crate::core::format::uptime_text;
use crate::core::greeting::greeting;
use crate::core::num::{pad_end, pad_start};
use crate::menu::{MAIN_ITEMS, option_rows};
use crate::state::{MenuPage, State, tab_spec};
use crate::ui::color::packed;
use crate::ui::draw::{color, rgb_of};
use crate::ui::layout::center;
use crate::ui::text::{text, truncate, width_of, wrap};
use crate::view::banner::{draw_thin_wordmark, thin_wordmark_size};
use crate::view::clicks::{Action, Clicks};
use crate::view::dim::dim_screen;
use crate::view::frame::{BoxTitle, draw_box_frame};
use crate::view::palette::{BACKGROUND, DIM, FAINT, HOTKEY, Inks, MUTED, TEXT, WHITE, ink};

const LOGO_WORD: &str = "hometop";
const BACKDROP_DIM: f64 = 0.6;
const TITLE_BACKDROP_DIM: f64 = 0.7;
/// Below the wordmark: a blank row, the greeting, the version, the rule, a blank row, the items,
/// their underline, the description, a blank row and the keys.
const TITLE_ROWS_BELOW_MARK: i32 = 10;
const WORDMARK_FOOT: u32 = 0xa3a3a3;
const RULE_COLUMNS: i32 = 40;
const ITEM_GAP: i32 = 7;
/// The dark field's half-width and half-height in cells, round-cornered as a superellipse.
const FIELD_RADII: (f64, f64) = (44.0, 14.0);
const FIELD_DEPTH: f64 = 0.95;
const FIELD_EDGE: f64 = 1.05;
const FIELD_FALLOFF: f64 = 0.45;

fn smooth(share: f64) -> f64 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Terminals that enforce a minimum contrast lift ink this dark back into view, so a glyph sunk
/// this far is erased rather than left for them to brighten.
const FAINTEST_INK: u32 = 0x30;

fn below_reading(ink: u32) -> bool {
    [ink >> 16, (ink >> 8) & 255, ink & 255]
        .iter()
        .all(|&channel| channel < FAINTEST_INK)
}

/// Blends every cell toward the background, most near (`middle`, `centre`) and not at all past
/// the field's edge; a glyph left too dark to read is blanked.
fn sink_toward(buf: &mut Buffer, middle: f64, centre: f64) {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let across = ((f64::from(x) - middle) / FIELD_RADII.0).abs().powi(4);
            let down = ((f64::from(y) - centre) / FIELD_RADII.1).abs().powi(4);
            let distance = (across + down).powf(0.25);
            let share = FIELD_DEPTH * smooth((FIELD_EDGE - distance) / FIELD_FALLOFF);
            if share <= 0.0 {
                continue;
            }
            let cell = &mut buf[(x, y)];
            let fg = mix(rgb_of(cell.fg).unwrap_or(TEXT), BACKGROUND, share);
            let bg = mix(rgb_of(cell.bg).unwrap_or(BACKGROUND), BACKGROUND, share);
            let sunk = packed(fg, bg, 0.5, 0.5);
            if [fg, bg].iter().all(|&ink| below_reading(ink)) {
                cell.set_symbol(" ");
            }
            cell.fg = color(sunk.fg);
            cell.bg = color(sunk.bg);
        }
    }
}

/// Writes `value` from (`x`, `y`) in `colour`, each cell keeping the background already there.
fn over(buf: &mut Buffer, x: i32, y: i32, value: &str, colour: u32, bold: bool) -> i32 {
    let mut x = x;
    for ch in value.chars() {
        let mut utf8 = [0; 4];
        let symbol = ch.encode_utf8(&mut utf8);
        let bg = u16::try_from(x)
            .ok()
            .zip(u16::try_from(y).ok())
            .and_then(|at| buf.cell(at))
            .and_then(|cell| rgb_of(cell.bg))
            .unwrap_or(BACKGROUND);
        x = text(buf, x, y, symbol, &ink(colour, bg, bold, false), None);
    }
    x
}

pub fn menu_top(screen_rows: i32, box_rows: i32) -> i32 {
    1.max((screen_rows - box_rows).div_euclid(3))
}

const HELP_ROWS: [(&str, &str); 16] = [
    ("tab  shift+tab", "Switch tab"),
    ("o  s  a", "Open Overview, System or Agents"),
    ("1 … 7", "Hide or show a box"),
    ("⋯", "A box with no room right now"),
    ("m  esc", "Open or close this menu"),
    ("?  h", "Show this help"),
    ("c  d", "Next wallpaper scene, mood"),
    ("↑  ↓  j  k", "Select a process, agent or row"),
    ("enter", "Jump to the picked agent's terminal"),
    ("f  c", "Open or copy its folder (c on Agents)"),
    ("x", "Stop a server, remove a worktree (x twice)"),
    ("r", "Reverse the process order"),
    ("←  →", "Change the process sort"),
    ("q  ctrl+c", "Quit"),
    ("mouse", "Click tabs, buttons and hint entries;"),
    ("", "hover charts and contribution days"),
];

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

    /// The title screen: the wordmark, who and what is running, a rule, the items in one row, the
    /// chosen one's description and the keys, centred together three eighths of the way down.
    fn main(&mut self, state: &State, name: Option<&str>) {
        let screen = self.buf.area;
        let (columns, rows) = (i32::from(screen.width), i32::from(screen.height));
        let (mark_columns, mark_rows) = thin_wordmark_size(LOGO_WORD);
        let block = mark_rows + TITLE_ROWS_BELOW_MARK;
        let top = i32::from(screen.y) + 0.max((rows - block) * 3 / 8);
        let middle = f64::from(screen.x) + f64::from(columns) / 2.0;
        sink_toward(
            self.buf,
            middle,
            f64::from(top) + f64::from(block - 1) / 2.0,
        );
        let left = i32::from(screen.x) + (columns - mark_columns).div_euclid(2);
        draw_thin_wordmark(
            self.buf,
            left,
            top,
            LOGO_WORD,
            |share| mix(WHITE, WORDMARK_FOOT, share),
            HOTKEY,
        );
        let tag_y = top + mark_rows + 1;
        if let Some(name) = name {
            self.centred_over(tag_y, &[(&greeting(state.now, name), TEXT, false)]);
        }
        let version = format!("v{VERSION}");
        let running = match &state.system {
            Some(sample) => format!("{version}  ·  up {}", uptime_text(sample.uptime)),
            None => version,
        };
        self.centred_over(tag_y + 1, &[(&running, FAINT, false)]);
        self.fading_rule(tag_y + 2);
        let selected = state.menu.map_or(0, |menu| menu.index);
        self.items(tag_y + 4, selected);
        if let Some(item) = MAIN_ITEMS.get(selected) {
            self.centred_over(tag_y + 6, &[(item.description, MUTED, false)]);
        }
        let back = format!("back to {}", tab_spec(state).label);
        let hints = [("←→", "select"), ("⏎", "open"), ("esc", back.as_str())];
        let mut pieces = Vec::new();
        for (index, (key, action)) in hints.iter().enumerate() {
            if index > 0 {
                pieces.push(("   ", MUTED, false));
            }
            pieces.push((*key, HOTKEY, true));
            pieces.push((" ", MUTED, false));
            pieces.push((*action, MUTED, false));
        }
        self.centred_over(tag_y + 8, &pieces);
    }

    /// The items in one row, `·` between them; the chosen one marked `›`, white and underlined.
    fn items(&mut self, y: i32, selected: usize) {
        let gap = ITEM_GAP as usize;
        let total = MAIN_ITEMS
            .iter()
            .map(|item| item.label.len())
            .sum::<usize>()
            + gap * (MAIN_ITEMS.len() - 1);
        let screen = self.buf.area;
        let mut x = i32::from(screen.x) + (i32::from(screen.width) - total as i32).div_euclid(2);
        let mark_room = 2;
        over(
            self.buf,
            x - mark_room,
            y,
            &" ".repeat(total + mark_room as usize),
            MUTED,
            false,
        );
        for (index, item) in MAIN_ITEMS.iter().enumerate() {
            let chosen = index == selected;
            let width = item.label.len() as i32;
            let (first, rest) = item.label.split_at(1);
            let colour = if chosen { WHITE } else { MUTED };
            over(self.buf, x, y, first, HOTKEY, true);
            over(self.buf, x + 1, y, rest, colour, chosen);
            if chosen {
                over(self.buf, x - 2, y, "›", HOTKEY, true);
                over(
                    self.buf,
                    x,
                    y + 1,
                    &"▔".repeat(width as usize),
                    HOTKEY,
                    false,
                );
            }
            if index + 1 < MAIN_ITEMS.len() {
                over(self.buf, x + width + (ITEM_GAP - 1) / 2, y, "·", DIM, false);
            }
            self.clicks
                .on_cells(x, y, width, 1, Action::MenuItem(index));
            x += width + ITEM_GAP;
        }
    }

    /// A rule that fades out toward both ends.
    fn fading_rule(&mut self, y: i32) {
        let screen = self.buf.area;
        let left = i32::from(screen.x) + (i32::from(screen.width) - RULE_COLUMNS).div_euclid(2);
        let half = f64::from(RULE_COLUMNS) / 2.0;
        for column in 0..RULE_COLUMNS {
            let off_centre = (f64::from(column) - (half - 0.5)).abs() / half;
            let colour = mix(DIM, BACKGROUND, smooth(off_centre));
            if !below_reading(colour) {
                over(self.buf, left + column, y, "─", colour, false);
            }
        }
    }

    /// Pieces of one line, centred on the screen, over the backdrop's own background.
    fn centred_over(&mut self, y: i32, pieces: &[(&str, u32, bool)]) {
        let width: i32 = pieces
            .iter()
            .map(|(value, _, _)| i32::from(width_of(value)))
            .sum();
        let screen = self.buf.area;
        let mut x = i32::from(screen.x) + (i32::from(screen.width) - width).div_euclid(2).max(0);
        for (value, colour, bold) in pieces {
            x = over(self.buf, x, y, value, *colour, *bold);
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

/// Draws the open menu over the screen; `name` is who the title screen greets.
pub fn draw_menu(
    buf: &mut Buffer,
    clicks: &mut Clicks,
    state: &State,
    name: Option<&str>,
    look: &Inks,
) {
    let Some(menu) = state.menu else {
        return;
    };
    clicks.on(buf.area, Action::Swallow);
    let dim = match menu.page {
        MenuPage::Main => TITLE_BACKDROP_DIM,
        _ => BACKDROP_DIM,
    };
    dim_screen(buf, dim);
    let mut view = Menu { buf, clicks, look };
    match menu.page {
        MenuPage::Main => view.main(state, name),
        MenuPage::Options => view.options(state),
        MenuPage::Help => view.help(),
    }
}

#[cfg(test)]
mod tests {
    use crate::menu::option_rows;
    use crate::state::{MenuPage, fixture_state};
    use crate::view::testing::{App, column_of};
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

    fn row_of(lines: &[String], needle: &str) -> usize {
        lines
            .iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} on screen"))
    }

    /// At 120×40 the 53-column wordmark starts at column 33 on row 9.
    const MARK: (usize, usize) = (33, 9);

    #[test]
    fn the_main_menu_is_a_title_screen_without_a_frame() {
        let mut app = open(120, 40);
        app.press("m");
        let lines = app.screen();
        assert!(!app.text().contains("┤menu├"));
        let items = row_of(&lines, "› Options   ·   Help   ·   Quit");
        let options = lines[items].find("Options").expect("Options");
        let under = lines[items + 1].find("▔▔▔▔▔▔▔").expect("the underline");
        assert_eq!(
            column_of(&lines[items + 1], under),
            column_of(&lines[items], options)
        );
        assert!(!lines[items + 1].contains("▔▔▔▔▔▔▔▔"));
        assert!(lines[items + 2].contains("tools, temperatures, refresh, wallpaper"));
        assert!(lines[items + 4].contains("←→ select   ⏎ open   esc back to Overview"));
        let greeting = crate::core::greeting::greeting(app.state.now, "octo");
        assert!(lines[items - 4].contains(&greeting));
        let running = format!("v{}  ·  up 7d 4h", crate::VERSION);
        assert!(lines[items - 3].contains(&running));
        let rule = lines[items - 2].matches("─").count();
        assert!((12..40).contains(&rule), "{rule}");
    }

    #[test]
    fn the_title_block_sits_three_eighths_of_the_way_down() {
        let mut app = open(120, 40);
        app.press("m");
        let (left, top) = MARK;
        assert_eq!(row_of(&app.screen(), "esc back to"), top + 15);
        let (x, y) = (left as u16, top as u16);
        assert_eq!(app.fg(x, y), Some(0xf2f2f2));
        assert_ne!(app.fg(x, y - 1), Some(0xf2f2f2));
    }

    #[test]
    fn right_moves_the_mark_and_shows_the_next_description() {
        let mut app = open(120, 40);
        app.press("m");
        app.press("right");
        let lines = app.screen();
        let items = row_of(&lines, "› Help");
        assert!(lines[items + 2].contains("every key on one page"));
    }

    #[test]
    fn the_hints_name_the_tab_escape_goes_back_to() {
        let mut state = fixture_state();
        state.tab = 1;
        let mut app = App::open(state, 100, 30);
        app.press("m");
        assert!(app.text().contains("esc back to System"));
    }

    #[test]
    fn the_dashboard_sinks_deepest_behind_the_title() {
        let mut app = open(120, 40);
        let brightness = |color: Option<u32>| {
            let color = color.expect("a colour");
            f64::from((color >> 16) + ((color >> 8) & 255) + (color & 255))
        };
        let (edge, near) = ((2, 21), (30, 21));
        let before = (
            brightness(app.fg(edge.0, edge.1)),
            brightness(app.fg(near.0, near.1)),
        );
        app.press("m");
        let kept_at_edge = brightness(app.fg(edge.0, edge.1)) / before.0;
        let kept_near = brightness(app.fg(near.0, near.1)) / before.1;
        assert!(
            kept_near * 3.0 < kept_at_edge,
            "edge {kept_at_edge} near {kept_near}"
        );
    }

    #[test]
    fn no_dashboard_glyph_is_left_behind_the_title_for_a_terminal_to_brighten() {
        let mut app = open(120, 40);
        app.press("m");
        let (left, top) = MARK;
        for y in top..top + 16 {
            for x in left..left + 53 {
                let (x, y) = (x as u16, y as u16);
                let symbol = app.buf[(x, y)].symbol();
                let inks = [app.fg(x, y), app.bg(x, y)];
                let brightest = inks
                    .iter()
                    .flatten()
                    .flat_map(|ink| [ink >> 16, (ink >> 8) & 255, ink & 255])
                    .max()
                    .unwrap_or(0);
                assert!(symbol == " " || brightest >= 0x30, "{symbol:?} at {x},{y}");
            }
        }
    }

    #[test]
    fn the_wordmark_shades_from_white_down_to_grey() {
        let mut app = open(120, 40);
        app.press("m");
        let (left, top) = MARK;
        let (x, y) = (left as u16, top as u16);
        assert_eq!(app.buf[(x, y)].symbol(), "▀");
        assert_eq!(app.fg(x, y), Some(0xf2f2f2));
        let foot = app.fg(x, y + 3).expect("a colour");
        assert!(foot < 0xf2f2f2 && foot > 0x808080, "{foot:06x}");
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
    fn the_options_list_the_wallpaper_scene_and_mood() {
        let mut app = open(100, 40);
        app.press("m");
        app.press("o");
        let screen = app.text();
        assert!(screen.contains("Wallpaper"));
        assert!(shows_row(&screen, "Scene", "◂ Koi pond ▸"), "{screen}");
        assert!(shows_row(&screen, "Mood", "◂ Auto ▸"));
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
