//! Text as tui measures, cuts, wraps and draws it: `text/text.js` and `text` in `app/frame.js`.

use std::borrow::Cow;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::num::js_trim_end;
use crate::ui::draw::{Ink, write};
use crate::ui::width::{is_control, scan};

const ELLIPSIS: &str = "…";

/// The character a control code is drawn as, so it never reaches the terminal: C0 as its control
/// picture, tab as a space, DEL as ␡, C1 as U+FFFD. Anything else is itself.
pub fn picture_of(ch: char) -> char {
    let code_point = u32::from(ch);
    if !is_control(code_point) {
        return ch;
    }
    match code_point {
        0x09 => ' ',
        0x00..0x20 => char::from_u32(0x2400 + code_point).unwrap_or('\u{fffd}'),
        0x7f => '\u{2421}',
        _ => '\u{fffd}',
    }
}

/// Columns `text` takes, one line of it. Control characters take one, as they're drawn.
pub fn width_of(text: &str) -> u16 {
    let mut width = 0_u16;
    let mut index = 0;
    while index < text.len() {
        let (end, columns) = scan(text, index);
        width = width.saturating_add(u16::from(columns));
        index = end;
    }
    width
}

/// Unicode's format characters (category Cf): invisible, but bidi overrides and isolates among
/// them reorder what is drawn after them.
const FORMAT_CHARACTERS: [(u32, u32); 21] = [
    (0x00ad, 0x00ad),
    (0x0600, 0x0605),
    (0x061c, 0x061c),
    (0x06dd, 0x06dd),
    (0x070f, 0x070f),
    (0x0890, 0x0891),
    (0x08e2, 0x08e2),
    (0x180e, 0x180e),
    (0x200b, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x2064),
    (0x2066, 0x206f),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0001, 0xe0001),
    (0xe0020, 0xe007f),
];

fn is_hidden(ch: char) -> bool {
    let code_point = u32::from(ch);
    ch.is_control()
        || FORMAT_CHARACTERS
            .iter()
            .any(|&(first, last)| (first..=last).contains(&code_point))
}

/// Characters that end a line or move the cursor; between words they read as a space.
fn is_break(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `text` on one line, each run of breaks a single space, without other control (Cc) or format
/// (Cf) characters. Text another program wrote (model, plan and tool names, titles, notes) goes
/// through this before it is drawn.
pub fn printable(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|ch| is_break(ch) || is_hidden(ch)) {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len());
    let mut in_break = false;
    for ch in text.chars() {
        if is_break(ch) {
            if !in_break {
                shown.push(' ');
            }
            in_break = true;
        } else if !is_hidden(ch) {
            shown.push(ch);
            in_break = false;
        }
    }
    Cow::Owned(shown)
}

/// `text` cut to at most `columns`, ending in `…` when anything was cut.
pub fn truncate(text: &str, columns: i32) -> String {
    if i32::from(width_of(text)) <= columns {
        return text.to_string();
    }
    let room = columns - i32::from(width_of(ELLIPSIS));
    if room < 0 {
        return String::new();
    }
    let mut used = 0;
    let mut index = 0;
    while index < text.len() {
        let (end, width) = scan(text, index);
        if used + i32::from(width) > room {
            break;
        }
        used += i32::from(width);
        index = end;
    }
    format!("{}{ELLIPSIS}", &text[..index])
}

/// `text` in lines of at most `columns`, broken at spaces where it can and inside a word only
/// when the word is longer than a line.
pub fn wrap(text: &str, columns: i32) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let room = columns.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        let mut break_at = 0;
        let mut break_used = 0;
        let mut index = 0;
        while index < paragraph.len() {
            let (end, width) = scan(paragraph, index);
            let cluster = &paragraph[index..end];
            index = end;
            if is_breaking_space(cluster) {
                if used + 1 > room {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                    break_at = 0;
                    continue;
                }
                line.push(' ');
                used += 1;
                break_at = line.len();
                break_used = used;
                continue;
            }
            let width = i32::from(width);
            if used + width > room && break_at > 0 {
                lines.push(js_trim_end(&line[..break_at]).to_string());
                line = line.split_off(break_at);
                used -= break_used;
                break_at = 0;
            }
            if used + width > room && used > 0 {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push_str(cluster);
            used += width;
        }
        lines.push(js_trim_end(&line).to_string());
    }
    lines
}

/// Whether a line may break at this cluster: a space, a tab, or a line break. A no-break space,
/// a narrow no-break space and a word joiner are not.
fn is_breaking_space(cluster: &str) -> bool {
    matches!(cluster, " " | "\t" | "\n" | "\r")
}

/// Writes one line of text at (`x`, `y`), clipped to `clip` (the whole buffer when `None`).
/// Text that starts left of the clip starts at its left edge. Returns the column after the last
/// cell written, or `x` when `y` is outside the clip.
pub fn text(buf: &mut Buffer, x: i32, y: i32, value: &str, ink: &Ink, clip: Option<Rect>) -> i32 {
    let clip = clip.unwrap_or(buf.area);
    let (top, bottom) = (
        i32::from(clip.y),
        i32::from(clip.y) + i32::from(clip.height),
    );
    if y < top || y >= bottom {
        return x;
    }
    let left = i32::from(clip.x);
    write(
        buf,
        x.max(left),
        y,
        value,
        ink,
        left + i32::from(clip.width),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::arb::{config, tricky_text};
    use crate::ui::draw::tests::{ink, row, row_text, screen};
    use crate::ui::width::width_of_cluster;
    use proptest::prelude::*;

    #[test]
    fn printable_drops_control_and_format_characters_and_turns_breaks_into_spaces() {
        assert_eq!(printable("opus\u{1b}[2J 4.5"), "opus[2J 4.5");
        assert_eq!(printable("max\u{202e}xam"), "maxxam");
        assert_eq!(printable("a\u{200b}b\u{feff}c\u{e0041}d\u{7f}"), "abcd");
        assert_eq!(printable("a\nb"), "a b");
        assert_eq!(printable("a\r\n\tb\u{85}c"), "a b c");
        assert_eq!(printable("x\u{2028}y\u{2029}z\u{b}\u{c}w"), "x y z w");
        assert_eq!(printable("café · 東京"), "café · 東京");
    }

    #[test]
    fn width_of_braille_and_middle_dot_is_one() {
        assert_eq!(width_of("⣿⡀"), 2);
        assert_eq!(width_of("·"), 1);
        assert_eq!(width_of("…"), 1);
        assert_eq!(width_of("─╭╮"), 3);
    }

    #[test]
    fn width_of_cjk_is_two() {
        assert_eq!(width_of("日本"), 4);
        assert_eq!(width_of("한글"), 4);
    }

    // Expected widths from tui's `widthOf` under Node.
    #[test]
    fn width_of_matches_tui() {
        let cases = [
            ("a\u{301}", 1),
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", 2),
            ("\u{1f1ef}\u{1f1f5}", 2),
            ("1\u{fe0f}\u{20e3}", 2),
            ("\u{1f44d}\u{1f3fd}", 2),
            ("☺\u{fe0f}", 2),
            ("♥\u{fe0e}", 1),
            ("\n", 1),
            ("\t", 1),
            ("\x7f", 1),
            ("\u{85}", 1),
            ("\u{ad}", 1),
            ("x\u{200d}y", 2),
            ("\u{feff}", 0),
            ("\u{301}", 0),
            ("", 0),
        ];
        for (text, width) in cases {
            assert_eq!(width_of(text), width, "{text:?}");
        }
    }

    #[test]
    fn truncate_matches_tui() {
        let cases = [
            ("hello world", 5, "hell…"),
            ("日本語", 4, "日…"),
            ("日本語", 3, "日…"),
            ("abc", 3, "abc"),
            ("abcd", 0, ""),
            ("", 0, ""),
            ("abcd", -2, ""),
            ("a\nb", 2, "a…"),
            ("日本語", 1, "…"),
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}x", 2, "…"),
        ];
        for (text, columns, expected) in cases {
            assert_eq!(truncate(text, columns), expected, "{text:?} {columns}");
        }
    }

    #[test]
    fn wrap_matches_tui() {
        let cases: &[(&str, i32, &[&str])] = &[
            ("hello world foo", 5, &["hello", "world", "foo"]),
            ("a  b", 1, &["a", "", "b"]),
            (
                "supercalifragilistic",
                5,
                &["super", "calif", "ragil", "istic"],
            ),
            ("one two\nthree", 7, &["one two", "three"]),
            ("\n\n", 5, &["", "", ""]),
            ("", 5, &[]),
            ("日本語テキスト", 5, &["日本", "語テ", "キス", "ト"]),
            ("word \t tab", 4, &["word", "", "tab"]),
            ("trailing   ", 4, &["trai", "ling", ""]),
            ("ab\u{feff} cd", 3, &["ab", "cd"]),
            ("a\rb c", 3, &["a b", "c"]),
            ("日", 1, &["日"]),
            ("x 日本", 0, &["x", "日", "本"]),
            ("aa bb cc", 5, &["aa bb", "cc"]),
            ("aaaa  bb", 5, &["aaaa ", "bb"]),
        ];
        for (text, columns, expected) in cases {
            assert_eq!(wrap(text, *columns), *expected, "{text:?} {columns}");
        }
    }

    #[test]
    fn newline_draws_as_symbol_for_newline() {
        assert_eq!(picture_of('\n'), '␊');
        assert_eq!(picture_of('\0'), '\u{2400}');
        assert_eq!(picture_of('\t'), ' ');
        assert_eq!(picture_of('\x7f'), '␡');
        assert_eq!(picture_of('\u{9f}'), '\u{fffd}');
        assert_eq!(picture_of('a'), 'a');
        assert_eq!(picture_of('\u{a0}'), '\u{a0}');
        let mut buf = screen(6, 1);
        text(&mut buf, 0, 0, "a\nb\tc\x7f", &ink(1), None);
        assert_eq!(row_text(&buf, 0), "a␊b c␡");
    }

    // Expected cells and return values from tui's `text` under Node.
    #[test]
    fn text_left_of_clip_starts_at_clip() {
        let mut buf = screen(10, 2);
        let end = text(
            &mut buf,
            2,
            0,
            "hello",
            &ink(7),
            Some(Rect::new(5, 0, 4, 2)),
        );
        assert_eq!(end, 9);
        assert_eq!(row_text(&buf, 0), "     hell ");
    }

    #[test]
    fn text_off_screen_is_noop() {
        let mut buf = screen(10, 2);
        assert_eq!(text(&mut buf, 3, -1, "x", &ink(1), None), 3);
        assert_eq!(text(&mut buf, 3, 2, "x", &ink(1), None), 3);
        assert_eq!(text(&mut buf, 12, 0, "x", &ink(1), None), 12);
        assert_eq!(buf, screen(10, 2));
        assert_eq!(text(&mut buf, -4, 1, "abcdef", &ink(1), None), 6);
        assert_eq!(row_text(&buf, 1), "abcdef    ");
    }

    #[test]
    fn text_returns_capped_end() {
        let mut buf = screen(10, 1);
        assert_eq!(text(&mut buf, 8, 0, "hello", &ink(3), None), 10);
        assert_eq!(row_text(&buf, 0), "        he");
    }

    #[test]
    fn text_never_splits_wide_char() {
        let mut buf = screen(10, 1);
        assert_eq!(text(&mut buf, 8, 0, "a日", &ink(3), None), 10);
        let tail: Vec<_> = row(&buf, 0).into_iter().skip(7).collect();
        let expected = [(" ", None), ("a", Some(3)), (" ", Some(3))];
        let expected: Vec<_> = expected
            .iter()
            .map(|(s, fg)| {
                (
                    s.to_string(),
                    Ink {
                        fg: *fg,
                        ..Ink::default()
                    },
                )
            })
            .collect();
        assert_eq!(tail, expected);
    }

    fn clusters(text: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut index = 0;
        while index < text.len() {
            let end = scan(text, index).0;
            out.push(&text[index..end]);
            index = end;
        }
        out
    }

    fn kept(text: &str) -> String {
        text.chars()
            .filter(|&ch| !crate::core::num::is_js_space(ch))
            .collect()
    }

    proptest! {
        #![proptest_config(config(512))]

        #[test]
        fn truncate_fits_its_columns_and_keeps_the_longest_prefix(
            text in tricky_text(40),
            columns in -3..48_i32,
        ) {
            let cut = truncate(&text, columns);
            prop_assert!(i32::from(width_of(&cut)) <= columns.max(0));
            if i32::from(width_of(&text)) <= columns {
                prop_assert_eq!(&cut, &text);
                return Ok(());
            }
            if columns < 1 {
                prop_assert_eq!(cut, "");
                return Ok(());
            }
            let kept = cut.strip_suffix(ELLIPSIS).expect("a cut ends in an ellipsis");
            prop_assert!(text.starts_with(kept));
            let parts = clusters(&text);
            let taken = clusters(kept).len();
            prop_assert_eq!(&parts[..taken].concat(), kept);
            let next = width_of_cluster(parts[taken]);
            prop_assert!(i32::from(width_of(kept)) + i32::from(next) > columns - 1);
        }

        #[test]
        fn wrap_keeps_every_visible_character_and_lines_fit_unless_one_wide_cluster(
            text in tricky_text(60),
            columns in -2..30_i32,
        ) {
            let lines = wrap(&text, columns);
            let room = columns.max(1);
            prop_assert_eq!(lines.is_empty(), text.is_empty());
            for line in &lines {
                let fits = i32::from(width_of(line)) <= room;
                let visible = clusters(line)
                    .into_iter()
                    .filter(|cluster| width_of_cluster(cluster) > 0)
                    .count();
                prop_assert!(fits || visible == 1, "{:?} over {}", line, room);
            }
            prop_assert_eq!(kept(&lines.concat()), kept(&text.replace('\n', "")));
        }

        #[test]
        fn printable_leaves_one_clean_line_and_drops_nothing_else(text in tricky_text(40)) {
            let shown = printable(&text);
            prop_assert!(!shown.chars().any(|ch| is_break(ch) || is_hidden(ch)));
            prop_assert_eq!(printable(&shown), shown.clone());
            let visible = |text: &str| -> String {
                text.chars()
                    .filter(|&ch| ch != ' ' && !is_break(ch) && !is_hidden(ch))
                    .collect()
            };
            prop_assert_eq!(visible(&shown), visible(&text));
        }

        #[test]
        fn text_changes_only_its_row_between_the_clip_and_one_cell_left_of_it(
            before in tricky_text(16),
            value in tricky_text(16),
            x in -6..16_i32,
            y in -1..4_i32,
            clip in (0..12_u16, 0..3_u16, 0..12_u16, 0..4_u16),
        ) {
            let mut buf = screen(12, 3);
            for row in 0..3 {
                write(&mut buf, 0, row, &before, &ink(1), 12);
            }
            let original = buf.clone();
            let clip = Rect::new(clip.0, clip.1, clip.2, clip.3).intersection(buf.area);
            let end = text(&mut buf, x, y, &value, &ink(2), Some(clip));
            let start = x.max(i32::from(clip.x));
            let right = i32::from(clip.right());
            for cell_y in 0..3_u16 {
                for cell_x in 0..12_u16 {
                    let (column, row) = (i32::from(cell_x), i32::from(cell_y));
                    let changed = buf[(cell_x, cell_y)] != original[(cell_x, cell_y)];
                    let reachable = row == y && (start - 1..=right).contains(&column);
                    prop_assert!(!changed || reachable, "({}, {}) changed", cell_x, cell_y);
                    let outside = column < i32::from(clip.x) || column >= right;
                    if changed && outside {
                        prop_assert_eq!(buf[(cell_x, cell_y)].symbol(), " ");
                    }
                }
            }
            prop_assert!(end <= x.max(right));
        }
    }

    #[test]
    fn wide_char_at_clip_edge_becomes_space() {
        let mut buf = screen(10, 1);
        let end = text(&mut buf, 0, 0, "ab日", &ink(5), Some(Rect::new(0, 0, 3, 1)));
        assert_eq!(end, 3);
        let cells = row(&buf, 0);
        assert_eq!(row_text(&buf, 0), "ab        ");
        assert_eq!(cells[2].1, ink(5));
        assert_eq!(cells[3].1, Ink::default());
    }
}
