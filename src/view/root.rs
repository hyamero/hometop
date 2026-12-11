//! The whole screen (`root.ts`): the header, the current tab's boxes, the hint bar, and the tip.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::greeting::display_name;
use crate::core::num::utf16_len;
use crate::menu::{MAIN_ITEMS, apply, choose_main, option_rows};
use crate::state::{MenuPage, State, cycle_sort, hidden_boxes, open_menu, tab_spec, toggle_box};
use crate::tabs::{WALLPAPER_BOX, box_ids};
use crate::ui::draw::paint;
use crate::ui::layout::center;
use crate::ui::text::text;
use crate::view::ai::Ai;
use crate::view::boxes::{BoxSize, BoxViews, Filler, Layout, Rows, Surface, layout_boxes};
use crate::view::clicks::{Action, Clicks};
use crate::view::header::draw_header;
use crate::view::hints::draw_hint_bar;
use crate::view::hover::Hover;
use crate::view::menu::draw_menu;
use crate::view::overview::Overview;
use crate::view::palette::{Inks, inks};
use crate::view::pixels::Pixels;
use crate::view::system::System;
use crate::view::wallpaper::{WALLPAPER_MIN_ROWS, wants_wallpaper};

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    /// The wallpaper moves, so the loop keeps drawing frames.
    pub animating: bool,
    /// The next timer tick may restore this frame and redraw only the wallpaper.
    pub wallpaper_only_next: bool,
}

/// What the views keep between frames: the click targets and the tip of the last full frame.
#[derive(Debug, Default)]
pub struct Ui {
    pub clicks: Clicks,
    pub hover: Hover,
    pub pixels: Pixels,
}

impl Ui {
    pub fn draw(
        &mut self,
        buf: &mut Buffer,
        state: &mut State,
        pointer: Option<(u16, u16)>,
    ) -> Drawn {
        let look = inks();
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
        };
        let layout = draw_boxes(&mut out, area, state, look);
        let greeted = out.greeted;
        if let Some(offset) = out.proc_offset {
            state.proc_offset = offset;
        }
        let header = Rect::new(screen.x, screen.y, screen.width, HEADER_ROWS);
        let now = (!greeted).then_some(state.now);
        draw_header(
            buf,
            header,
            state.tab,
            now,
            name.as_deref(),
            look,
            &mut self.clicks,
        );
        let hints = Rect::new(screen.x, screen.bottom() - 1, screen.width, 1);
        draw_hint_bar(buf, hints, state, &layout.dropped, look, &mut self.clicks);
        if state.menu.is_some() {
            draw_menu(buf, &mut self.pixels, &mut self.clicks, state, look);
        } else {
            self.hover.draw_tip(buf, look);
        }
        Drawn::default()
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
        }
        true
    }
}

/// The views of the boxes on `state`'s tab; a tab not yet drawn has none.
fn tab_boxes<'a>(state: &'a State, look: &'a Inks) -> Option<Box<dyn BoxViews + 'a>> {
    match state.tab {
        0 => Some(Box::new(Overview::new(state, look))),
        1 => Some(Box::new(System::new(state, look))),
        2 => Some(Box::new(Ai::new(state, look))),

        _ => None,
    }
}

fn draw_boxes(out: &mut Surface, area: Rect, state: &State, look: &Inks) -> Layout<'static> {
    let views = tab_boxes(state, look);
    let spec = tab_spec(state);
    let hidden = hidden_boxes(state);
    let filler = (wants_wallpaper(state) && !hidden.contains(WALLPAPER_BOX)).then_some(Filler {
        before: spec.wallpaper_before,
        min_rows: WALLPAPER_MIN_ROWS,
    });
    let sizer = |id: &str, columns: i32| {
        views
            .as_ref()
            .and_then(|views| views.size(id, columns))
            .unwrap_or(EMPTY_BOX)
    };
    let layout = layout_boxes(area, spec.rows, spec.drop, &hidden, sizer, filler);
    let ids = box_ids(state.tab);
    for placed in &layout.placed {
        let number = ids
            .iter()
            .position(|id| *id == placed.id)
            .map_or(0, |at| at + 1);
        if let Some(views) = &views {
            views.draw(placed.id, placed.rect, number as u32, out);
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
        assert!(first_process_row(&app.screen()).contains("Google Chrome Helper"));
        assert!(app.text().contains("← mem →"));
        app.press("left");
        assert!(first_process_row(&app.screen()).contains("WindowServer"));
    }

    #[test]
    fn the_ai_tab_lists_every_limit_window_and_per_model_usage() {
        let screen = open_tab(2, 80, 24).text();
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
    fn token_table_cells_stay_separate_at_the_minimum_width() {
        let lines = open_tab(2, 60, 24).screen();
        let row = lines
            .iter()
            .find(|line| line.contains("Claude   "))
            .map_or("", String::as_str);
        let flat = row.replace('│', "");
        let cells: Vec<&str> = flat.split_whitespace().skip(2).collect();
        assert!(cells.len() >= 3, "{row}");
        for cell in cells {
            assert!(is_table_cell(cell), "{cell:?} in {row}");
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
        let expected = std::fs::read_to_string(path).expect("the 0.1.0 snapshot");
        assert_eq!(screen, expected);
    }

    #[test]
    fn hiding_every_box_leaves_a_note_on_how_to_bring_them_back() {
        let mut state = fixture_state();
        let hidden = state.config.hidden.get_mut(TabId::Overview);
        hidden.extend(["mac", "ai", "tokens", "github"].map(String::from));
        let app = App::open(state, 80, 24);
        assert_eq!(
            app.find("every box is hidden · press its number to show it"),
            Some((15, 12))
        );
    }
}
