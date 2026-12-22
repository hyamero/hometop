//! Cell writers as tui's `cells/cells.js` and `draw/box.js` have them. Every writer replaces a
//! cell's whole style, takes `i32` coordinates and does nothing outside the buffer.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use crate::ui::text::picture_of;
use crate::ui::width::{is_control, scan};

/// What the right half of a wide character holds: it adds no text of its own.
const CONTINUATION: &str = "";

/// A cell's style: its colours as `0xrrggbb` (`None` is the terminal's default) and attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ink {
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub modifier: Modifier,
}

/// A colour as ratatui holds it: always RGB, since named colours follow the terminal's palette.
pub fn color(rgb: Option<u32>) -> Color {
    match rgb {
        Some(rgb) => Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
        None => Color::Reset,
    }
}

/// The `0xrrggbb` of a colour `color` made, or `None` for any other.
pub fn rgb_of(color: Color) -> Option<u32> {
    match color {
        Color::Rgb(red, green, blue) => {
            Some(u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue))
        }
        _ => None,
    }
}

/// The buffer as tui's cells see it: a row-major grid from (0, 0), whatever the buffer's area.
struct Grid<'a> {
    buf: &'a mut Buffer,
    columns: i32,
    rows: i32,
}

impl<'a> Grid<'a> {
    fn new(buf: &'a mut Buffer) -> Grid<'a> {
        let (columns, rows) = (i32::from(buf.area.width), i32::from(buf.area.height));
        Grid { buf, columns, rows }
    }

    fn local(&self, x: i32, y: i32) -> (i32, i32) {
        (
            x - i32::from(self.buf.area.x),
            y - i32::from(self.buf.area.y),
        )
    }

    /// The index of (`column`, `row`) when it's on the grid.
    fn index(&self, column: i32, row: i32) -> Option<usize> {
        let inside = (0..self.columns).contains(&column) && (0..self.rows).contains(&row);
        inside.then(|| (row * self.columns + column) as usize)
    }

    fn row_bounds(&self, row: i32) -> (usize, usize) {
        let start = (row * self.columns) as usize;
        (start, start + self.columns as usize)
    }

    /// A cell's width as tui keeps it: 0 for the right half of a wide character, 2 for its left,
    /// 1 for any other. The left half is always followed by the right, so the next cell tells.
    fn width(&self, at: usize, row_end: usize) -> u8 {
        let content = &self.buf.content;
        if content[at].symbol() == CONTINUATION {
            0
        } else if at + 1 < row_end && content[at + 1].symbol() == CONTINUATION {
            2
        } else {
            1
        }
    }

    fn assign(&mut self, at: usize, symbol: &str, ink: &Ink) {
        let cell = &mut self.buf.content[at];
        cell.set_symbol(symbol);
        cell.fg = color(ink.fg);
        cell.bg = color(ink.bg);
        cell.modifier = ink.modifier;
    }

    fn blank(&mut self, at: usize, ink: &Ink) {
        self.assign(at, " ", ink);
    }

    /// Clears what a write at `at` breaks: half of a wide character on either side, each blanked
    /// in its own style.
    fn release(&mut self, at: usize, row_start: usize, row_end: usize) {
        let width = self.width(at, row_end);
        if width == 0 && at > row_start {
            self.buf.content[at - 1].set_symbol(" ");
        }
        if width == 2 && at + 1 < row_end {
            self.buf.content[at + 1].set_symbol(" ");
        }
    }

    /// Sets one cell to a symbol one column wide, releasing a wide character it breaks.
    fn set(&mut self, x: i32, y: i32, symbol: &str, ink: &Ink) {
        let (column, row) = self.local(x, y);
        let Some(at) = self.index(column, row) else {
            return;
        };
        let (row_start, row_end) = self.row_bounds(row);
        if self.width(at, row_end) != 1 {
            self.release(at, row_start, row_end);
        }
        self.assign(at, symbol, ink);
    }
}

/// Sets one cell to `symbol`, one column wide: a single character as tui's `setCell` draws it,
/// or a cluster as `setCluster` does, U+FFFD when it holds a control code. An empty symbol draws
/// a space.
pub fn put(buf: &mut Buffer, x: i32, y: i32, symbol: &str, ink: &Ink) {
    let mut chars = symbol.chars();
    match (chars.next(), chars.next()) {
        (None, _) => set_cell(buf, x, y, ' ', ink),
        (Some(ch), None) => set_cell(buf, x, y, ch, ink),
        _ if symbol.chars().any(|ch| is_control(u32::from(ch))) => {
            Grid::new(buf).set(x, y, "\u{fffd}", ink);
        }
        _ => Grid::new(buf).set(x, y, symbol, ink),
    }
}

/// tui's `setCell`: one single-width character, a control code drawn as its picture.
pub fn set_cell(buf: &mut Buffer, x: i32, y: i32, ch: char, ink: &Ink) {
    let mut utf8 = [0; 4];
    Grid::new(buf).set(x, y, picture_of(ch).encode_utf8(&mut utf8), ink);
}

/// tui's `write`: one line of `text` from column `x`, clipped to `right` (exclusive) and the
/// buffer. Returns the column after the last cell written; a wide character that would cross the
/// edge is left out and its cell filled with a space.
pub fn write(buf: &mut Buffer, x: i32, y: i32, text: &str, ink: &Ink, right: i32) -> i32 {
    let mut grid = Grid::new(buf);
    let origin = i32::from(grid.buf.area.x);
    let (mut column, row) = grid.local(x, y);
    let edge = (right - origin).min(grid.columns);
    if row < 0 || row >= grid.rows || column >= edge {
        return column + origin;
    }
    let (row_start, row_end) = grid.row_bounds(row);
    let mut index = 0;
    while index < text.len() && column < edge {
        let (end, width) = scan(text, index);
        let cluster = &text[index..end];
        index = end;
        let width = i32::from(width);
        if width == 0 {
            continue;
        }
        if column < 0 {
            column += width;
            continue;
        }
        let at = row_start + column as usize;
        if column + width > edge {
            grid.release(at, row_start, row_end);
            grid.blank(at, ink);
            column = edge;
            break;
        }
        if grid.width(at, row_end) != 1 {
            grid.release(at, row_start, row_end);
        }
        let mut chars = cluster.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => {
                let mut utf8 = [0; 4];
                grid.assign(at, picture_of(ch).encode_utf8(&mut utf8), ink);
            }
            _ => grid.assign(at, cluster, ink),
        }
        if width == 2 {
            if grid.width(at + 1, row_end) != 1 {
                grid.release(at + 1, row_start, row_end);
            }
            grid.assign(at + 1, CONTINUATION, ink);
        }
        column += width;
    }
    column + origin
}

/// Fills `rect` with spaces in `ink`: a background.
pub fn paint(buf: &mut Buffer, rect: Rect, ink: &Ink) {
    let mut grid = Grid::new(buf);
    let (x, y) = grid.local(i32::from(rect.x), i32::from(rect.y));
    let left = x.max(0);
    let top = y.max(0);
    let right = grid.columns.min(x + i32::from(rect.width));
    let bottom = grid.rows.min(y + i32::from(rect.height));
    for row in top..bottom {
        let (row_start, row_end) = grid.row_bounds(row);
        if left < right {
            grid.release(row_start + left as usize, row_start, row_end);
            grid.release(row_start + right as usize - 1, row_start, row_end);
        }
        for column in left..right {
            grid.blank(row_start + column as usize, ink);
        }
    }
}

/// Gives every cell the ink `style` makes of its own, keeping its symbol.
pub fn restyle(buf: &mut Buffer, mut style: impl FnMut(Ink) -> Ink) {
    for cell in &mut buf.content {
        let ink = style(Ink {
            fg: rgb_of(cell.fg),
            bg: rgb_of(cell.bg),
            modifier: cell.modifier,
        });
        cell.fg = color(ink.fg);
        cell.bg = color(ink.bg);
        cell.modifier = ink.modifier;
    }
}

/// Draws a rounded border around `rect` and returns the rect inside it. Under 2×2 it draws
/// nothing.
pub fn rounded_box(buf: &mut Buffer, rect: Rect, ink: &Ink) -> Rect {
    if rect.width < 2 || rect.height < 2 {
        return Rect::new(rect.x, rect.y, 0, 0);
    }
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let right = x + i32::from(rect.width);
    let bottom = y + i32::from(rect.height) - 1;
    let line = "─".repeat(usize::from(rect.width) - 2);
    write(buf, x, y, &format!("╭{line}╮"), ink, right);
    write(buf, x, bottom, &format!("╰{line}╯"), ink, right);
    for row in y + 1..bottom {
        write(buf, x, row, "│", ink, right);
        write(buf, right - 1, row, "│", ink, right);
    }
    Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ui::arb::{self, tricky_text};
    use crate::ui::text::width_of;
    use proptest::prelude::*;

    pub(crate) fn ink(fg: u32) -> Ink {
        Ink {
            fg: Some(fg),
            ..Ink::default()
        }
    }

    pub(crate) fn screen(columns: u16, rows: u16) -> Buffer {
        Buffer::empty(Rect::new(0, 0, columns, rows))
    }

    /// Row `y` as tui's `cellText` sees it, with each cell's ink.
    pub(crate) fn row(buf: &Buffer, y: u16) -> Vec<(String, Ink)> {
        (0..buf.area.width)
            .map(|x| {
                let cell = &buf[(x, y)];
                let ink = Ink {
                    fg: rgb_of(cell.fg),
                    bg: rgb_of(cell.bg),
                    modifier: cell.modifier,
                };
                (cell.symbol().to_string(), ink)
            })
            .collect()
    }

    pub(crate) fn row_text(buf: &Buffer, y: u16) -> String {
        row(buf, y).into_iter().map(|(symbol, _)| symbol).collect()
    }

    fn cells(spec: &[(&str, Ink)]) -> Vec<(String, Ink)> {
        spec.iter().map(|(s, ink)| (s.to_string(), *ink)).collect()
    }

    const NONE: Ink = Ink {
        fg: None,
        bg: None,
        modifier: Modifier::empty(),
    };

    // Expected cells from tui's `write`, `setCell` and `fill` under Node.
    #[test]
    fn overwriting_half_a_wide_char_blanks_the_other() {
        let (a, b) = (ink(4), ink(9));
        let mut right = screen(6, 1);
        write(&mut right, 0, 0, "日本", &a, 6);
        write(&mut right, 1, 0, "x", &b, 6);
        let expected = [
            (" ", a),
            ("x", b),
            ("本", a),
            ("", a),
            (" ", NONE),
            (" ", NONE),
        ];
        assert_eq!(row(&right, 0), cells(&expected));

        let mut left = screen(6, 1);
        write(&mut left, 0, 0, "日本", &a, 6);
        write(&mut left, 2, 0, "y", &b, 6);
        let expected = [
            ("日", a),
            ("", a),
            ("y", b),
            (" ", a),
            (" ", NONE),
            (" ", NONE),
        ];
        assert_eq!(row(&left, 0), cells(&expected));

        let mut single = screen(6, 1);
        write(&mut single, 0, 0, "日本", &a, 6);
        set_cell(&mut single, 3, 0, 'A', &b);
        let expected = [
            ("日", a),
            ("", a),
            (" ", a),
            ("A", b),
            (" ", NONE),
            (" ", NONE),
        ];
        assert_eq!(row(&single, 0), cells(&expected));
    }

    #[test]
    fn paint_releases_wide_chars_at_its_edges() {
        let (a, b) = (ink(4), ink(9));
        let mut buf = screen(6, 1);
        write(&mut buf, 0, 0, "日本語", &a, 6);
        paint(&mut buf, Rect::new(1, 0, 2, 1), &b);
        let expected = [(" ", a), (" ", b), (" ", b), (" ", a), ("語", a), ("", a)];
        assert_eq!(row(&buf, 0), cells(&expected));
    }

    #[test]
    fn paint_replaces_symbols() {
        let mut buf = screen(4, 2);
        write(&mut buf, 0, 0, "⣿⣿⣿⣿", &ink(0x39d353), 4);
        let tip = Ink {
            fg: Some(0xededed),
            bg: Some(0x0a0a0a),
            modifier: Modifier::empty(),
        };
        paint(&mut buf, Rect::new(1, 0, 2, 2), &tip);
        assert_eq!(row_text(&buf, 0), "⣿  ⣿");
        assert_eq!(row(&buf, 0)[1].1, tip);
        assert_eq!(row(&buf, 1)[2].1, tip);
        assert_eq!(row(&buf, 1)[3].1, NONE);
    }

    #[test]
    fn paint_over_bold_clears_bold() {
        let mut buf = screen(3, 1);
        let bold = Ink {
            fg: Some(0xff0000),
            bg: Some(0x00ff00),
            modifier: Modifier::BOLD | Modifier::CROSSED_OUT,
        };
        write(&mut buf, 0, 0, "abc", &bold, 3);
        paint(&mut buf, Rect::new(0, 0, 2, 1), &NONE);
        write(&mut buf, 1, 0, "x", &ink(0x123456), 3);
        assert_eq!(
            row(&buf, 0),
            cells(&[(" ", NONE), ("x", ink(0x123456)), ("c", bold)])
        );
    }

    #[test]
    fn writes_off_screen_do_nothing() {
        let mut buf = screen(3, 2);
        assert_eq!(write(&mut buf, 1, -1, "x", &NONE, 3), 1);
        assert_eq!(write(&mut buf, 1, 2, "x", &NONE, 3), 1);
        assert_eq!(write(&mut buf, 5, 0, "x", &NONE, 3), 5);
        set_cell(&mut buf, -1, 0, 'x', &NONE);
        set_cell(&mut buf, 3, 0, 'x', &NONE);
        set_cell(&mut buf, 0, 2, 'x', &NONE);
        put(&mut buf, 0, -1, "x", &NONE);
        paint(&mut buf, Rect::new(2, 1, 5, 5), &ink(1));
        assert_eq!(row_text(&buf, 0), "   ");
        assert_eq!(row(&buf, 1)[2].1, ink(1));
    }

    #[test]
    fn write_left_of_the_screen_skips_whole_clusters() {
        let mut buf = screen(6, 1);
        let a = ink(1);
        assert_eq!(write(&mut buf, -1, 0, "日ab", &a, 6), 3);
        let expected = [
            (" ", NONE),
            ("a", a),
            ("b", a),
            (" ", NONE),
            (" ", NONE),
            (" ", NONE),
        ];
        assert_eq!(row(&buf, 0), cells(&expected));
    }

    #[test]
    fn set_cell_draws_controls_as_pictures() {
        let mut buf = screen(3, 1);
        set_cell(&mut buf, 0, 0, '\n', &NONE);
        set_cell(&mut buf, 1, 0, '\t', &NONE);
        set_cell(&mut buf, 2, 0, '\u{85}', &NONE);
        assert_eq!(row_text(&buf, 0), "\u{240a} \u{fffd}");
    }

    #[test]
    fn put_keeps_a_cluster_in_one_cell() {
        let mut buf = screen(3, 1);
        put(&mut buf, 0, 0, "e\u{301}", &NONE);
        put(&mut buf, 1, 0, "a\u{7}", &NONE);
        put(&mut buf, 2, 0, "\u{7}", &NONE);
        assert_eq!(row_text(&buf, 0), "e\u{301}\u{fffd}\u{2407}");
    }

    #[derive(Clone, Debug)]
    enum Op {
        Write(i32, i32, String, Ink, i32),
        Put(i32, i32, String, Ink),
        SetCell(i32, i32, char, Ink),
        Paint(Rect, Ink),
        Box(Rect, Ink),
    }

    fn narrow_cluster() -> impl Strategy<Value = String> {
        prop_oneof![
            Just(String::new()),
            "[a-z]".prop_map(String::from),
            Just("e\u{301}".to_string()),
            Just("a\u{7}".to_string()),
            Just("\u{1b}".to_string()),
        ]
    }

    fn op() -> impl Strategy<Value = Op> {
        let x = -3..12_i32;
        let y = -1..5_i32;
        let rect = (0..12_u16, 0..5_u16, 0..14_u16, 0..6_u16)
            .prop_map(|(x, y, width, height)| Rect::new(x, y, width, height));
        prop_oneof![
            4 => (x.clone(), y.clone(), tricky_text(12), arb::ink(), -2..14_i32)
                .prop_map(|(x, y, text, ink, right)| Op::Write(x, y, text, ink, right)),
            1 => (x.clone(), y.clone(), narrow_cluster(), arb::ink())
                .prop_map(|(x, y, symbol, ink)| Op::Put(x, y, symbol, ink)),
            1 => (x, y, prop::sample::select(vec!['a', '\n', '\u{85}', '·']), arb::ink())
                .prop_map(|(x, y, ch, ink)| Op::SetCell(x, y, ch, ink)),
            1 => (rect.clone(), arb::ink()).prop_map(|(rect, ink)| Op::Paint(rect, ink)),
            1 => (rect, arb::ink()).prop_map(|(rect, ink)| Op::Box(rect, ink)),
        ]
    }

    fn run(buf: &mut Buffer, op: &Op) {
        match op {
            Op::Write(x, y, text, ink, right) => {
                write(buf, *x, *y, text, ink, *right);
            }
            Op::Put(x, y, symbol, ink) => put(buf, *x, *y, symbol, ink),
            Op::SetCell(x, y, ch, ink) => set_cell(buf, *x, *y, *ch, ink),
            Op::Paint(rect, ink) => paint(buf, *rect, ink),
            Op::Box(rect, ink) => {
                rounded_box(buf, *rect, ink);
            }
        }
    }

    /// Every right half follows a left half of a wide character in its row, every wide
    /// character has its right half, and no cell holds a control code.
    pub(crate) fn assert_well_formed(buf: &Buffer) {
        let columns = usize::from(buf.area.width);
        for (at, cell) in buf.content.iter().enumerate() {
            let symbol = cell.symbol();
            let column = at % columns.max(1);
            assert!(
                !symbol.chars().any(char::is_control),
                "control in {symbol:?} at {at}"
            );
            if symbol == CONTINUATION {
                assert!(column > 0, "right half at the start of a row, cell {at}");
                let left = buf.content[at - 1].symbol();
                assert!(
                    left != CONTINUATION && width_of(left) == 2,
                    "right half after {left:?}, cell {at}"
                );
            } else if width_of(symbol) == 2 {
                let right = (column + 1 < columns).then(|| buf.content[at + 1].symbol());
                assert_eq!(right, Some(CONTINUATION), "{symbol:?} lost its right half");
            }
        }
    }

    proptest! {
        #![proptest_config(arb::config(512))]

        #[test]
        fn any_sequence_of_writes_leaves_wide_characters_whole(
            ops in prop::collection::vec(op(), 1..24),
            offset in (0..3_u16, 0..3_u16),
        ) {
            let mut buf = Buffer::empty(Rect::new(offset.0, offset.1, 10, 4));
            for op in &ops {
                run(&mut buf, op);
                assert_well_formed(&buf);
            }
        }

        #[test]
        fn write_changes_only_its_row_from_one_cell_left_of_it_to_its_edge(
            ops in prop::collection::vec(op(), 0..10),
            x in -3..12_i32,
            y in -1..5_i32,
            text in tricky_text(12),
            right in -2..14_i32,
        ) {
            let mut buf = screen(10, 4);
            for op in &ops {
                run(&mut buf, op);
            }
            let before = buf.clone();
            let end = write(&mut buf, x, y, &text, &ink(3), right);
            let edge = right.min(10);
            for (at, (now, was)) in buf.content.iter().zip(&before.content).enumerate() {
                let (column, row) = ((at % 10) as i32, (at / 10) as i32);
                let reachable = row == y && (x.max(0) - 1..=edge).contains(&column);
                prop_assert!(now == was || reachable, "cell ({}, {}) changed", column, row);
            }
            if x >= 0 {
                prop_assert!((x..=edge.max(x)).contains(&end));
            }
        }
    }

    #[test]
    fn box_smaller_than_2x2_draws_nothing() {
        let mut buf = screen(5, 4);
        assert_eq!(
            rounded_box(&mut buf, Rect::new(0, 0, 1, 4), &NONE),
            Rect::new(0, 0, 0, 0)
        );
        assert_eq!(
            rounded_box(&mut buf, Rect::new(0, 0, 4, 1), &NONE),
            Rect::new(0, 0, 0, 0)
        );
        assert_eq!(buf, screen(5, 4));
    }

    #[test]
    fn rounded_box_matches_tui() {
        let mut buf = screen(6, 4);
        let inner = rounded_box(&mut buf, Rect::new(1, 0, 5, 3), &ink(7));
        assert_eq!(inner, Rect::new(2, 1, 3, 1));
        let rows: Vec<String> = (0..3).map(|y| row_text(&buf, y)).collect();
        assert_eq!(rows, [" ╭───╮", " │   │", " ╰───╯"]);
        assert_eq!(row(&buf, 1)[3].1, NONE);
        assert_eq!(row(&buf, 1)[5].1, ink(7));

        let mut clipped = screen(4, 3);
        let inner = rounded_box(&mut clipped, Rect::new(1, 1, 6, 3), &ink(7));
        assert_eq!(inner, Rect::new(2, 2, 4, 1));
        let rows: Vec<String> = (0..3).map(|y| row_text(&clipped, y)).collect();
        assert_eq!(rows, ["    ", " ╭──", " │  "]);
    }
}
