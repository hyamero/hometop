//! A box's border and title row (`frame.ts`): its raised number and name, buttons, and a label
//! on the right.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::num::utf16_len;
use crate::ui::draw::{Ink, paint, rounded_box};
use crate::ui::text::{text, width_of};
use crate::view::clicks::{Action, Clicks};
use crate::view::palette::Inks;

/// A title button. A one-character hotkey colours its first match in the label; a longer one
/// colours every character it lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Button<'a> {
    pub label: &'a str,
    pub hotkey: Option<&'a str>,
    pub on_press: Option<Action>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoxTitle<'a> {
    pub number: Option<u32>,
    pub name: &'a str,
    pub buttons: Vec<Button<'a>>,
    pub right: Option<&'a str>,
    pub border: Option<Ink>,
}

/// The rect a box draws into, and the column after its title's last segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxInner {
    pub rect: Rect,
    pub title_end: i32,
}

const RAISED: [&str; 10] = ["⁰", "¹", "²", "³", "⁴", "⁵", "⁶", "⁷", "⁸", "⁹"];

pub fn superscript(value: u32) -> String {
    value
        .to_string()
        .chars()
        .map(|digit| RAISED[digit.to_digit(10).unwrap_or(0) as usize])
        .collect()
}

fn segment_width(content: &str) -> i32 {
    i32::from(width_of(content)) + 2
}

fn is_hotkey(button: &Button, ch: char, index: usize) -> bool {
    let Some(hotkey) = button.hotkey.filter(|hotkey| !hotkey.is_empty()) else {
        return false;
    };
    // `hotkey.length === 1` and `label.indexOf` count UTF-16 units; `index` counts code points.
    if utf16_len(hotkey) == 1 {
        let first = button.label.find(hotkey);
        first.map(|at| utf16_len(&button.label[..at])) == Some(index)
    } else {
        hotkey.contains(ch)
    }
}

fn draw_button(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    button: &Button,
    look: &Inks,
    border: &Ink,
    clicks: &mut Clicks,
) -> i32 {
    let mut cursor = text(buf, x, y, "┤", border, None);
    let start = cursor;
    for (index, ch) in button.label.chars().enumerate() {
        let ink = if is_hotkey(button, ch, index) {
            &look.hotkey
        } else {
            &look.muted
        };
        cursor = text(buf, cursor, y, ch.encode_utf8(&mut [0; 4]), ink, None);
    }
    if let Some(action) = button.on_press {
        clicks.on_cells(start, y, cursor - start, 1, action);
    }
    text(buf, cursor, y, "├", border, None)
}

pub fn draw_box_frame(
    buf: &mut Buffer,
    rect: Rect,
    title: &BoxTitle,
    look: &Inks,
    clicks: &mut Clicks,
) -> BoxInner {
    paint(buf, rect, &look.plain);
    let border = title.border.unwrap_or(look.border);
    rounded_box(buf, rect, &border);
    let y = i32::from(rect.y);
    let limit = i32::from(rect.x) + i32::from(rect.width) - 2;
    let number = title.number.map(superscript).unwrap_or_default();
    let name = format!("{number}{}", title.name);
    let right = title.right.filter(|right| !right.is_empty());
    let right_width = right.map_or(0, |right| segment_width(right) + 1);
    let mut x = i32::from(rect.x) + 2;
    if x + segment_width(&name) <= limit {
        x = text(buf, x, y, "┤", &border, None);
        x = text(buf, x, y, &number, &look.hotkey, None);
        x = text(buf, x, y, title.name, &look.bold, None);
        x = text(buf, x, y, "├", &border, None) + 1;
    }
    for button in &title.buttons {
        if x + segment_width(button.label) > limit - right_width {
            break;
        }
        x = draw_button(buf, x, y, button, look, &border, clicks) + 1;
    }
    if let Some(right) = right
        && x + right_width <= limit + 1
    {
        let right_x = i32::from(rect.x) + i32::from(rect.width) - 2 - segment_width(right);
        text(buf, right_x, y, "┤", &border, None);
        text(buf, right_x + 1, y, right, &look.muted, None);
        let after = right_x + 1 + i32::from(width_of(right));
        text(buf, after, y, "├", &border, None);
    }
    BoxInner {
        rect: box_inner(rect),
        title_end: x,
    }
}

/// The rect `draw_box_frame` draws into: inside the border, with a column of padding each side.
pub fn box_inner(rect: Rect) -> Rect {
    Rect::new(
        rect.x.saturating_add(2),
        rect.y.saturating_add(1),
        rect.width.saturating_sub(4),
        rect.height.saturating_sub(2),
    )
}

pub fn menu_button() -> Button<'static> {
    Button {
        label: "menu",
        hotkey: Some("m"),
        on_press: Some(Action::OpenMenu),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::screen::Screen;
    use crate::view::palette::inks;

    #[test]
    fn superscript_writes_box_numbers_raised() {
        assert_eq!(superscript(12), "¹²");
    }

    #[test]
    fn a_box_title_shows_its_number_name_buttons_and_right_label() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 50, 4));
        let mut clicks = Clicks::default();
        let title = BoxTitle {
            number: Some(1),
            name: "mac",
            buttons: vec![menu_button()],
            right: Some("up 7d"),
            border: None,
        };
        let area = buf.area;
        draw_box_frame(&mut buf, area, &title, inks(), &mut clicks);
        let top = &Screen::from_buffer(&buf).text[0];
        let middle = "─".repeat(50 - 24);
        assert_eq!(top, &format!("╭─┤¹mac├─┤menu├{middle}┤up 7d├─╮"));
        let m = top[..top.find("menu").expect("menu")].chars().count();
        assert_eq!(buf[(m as u16, 0)].symbol(), "m");
        assert_ne!(buf[(m as u16, 0)].fg, buf[(m as u16 + 1, 0)].fg);
        assert_eq!(clicks.at(m as u16, 0), Some(Action::OpenMenu));
        assert_eq!(clicks.at(m as u16 - 1, 0), None);
    }

    #[test]
    fn a_two_character_hotkey_colours_every_character_it_lists() {
        let button = Button {
            label: "← cpu →",
            hotkey: Some("←→"),
            on_press: None,
        };
        let marked: Vec<bool> = button
            .label
            .chars()
            .enumerate()
            .map(|(index, ch)| is_hotkey(&button, ch, index))
            .collect();
        assert_eq!(marked, [true, false, false, false, false, false, true]);
    }
}
