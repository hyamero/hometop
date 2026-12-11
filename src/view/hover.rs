//! The tip a view shows while the pointer is over it (`hover.ts`); one a frame, drawn last.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::ui::draw::{paint, rounded_box};
use crate::ui::text::{text, width_of};
use crate::view::palette::{Inks, RAISED, ink};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TipLine {
    pub label: String,
    pub value: String,
    pub color: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tip {
    pub title: String,
    pub lines: Vec<TipLine>,
}

#[derive(Debug)]
pub struct Hover {
    current: Option<Tip>,
    /// Where the pointer is, (-1, -1) until it first moves, as tui's `frame.pointer` starts.
    pointer: (i32, i32),
    /// Where the last full frame asked for the pointer: a draw there depends on where it is.
    watched: Vec<Rect>,
}

impl Default for Hover {
    fn default() -> Hover {
        Hover {
            current: None,
            pointer: (-1, -1),
            watched: Vec::new(),
        }
    }
}

const DOT_WIDTH: i32 = 2;
const LABEL_GAP: i32 = 3;

fn tip_width(tip: &Tip) -> i32 {
    let lines = tip.lines.iter().map(|line| {
        let dot = if line.color.is_some() { DOT_WIDTH } else { 0 };
        dot + i32::from(width_of(&line.label)) + LABEL_GAP + i32::from(width_of(&line.value))
    });
    lines.fold(i32::from(width_of(&tip.title)), i32::max) + 4
}

fn place_beside(pointer: i32, size: i32, screen: i32, gap: i32, floor: i32) -> i32 {
    let after = pointer + gap;
    if after + size <= screen {
        return after;
    }
    floor.max((screen - size).min(pointer - gap - size + 1))
}

impl Hover {
    pub fn begin(&mut self, pointer: Option<(u16, u16)>) {
        self.current = None;
        self.watched.clear();
        self.point(pointer);
    }

    /// Moves the pointer without dropping the tip, for a draw that keeps the last full frame.
    pub fn point(&mut self, pointer: Option<(u16, u16)>) {
        if let Some((x, y)) = pointer {
            self.pointer = (i32::from(x), i32::from(y));
        }
    }

    pub fn pointer(&self) -> (i32, i32) {
        self.pointer
    }

    /// The pointer when it is over `rect`.
    pub fn pointer_in(&mut self, rect: Rect) -> Option<(i32, i32)> {
        self.watched.push(rect);
        let (x, y) = self.pointer;
        let (left, top) = (i32::from(rect.x), i32::from(rect.y));
        let inside = x >= left
            && x < left + i32::from(rect.width)
            && y >= top
            && y < top + i32::from(rect.height);
        inside.then_some((x, y))
    }

    /// Whether the last full frame drew something that follows the pointer at (`x`, `y`).
    pub fn watches(&self, x: u16, y: u16) -> bool {
        self.watched.iter().any(|rect| rect.contains((x, y).into()))
    }

    pub fn shown(&self) -> bool {
        self.current.is_some()
    }

    pub fn show(&mut self, tip: Tip) {
        self.current = Some(tip);
    }

    pub fn draw_tip(&self, buf: &mut Buffer, look: &Inks) {
        let Some(tip) = &self.current else {
            return;
        };
        let screen = buf.area;
        let (screen_columns, screen_rows) = (i32::from(screen.width), i32::from(screen.height));
        let columns = screen_columns.min(tip_width(tip));
        let rows = screen_rows.min(tip.lines.len() as i32 + 3);
        let x = place_beside(self.pointer.0, columns, screen_columns, 2, 0);
        let y = place_beside(self.pointer.1, rows, screen_rows, 1, 0);
        let tip_box = Rect::new(x as u16, y as u16, columns as u16, rows as u16);
        paint(buf, tip_box, &look.tip_text);
        let inner = rounded_box(buf, tip_box, &look.tip_border);
        let area = Rect {
            x: inner.x + 1,
            width: inner.width.saturating_sub(2),
            ..inner
        };
        let (left, top) = (i32::from(area.x), i32::from(area.y));
        text(buf, left, top, &tip.title, &look.tip_bold, Some(area));
        for (index, line) in tip.lines.iter().enumerate() {
            let y = top + 1 + index as i32;
            let mut x = left;
            if let Some(color) = line.color {
                x = text(
                    buf,
                    x,
                    y,
                    "● ",
                    &ink(color, RAISED, false, false),
                    Some(area),
                );
            }
            text(buf, x, y, &line.label, &look.tip_muted, Some(area));
            let value_x = left + i32::from(area.width) - i32::from(width_of(&line.value));
            text(buf, value_x, y, &line.value, &look.tip_text, Some(area));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::screen::Screen;
    use crate::view::palette::inks;

    /// One frame of 0.1.0's tip test app: a target at the top right with a tip over it.
    fn frame(hover: &mut Hover, pointer: Option<(u16, u16)>) -> Vec<String> {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 10));
        hover.begin(pointer);
        let target = Rect::new(30, 0, 10, 2);
        text(&mut buf, 30, 0, "target", &Default::default(), None);
        if hover.pointer_in(target).is_some() {
            hover.show(Tip {
                title: "Hello".to_string(),
                lines: vec![TipLine {
                    label: "used".to_string(),
                    value: "42%".to_string(),
                    color: Some(0xff0000),
                }],
            });
        }
        hover.draw_tip(&mut buf, inks());
        Screen::from_buffer(&buf).text
    }

    #[test]
    fn a_tip_shows_only_while_the_pointer_is_over_its_target() {
        let mut hover = Hover::default();
        assert!(!frame(&mut hover, None).join("\n").contains("Hello"));
        let screen = frame(&mut hover, Some((32, 1))).join("\n");
        assert!(screen.contains("Hello"), "{screen}");
        assert!(screen.contains("● used   42%"), "{screen}");
        assert!(!frame(&mut hover, Some((5, 8))).join("\n").contains("Hello"));
    }

    #[test]
    fn a_tip_near_the_right_edge_opens_to_its_left_and_stays_on_screen() {
        let mut hover = Hover::default();
        let lines = frame(&mut hover, Some((38, 0)));
        let title_row = lines
            .iter()
            .position(|line| line.contains("Hello"))
            .expect("a title row");
        assert!(title_row > 0);
        for line in &lines[title_row - 1..title_row + 3] {
            assert!(line.chars().count() <= 40);
        }
        let title = &lines[title_row];
        assert!(title[..title.find("Hello").expect("Hello")].chars().count() < 38);
    }
}
