//! Braille graphs: two values side by side in each cell, four dot rows to a cell row.

use crate::core::num::{js_max, js_min, js_round};

const BRAILLE_BASE: u32 = 0x2800;
const LEFT_DOTS: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
const RIGHT_DOTS: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
const DOTS_PER_ROW: usize = 4;

/// NaN comes back as NaN, which fills no dots.
fn dot_height(value: f64, ceiling: f64, rows: usize) -> f64 {
    let dots = (rows * DOTS_PER_ROW) as f64;
    if ceiling <= 0.0 || value <= 0.0 {
        return 0.0;
    }
    js_min(dots, js_round(value / ceiling * dots))
}

fn column_bits(dots: f64, row: usize, rows: usize, bits: &[u32; 4]) -> u32 {
    let from_bottom = ((rows - 1 - row) * DOTS_PER_ROW) as f64;
    let filled = js_max(0.0, js_min(DOTS_PER_ROW as f64, dots - from_bottom));
    if filled.is_nan() {
        return 0;
    }
    bits.iter()
        .take(filled as usize)
        .fold(0, |sum, bit| sum | bit)
}

fn value_at(values: &[f64], index: usize) -> f64 {
    values.get(index).copied().unwrap_or(0.0)
}

/// Braille dot bits per cell, top row first; each cell holds two values side by side.
pub fn braille_bits(values: &[f64], ceiling: f64, rows: usize) -> Vec<Vec<u32>> {
    let cells = values.len().div_ceil(2);
    (0..rows)
        .map(|row| {
            (0..cells)
                .map(|cell| {
                    let left = dot_height(value_at(values, cell * 2), ceiling, rows);
                    let right = dot_height(value_at(values, cell * 2 + 1), ceiling, rows);
                    column_bits(left, row, rows, &LEFT_DOTS)
                        | column_bits(right, row, rows, &RIGHT_DOTS)
                })
                .collect()
        })
        .collect()
}

pub fn braille_glyph(bits: u32) -> char {
    if bits == 0 {
        ' '
    } else {
        char::from_u32(BRAILLE_BASE + bits).unwrap_or(' ')
    }
}

pub fn braille_columns(values: &[f64], ceiling: f64, rows: usize) -> Vec<String> {
    braille_bits(values, ceiling, rows)
        .iter()
        .map(|line| line.iter().copied().map(braille_glyph).collect())
        .collect()
}

#[cfg(test)]
mod tests {

    use super::*;

    fn columns(values: &[f64], ceiling: f64, rows: usize) -> Vec<String> {
        braille_columns(values, ceiling, rows)
    }

    #[test]
    fn braille_columns_fill_dots_by_value_and_leave_empty_ones_blank() {
        for (case, values, ceiling, rows, expected) in [
            (
                "a full pair of values fills every dot",
                &[4.0, 4.0][..],
                4.0,
                1,
                &["⣿"][..],
            ),
            (
                "zero values leave the cell blank",
                &[0.0, 0.0][..],
                4.0,
                1,
                &[" "][..],
            ),
            (
                "a half value fills the bottom two dots of its own column",
                &[2.0, 0.0][..],
                4.0,
                1,
                &["⡄"][..],
            ),
            (
                "values taller than one row spill into the rows above",
                &[8.0, 4.0][..],
                8.0,
                2,
                &["⡇", "⣿"][..],
            ),
            (
                "an odd value leaves the right column empty",
                &[4.0][..],
                4.0,
                1,
                &["⡇"][..],
            ),
            (
                "a nan value draws no dots",
                &[f64::NAN, 4.0][..],
                4.0,
                1,
                &["⢸"][..],
            ),
        ] {
            assert_eq!(columns(values, ceiling, rows), expected, "{case}");
        }
    }
}
