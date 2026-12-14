//! tui's packed colours (`rgb` in `cells/style.js`): colours cut to 32 levels a channel, dithered
//! when a threshold varies from cell to cell.

use crate::ui::draw::Ink;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
