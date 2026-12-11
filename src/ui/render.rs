//! The colour side of tui's `cells/renderer.js`: the depth the environment asks for, and what a
//! colour becomes at each depth.

use ratatui::style::Modifier;

use crate::core::num::js_round;
use crate::ui::draw::Ink;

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

/// tui's `colorDepthOf`. `no_color` is whether `NO_COLOR` is set and not empty.
pub fn color_depth(colorterm: Option<&str>, term: Option<&str>, no_color: bool) -> ColorDepth {
    if no_color {
        ColorDepth::None
    } else if matches!(colorterm, Some("truecolor" | "24bit")) {
        ColorDepth::True
    } else if term.is_some_and(|term| term.contains("256color")) {
        ColorDepth::Ansi256
    } else {
        ColorDepth::Ansi16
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
    let mut out = String::from("\x1b[0");
    for (modifier, code) in ATTRIBUTES {
        if ink.modifier.contains(modifier) {
            out.push_str(code);
        }
    }
    color(&mut out, ink.fg, false, depth);
    color(&mut out, ink.bg, true, depth);
    out.push('m');
    out
}

fn color(out: &mut String, rgb: Option<u32>, background: bool, depth: ColorDepth) {
    let Some(rgb) = rgb else {
        return;
    };
    let [red, green, blue] = channels(rgb);
    let part = match depth {
        ColorDepth::None => return,
        ColorDepth::True => {
            let prefix = if background { 48 } else { 38 };
            format!(";{prefix};2;{red};{green};{blue}")
        }
        ColorDepth::Ansi256 => {
            let prefix = if background { 48 } else { 38 };
            format!(";{prefix};5;{}", rgb_to_256(rgb))
        }
        ColorDepth::Ansi16 => {
            let index = rgb_to_16(rgb);
            let base = if background { 40 } else { 30 };
            let code = if index < 8 {
                base + index
            } else {
                base + 60 + index - 8
            };
            format!(";{code}")
        }
    };
    out.push_str(&part);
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
                color_depth(colorterm, term, no_color),
                depth,
                "{colorterm:?} {term:?}"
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
    fn no_color_keeps_attributes() {
        assert_eq!(sgr(&everything(), ColorDepth::None), "\x1b[0;1;2;3;4;7;9m");
    }

    #[test]
    fn sgr_matches_tui_at_each_depth() {
        let ink = everything();
        assert_eq!(
            sgr(&ink, ColorDepth::True),
            "\x1b[0;1;2;3;4;7;9;38;2;255;0;0;48;2;0;255;0m"
        );
        assert_eq!(
            sgr(&ink, ColorDepth::Ansi256),
            "\x1b[0;1;2;3;4;7;9;38;5;196;48;5;46m"
        );
        assert_eq!(sgr(&ink, ColorDepth::Ansi16), "\x1b[0;1;2;3;4;7;9;91;102m");
        assert_eq!(sgr(&Ink::default(), ColorDepth::True), "\x1b[0m");
    }
}
