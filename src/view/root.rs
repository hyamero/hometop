//! The whole screen: the header, the current tab's boxes, the hint bar, and the tip.

use std::collections::HashSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::greeting::display_name;
use crate::core::num::utf16_len;
use crate::menu::{MAIN_ITEMS, apply, choose_main, option_rows};
use crate::state::{
    MenuPage, State, cycle_sort, hidden_boxes, needs_you, next_scene, open_menu, select_agent_row,
    tab_spec, toggle_box,
};
use crate::tabs::{TABS, TabId, box_ids};
use crate::ui::draw::paint;
use crate::ui::layout::center;
use crate::ui::text::text;
use crate::view::agents::Agents;
use crate::view::boxes::{BoxSize, BoxViews, Layout, Rows, Surface, layout_with_title_gaps};
use crate::view::clicks::{Action, Clicks};
use crate::view::frame::draw_shared_wall;
use crate::view::header::draw_header;
use crate::view::hints::draw_hint_bar;
use crate::view::hover::Hover;
use crate::view::menu::draw_menu;
use crate::view::overview::Overview;
use crate::view::palette::{AMBER, Inks, color_ink, inks, tint};
use crate::view::pixels::Pixels;
use crate::view::still::Still;
use crate::view::system::System;
use crate::view::wallpaper::{Greeting, WallpaperView, Window};
use crate::wallpaper::scenes::Scene;

pub const MIN_COLUMNS: u16 = 60;
pub const MIN_ROWS: u16 = 16;
const HEADER_ROWS: u16 = 2;
const ALL_HIDDEN: &str = "every box is hidden · press its number to show it";

/// The size a box without a view of its own asks for: nothing, so it is never placed.
const EMPTY_BOX: BoxSize = BoxSize {
    min_rows: 0,
    min_columns: 0,
    rows: Rows::Fixed(0),
    max_rows: None,
    weight: None,
};

/// What one draw leaves for the app loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    /// The wallpaper moves, so the loop keeps ticking.
    pub animating: bool,
    /// Milliseconds until a wallpaper that changes in steps takes its next.
    pub step_ms: Option<f64>,
}

/// What the views keep between frames: the click targets and the tip of the last full frame, the
/// wallpaper, and the copy of the last full frame a wallpaper tick starts from.
#[derive(Default)]
pub struct Ui {
    pub clicks: Clicks,
    pub hover: Hover,
    pub pixels: Pixels,
    pub wallpaper: WallpaperView,
    still: Still,
}

impl Ui {
    /// The next draw is a timer tick: it may copy back the last full frame and redraw only the
    /// wallpaper.
    pub fn request_wallpaper_frame(&mut self) {
        self.still.request_wallpaper_frame();
    }

    /// Drops the kept frame, so the next draw is a full one even if a tick was requested. Call it
    /// for every key, paste and mouse report and for every change to the state a tick does not make
    /// (data, the clock); otherwise a tick shows stale boxes.
    pub fn invalidate_still(&mut self) {
        self.still.invalidate();
    }

    /// Swaps in the wallpaper scripts (`wallpaper::custom::Library::scan`) and lists them in the
    /// scene choices, which also invalidates the kept frame.
    pub fn set_custom_scenes(&mut self, state: &mut State, scenes: Vec<Box<dyn Scene>>) {
        state.scenes = self.wallpaper.set_custom_scenes(scenes);
        self.still.invalidate();
    }

    pub fn draw(
        &mut self,
        buf: &mut Buffer,
        state: &mut State,
        pointer: Option<(u16, u16)>,
    ) -> Drawn {
        let look = inks();
        if let Some(rect) = self.still.restore(buf) {
            self.hover.point(pointer);
            let window = Window {
                rect,
                frozen: false,
                greeting: Greeting::Kept,
            };
            let shown = self.wallpaper.draw(buf, window, state, look);
            return Drawn {
                animating: shown.moving,
                step_ms: shown.step_ms,
            };
        }
        let screen = buf.area;
        paint(buf, screen, &look.screen);
        self.hover.begin(pointer);
        self.clicks.begin();
        if screen.width < MIN_COLUMNS || screen.height < MIN_ROWS {
            let too_small = format!("hometop needs at least {MIN_COLUMNS}×{MIN_ROWS}");
            let columns = i32::from(screen.width).min(utf16_len(&too_small) as i32);
            let line = center(screen, columns, 1);
            let (x, y) = (i32::from(line.x), i32::from(line.y));
            text(buf, x, y, &too_small, &look.screen, None);
            return Drawn::default();
        }
        self.pixels.begin(screen);
        let login = state
            .github
            .calendar
            .as_ref()
            .map(|calendar| calendar.login.as_str());
        let name = display_name(&state.owner, login);
        let area = Rect::new(
            screen.x + 1,
            screen.y + HEADER_ROWS,
            screen.width - 2,
            screen.height - HEADER_ROWS - 1,
        );
        let mut out = Surface {
            buf,
            clicks: &mut self.clicks,
            hover: &mut self.hover,
            greeted: false,
            proc_offset: None,
            window: None,
            title_gap: false,
        };
        let layout = draw_boxes(&mut out, area, state, look);
        let mut step_ms = None;
        let animating = out.window.is_some_and(|rect| {
            let window = Window {
                rect,
                frozen: state.menu.is_some(),
                greeting: name.as_deref().map_or(Greeting::None, Greeting::For),
            };
            out.clicks.on(rect, Action::NextScene);
            let shown = self.wallpaper.draw(out.buf, window, state, look);
            out.greeted |= shown.greeted;
            step_ms = shown.step_ms;
            shown.moving
        });
        let (greeted, window) = (out.greeted, out.window);
        if let Some(offset) = out.proc_offset {
            state.proc_offset = offset;
        }
        let header = Rect::new(screen.x, screen.y, screen.width, HEADER_ROWS);
        let clock = (!greeted).then_some((state.now, name.as_deref()));
        let needing = needs_you(state);
        let badge = (needing > 0).then(|| (agents_tab(), needing.to_string(), AMBER));
        draw_header(buf, header, state.tab, clock, badge, look, &mut self.clicks);
        let hints = Rect::new(screen.x, screen.bottom() - 1, screen.width, 1);
        draw_hint_bar(buf, hints, state, &layout.dropped, look, &mut self.clicks);
        if state.menu.is_some() {
            draw_menu(buf, &mut self.clicks, state, name.as_deref(), look);
        } else {
            self.hover.draw_tip(buf, look);
        }
        match window {
            Some(window) if animating && !self.hover.shown() => self.still.keep(buf, window),
            _ => self.still.invalidate(),
        }
        Drawn { animating, step_ms }
    }

    /// Whether a pointer at `at` changes what is drawn: a view under it follows the pointer.
    pub fn pointer_matters(&self, at: Option<(u16, u16)>) -> bool {
        at.is_some_and(|(x, y)| self.hover.watches(x, y))
    }

    /// Runs what the target under (`x`, `y`) does; false when there is none.
    pub fn click(&mut self, x: u16, y: u16, state: &mut State) -> bool {
        let Some(action) = self.clicks.at(x, y) else {
            return false;
        };
        match action {
            Action::OpenMenu => {
                open_menu(state, MenuPage::Main);
            }
            Action::SelectTab(tab) => state.tab = tab,
            Action::ToggleBox(id) => toggle_box(state, id),
            Action::CycleSort => {
                cycle_sort(state, 1);
            }
            Action::ReverseProcs => state.proc_reverse = !state.proc_reverse,
            Action::Swallow => {}
            Action::SelectAgent(row) => {
                select_agent_row(state, row);
            }
            Action::MenuItem(index) => {
                if let Some(item) = MAIN_ITEMS.get(index) {
                    choose_main(state, item.target);
                }
            }
            Action::OptionPress(index) => {
                if let Some(menu) = &mut state.menu {
                    menu.index = index;
                }
                if let Some(row) = option_rows(state).get(index) {
                    apply(state, row.press, 1);
                }
            }
            Action::NextScene => {
                next_scene(state);
            }
        }
        true
    }
}

fn agents_tab() -> usize {
    TABS.iter()
        .position(|spec| spec.id == TabId::Ai)
        .unwrap_or(TABS.len())
}

/// The views of the boxes on `state`'s tab; a tab not yet drawn has none.
fn tab_boxes<'a>(state: &'a State, look: &'a Inks) -> Option<Box<dyn BoxViews + 'a>> {
    match state.tab {
        0 => Some(Box::new(Overview::new(state, look))),
        1 => Some(Box::new(System::new(state, look))),
        2 => Some(Box::new(Agents::new(state, look))),
        _ => None,
    }
}

fn lay_out(
    area: Rect,
    state: &State,
    hidden: &HashSet<&str>,
    views: &Option<Box<dyn BoxViews + '_>>,
) -> (Layout<'static>, bool) {
    let sizer = |id: &str, columns: i32| {
        views
            .as_ref()
            .and_then(|views| views.size(id, columns))
            .unwrap_or(EMPTY_BOX)
    };
    let gapped = |id: &str| views.as_ref().is_some_and(|views| views.title_gap(id));
    layout_with_title_gaps(area, tab_spec(state), hidden, sizer, gapped)
}

fn draw_boxes(out: &mut Surface, area: Rect, state: &State, look: &Inks) -> Layout<'static> {
    let mut views = tab_boxes(state, look);
    let mut hidden = hidden_boxes(state);
    let first = lay_out(area, state, &hidden, &views);
    let uncrop = views
        .as_ref()
        .map_or(&[][..], |boxes| boxes.uncrop(&first.0));
    let mut dropped = first.0.dropped.clone();
    dropped.extend(uncrop);
    let (mut layout, title_gaps) = match views.as_mut() {
        Some(boxes) if !dropped.is_empty() => {
            boxes.size_without(&dropped);
            hidden.extend(uncrop);
            lay_out(area, state, &hidden, &views)
        }
        _ => first,
    };
    layout.dropped.extend(uncrop);
    let ids = box_ids(state.tab);
    for placed in &layout.placed {
        let number = ids
            .iter()
            .position(|id| *id == placed.id)
            .map_or(0, |at| at + 1);
        if let Some(views) = &views {
            out.title_gap = title_gaps && views.title_gap(placed.id);
            views.draw(placed.id, placed.rect, number as u32, out);
            if let Some(left) = placed.joins {
                let wall = match (views.accent(left), views.accent(placed.id)) {
                    (Some(left), Some(right)) => color_ink(mix(tint(left), tint(right), 0.5)),
                    (left, right) => left
                        .or(right)
                        .map_or(look.border, |accent| color_ink(tint(accent))),
                };
                draw_shared_wall(out.buf, placed.rect, &wall);
            }
        }
    }
    if layout.placed.is_empty() {
        let columns = i32::from(area.width).min(utf16_len(ALL_HIDDEN) as i32);
        let line = center(area, columns, 1);
        let (x, y) = (i32::from(line.x), i32::from(line.y));
        text(out.buf, x, y, ALL_HIDDEN, &look.hint_text, None);
    }
    layout
}

#[cfg(test)]
mod tests {
    use crate::core::types::ToolId;
    use crate::state::{Indexing, fixture_state};
    use crate::tabs::TabId;
    use crate::view::testing::App;

    fn open_tab(tab: usize, columns: u16, rows: u16) -> App {
        let mut state = fixture_state();
        state.tab = tab;
        App::open(state, columns, rows)
    }

    fn first_process_row(lines: &[String]) -> &str {
        let header = lines
            .iter()
            .position(|line| line.contains("PID") && line.contains("PROGRAM"))
            .expect("the process header");
        lines.get(header + 1).map_or("", String::as_str)
    }

    #[test]
    fn left_and_right_change_the_process_sort() {
        let mut app = open_tab(1, 80, 24);
        assert!(first_process_row(&app.screen()).contains("WindowServer"));
        app.press("right");
        assert!(first_process_row(&app.screen()).contains("Google Chro"));
        assert!(app.text().contains("← mem →"));
        app.press("left");
        assert!(first_process_row(&app.screen()).contains("WindowServer"));
    }

    /// The row under the title of the box named `title`.
    fn row_under_title(lines: &[String], title: &str) -> String {
        let at = lines
            .iter()
            .position(|line| line.contains(title))
            .unwrap_or_else(|| panic!("no {title}"));
        let column = lines[at][..lines[at].find(title).expect("title")]
            .chars()
            .count();
        lines[at + 1].chars().skip(column).take(12).collect()
    }

    #[test]
    fn with_rows_to_spare_each_box_keeps_a_blank_row_under_its_title() {
        let lines = open_tab(0, 120, 62).screen();
        for title in ["┤²agents├", "┤⁴github├"] {
            assert_eq!(
                row_under_title(&lines, title).trim(),
                "",
                "{title}\n{}",
                lines.join("\n")
            );
        }
    }

    #[test]
    fn a_tab_without_rows_to_spare_gives_every_row_to_its_boxes() {
        let lines = open_tab(0, 80, 24).screen();
        let under = row_under_title(&lines, "┤²agents├");
        assert!(under.contains("looking"), "{}", lines.join("\n"));
    }

    #[test]
    fn the_agents_tab_lists_every_limit_window_and_per_model_usage() {
        let screen = open_tab(2, 120, 40).text();
        for needle in [
            "week Fable",
            "2 banked resets",
            "claude-opus-5-5",
            "gpt-6.2-sol",
        ] {
            assert!(screen.contains(needle), "{needle}\n{screen}");
        }
    }

    fn digits(text: &str) -> bool {
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
    }

    /// `^(—|\d+(\.\d)?[KMB]?|\$\d+(\.\d+)?[K]?)$`
    fn is_table_cell(cell: &str) -> bool {
        let tokens = cell.strip_suffix(['K', 'M', 'B']).unwrap_or(cell);
        let tokens_ok = match tokens.split_once('.') {
            Some((whole, fraction)) => digits(whole) && fraction.len() == 1 && digits(fraction),
            None => digits(tokens),
        };
        let money_ok = cell.strip_prefix('$').is_some_and(|money| {
            let money = money.strip_suffix('K').unwrap_or(money);
            match money.split_once('.') {
                Some((whole, fraction)) => digits(whole) && digits(fraction),
                None => digits(money),
            }
        });
        cell == "—" || tokens_ok || money_ok
    }

    #[test]
    fn token_table_cells_stay_separate_when_narrow() {
        let model = "claude-sonnet-5-5";
        for columns in [60, 80] {
            let lines = open_tab(2, columns, 30).screen();
            let row = lines
                .iter()
                .find(|line| line.contains(model))
                .map_or("", String::as_str);
            let after = row.find(model).map_or("", |at| &row[at + model.len()..]);
            let table = after.split('│').next().unwrap_or("");
            let cells: Vec<&str> = table.split_whitespace().collect();
            assert!(cells.len() >= 2, "{row}");
            for cell in cells {
                assert!(is_table_cell(cell), "{cell:?} in {row}");
            }
        }
    }

    #[test]
    fn boxes_that_dont_fit_step_aside_and_the_hint_bar_marks_them() {
        let mut state = fixture_state();
        state.detected = ToolId::ALL.to_vec();
        state.indexing = Some(Indexing { done: 1, total: 2 });
        let lines = App::open(state, 80, 20).screen();
        assert!(lines.last().is_some_and(|line| line.contains("⁴github⋯")));
        assert!(!lines.join("\n").contains("this year"));
    }

    #[test]
    fn hiding_mem_and_net_gives_their_rows_to_disks_and_proc() {
        let mut state = fixture_state();
        state.tab = 1;
        state
            .config
            .hidden
            .get_mut(TabId::System)
            .extend(["mem".to_string(), "net".to_string()]);
        let screen = App::open(state, 80, 24).text();
        assert!(!screen.contains("²mem├"));
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/golden/snapshots/hiding-mem-net-80x24.txt"
        );
        if crate::view::expected::blessing() {
            std::fs::write(path, &screen).expect("the snapshot");
            return;
        }
        let expected = std::fs::read_to_string(path).expect("the 0.1.0 snapshot");
        assert_eq!(screen, expected);
    }
}
