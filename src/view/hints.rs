//! The bottom row: each box's number and name, struck through when hidden and dim
//! when dropped, then the key hints on the right as far as they fit.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::agents::model::StopTarget;
use crate::state::{State, hidden_boxes, selected_server, stop_shown, tab_spec};
use crate::tabs::{TabId, WALLPAPER_BOX, box_ids};
use crate::ui::text::{text, width_of};
use crate::view::clicks::{Action, Clicks};
use crate::view::frame::superscript;
use crate::view::palette::Inks;
use crate::view::wallpaper::wants_wallpaper;

struct KeyHint {
    key: &'static str,
    label: &'static str,
    on_press: Option<Action>,
}

const STOP_HINT: KeyHint = KeyHint {
    key: "x",
    label: "stop",
    on_press: None,
};
const KEY_HINTS: [KeyHint; 4] = [
    KeyHint {
        key: "m",
        label: "menu",
        on_press: Some(Action::OpenMenu),
    },
    KeyHint {
        key: "?",
        label: "help",
        on_press: None,
    },
    KeyHint {
        key: "tab",
        label: "next",
        on_press: None,
    },
    KeyHint {
        key: "q",
        label: "quit",
        on_press: None,
    },
];
/// Which key hints a narrow bar keeps, most needed first.
const KEEP_ORDER: [&str; 5] = ["x", "q", "?", "m", "tab"];
const GAP: i32 = 2;
const DROPPED_MARK: &str = "⋯";

fn hint_width(hint: &KeyHint) -> i32 {
    i32::from(width_of(hint.key)) + 1 + i32::from(width_of(hint.label))
}

fn offers_stop(state: &State) -> bool {
    tab_spec(state).id == TabId::Ai
        && state.menu.is_none()
        && stop_shown(state)
        && selected_server(state).is_some_and(|server| server.stop != StopTarget::Never)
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
    let mut hints: Vec<&KeyHint> = KEY_HINTS.iter().collect();
    if offers_stop(state) {
        hints.insert(0, &STOP_HINT);
    }
    let mut kept = hints.clone();
    kept.sort_by_key(|hint| KEEP_ORDER.iter().position(|key| *key == hint.key));
    for count in (1..=kept.len()).rev() {
        let shown: Vec<&KeyHint> = hints
            .iter()
            .copied()
            .filter(|hint| kept[..count].iter().any(|kept| kept.key == hint.key))
            .collect();
        let gaps = GAP * (shown.len() as i32 - 1);
        let width = shown.iter().map(|hint| hint_width(hint)).sum::<i32>() + gaps;
        if end - width < x {
            continue;
        }
        let mut hint_x = end - width;
        for hint in &shown {
            let start = hint_x;
            hint_x = text(buf, hint_x, y, hint.key, &look.hint_key, None);
            hint_x = text(buf, hint_x + 1, y, hint.label, &look.hint_text, None);
            if let Some(action) = hint.on_press {
                clicks.on_cells(start, y, hint_x - start, 1, action);
            }
            hint_x += GAP;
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
        assert!(line.contains("¹mac  ²agents  ³tokens  ⁴github⋯"), "{line}");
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
        assert!(line.contains("¹mac  ²agents  ³tokens  ⁴github"), "{line}");
        assert!(!line.contains("quit"), "{line}");
    }

    #[test]
    fn a_narrow_hint_bar_keeps_quit_and_drops_next_first() {
        let mut state = fixture_state();
        state.tab = 2;
        let line = Screen::from_buffer(&hint_bar(&state, 80, &[])).text[0].clone();
        assert!(line.trim_end().ends_with("  q quit"), "{line}");
        assert!(!line.contains("next"), "{line}");
    }

    #[test]
    fn the_hint_bar_offers_x_only_for_a_server() {
        use crate::state::Selected;
        use crate::view::agents::fixtures::{SIX, with_agents};
        let line = |state: &State| Screen::from_buffer(&hint_bar(state, 120, &[])).text[0].clone();
        let mut state = with_agents(SIX);
        state.tab = 2;
        assert!(!line(&state).contains("x stop"), "{}", line(&state));
        state.agents.selected = Some(Selected::Server {
            pid: 30877,
            port: 5173,
        });
        assert!(line(&state).contains("x stop  m menu"), "{}", line(&state));
        state.tab = 0;
        assert!(!line(&state).contains("x stop"));
        state.tab = 2;
        state.menu = Some(crate::state::MenuState {
            page: crate::state::MenuPage::Main,
            index: 0,
        });
        assert!(!line(&state).contains("x stop"));
        state.menu = None;
        state.agents.selected = Some(Selected::Server {
            pid: 1412,
            port: 54321,
        });
        assert!(!line(&state).contains("x stop"));
    }

    #[test]
    fn the_hint_bar_offers_no_x_with_the_session_box_hidden() {
        use crate::state::{Selected, toggle_box};
        use crate::view::agents::fixtures::{SIX, with_agents};
        let mut state = with_agents(SIX);
        state.tab = 2;
        state.agents.selected = Some(Selected::Server {
            pid: 30877,
            port: 5173,
        });
        toggle_box(&mut state, "session");
        let line = Screen::from_buffer(&hint_bar(&state, 120, &[])).text[0].clone();
        assert!(!line.contains("x stop"), "{line}");
    }

    #[test]
    fn clicking_the_menu_hint_opens_the_menu() {
        let mut app = crate::view::testing::App::open(fixture_state(), 120, 40);
        let bottom = app.screen().len() as u16 - 1;
        let line = app.screen()[usize::from(bottom)].clone();
        let x = column_of(&line, "m menu");
        assert!(app.ui.click(x + 2, bottom, &mut app.state));
        assert!(app.state.menu.is_some());
    }
}
