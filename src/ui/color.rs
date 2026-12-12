//! tui's packed colours (`rgb` in `cells/style.js`) and `drawShader` (`draw/shader.js`): colours
//! cut to 32 levels a channel, dithered when a threshold varies from cell to cell.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::ui::draw::{Ink, set_cell};

const UPPER_HALF: char = '\u{2580}';

// A 4 by 4 ordered dither: each pixel's channels round up from its threshold, so a smooth
// gradient keeps its shades between the 32 levels a channel has.
const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

fn threshold(at: usize) -> f64 {
    (f64::from(BAYER[at]) + 0.5) / 16.0
}

/// The same column of `BAYER` one row down, so a cell's two pixels never share a threshold.
fn row_below(at: usize) -> usize {
    (at + 4) & 15
}

/// A channel's 8 bits, the low ones of `value`, as one of 32 levels.
fn level(value: u32, threshold: f64) -> u32 {
    let level = (f64::from(value & 0xff) * 31.0 / 255.0 + threshold).floor();
    level.min(31.0) as u32
}

/// A 5-bit level as the 8 bits a terminal is sent.
fn widen(level: u32) -> u32 {
    (level << 3) | (level >> 2)
}

/// `c` (`0xrrggbb`) cut to 32 levels a channel, each rounding up from `threshold` (0 to 1) of
/// the way between two levels, and widened back to 8 bits as a terminal shows it.
pub fn quantize(c: u32, threshold: f64) -> u32 {
    let channel = |shift: u32| widen(level(c >> shift, threshold)) << shift;
    channel(16) | channel(8) | channel(0)
}

/// The ink of two packed colours: no attributes, each colour quantized at its threshold.
pub fn packed(fg: u32, bg: u32, fg_threshold: f64, bg_threshold: f64) -> Ink {
    Ink {
        fg: Some(quantize(fg, fg_threshold)),
        bg: Some(quantize(bg, bg_threshold)),
        ..Ink::default()
    }
}

/// Fills `rect` with `▀` cells, two pixels a cell: `shade(x, y)` gives the colour of the pixel
/// `x` across and `y` down from the rect's top left, `rect.height * 2` pixels down.
pub fn shader(buf: &mut Buffer, rect: Rect, mut shade: impl FnMut(u16, u16) -> u32) {
    let area = rect.intersection(buf.area);
    for row in area.top()..area.bottom() {
        let y = (row - rect.y) * 2;
        for column in area.left()..area.right() {
            let x = column - rect.x;
            let upper = shade(x, y);
            let lower = shade(x, y + 1);
            let at = (usize::from(y & 3) << 2) | usize::from(x & 3);
            let ink = packed(upper, lower, threshold(at), threshold(row_below(at)));
            set_cell(buf, i32::from(column), i32::from(row), UPPER_HALF, &ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::draw::tests::{row, screen};

    #[test]
    fn packed_quantizes_to_32_levels() {
        assert_eq!(quantize(0xff8040, 0.5), 0xff8442);
        let ink = packed(0xff8040, 0x000000, 0.5, 0.5);
        assert_eq!(
            ink,
            Ink {
                fg: Some(0xff8442),
                bg: Some(0),
                ..Ink::default()
            }
        );
    }

    // Expected values from tui's `styles.rgb` and `packedColor` under Node.
    #[test]
    fn quantize_rounds_up_from_the_threshold() {
        assert_eq!(quantize(0x7f7f7f, 0.96875), 0x848484);
        assert_eq!(quantize(0x010101, 0.03125), 0x000000);
        assert_eq!(quantize(0xffffff, 0.99), 0xffffff);
    }

    // Expected colours from tui's `drawShader` under Node, with the same `shade`.
    #[test]
    fn shader_dithers_lower_pixel_a_row_down() {
        let mut buf = screen(6, 3);
        shader(&mut buf, Rect::new(1, 1, 4, 2), |x, y| {
            ((u32::from(x) * 37 + u32::from(y) * 91) * 0x010203 + 0x102030) & 0xffffff
        });
        let expected: [[(u32, u32); 4]; 2] = [
            [
                (0x081829, 0x6bd642),
                (0x316b9c, 0x8c21ad),
                (0x5ab508, 0xbd7321),
                (0x84ff7b, 0xdeb58c),
            ],
            [
                (0xc68c52, 0x294a6b),
                (0xefd6c6, 0x4a8cce),
                (0x102129, 0x73de42),
                (0x396b9c, 0x9421ad),
            ],
        ];
        assert!(
            row(&buf, 0)
                .iter()
                .all(|(s, ink)| s == " " && *ink == Ink::default())
        );
        for (y, colours) in expected.iter().enumerate() {
            let cells = row(&buf, y as u16 + 1);
            assert_eq!(cells[0], (" ".to_string(), Ink::default()));
            assert_eq!(cells[5], (" ".to_string(), Ink::default()));
            for (x, (fg, bg)) in colours.iter().enumerate() {
                let ink = Ink {
                    fg: Some(*fg),
                    bg: Some(*bg),
                    ..Ink::default()
                };
                assert_eq!(
                    cells[x + 1],
                    ("▀".to_string(), ink),
                    "({}, {})",
                    x + 1,
                    y + 1
                );
            }
        }
    }

    #[test]
    fn shader_clips_to_the_buffer() {
        let mut buf = screen(2, 1);
        let mut calls = 0;
        shader(&mut buf, Rect::new(1, 0, 5, 3), |_, _| {
            calls += 1;
            0xffffff
        });
        assert_eq!(calls, 2);
        assert_eq!(row(&buf, 0)[1].0, "▀");
    }
}
