//! tui's `cells/renderer.js`: the depth the environment asks for, what a colour becomes at each
//! depth, and the `Renderer` that turns frames into what the terminal needs to show them.

use std::io::Write;

use ratatui::buffer::{Buffer, Cell};
use ratatui::style::Modifier;

use crate::core::num::js_round;
use crate::ui::draw::{Ink, rgb_of};

const CUBE: [i32; 6] = [0, 95, 135, 175, 215, 255];

const BASIC: [u32; 16] = [
    0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0, 0x808080,
    0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
];

const ATTRIBUTES: [(Modifier, &str); 6] = [
    (Modifier::BOLD, ";1"),
    (Modifier::DIM, ";2"),
    (Modifier::ITALIC, ";3"),
    (Modifier::UNDERLINED, ";4"),
    (Modifier::REVERSED, ";7"),
    (Modifier::CROSSED_OUT, ";9"),
];

fn channels(rgb: u32) -> [i32; 3] {
    [16, 8, 0].map(|shift| ((rgb >> shift) & 0xff) as i32)
}

fn nearest_level(value: i32) -> usize {
    let mut best = 0;
    for (index, level) in CUBE.iter().enumerate().skip(1) {
        if (level - value).abs() < (CUBE[best] - value).abs() {
            best = index;
        }
    }
    best
}

fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|at| (a[at] - b[at]).pow(2)).sum()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorDepth {
    True,
    Ansi256,
    Ansi16,
    None,
}

/// tui's `colorDepthOf`. `no_color` is whether `NO_COLOR` is set and not empty; `default` is the
/// depth when neither `COLORTERM` nor `TERM` names one.
pub fn color_depth(
    colorterm: Option<&str>,
    term: Option<&str>,
    no_color: bool,
    default: ColorDepth,
) -> ColorDepth {
    if no_color {
        ColorDepth::None
    } else if matches!(colorterm, Some("truecolor" | "24bit")) {
        ColorDepth::True
    } else if term.is_some_and(|term| term.contains("256color")) {
        ColorDepth::Ansi256
    } else {
        default
    }
}

/// The xterm 256-colour index nearest `rgb`: the 6×6×6 cube or the grey ramp.
pub fn rgb_to_256(rgb: u32) -> u8 {
    let [red, green, blue] = channels(rgb);
    let levels = [red, green, blue].map(nearest_level);
    let [r, g, b] = levels;
    let cube_index = 16 + 36 * r + 6 * g + b;
    let cube_distance = distance(levels.map(|level| CUBE[level]), [red, green, blue]);
    let mean = f64::from(red + green + blue) / 3.0;
    let gray = js_round((mean - 8.0) / 10.0).clamp(0.0, 23.0) as i32;
    let level = 8 + gray * 10;
    let gray_distance = distance([level; 3], [red, green, blue]);
    if gray_distance < cube_distance {
        (232 + gray) as u8
    } else {
        cube_index as u8
    }
}

/// The basic 16-colour index nearest `rgb`.
pub fn rgb_to_16(rgb: u32) -> u8 {
    let target = channels(rgb);
    let mut best = 0;
    let mut best_distance = i32::MAX;
    for (index, &color) in BASIC.iter().enumerate() {
        let distance = distance(channels(color), target);
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    best as u8
}

/// The SGR sequence tui's renderer writes for a style: a reset, the attributes, then the colours
/// at `depth`.
pub fn sgr(ink: &Ink, depth: ColorDepth) -> String {
    let mut out = Vec::new();
    sgr_into(&mut out, ink, depth);
    String::from_utf8_lossy(&out).into_owned()
}

fn sgr_into(out: &mut Vec<u8>, ink: &Ink, depth: ColorDepth) {
    out.extend_from_slice(b"\x1b[0");
    for (modifier, code) in ATTRIBUTES {
        if ink.modifier.contains(modifier) {
            out.extend_from_slice(code.as_bytes());
        }
    }
    color(out, ink.fg, false, depth);
    color(out, ink.bg, true, depth);
    out.push(b'm');
}

fn color(out: &mut Vec<u8>, rgb: Option<u32>, background: bool, depth: ColorDepth) {
    let Some(rgb) = rgb else {
        return;
    };
    let [red, green, blue] = channels(rgb);
    let prefix = if background { 48 } else { 38 };
    let _ = match depth {
        ColorDepth::None => Ok(()),
        ColorDepth::True => write!(out, ";{prefix};2;{red};{green};{blue}"),
        ColorDepth::Ansi256 => write!(out, ";{prefix};5;{}", rgb_to_256(rgb)),
        ColorDepth::Ansi16 => {
            let index = rgb_to_16(rgb);
            let base = if background { 40 } else { 30 };
            let code = if index < 8 {
                base + index
            } else {
                base + 60 + index - 8
            };
            write!(out, ";{code}")
        }
    };
}

/// An unchanged stretch this short is rewritten rather than skipped with a cursor move.
const GAP: usize = 4;

/// The bytes being written and what the terminal is known to hold: the style and the cursor.
struct Output {
    depth: ColorDepth,
    bytes: Vec<u8>,
    /// `None` when the terminal's style is unknown.
    style: Option<Ink>,
    /// -1 when unknown.
    cursor_x: i64,
    cursor_y: i64,
}

impl Output {
    fn move_to(&mut self, x: usize, y: usize) {
        let (x, y) = (x as i64, y as i64);
        if x == self.cursor_x && y == self.cursor_y {
            return;
        }
        let _ = write!(self.bytes, "\x1b[{};{}H", y + 1, x + 1);
        self.cursor_x = x;
        self.cursor_y = y;
    }

    fn set_style(&mut self, ink: Ink) {
        if self.style == Some(ink) {
            return;
        }
        let previous = self.style.replace(ink);
        match (previous, self.depth) {
            (Some(previous), ColorDepth::True) if is_packed(&previous) && is_packed(&ink) => {
                packed_change(&mut self.bytes, &previous, &ink);
            }
            _ => sgr_into(&mut self.bytes, &ink, self.depth),
        }
    }
}

/// A style of colours alone, as a shader's pixels are: after another, tui writes only the colour
/// that changed.
fn is_packed(ink: &Ink) -> bool {
    ink.modifier.is_empty() && ink.fg.is_some() && ink.bg.is_some()
}

fn packed_change(out: &mut Vec<u8>, previous: &Ink, next: &Ink) {
    let (fg, bg) = (next.fg.unwrap_or(0), next.bg.unwrap_or(0));
    let rgb = |out: &mut Vec<u8>, prefix: &str, rgb: u32| {
        let [red, green, blue] = channels(rgb);
        let _ = write!(out, "{prefix}{red};{green};{blue}");
    };
    if next.fg != previous.fg {
        rgb(out, "\x1b[38;2;", fg);
        if next.bg != previous.bg {
            rgb(out, ";48;2;", bg);
        }
    } else {
        rgb(out, "\x1b[48;2;", bg);
    }
    out.push(b'm');
}

fn ink_of(cell: &Cell) -> Ink {
    Ink {
        fg: rgb_of(cell.fg),
        bg: rgb_of(cell.bg),
        modifier: cell.modifier,
    }
}

/// A cell's width as tui keeps it: 0 for the right half of a wide character, 2 for its left.
fn width(cells: &[Cell], at: usize, row_end: usize) -> usize {
    if cells[at].symbol().is_empty() {
        0
    } else if at + 1 < row_end && cells[at + 1].symbol().is_empty() {
        2
    } else {
        1
    }
}

fn same(next: &[Cell], previous: &[Cell], at: usize, row_end: usize) -> bool {
    next[at] == previous[at] && width(next, at, row_end) == width(previous, at, row_end)
}

fn is_blank(cell: &Cell) -> bool {
    cell.symbol() == " " && ink_of(cell) == Ink::default()
}

/// Turns frames into bytes for the terminal (tui's `createRenderer`): after the first, only the
/// cells that changed, each frame inside a synchronized update with the cursor hidden.
pub struct Renderer {
    out: Output,
    previous: Option<Buffer>,
}

impl Renderer {
    pub fn new(depth: ColorDepth) -> Renderer {
        Renderer {
            out: Output {
                depth,
                bytes: Vec::with_capacity(64 * 1024),
                style: None,
                cursor_x: -1,
                cursor_y: -1,
            },
            previous: None,
        }
    }

    /// The bytes that turn the screen into `next`, valid until the next call.
    pub fn render(&mut self, next: &Buffer) -> &[u8] {
        let out = &mut self.out;
        out.bytes.clear();
        out.bytes.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
        if self
            .previous
            .as_ref()
            .is_some_and(|previous| previous.area != next.area)
        {
            self.previous = None;
        }
        if self.previous.is_none() {
            out.style = None;
            out.cursor_x = -1;
            out.bytes.extend_from_slice(b"\x1b[0m\x1b[2J");
        }
        let columns = usize::from(next.area.width);
        for y in 0..usize::from(next.area.height) {
            let previous = self.previous.as_ref().map(|buf| buf.content.as_slice());
            row(out, &next.content, previous, y, columns);
        }
        out.bytes.extend_from_slice(b"\x1b[?2026l");
        match &mut self.previous {
            Some(previous) => previous.content.clone_from_slice(&next.content),
            None => self.previous = Some(next.clone()),
        }
        &self.out.bytes
    }

    /// Draws everything next time: after the terminal was cleared or resized.
    pub fn invalidate(&mut self) {
        self.previous = None;
    }
}

fn row(out: &mut Output, next: &[Cell], previous: Option<&[Cell]>, y: usize, columns: usize) {
    let start = y * columns;
    let end = start + columns;
    if previous.is_some_and(|previous| previous[start..end] == next[start..end]) {
        return;
    }
    let mut x = 0;
    while x < columns {
        if previous.is_some_and(|previous| same(next, previous, start + x, end)) {
            x += 1;
            continue;
        }
        if width(next, start + x, end) == 0 && x > 0 {
            x -= 1;
        }
        while x < columns {
            let at = start + x;
            let cell_width = width(next, at, end);
            let cell = &next[at];
            // On a cleared screen a blank cell is already there.
            let blank = previous.is_none() && is_blank(cell);
            if cell_width != 0 && !blank {
                out.move_to(x, y);
                out.set_style(ink_of(cell));
                out.bytes.extend_from_slice(cell.symbol().as_bytes());
                out.cursor_x += cell_width as i64;
            }
            x += cell_width.max(1);
            let Some(previous) = previous else {
                continue;
            };
            let mut ahead = 0;
            while ahead < GAP && x + ahead < columns && same(next, previous, start + x + ahead, end)
            {
                ahead += 1;
            }
            if ahead == GAP || x + ahead >= columns {
                x += ahead;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fnv(values: impl IntoIterator<Item = u32>) -> u32 {
        values.into_iter().fold(0x811c_9dc5_u32, |hash, value| {
            (hash ^ value).wrapping_mul(0x0100_0193)
        })
    }

    fn sample() -> impl Iterator<Item = u32> {
        (0..4096_u32).map(|i| (i * 4093 + 7) % 0x0100_0000)
    }

    const LITERAL: [(u32, u8, u8); 14] = [
        (0x000000, 16, 0),
        (0xffffff, 231, 15),
        (0x808080, 244, 8),
        (0xff0000, 196, 9),
        (0x5f87af, 67, 8),
        (0x7f7f7f, 244, 8),
        (0x0a0a0a, 232, 0),
        (0xededed, 255, 15),
        (0xa1a1a1, 247, 7),
        (0x39d353, 77, 10),
        (0x2e2e2e, 236, 0),
        (0x123456, 23, 4),
        (0xc0c0c0, 250, 7),
        (0x010203, 16, 0),
    ];

    // Expected indices from what tui's renderer writes at depth "256" under Node; the hash covers
    // 4096 colours spread over the whole cube.
    #[test]
    fn rgb_to_256_matches_tui() {
        for (rgb, index, _) in LITERAL {
            assert_eq!(rgb_to_256(rgb), index, "{rgb:06x}");
        }
        assert_eq!(fnv(sample().map(|c| u32::from(rgb_to_256(c)))), 285_528_439);
    }

    #[test]
    fn rgb_to_16_matches_tui() {
        for (rgb, _, index) in LITERAL {
            assert_eq!(rgb_to_16(rgb), index, "{rgb:06x}");
        }
        assert_eq!(
            fnv(sample().map(|c| u32::from(rgb_to_16(c)))),
            2_408_791_491
        );
    }

    #[test]
    fn color_depth_matches_tui() {
        let cases = [
            (
                Some("truecolor"),
                Some("xterm-256color"),
                false,
                ColorDepth::True,
            ),
            (Some("24bit"), None, false, ColorDepth::True),
            (None, Some("screen-256color"), false, ColorDepth::Ansi256),
            (None, Some("xterm"), false, ColorDepth::Ansi16),
            (None, None, false, ColorDepth::Ansi16),
            (Some("truecolor"), None, true, ColorDepth::None),
            (
                Some("yes"),
                Some("tmux-256color"),
                false,
                ColorDepth::Ansi256,
            ),
        ];
        for (colorterm, term, no_color, depth) in cases {
            assert_eq!(
                color_depth(colorterm, term, no_color, ColorDepth::Ansi16),
                depth,
                "{colorterm:?} {term:?}"
            );
        }
    }

    #[test]
    fn the_default_applies_only_when_no_variable_names_a_depth() {
        let cases = [
            (None, None, false, ColorDepth::True),
            (None, Some("xterm"), false, ColorDepth::True),
            (None, Some("xterm-256color"), false, ColorDepth::Ansi256),
            (Some("truecolor"), None, false, ColorDepth::True),
            (None, None, true, ColorDepth::None),
        ];
        for (colorterm, term, no_color, depth) in cases {
            assert_eq!(
                color_depth(colorterm, term, no_color, ColorDepth::True),
                depth,
                "{colorterm:?} {term:?} {no_color}"
            );
        }
    }

    fn everything() -> Ink {
        Ink {
            fg: Some(0xff0000),
            bg: Some(0x00ff00),
            modifier: Modifier::BOLD
                | Modifier::DIM
                | Modifier::ITALIC
                | Modifier::UNDERLINED
                | Modifier::REVERSED
                | Modifier::CROSSED_OUT,
        }
    }

    // Expected sequences from tui's renderer under Node.
    #[test]
    fn sgr_matches_tui_at_each_depth_and_no_color_keeps_attributes() {
        for (case, ink, depth, expected) in [
            (
                "no colour",
                everything(),
                ColorDepth::None,
                "\x1b[0;1;2;3;4;7;9m",
            ),
            (
                "true colour",
                everything(),
                ColorDepth::True,
                "\x1b[0;1;2;3;4;7;9;38;2;255;0;0;48;2;0;255;0m",
            ),
            (
                "256 colours",
                everything(),
                ColorDepth::Ansi256,
                "\x1b[0;1;2;3;4;7;9;38;5;196;48;5;46m",
            ),
            (
                "16 colours",
                everything(),
                ColorDepth::Ansi16,
                "\x1b[0;1;2;3;4;7;9;91;102m",
            ),
            ("a plain ink", Ink::default(), ColorDepth::True, "\x1b[0m"),
        ] {
            assert_eq!(sgr(&ink, depth), expected, "{case}");
        }
    }

    use crate::ui::color::packed;
    use crate::ui::draw::set_cell;
    use crate::ui::text::text;
    use proptest::prelude::*;
    use ratatui::layout::Rect;

    const BEGIN: &str = "\x1b[?2026h\x1b[?25l";
    const END: &str = "\x1b[?2026l";

    fn blank(columns: u16, rows: u16) -> Buffer {
        Buffer::empty(Rect::new(0, 0, columns, rows))
    }

    fn red() -> Ink {
        Ink {
            fg: Some(0xff0000),
            ..Ink::default()
        }
    }

    fn rendered(renderer: &mut Renderer, buf: &Buffer) -> String {
        String::from_utf8(renderer.render(buf).to_vec()).expect("utf-8")
    }

    #[test]
    fn the_first_frame_clears_the_screen_and_leaves_blank_cells_out() {
        let mut buf = blank(3, 1);
        set_cell(&mut buf, 1, 0, 'a', &red());
        let mut renderer = Renderer::new(ColorDepth::True);
        let expected = format!("{BEGIN}\x1b[0m\x1b[2J\x1b[1;2H\x1b[0;38;2;255;0;0ma{END}");
        assert_eq!(rendered(&mut renderer, &buf), expected);
    }

    #[test]
    fn an_unchanged_frame_writes_only_its_marks() {
        let mut buf = blank(3, 2);
        set_cell(&mut buf, 1, 1, 'a', &red());
        let mut renderer = Renderer::new(ColorDepth::True);
        rendered(&mut renderer, &buf);
        assert_eq!(rendered(&mut renderer, &buf), format!("{BEGIN}{END}"));
    }

    #[test]
    fn only_changed_cells_are_written() {
        let mut buf = blank(10, 1);
        let mut renderer = Renderer::new(ColorDepth::True);
        rendered(&mut renderer, &buf);
        set_cell(&mut buf, 5, 0, 'b', &Ink::default());
        let expected = format!("{BEGIN}\x1b[1;6H\x1b[0mb{END}");
        assert_eq!(rendered(&mut renderer, &buf), expected);
    }

    #[test]
    fn a_short_unchanged_stretch_is_rewritten_rather_than_skipped() {
        let mut buf = blank(10, 1);
        let mut renderer = Renderer::new(ColorDepth::True);
        rendered(&mut renderer, &buf);
        set_cell(&mut buf, 1, 0, 'x', &Ink::default());
        set_cell(&mut buf, 4, 0, 'y', &Ink::default());
        let expected = format!("{BEGIN}\x1b[1;2H\x1b[0mx  y{END}");
        assert_eq!(rendered(&mut renderer, &buf), expected);
    }

    #[test]
    fn a_new_size_or_an_invalidate_redraws_everything() {
        let mut renderer = Renderer::new(ColorDepth::True);
        rendered(&mut renderer, &blank(2, 1));
        let resized = rendered(&mut renderer, &blank(3, 1));
        assert_eq!(resized, format!("{BEGIN}\x1b[0m\x1b[2J{END}"));
        renderer.invalidate();
        let again = rendered(&mut renderer, &blank(3, 1));
        assert_eq!(again, format!("{BEGIN}\x1b[0m\x1b[2J{END}"));
    }

    #[test]
    fn a_wide_character_is_written_by_its_first_half() {
        let mut buf = blank(4, 1);
        text(&mut buf, 0, 0, "中", &Ink::default(), None);
        let mut renderer = Renderer::new(ColorDepth::True);
        let first = rendered(&mut renderer, &buf);
        assert_eq!(
            first,
            format!("{BEGIN}\x1b[0m\x1b[2J\x1b[1;1H\x1b[0m中{END}")
        );
        buf[(1, 0)].fg = ratatui::style::Color::Rgb(1, 2, 3);
        let second = rendered(&mut renderer, &buf);
        assert_eq!(second, format!("{BEGIN}\x1b[1;1H中{END}"));
    }

    #[test]
    fn packed_colours_write_only_the_colour_that_changed() {
        let mut buf = blank(4, 1);
        let inks = [
            packed(0x102030, 0x405060, 0.0, 0.0),
            packed(0x102030, 0x708090, 0.0, 0.0),
            packed(0xa0b0c0, 0x708090, 0.0, 0.0),
            packed(0x000000, 0xffffff, 0.0, 0.0),
        ];
        for (x, ink) in inks.iter().enumerate() {
            set_cell(&mut buf, x as i32, 0, '▀', ink);
        }
        let [a, b, c, d] = inks.map(|ink| (ink.fg.unwrap_or(0), ink.bg.unwrap_or(0)));
        let rgb = |value: u32| format!("{};{};{}", value >> 16, (value >> 8) & 0xff, value & 0xff);
        let expected = format!(
            "{BEGIN}\x1b[0m\x1b[2J\x1b[1;1H\x1b[0;38;2;{};48;2;{}m▀\x1b[48;2;{}m▀\x1b[38;2;{}m▀\x1b[38;2;{};48;2;{}m▀{END}",
            rgb(a.0),
            rgb(a.1),
            rgb(b.1),
            rgb(c.0),
            rgb(d.0),
            rgb(d.1),
        );
        let mut renderer = Renderer::new(ColorDepth::True);
        assert_eq!(rendered(&mut renderer, &buf), expected);
    }

    #[test]
    fn colours_are_written_at_the_detected_depth() {
        let mut buf = blank(1, 1);
        set_cell(&mut buf, 0, 0, 'a', &red());
        let mut renderer = Renderer::new(ColorDepth::Ansi256);
        let expected = format!("{BEGIN}\x1b[0m\x1b[2J\x1b[1;1H\x1b[0;38;5;196ma{END}");
        assert_eq!(rendered(&mut renderer, &buf), expected);
    }

    /// A terminal as far as the renderer drives it: cursor moves, SGR, clearing, and clusters
    /// that take the columns `scan` gives them, breaking any wide character they land on.
    struct Terminal {
        columns: usize,
        cells: Vec<(String, Ink)>,
        cursor: usize,
        ink: Ink,
    }

    impl Terminal {
        fn new(columns: u16, rows: u16) -> Terminal {
            let columns = usize::from(columns);
            Terminal {
                columns,
                cells: vec![(" ".to_string(), Ink::default()); columns * usize::from(rows)],
                cursor: 0,
                ink: Ink::default(),
            }
        }

        fn play(&mut self, bytes: &[u8]) {
            let text = std::str::from_utf8(bytes).expect("utf-8");
            let mut index = 0;
            while index < text.len() {
                if let Some(rest) = text[index..].strip_prefix("\x1b[") {
                    let end = rest
                        .find(|ch: char| ch.is_ascii_alphabetic())
                        .expect("a final byte");
                    self.control(&rest[..end], rest.as_bytes()[end]);
                    index += 2 + end + 1;
                    continue;
                }
                let (end, width) = crate::ui::width::scan(text, index);
                self.print(&text[index..end], usize::from(width));
                index = end;
            }
        }

        fn control(&mut self, params: &str, last: u8) {
            if params.starts_with('?') {
                return;
            }
            let numbers: Vec<u32> = params
                .split(';')
                .map(|part| part.parse().unwrap_or(0))
                .collect();
            match last {
                b'J' => self.cells.fill((" ".to_string(), Ink::default())),
                b'H' => {
                    let (row, column) = (numbers[0] as usize - 1, numbers[1] as usize - 1);
                    assert!(column < self.columns, "cursor moved off the row");
                    self.cursor = row * self.columns + column;
                }
                b'm' => self.style(&numbers),
                other => panic!("unexpected sequence {params}{}", other as char),
            }
        }

        fn style(&mut self, numbers: &[u32]) {
            let mut at = 0;
            while at < numbers.len() {
                let attribute = ATTRIBUTES
                    .iter()
                    .find(|(_, code)| code[1..].parse() == Ok(numbers[at]));
                match numbers[at] {
                    0 => self.ink = Ink::default(),
                    38 | 48 if numbers[at + 1] == 2 => {
                        let rgb = numbers[at + 2] << 16 | numbers[at + 3] << 8 | numbers[at + 4];
                        if numbers[at] == 38 {
                            self.ink.fg = Some(rgb);
                        } else {
                            self.ink.bg = Some(rgb);
                        }
                        at += 4;
                    }
                    38 | 48 => at += 2,
                    _ => {
                        if let Some((modifier, _)) = attribute {
                            self.ink.modifier |= *modifier;
                        }
                    }
                }
                at += 1;
            }
        }

        fn print(&mut self, cluster: &str, width: usize) {
            let column = self.cursor % self.columns;
            assert!(width > 0, "a zero-width cluster {cluster:?} was written");
            assert!(
                column + width <= self.columns,
                "{cluster:?} runs off the row"
            );
            for at in self.cursor..self.cursor + width {
                self.break_wide(at);
            }
            self.cells[self.cursor] = (cluster.to_string(), self.ink);
            if width == 2 {
                self.cells[self.cursor + 1] = (String::new(), self.ink);
            }
            self.cursor += width;
        }

        fn break_wide(&mut self, at: usize) {
            let column = at % self.columns;
            if self.cells[at].0.is_empty() && column > 0 {
                self.cells[at - 1].0 = " ".to_string();
            }
            if column + 1 < self.columns && self.cells[at + 1].0.is_empty() {
                self.cells[at + 1].0 = " ".to_string();
            }
        }
    }

    /// No lone regional indicator and no joiner: a cell ending in one merges with the next
    /// cell's cluster on a terminal, which the renderer can't prevent.
    fn frame_text() -> impl Strategy<Value = String> {
        let chars = prop_oneof![
            6 => proptest::char::range('a', 'z'),
            2 => Just(' '),
            3 => prop::sample::select(vec!['日', '本', '😀', '⣿', '·', '…', 'é', '\u{301}', '\u{fe0f}', '☺', '\n', '\x1b']),
        ];
        prop::collection::vec(chars, 0..10).prop_map(String::from_iter)
    }

    /// Mostly a shader's colours from a few, so styles repeat and packed changes happen.
    fn frame_ink() -> impl Strategy<Value = Ink> {
        let few = prop::sample::select(vec![0x000000, 0xff0000, 0x00ff00, 0x123456]);
        prop_oneof![
            3 => (few.clone(), few).prop_map(|(fg, bg)| packed(fg, bg, 0.0, 0.0)),
            1 => crate::ui::arb::ink(),
        ]
    }

    #[derive(Clone, Debug)]
    enum Change {
        Write(i32, i32, String, Ink),
        Paint(Rect, Ink),
        Resize(u16, u16),
    }

    fn change() -> impl Strategy<Value = Change> {
        prop_oneof![
            8 => (-2..14_i32, 0..5_i32, frame_text(), frame_ink())
                .prop_map(|(x, y, text, ink)| Change::Write(x, y, text, ink)),
            2 => ((0..12_u16, 0..5_u16, 0..8_u16, 0..3_u16), crate::ui::arb::ink())
                .prop_map(|((x, y, w, h), ink)| Change::Paint(Rect::new(x, y, w, h), ink)),
            1 => (1..13_u16, 1..6_u16).prop_map(|(columns, rows)| Change::Resize(columns, rows)),
        ]
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(512))]

        #[test]
        fn a_terminal_fed_every_frame_shows_the_last_one(
            frames in prop::collection::vec(prop::collection::vec(change(), 0..6), 1..10),
            depth in prop::sample::select(vec![ColorDepth::True, ColorDepth::Ansi256, ColorDepth::None]),
            invalidate_at in prop::option::of(0..10_usize),
        ) {
            let mut renderer = Renderer::new(depth);
            let mut buf = blank(12, 5);
            let mut terminal = Terminal::new(12, 5);
            for (index, changes) in frames.iter().enumerate() {
                for change in changes {
                    match change {
                        Change::Write(x, y, value, ink) => {
                            text(&mut buf, *x, *y, value, ink, None);
                        }
                        Change::Paint(rect, ink) => crate::ui::draw::paint(&mut buf, *rect, ink),
                        Change::Resize(columns, rows) => {
                            buf = blank(*columns, *rows);
                            terminal = Terminal::new(*columns, *rows);
                            renderer.invalidate();
                        }
                    }
                }
                if invalidate_at == Some(index) {
                    renderer.invalidate();
                }
                terminal.play(renderer.render(&buf));
                for (at, cell) in buf.content.iter().enumerate() {
                    let (symbol, ink) = &terminal.cells[at];
                    prop_assert_eq!(symbol.as_str(), cell.symbol(), "cell {}", at);
                    let wanted = ink_of(cell);
                    if depth == ColorDepth::True {
                        prop_assert_eq!(*ink, wanted, "cell {}", at);
                    } else {
                        prop_assert_eq!(ink.modifier, wanted.modifier, "cell {}", at);
                    }
                }
            }
        }

        #[test]
        fn the_256_colour_index_is_a_nearest_cube_or_grey_entry(rgb in 0..=0xff_ffff_u32) {
            let entry = |index: u8| -> [i32; 3] {
                if index >= 232 {
                    [8 + (i32::from(index) - 232) * 10; 3]
                } else {
                    let cube = i32::from(index) - 16;
                    [CUBE[(cube / 36) as usize], CUBE[(cube / 6 % 6) as usize], CUBE[(cube % 6) as usize]]
                }
            };
            let chosen = rgb_to_256(rgb);
            prop_assert!(chosen >= 16);
            let best = (16..=255_u8).map(|index| distance(entry(index), channels(rgb))).min();
            prop_assert_eq!(Some(distance(entry(chosen), channels(rgb))), best);
            prop_assert!(rgb_to_16(rgb) < 16);
        }
    }
}
