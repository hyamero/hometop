//! The greeting beside the mac meters and the pixel-lettered logo.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::greeting::greeting;
use crate::state::State;
use crate::ui::draw::{rgb_of, set_cell};
use crate::ui::text::{text, width_of};
use crate::view::header::long_clock_text;
use crate::view::palette::{BACKGROUND, MUTED, WHITE, ink};
use crate::view::pixels::Pixels;

const FONT: [(char, &str); 40] = [
    ('a', ".##./#..#/####/#..#/#..#"),
    ('b', "###./#..#/###./#..#/###."),
    ('c', ".###/#.../#.../#.../.###"),
    ('d', "###./#..#/#..#/#..#/###."),
    ('e', "####/#.../###./#.../####"),
    ('f', "####/#.../###./#.../#..."),
    ('g', ".###/#.../#.##/#..#/.###"),
    ('h', "#..#/#..#/####/#..#/#..#"),
    ('i', "###/.#./.#./.#./###"),
    ('j', "..##/...#/...#/#..#/.##."),
    ('k', "#..#/#.#./##../#.#./#..#"),
    ('l', "#.../#.../#.../#.../####"),
    ('m', "#...#/##.##/#.#.#/#...#/#...#"),
    ('n', "#..#/##.#/#.##/#..#/#..#"),
    ('o', ".##./#..#/#..#/#..#/.##."),
    ('p', "###./#..#/###./#.../#..."),
    ('q', ".##./#..#/#..#/#.#./.#.#"),
    ('r', "###./#..#/###./#.#./#..#"),
    ('s', ".###/#.../.##./...#/###."),
    ('t', "###/.#./.#./.#./.#."),
    ('u', "#..#/#..#/#..#/#..#/.##."),
    ('v', "#...#/#...#/.#.#./.#.#./..#.."),
    ('w', "#...#/#...#/#.#.#/##.##/#...#"),
    ('x', "#..#/#..#/.##./#..#/#..#"),
    ('y', "#.#/#.#/.#./.#./.#."),
    ('z', "####/...#/.##./#.../####"),
    ('0', ".##./#.##/##.#/#..#/.##."),
    ('1', ".#./##./.#./.#./###"),
    ('2', "###./...#/.##./#.../####"),
    ('3', "###./...#/.##./...#/###."),
    ('4', "#..#/#..#/####/...#/...#"),
    ('5', "####/#.../###./...#/###."),
    ('6', ".##./#.../###./#..#/.##."),
    ('7', "####/...#/..#./.#../.#.."),
    ('8', ".##./#..#/.##./#..#/.##."),
    ('9', ".##./#..#/.###/...#/.##."),
    ('-', ".../.../###/.../..."),
    ('_', "..../..../..../..../####"),
    ('.', "././././#"),
    (' ', "../../../../.."),
];
const UPPER_HALF: char = '\u{2580}';
const UNKNOWN_GLYPH: &str = "###/#.#/#.#/#.#/###";
const GLYPH_HEIGHT: usize = 5;

/// A glyph from `font`, looked up as JS's `toLowerCase` would: a character that lowercases to
/// more than one is unknown.
fn lookup(font: &[(char, &'static str)], ch: char) -> Option<&'static str> {
    let mut lower = ch.to_lowercase();
    let (Some(lower), None) = (lower.next(), lower.next()) else {
        return None;
    };
    font.iter()
        .find(|(key, _)| *key == lower)
        .map(|(_, glyph)| *glyph)
}

fn glyph(ch: char) -> Vec<&'static str> {
    lookup(&FONT, ch)
        .unwrap_or(UNKNOWN_GLYPH)
        .split('/')
        .collect()
}

fn join_rows(glyphs: &[Vec<&str>], height: usize, gap: &str) -> Vec<String> {
    (0..height)
        .map(|row| {
            let parts: Vec<&str> = glyphs
                .iter()
                .map(|rows| rows.get(row).copied().unwrap_or(""))
                .collect();
            parts.join(gap)
        })
        .collect()
}

pub fn banner_bitmap(name: &str) -> Vec<String> {
    let glyphs: Vec<Vec<&str>> = name.chars().map(glyph).collect();
    join_rows(&glyphs, GLYPH_HEIGHT, ".")
}

/// Rows above the baseline, then after `|` the rows that drop below it. Strokes are two pixels wide.
const WORDMARK_FONT: [(char, &str); 40] = [
    (
        'a',
        "######./#######/.....##/.######/#######/##...##/#######/.######",
    ),
    (
        'b',
        "##....../##....../##....../#######./########/##....##/##....##/##....##/##....##/########/#######.",
    ),
    (
        'c',
        ".#######/########/##....../##....../##....../##....../########/.#######",
    ),
    (
        'd',
        "......##/......##/......##/.#######/########/##....##/##....##/##....##/##....##/########/.#######",
    ),
    (
        'e',
        ".######./########/##....##/########/########/##....../########/.######.",
    ),
    (
        'f',
        "..#####/.######/.##..../#######/#######/.##..../.##..../.##..../.##..../.##..../.##....",
    ),
    (
        'g',
        ".#######/########/##....##/##....##/##....##/##....##/########/.#######|......##/########/#######.",
    ),
    (
        'h',
        "##....../##....../##....../#######./########/##....##/##....##/##....##/##....##/##....##/##....##",
    ),
    ('i', "##/##/../##/##/##/##/##/##/##/##"),
    (
        'j',
        "...##/...##/...../...##/...##/...##/...##/...##/...##/...##/...##|...##/#####/####.",
    ),
    (
        'k',
        "##....../##....../##....../##....##/##...##./##..##../#####.../#####.../##..##../##...##./##....##",
    ),
    ('l', "##/##/##/##/##/##/##/##/##/##/##"),
    (
        'm',
        "###########./############/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##",
    ),
    (
        'n',
        "#######./########/##....##/##....##/##....##/##....##/##....##/##....##",
    ),
    (
        'o',
        ".######./########/##....##/##....##/##....##/##....##/########/.######.",
    ),
    (
        'p',
        "#######./########/##....##/##....##/##....##/##....##/########/#######.|##....../##....../##......",
    ),
    (
        'q',
        ".#######/########/##....##/##....##/##....##/##....##/########/.#######|......##/......##/......##",
    ),
    (
        'r',
        "######./#######/##...../##...../##...../##...../##...../##.....",
    ),
    (
        's',
        ".#######/########/##....../#######./.#######/......##/########/#######.",
    ),
    (
        't',
        ".##..../.##..../#######/#######/.##..../.##..../.##..../.##..../.######/..#####",
    ),
    (
        'u',
        "##....##/##....##/##....##/##....##/##....##/##....##/########/.#######",
    ),
    (
        'v',
        "##....##/##....##/##....##/##....##/.##..##./.##..##./..####../...##...",
    ),
    (
        'w',
        "##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/############/.##########.",
    ),
    (
        'x',
        "##....##/.##..##./..####../...##.../...##.../..####../.##..##./##....##",
    ),
    (
        'y',
        "##....##/##....##/##....##/##....##/##....##/##....##/########/.#######|......##/########/#######.",
    ),
    (
        'z',
        "########/########/.....##./....##../...##.../..##..../########/########",
    ),
    (
        '0',
        ".######./########/##....##/##....##/##....##/##....##/##....##/##....##/##....##/########/.######.",
    ),
    (
        '1',
        "####/####/..##/..##/..##/..##/..##/..##/..##/..##/..##",
    ),
    (
        '2',
        ".######./########/......##/......##/.#######/#######./##....../##....../##....../########/########",
    ),
    (
        '3',
        ".######./########/......##/......##/..######/..######/......##/......##/......##/########/.######.",
    ),
    (
        '4',
        "##....##/##....##/##....##/##....##/########/.#######/......##/......##/......##/......##/......##",
    ),
    (
        '5',
        "########/########/##....../##....../#######./########/......##/......##/......##/########/#######.",
    ),
    (
        '6',
        ".######./#######./##....../##....../#######./########/##....##/##....##/##....##/########/.######.",
    ),
    (
        '7',
        "########/########/......##/......##/......##/......##/......##/......##/......##/......##/......##",
    ),
    (
        '8',
        ".######./########/##....##/##....##/.######./.######./##....##/##....##/##....##/########/.######.",
    ),
    (
        '9',
        ".######./########/##....##/##....##/##....##/########/.#######/......##/......##/.#######/.######.",
    ),
    ('-', "######/######/....../....../......"),
    ('_', "########/########"),
    ('.', "##/##"),
    (' ', "..../...."),
];
const UNKNOWN_WORDMARK_GLYPH: &str = "######/##..##/##..##/##..##/##..##/##..##/##..##/######";
const WORDMARK_ABOVE: usize = 11;
const WORDMARK_BELOW: usize = 3;
const WORDMARK_HEIGHT: usize = WORDMARK_ABOVE + WORDMARK_BELOW;
const WORDMARK_GAP: usize = 2;

fn wordmark_glyph(ch: char) -> Vec<String> {
    let source = lookup(&WORDMARK_FONT, ch).unwrap_or(UNKNOWN_WORDMARK_GLYPH);
    let mut halves = source.split('|');
    let above = halves.next().unwrap_or("");
    let below = halves.next().unwrap_or("");
    let top: Vec<&str> = above.split('/').collect();
    let bottom: Vec<&str> = if below.is_empty() {
        Vec::new()
    } else {
        below.split('/').collect()
    };
    let blank = ".".repeat(top.first().map_or(0, |row| row.len()));
    let pad = |count: usize| vec![blank.clone(); count];
    let mut rows = pad(WORDMARK_ABOVE.saturating_sub(top.len()));
    rows.extend(top.iter().map(|row| row.to_string()));
    rows.extend(bottom.iter().map(|row| row.to_string()));
    rows.extend(pad(WORDMARK_BELOW.saturating_sub(bottom.len())));
    rows
}

pub fn wordmark_bitmap(name: &str) -> Vec<String> {
    let glyphs: Vec<Vec<String>> = name.chars().map(wordmark_glyph).collect();
    let borrowed: Vec<Vec<&str>> = glyphs
        .iter()
        .map(|rows| rows.iter().map(String::as_str).collect())
        .collect();
    join_rows(&borrowed, WORDMARK_HEIGHT, &".".repeat(WORDMARK_GAP))
}

fn bitmap_width(bitmap: &[String]) -> i32 {
    bitmap.first().map_or(0, |row| row.len() as i32)
}

/// One-pixel strokes after the big wordmark's shapes: the rows above the baseline, then after `|`
/// the rows that drop below it.
const THIN_FONT: [(char, &str); 6] = [
    (
        'h',
        "#...../#...../#####./#....#/#....#/#....#/#....#/#....#/#....#",
    ),
    (
        'o',
        "....../....../.####./#....#/#....#/#....#/#....#/#....#/.####.",
    ),
    (
        'm',
        "........./........./########./#...#...#/#...#...#/#...#...#/#...#...#/#...#...#/#...#...#",
    ),
    (
        'e',
        "....../....../.####./#....#/#....#/######/#...../#...../.#####",
    ),
    ('t', "...../.#.../#####/.#.../.#.../.#.../.#.../.#.../..###"),
    (
        'p',
        "....../....../#####./#....#/#....#/#....#/#....#/#....#/#####.|#...../#.....",
    ),
];
const UNKNOWN_THIN_GLYPH: &str = "######/#....#/#....#/#....#/#....#/#....#/######";
const THIN_ABOVE: usize = 9;
const THIN_BELOW: usize = 2;
const THIN_HEIGHT: usize = THIN_ABOVE + THIN_BELOW;
const THIN_GAP: usize = 1;
const THIN_STOP: usize = 2;

fn thin_glyph(ch: char) -> Vec<String> {
    let source = lookup(&THIN_FONT, ch).unwrap_or(UNKNOWN_THIN_GLYPH);
    let (above, below) = source.split_once('|').unwrap_or((source, ""));
    let top: Vec<&str> = above.split('/').collect();
    let bottom: Vec<&str> = below.split('/').filter(|row| !row.is_empty()).collect();
    let blank = ".".repeat(top.first().map_or(0, |row| row.len()));
    let mut rows = vec![blank.clone(); THIN_ABOVE.saturating_sub(top.len())];
    rows.extend(top.iter().map(|row| row.to_string()));
    rows.extend(bottom.iter().map(|row| row.to_string()));
    rows.resize(THIN_HEIGHT, blank);
    rows
}

/// `name` in the thin font, with the stop's pixels set on the baseline after a one-pixel gap.
fn thin_bitmap(name: &str) -> Vec<Vec<bool>> {
    let glyphs: Vec<Vec<String>> = name.chars().map(thin_glyph).collect();
    let borrowed: Vec<Vec<&str>> = glyphs
        .iter()
        .map(|rows| rows.iter().map(String::as_str).collect())
        .collect();
    join_rows(&borrowed, THIN_HEIGHT, &".".repeat(THIN_GAP))
        .iter()
        .map(|row| {
            let mut pixels: Vec<bool> = row.bytes().map(|pixel| pixel == b'#').collect();
            pixels.resize(pixels.len() + THIN_GAP + THIN_STOP, false);
            pixels
        })
        .collect()
}

fn is_stop(x: usize, y: usize, columns: usize) -> bool {
    x + THIN_STOP >= columns && (THIN_ABOVE - THIN_STOP..THIN_ABOVE).contains(&y)
}

/// The cells the thin wordmark of `name` takes.
pub fn thin_wordmark_size(name: &str) -> (i32, i32) {
    let columns = thin_bitmap(name).first().map_or(0, Vec::len);
    (columns as i32, THIN_HEIGHT.div_ceil(2) as i32)
}

/// Draws the thin wordmark with its top-left cell at (`x`, `y`), two pixels a cell, over what is
/// already there: a pixel left empty keeps the colour under it. Letters take `shade` of how far
/// down from the top row to the baseline their pixel row is, 0 to 1; the stop is `stop`.
pub fn draw_thin_wordmark(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    name: &str,
    shade: impl Fn(f64) -> u32,
    stop: u32,
) {
    let bitmap = thin_bitmap(name);
    let columns = bitmap.first().map_or(0, Vec::len);
    let pixel = |column: usize, row: usize| {
        let on = bitmap.get(row).is_some_and(|pixels| pixels[column]);
        if is_stop(column, row, columns) {
            Some(stop)
        } else {
            on.then(|| shade((row as f64 / (THIN_ABOVE - 1) as f64).min(1.0)))
        }
    };
    for cell_row in 0..THIN_HEIGHT.div_ceil(2) {
        for column in 0..columns {
            let (upper, lower) = (pixel(column, cell_row * 2), pixel(column, cell_row * 2 + 1));
            if upper.is_none() && lower.is_none() {
                continue;
            }
            let (cx, cy) = (x + column as i32, y + cell_row as i32);
            let Some(under) = colours_under(buf, cx, cy) else {
                continue;
            };
            let ink = ink(
                upper.unwrap_or(under.0),
                lower.unwrap_or(under.1),
                false,
                false,
            );
            set_cell(buf, cx, cy, UPPER_HALF, &ink);
        }
    }
}

/// The colours a cell shows in its upper and lower half.
fn colours_under(buf: &Buffer, x: i32, y: i32) -> Option<(u32, u32)> {
    let position = (u16::try_from(x).ok()?, u16::try_from(y).ok()?);
    let cell = buf.cell(position)?;
    let bg = rgb_of(cell.bg).unwrap_or(BACKGROUND);
    let upper = if cell.symbol() == "▀" {
        rgb_of(cell.fg).unwrap_or(bg)
    } else {
        bg
    };
    Some((upper, bg))
}

pub const BANNER_LETTERS: u32 = WHITE;
pub const BANNER_STOP: u32 = 0x39d353;

struct Mark {
    bitmap: Vec<String>,
    stop: i32,
    columns: i32,
    height: usize,
}

/// The big wordmark ends in a two-pixel stop two columns after its last letter; the small one in a single pixel.
fn wordmark_mark(name: &str) -> Mark {
    let bitmap = wordmark_bitmap(name);
    let columns = bitmap_width(&bitmap) + WORDMARK_GAP as i32 + 2;
    Mark {
        bitmap,
        stop: 2,
        columns,
        height: WORDMARK_HEIGHT,
    }
}

fn small_mark(name: &str) -> Mark {
    let bitmap = banner_bitmap(name);
    let columns = bitmap_width(&bitmap) + 2;
    Mark {
        bitmap,
        stop: 1,
        columns,
        height: GLYPH_HEIGHT,
    }
}

fn draw_mark(pixels: &mut Pixels, mark: &Mark, left: i32, top: i32) {
    for (y, row) in mark.bitmap.iter().enumerate() {
        let y = top + y as i32;
        for (x, pixel) in row.bytes().enumerate() {
            let x = left + x as i32;
            if pixel == b'#' {
                pixels.block(x, y, x + 1, y + 1, BANNER_LETTERS);
            }
        }
    }
    let stop_x = left + mark.columns - mark.stop;
    let baseline = if mark.height == WORDMARK_HEIGHT {
        WORDMARK_ABOVE
    } else {
        GLYPH_HEIGHT
    };
    let stop_y = top + baseline as i32 - mark.stop;
    pixels.block(
        stop_x,
        stop_y,
        stop_x + mark.stop,
        stop_y + mark.stop,
        BANNER_STOP,
    );
}

pub const BANNER_ROWS: i32 = 2;

const BANNER_INDENT: i32 = 2;

/// Draws the greeting and the long date when they fit; true when it drew them, so the header
/// leaves them out.
pub fn draw_banner(
    buf: &mut Buffer,
    rect: Rect,
    state: &State,
    name: &str,
    background: u32,
) -> bool {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let rows = i32::from(rect.height);
    let text_x = x + BANNER_INDENT;
    let room = x + i32::from(rect.width) - text_x;
    let lines = [
        (
            greeting(state.now, name),
            ink(WHITE, background, true, false),
        ),
        (
            long_clock_text(state.now),
            ink(MUTED, background, false, false),
        ),
    ];
    let count = lines.len() as i32;
    let first_y = if rows > count { y + 1 } else { y };
    let fits = lines
        .iter()
        .all(|(line, _)| i32::from(width_of(line)) <= room);
    if !fits || first_y + count > y + rows {
        return false;
    }
    for (index, (line, style)) in lines.iter().enumerate() {
        text(buf, text_x, first_y + index as i32, line, style, None);
    }
    true
}

fn logo_mark(word: &str, columns: i32) -> Mark {
    let large = wordmark_mark(word);
    if large.columns <= columns {
        large
    } else {
        small_mark(word)
    }
}

/// The cells the logo of `word` takes when it may be `columns` wide.
pub fn logo_size(word: &str, columns: i32) -> (i32, i32) {
    let mark = logo_mark(word, columns);
    (mark.columns, (mark.height as i32 + 1) / 2)
}

pub fn draw_logo(buf: &mut Buffer, pixels: &mut Pixels, rect: Rect, word: &str, background: u32) {
    let columns = i32::from(rect.width);
    let mark = logo_mark(word, columns);
    let left = i32::from(rect.x) + (columns - mark.columns).div_euclid(2).max(0);
    pixels.fill_cells(rect, background);
    draw_mark(pixels, &mark, left, i32::from(rect.y) * 2);
    pixels.flush(buf, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::ui::draw::rgb_of;
    use crate::view::testing::App;

    fn octo_greeting() -> String {
        greeting(fixture_state().now, "octo")
    }

    #[test]
    fn banner_bitmap_spells_a_name_in_the_pixel_font_case_insensitively() {
        assert_eq!(
            banner_bitmap("Hi"),
            ["#..#.###", "#..#..#.", "####..#.", "#..#..#.", "#..#.###"]
        );
    }

    #[test]
    fn banner_bitmap_draws_unknown_characters_as_a_box() {
        assert_eq!(banner_bitmap("é"), ["###", "#.#", "#.#", "#.#", "###"]);
        assert_eq!(banner_bitmap("İ"), banner_bitmap("é"));
    }

    fn inked(row: Option<&String>) -> bool {
        row.is_some_and(|row| row.contains('#'))
    }

    #[test]
    fn the_wordmark_sets_lowercase_letters_on_one_baseline_with_ascenders_and_descenders() {
        let (h, o, y) = (
            wordmark_bitmap("h"),
            wordmark_bitmap("o"),
            wordmark_bitmap("y"),
        );
        for rows in [&h, &o, &y] {
            assert_eq!(rows.len(), 14);
        }
        assert!(inked(h.first()), "h rises to the top row");
        assert!(
            !inked(o.get(2)) && inked(o.get(3)),
            "o starts at the x-height"
        );
        assert!(
            inked(o.get(10)) && !inked(o.get(11)),
            "o sits on the baseline"
        );
        assert!(inked(y.get(13)), "y drops below the baseline");
        assert_eq!(wordmark_bitmap("HYAMERO"), wordmark_bitmap("hyamero"));
    }

    #[test]
    fn every_letter_digit_and_mark_has_its_own_wordmark_glyph() {
        let unknown = wordmark_bitmap("é");
        for ch in "abcdefghijklmnopqrstuvwxyz0123456789-_. ".chars() {
            let rows = wordmark_bitmap(&ch.to_string());
            assert_eq!(rows.len(), 14, "{ch}");
            assert!(
                rows.iter().all(|row| row.len() == rows[0].len()),
                "{ch} is square"
            );
            assert_ne!(rows, unknown, "{ch} has a glyph");
        }
    }

    #[test]
    fn wordmark_letters_sit_two_columns_apart() {
        let pair = wordmark_bitmap("ll");
        assert!(pair.iter().all(|row| &row[2..4] == ".."));
        assert_eq!(pair[0], "##..##");
    }

    #[test]
    fn the_logo_uses_the_wordmark_when_it_fits_and_the_small_font_when_not() {
        assert_eq!(logo_size("hometop", 80), (75, 7));
        assert_eq!(logo_size("hometop", 44), (36, 3));
    }

    #[test]
    fn the_logo_is_drawn_in_half_cell_pixels_ending_in_a_green_stop() {
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        let mut pixels = Pixels::default();
        pixels.begin(area);
        draw_logo(&mut buf, &mut pixels, area, "hi", 0x0a0a0a);
        let mark = small_mark("hi");
        assert_eq!(mark.columns, 10);
        assert!(buf.content.iter().all(|cell| cell.symbol() == "▀"));
        assert_eq!(rgb_of(buf[(1, 0)].fg), Some(0xefefef));
        assert_eq!(rgb_of(buf[(0, 0)].fg), Some(0x080808));
        assert_eq!(rgb_of(buf[(10, 2)].fg), Some(0x39d652));
    }

    #[test]
    fn the_header_greets_the_user_by_name_when_no_name_box_is_shown() {
        let mut state = fixture_state();
        state.tab = 1;
        let wide = App::open(state.clone(), 120, 40).screen()[0].clone();
        assert!(wide.contains(&format!("{} · Wed 9 Dec 18:42", octo_greeting())));
        let narrow = App::open(state, 60, 24).screen()[0].clone();
        assert!(narrow.contains("Wed 9 Dec 18:42"));
        assert!(!narrow.contains(&octo_greeting()));
    }

    #[test]
    fn a_wide_overview_greets_the_user_by_name_in_the_mac_box_with_no_pixel_lettering() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "none".to_string();
        let lines = App::open(state, 200, 50).screen()[2..9].join("\n");
        assert!(lines.contains(&octo_greeting()));
        let blocks = ['█', '▀', '▄'];
        let chars: Vec<char> = lines.chars().collect();
        assert!(
            !chars
                .windows(2)
                .any(|pair| blocks.contains(&pair[0]) && blocks.contains(&pair[1]))
        );
    }

    #[test]
    fn with_the_name_box_shown_the_greeting_and_long_date_live_only_in_it() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        assert!(!lines[0].contains("octo") && !lines[0].contains("18:42"));
        assert!(
            lines[2..9]
                .join("\n")
                .contains("Wednesday 9 December · 18:42")
        );
    }

    #[test]
    fn the_greeting_sits_one_row_below_the_top_of_the_mac_box() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let top = lines
            .iter()
            .position(|line| line.contains("┤¹mac├"))
            .expect("mac");
        assert!(
            lines[top + 2].contains(&octo_greeting()),
            "{}",
            lines[top + 2]
        );
        assert!(lines[top + 3].contains("Wednesday 9 December · 18:42"));
    }

    #[test]
    fn the_80x24_overview_has_no_banner() {
        let lines = App::open(fixture_state(), 80, 24).screen();
        assert!(lines[2].contains("¹mac"));
        assert!(!lines[3..9].join("\n").contains('▀'));
    }

    #[test]
    fn a_narrow_header_still_shows_the_name_beside_the_clock() {
        let header = App::open(fixture_state(), 80, 24).screen()[0].clone();
        assert!(header.contains("octo · Wed 9 Dec 18:42"), "{header}");
    }

    #[test]
    fn the_tabs_start_four_columns_after_the_name() {
        let header = App::open(fixture_state(), 120, 40).screen()[0].clone();
        assert!(
            header.starts_with(" hometop    Overview  System  Agents"),
            "{header}"
        );
    }

    #[test]
    fn the_active_tab_is_underlined_in_a_padding_row_above_the_boxes() {
        let mut state = fixture_state();
        state.tab = 1;
        let lines = App::open(state, 120, 40).screen();
        let system = lines[0].find("System").expect("System");
        let column = lines[0][..system].chars().count();
        let underline: String = lines[1].chars().skip(column).take(6).collect();
        assert_eq!(underline, "▔".repeat(6));
        assert_eq!(lines[1].matches('▔').count(), 6, "{}", lines[1]);
        assert!(lines[2].contains("¹cpu"), "{}", lines[2]);
    }
}
