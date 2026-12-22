//! Terminal widths as tui measures them: `text/width.js` (the tables) and `scan` from
//! `text/text.js` (grapheme clusters). East Asian Ambiguous characters are one column, tui's
//! default. Indices are UTF-8 byte offsets where tui's are UTF-16 units; the clusters are the same.

use std::sync::LazyLock;

use crate::ui::width_data::{AMBIGUOUS, PICTOGRAPHIC, WIDE, ZERO_WIDTH};

const ZERO: u8 = 0;
const NARROW: u8 = 1;
const WIDE_KIND: u8 = 2;
const AMBIGUOUS_KIND: u8 = 3;
const PICTOGRAPHIC_FLAG: u8 = 4;

const ZWJ: u32 = 0x200d;
const VS15: u32 = 0xfe0e;
const VS16: u32 = 0xfe0f;
const KEYCAP: u32 = 0x20e3;

/// The Basic Multilingual Plane as one lookup; the astral planes as sorted ranges, each with one
/// kind and pictographic flag.
struct Kinds {
    plane: Vec<u8>,
    astral: Vec<(u32, u32, u8)>,
}

static KINDS: LazyLock<Kinds> = LazyLock::new(build);

struct Range {
    start: u32,
    end: u32,
    kind: u8,
}

fn mark(plane: &mut [u8], table: &[(u32, u32)], kind: u8, astral: &mut Vec<Range>) {
    for &(start, end) in table {
        for point in start..=end.min(0xffff) {
            let at = point as usize;
            plane[at] = if kind == PICTOGRAPHIC_FLAG {
                plane[at] | PICTOGRAPHIC_FLAG
            } else {
                kind
            };
        }
        if end > 0xffff {
            astral.push(Range {
                start: start.max(0x10000),
                end,
                kind,
            });
        }
    }
}

fn build() -> Kinds {
    let mut plane = vec![NARROW; 0x10000];
    let mut widths = Vec::new();
    mark(&mut plane, AMBIGUOUS, AMBIGUOUS_KIND, &mut widths);
    mark(&mut plane, WIDE, WIDE_KIND, &mut widths);
    mark(&mut plane, ZERO_WIDTH, ZERO, &mut widths);
    let mut flags = Vec::new();
    mark(&mut plane, PICTOGRAPHIC, PICTOGRAPHIC_FLAG, &mut flags);
    let astral = astral_spans(&widths, &flags);
    Kinds { plane, astral }
}

/// Cuts the astral ranges at every boundary, so each span has one width and one flag.
fn astral_spans(widths: &[Range], flags: &[Range]) -> Vec<(u32, u32, u8)> {
    let mut bounds: Vec<u32> = widths
        .iter()
        .chain(flags)
        .flat_map(|r| [r.start, r.end + 1])
        .collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut astral = Vec::new();
    for pair in bounds.windows(2) {
        let (start, end) = (pair[0], pair[1] - 1);
        let mut kind = NARROW;
        for range in widths {
            if range.start <= start && end <= range.end {
                kind = range.kind;
            }
        }
        if flags
            .iter()
            .any(|range| range.start <= start && end <= range.end)
        {
            kind |= PICTOGRAPHIC_FLAG;
        }
        if kind != NARROW {
            astral.push((start, end, kind));
        }
    }
    astral
}

fn kind_of(code_point: u32) -> u8 {
    let kinds = &*KINDS;
    if code_point < 0x10000 {
        return kinds.plane[code_point as usize];
    }
    let found = kinds.astral.binary_search_by(|&(start, end, _)| {
        if code_point < start {
            std::cmp::Ordering::Greater
        } else if code_point > end {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });
    found.map_or(NARROW, |at| kinds.astral[at].2)
}

/// Columns a code point takes on its own: 0, 1 or 2. Control characters take 1, as they're drawn
/// as visible symbols.
pub fn point_width(code_point: u32) -> u8 {
    match kind_of(code_point) & 3 {
        AMBIGUOUS_KIND => 1,
        kind => kind,
    }
}

/// Whether a code point is Extended_Pictographic, which a variation selector or a joiner can turn
/// into an emoji.
pub fn is_pictographic(code_point: u32) -> bool {
    kind_of(code_point) & PICTOGRAPHIC_FLAG != 0
}

pub fn is_regional_indicator(code_point: u32) -> bool {
    (0x1f1e6..=0x1f1ff).contains(&code_point)
}

pub fn is_control(code_point: u32) -> bool {
    code_point < 0x20 || (0x7f..=0x9f).contains(&code_point)
}

/// The grapheme cluster that starts at byte `index` of `text`: the byte it ends at, and how many
/// columns it takes. Every cluster is at least one character long.
pub fn scan(text: &str, index: usize) -> (usize, u8) {
    let first = point_at(text, index).unwrap_or(0);
    let after = index + char_len(first);
    // Printable ASCII is one column, and only a combining mark or a selector (all at U+0300 and
    // above) could join it: most text never reaches the full rules.
    if (0x20..0x7f).contains(&first) && point_at(text, after).unwrap_or(0) < 0x300 {
        return (after, 1);
    }
    // Any other character of the Basic Multilingual Plane ends where it starts when the next one
    // takes columns of its own and is in that plane too (no surrogate pair in UTF-16).
    if (0xa0..=0xffff).contains(&first) {
        let following = point_at(text, after).unwrap_or(0x20);
        if following <= 0xffff && point_width(following) != 0 {
            return (after, point_width(first));
        }
    }
    scan_cluster(text, index)
}

/// The full rules: emoji sequences, flags, keycaps, joiners and combining marks.
fn scan_cluster(text: &str, index: usize) -> (usize, u8) {
    let base = point_at(text, index).unwrap_or(0);
    let mut end = index + char_len(base);
    if is_control(base) {
        return (end, 1);
    }
    let mut width = point_width(base);
    let emoji = is_pictographic(base);
    if is_regional_indicator(base) {
        return match point_at(text, end) {
            Some(next) if is_regional_indicator(next) => (end + char_len(next), 2),
            _ => (end, width),
        };
    }
    while let Some(next) = point_at(text, end) {
        if next == VS16 {
            if emoji {
                width = 2;
            }
        } else if next == VS15 {
            if emoji {
                width = 1;
            }
        } else if next == KEYCAP {
            if is_keycap_base(base) {
                width = 2;
            }
        } else if next == ZWJ {
            let joined_at = end + char_len(ZWJ);
            if let Some(joined) = point_at(text, joined_at)
                && emoji
                && is_pictographic(joined)
            {
                end = joined_at + char_len(joined);
                continue;
            }
        } else if is_skin_tone(next) {
            if !emoji {
                break;
            }
            width = 2;
        } else if point_width(next) != 0 || is_control(next) {
            break;
        }
        end += char_len(next);
    }
    (end, width)
}

fn point_at(text: &str, index: usize) -> Option<u32> {
    text.get(index..)?.chars().next().map(u32::from)
}

fn char_len(code_point: u32) -> usize {
    char::from_u32(code_point).map_or(1, char::len_utf8)
}

fn is_skin_tone(code_point: u32) -> bool {
    (0x1f3fb..=0x1f3ff).contains(&code_point)
}

fn is_keycap_base(code_point: u32) -> bool {
    (0x30..=0x39).contains(&code_point) || code_point == 0x23 || code_point == 0x2a
}

/// Columns the cluster at the start of `cluster` takes.
pub fn width_of_cluster(cluster: &str) -> u8 {
    if cluster.is_empty() {
        0
    } else {
        scan(cluster, 0).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn fnv(values: impl IntoIterator<Item = u32>) -> u32 {
        values.into_iter().fold(0x811c_9dc5_u32, |hash, value| {
            (hash ^ value).wrapping_mul(0x0100_0193)
        })
    }

    // The hash of `codePointWidth(cp) | (isPictographic(cp) ? 4 : 0)` over every code point, from
    // tui under Node.
    #[test]
    fn width_tables_match_tui() {
        let kinds = (0..=0x10ffff_u32)
            .map(|cp| u32::from(point_width(cp)) | if is_pictographic(cp) { 4 } else { 0 });
        assert_eq!(fnv(kinds), 700_484_443);
    }

    fn clusters(text: &str) -> Vec<(&str, u8)> {
        let mut out = Vec::new();
        let mut index = 0;
        while index < text.len() {
            let (end, width) = scan(text, index);
            out.push((&text[index..end], width));
            index = end;
        }
        out
    }

    // Expected clusters from tui's `scan` under Node.
    #[test]
    fn scan_matches_tui() {
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let cases: &[(&str, &[(&str, u8)])] = &[
            ("⣿⡀", &[("⣿", 1), ("⡀", 1)]),
            ("·", &[("·", 1)]),
            ("日本", &[("日", 2), ("本", 2)]),
            ("a\u{301}", &[("a\u{301}", 1)]),
            (family, &[(family, 2)]),
            ("\u{1f1ef}\u{1f1f5}", &[("\u{1f1ef}\u{1f1f5}", 2)]),
            ("\u{1f1ef}", &[("\u{1f1ef}", 1)]),
            ("1\u{fe0f}\u{20e3}", &[("1\u{fe0f}\u{20e3}", 2)]),
            ("\u{1f44d}\u{1f3fd}", &[("\u{1f44d}\u{1f3fd}", 2)]),
            ("☺\u{fe0f}", &[("☺\u{fe0f}", 2)]),
            ("☺", &[("☺", 1)]),
            ("♥\u{fe0e}", &[("♥\u{fe0e}", 1)]),
            ("\n", &[("\n", 1)]),
            ("\t", &[("\t", 1)]),
            ("\x7f", &[("\x7f", 1)]),
            ("\u{85}", &[("\u{85}", 1)]),
            ("─╭╮", &[("─", 1), ("╭", 1), ("╮", 1)]),
            ("\u{ad}", &[("\u{ad}", 1)]),
            ("e\u{200d}", &[("e\u{200d}", 1)]),
            ("x\u{200d}y", &[("x\u{200d}", 1), ("y", 1)]),
            ("\u{feff}", &[("\u{feff}", 0)]),
            ("Ā", &[("Ā", 1)]),
            ("\u{301}", &[("\u{301}", 0)]),
            ("\u{1f600}", &[("\u{1f600}", 2)]),
            ("한글", &[("한", 2), ("글", 2)]),
        ];
        for (text, expected) in cases {
            assert_eq!(clusters(text), *expected, "{text:?}");
        }
    }

    #[test]
    fn every_scalar_alone_is_one_cluster_of_at_most_two_columns() {
        for ch in (0..=0x10ffff_u32).filter_map(char::from_u32) {
            let text = ch.to_string();
            let (end, width) = scan(&text, 0);
            assert_eq!(end, text.len(), "{ch:?}");
            let expected = if is_control(u32::from(ch)) {
                1
            } else {
                point_width(u32::from(ch))
            };
            assert_eq!(width, expected, "{ch:?}");
            assert!(width <= 2, "{ch:?}");
        }
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(1024))]

        #[test]
        fn scan_moves_forward_to_a_char_boundary(text in crate::ui::arb::tricky_text(40)) {
            let mut index = 0;
            while index < text.len() {
                let (end, width) = scan(&text, index);
                prop_assert!(end > index && end <= text.len() && text.is_char_boundary(end));
                prop_assert!(width <= 2);
                index = end;
            }
        }
    }

    #[test]
    fn width_of_cluster_reads_the_first_cluster() {
        assert_eq!(width_of_cluster("日"), 2);
        assert_eq!(width_of_cluster("a\u{301}"), 1);
        assert_eq!(width_of_cluster(""), 0);
    }
}
