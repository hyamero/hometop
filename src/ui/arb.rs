//! Generators for the property tests: text that reaches the width rules' corners (wide and
//! zero-width characters, emoji sequences, controls, bidi overrides) and inks.

use proptest::prelude::*;

use ratatui::style::Modifier;

use crate::ui::draw::Ink;

/// The attributes a view draws with, the ones the renderer writes.
const DRAWN_ATTRIBUTES: &[Modifier] = &[
    Modifier::BOLD,
    Modifier::DIM,
    Modifier::ITALIC,
    Modifier::UNDERLINED,
    Modifier::REVERSED,
    Modifier::CROSSED_OUT,
];

const WIDE_OR_SYMBOL: &[char] = &[
    '日', '本', '語', '한', '😀', '👍', '👨', '👩', '❤', '☺', '♥', '⣿', '·', '…', '─', 'Ā', 'é',
    '#', '1',
];

const JOINING: &[char] = &[
    '\u{301}',
    '\u{200d}',
    '\u{fe0f}',
    '\u{fe0e}',
    '\u{20e3}',
    '\u{1f3fd}',
    '\u{1f1ef}',
    '\u{1f1f5}',
    '\u{200b}',
    '\u{feff}',
    '\u{ad}',
    '\u{e0041}',
];

/// Characters that must never reach the terminal as they are: C0 and C1 controls, line breaks
/// and the bidi overrides and isolates.
pub(crate) const HOSTILE: &[char] = &[
    '\n', '\t', '\r', '\x1b', '\x07', '\x7f', '\0', '\u{85}', '\u{9b}', '\u{2028}', '\u{202e}',
    '\u{202a}', '\u{2066}', '\u{2067}', '\u{2069}', '\u{200f}', '\u{61c}',
];

const SPACES: &[char] = &[' ', ' ', ' ', '\u{a0}', '\u{3000}'];

pub(crate) fn tricky_char() -> impl Strategy<Value = char> {
    prop_oneof![
        6 => proptest::char::range('a', 'z'),
        2 => prop::sample::select(SPACES),
        3 => prop::sample::select(WIDE_OR_SYMBOL),
        2 => prop::sample::select(JOINING),
        1 => prop::sample::select(HOSTILE),
        1 => any::<char>(),
    ]
}

pub(crate) fn tricky_text(max_chars: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(tricky_char(), 0..max_chars).prop_map(String::from_iter)
}

pub(crate) fn ink() -> impl Strategy<Value = Ink> {
    (
        prop::option::of(0..=0xff_ffff_u32),
        prop::option::of(0..=0xff_ffff_u32),
        prop::sample::subsequence(DRAWN_ATTRIBUTES, 0..=DRAWN_ATTRIBUTES.len()),
    )
        .prop_map(|(fg, bg, attributes)| Ink {
            fg,
            bg,
            modifier: attributes
                .into_iter()
                .fold(Modifier::empty(), |all, one| all | one),
        })
}

/// Properties run with failures kept as plain regression tests instead of files beside the code.
pub(crate) fn config(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}
/// Text another program could have written: mostly plain, with a hostile character mixed in.
pub(crate) fn foreign_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            8 => proptest::char::range('a', 'z'),
            2 => prop::sample::select(WIDE_OR_SYMBOL),
            1 => prop::sample::select(JOINING),
            2 => prop::sample::select(HOSTILE),
        ],
        1..24,
    )
    .prop_map(String::from_iter)
}

/// Whether `ch` would act on the terminal rather than be drawn: a C0 or C1 control, or a bidi
/// control that reorders what follows.
pub(crate) fn is_hostile(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
        )
        || ('\u{202a}'..='\u{202e}').contains(&ch)
        || ('\u{2066}'..='\u{2069}').contains(&ch)
}
