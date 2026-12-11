//! The whole screen (`root.ts`): the header, the current tab's boxes, the hint bar, and the tip.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::greeting::display_name;
use crate::core::num::utf16_len;
use crate::state::{MenuPage, State, cycle_sort, hidden_boxes, open_menu, tab_spec, toggle_box};
use crate::tabs::{WALLPAPER_BOX, box_ids};
use crate::ui::draw::paint;
use crate::ui::layout::center;
use crate::ui::text::text;
use crate::view::boxes::{BoxSize, BoxViews, Filler, Layout, Rows, Surface, layout_boxes};
use crate::view::clicks::{Action, Clicks};
use crate::view::header::draw_header;
use crate::view::hints::draw_hint_bar;
use crate::view::hover::Hover;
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
        if state.menu.is_none() {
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
        }
        true
    }
}

/// The views of the boxes on `state`'s tab; a tab not yet drawn has none.
fn tab_boxes<'a>(state: &'a State, look: &'a Inks) -> Option<Box<dyn BoxViews + 'a>> {
    match state.tab {
        0 => Some(Box::new(Overview::new(state, look))),
        1 => Some(Box::new(System::new(state, look))),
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
