//! The bottom row (`hints.ts`): each box's number and name, struck through when hidden and dim
//! when dropped, then the key hints on the right as far as they fit.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::state::{State, hidden_boxes};
use crate::tabs::{WALLPAPER_BOX, box_ids};
use crate::ui::text::{text, width_of};
use crate::view::clicks::{Action, Clicks};
use crate::view::frame::superscript;
use crate::view::palette::Inks;
use crate::view::wallpaper::wants_wallpaper;

struct KeyHint {
    key: &'static str,
    label: &'static str,
}

const KEY_HINTS: [KeyHint; 4] = [
    KeyHint {
        key: "m",
        label: "menu",
    },
    KeyHint {
        key: "?",
        label: "help",
    },
    KeyHint {
        key: "tab",
        label: "next",
    },
    KeyHint {
        key: "q",
        label: "quit",
    },
];
const GAP: i32 = 2;
const DROPPED_MARK: &str = "⋯";

fn hint_width(hint: &KeyHint) -> i32 {
    i32::from(width_of(hint.key)) + 1 + i32::from(width_of(hint.label))
}

pub fn draw_hint_bar(
    buf: &mut Buffer,
    rect: Rect,
    state: &State,
    dropped: &[&str],
    look: &Inks,
    clicks: &mut Clicks,
) {
    let hidden = hidden_boxes(state);
    let y = i32::from(rect.y);
    let clip = Some(rect);
    let mut x = i32::from(rect.x) + 1;
    for (index, id) in box_ids(state.tab).into_iter().enumerate() {
        if id == WALLPAPER_BOX && !wants_wallpaper(state) {
            continue;
        }
        let start = x;
        let is_hidden = hidden.contains(id);
        let is_dropped = dropped.contains(&id);
        x = text(
            buf,
            x,
            y,
            &superscript(index as u32 + 1),
            &look.hint_key,
            clip,
        );
        let name = if is_hidden {
            &look.hint_struck
        } else if is_dropped {
            &look.hint_dim
        } else {
            &look.hint_text
        };
        x = text(buf, x, y, id, name, clip);
        if is_dropped && !is_hidden {
            x = text(buf, x, y, DROPPED_MARK, &look.hint_dim, clip);
        }
        clicks.on_cells(start, y, x - start, 1, Action::ToggleBox(id));
        x += GAP;
    }
    let end = i32::from(rect.x) + i32::from(rect.width) - 1;
    for count in (1..=KEY_HINTS.len()).rev() {
        let shown = &KEY_HINTS[..count];
        let gaps = GAP * (shown.len() as i32 - 1);
        let width = shown.iter().map(hint_width).sum::<i32>() + gaps;
        if end - width < x {
            continue;
        }
        let mut hint_x = end - width;
        for hint in shown {
            hint_x = text(buf, hint_x, y, hint.key, &look.hint_key, None);
            hint_x = text(buf, hint_x + 1, y, hint.label, &look.hint_text, None) + GAP;
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::ui::screen::Screen;
    use crate::view::palette::inks;
    use ratatui::style::Modifier;

    fn hint_bar(state: &State, columns: u16, dropped: &[&str]) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, 1));
        let area = buf.area;
        draw_hint_bar(
            &mut buf,
            area,
            state,
            dropped,
            inks(),
            &mut Clicks::default(),
        );
        buf
    }

    fn column_of(line: &str, needle: &str) -> u16 {
        let at = line
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} not in {line:?}"));
        line[..at].chars().count() as u16
    }

    #[test]
    fn the_hint_bar_strikes_through_hidden_boxes_and_marks_dropped_ones() {
        let mut state = fixture_state();
        state.config.hidden.overview = vec!["tokens".to_string()];
        let buf = hint_bar(&state, 100, &["github"]);
        let line = &Screen::from_buffer(&buf).text[0];
        assert!(line.contains("¹mac  ²ai  ³tokens  ⁴github⋯"), "{line}");
        assert!(line.contains("m menu  ? help  tab next  q quit"), "{line}");
        let struck = |needle| {
            let cell = &buf[(column_of(line, needle), 0)];
            cell.modifier.contains(Modifier::CROSSED_OUT)
        };
        assert!(struck("tokens"));
        assert!(!struck("mac"));
    }

    #[test]
    fn the_hint_bar_drops_its_key_hints_before_its_box_list_when_narrow() {
        let state = fixture_state();
        let buf = hint_bar(&state, 40, &[]);
        let line = &Screen::from_buffer(&buf).text[0];
        assert!(line.contains("¹mac  ²ai  ³tokens  ⁴github"), "{line}");
        assert!(!line.contains("quit"), "{line}");
    }
}
