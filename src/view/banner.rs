//! The greeting beside the mac rows and the pixel-lettered logo (`banner.ts`).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::github::calendar_stats;
use crate::core::format::compact_tokens;
use crate::core::greeting::greeting;
use crate::core::time::local_day;
use crate::state::{State, visible_tools};
use crate::ui::text::{text, width_of};
use crate::view::header::clock_text;
use crate::view::palette::{FAINT, MUTED, WHITE, ink};
use crate::view::pixels::Pixels;
use crate::view::summaries::summary_across;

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

pub const BANNER_ROWS: i32 = 4;

const BANNER_INDENT: i32 = 2;

fn today_parts(state: &State) -> Vec<String> {
    let today = local_day(state.now);
    let mut parts = Vec::new();
    if let Some(calendar) = &state.github.calendar {
        let streak = calendar_stats(calendar, &today).current;
        parts.push(format!("{streak}-day streak"));
    }
    let tools = visible_tools(state);
    let tokens = summary_across(state.usage.as_ref(), &tools, &today, &today).tokens;
    if tokens > 0.0 {
        parts.push(format!("{} tokens today", compact_tokens(tokens)));
    }
    parts
}

/// Draws the greeting, clock and today's stats when they fit; true when it drew them, so the
/// header leaves them out.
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
    let today = today_parts(state);
    let joined = today.join(" · ");
    let faint = ink(FAINT, background, false, false);
    let today_lines = if i32::from(width_of(&joined)) <= room || rows < 3 {
        vec![joined]
    } else {
        today
    };
    let mut lines = vec![
        (
            greeting(state.now, name),
            ink(WHITE, background, true, false),
        ),
        (clock_text(state.now), ink(MUTED, background, false, false)),
    ];
    lines.extend(today_lines.into_iter().map(|line| (line, faint)));
    lines.retain(|(line, _)| !line.is_empty());
    let count = lines.len() as i32;
    let first_y = y + (rows - count).div_euclid(2).max(0);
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
    use crate::core::greeting::Owner;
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
        assert_eq!(rgb_of(buf[(1, 0)].fg), Some(0xffffff));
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
        let lines = App::open(fixture_state(), 200, 50).screen()[2..9].join("\n");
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
    fn with_the_name_box_shown_the_greeting_and_clock_live_only_in_it() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        assert!(!lines[0].contains("octo") && !lines[0].contains("18:42"));
        assert!(lines[2..9].join("\n").contains("Wed 9 Dec 18:42"));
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
    fn the_banner_stacks_todays_stats_when_they_do_not_fit_on_one_line() {
        let mut state = fixture_state();
        state.owner = Owner {
            override_name: Some("hyamero".to_string()),
            account: String::new(),
        };
        let lines = App::open(state, 160, 50).screen()[1..14].join("\n");
        assert!(lines.contains("2-day streak"), "{lines}");
        assert!(lines.contains("2.0M tokens today"), "{lines}");
    }

    /// The `¹cpu` half of this case needs the System tab's boxes.
    #[test]
    fn the_active_tab_is_underlined_in_a_padding_row_above_the_boxes() {
        let mut state = fixture_state();
        state.tab = 1;
        let lines = App::open(state, 120, 40).screen();
        let system = lines[0].find("System").expect("System");
        let column = lines[0][..system].chars().count();
        let underline: String = lines[1].chars().skip(column - 1).take(8).collect();
        assert_eq!(underline, "▔".repeat(8));
        assert_eq!(lines[1].replace('▔', "").trim(), "");
    }
}
