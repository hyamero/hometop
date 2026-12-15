//! Braille graphs: two values side by side in each cell, four dot rows to a cell row.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::num::{js_max, js_min, js_round};
use crate::ui::text::text;
use crate::view::palette::{AMBER, GREEN, RED, color_ink};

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

pub fn heat_color(share: f64) -> u32 {
    if share <= 0.5 {
        mix(GREEN, AMBER, share * 2.0)
    } else {
        mix(AMBER, RED, (share - 0.5) * 2.0)
    }
}

/// A fixed colour, or one chosen from how high the cell's tallest column stands.
#[derive(Clone, Copy)]
pub enum BrailleColor<'a> {
    Fixed(u32),
    By(&'a dyn Fn(f64) -> u32),
}

#[derive(Clone, Copy)]
pub struct BrailleOptions<'a> {
    pub ceiling: f64,
    /// `heat_color` when `None`.
    pub color: Option<BrailleColor<'a>>,
}

impl BrailleOptions<'_> {
    pub fn new(ceiling: f64) -> BrailleOptions<'static> {
        BrailleOptions {
            ceiling,
            color: None,
        }
    }
}

fn cell_share(values: &[f64], cell: usize, row: usize, ceiling: f64, rows: usize) -> f64 {
    let highest = js_max(
        dot_height(value_at(values, cell * 2), ceiling, rows),
        dot_height(value_at(values, cell * 2 + 1), ceiling, rows),
    );
    let cell_top = ((rows - row) * DOTS_PER_ROW) as f64;
    js_min(highest, cell_top) / (rows * DOTS_PER_ROW) as f64
}

pub fn draw_braille(buf: &mut Buffer, rect: Rect, values: &[f64], options: &BrailleOptions) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let rows = usize::from(rect.height);
    let keep = usize::from(rect.width) * 2;
    let shown = &values[values.len().saturating_sub(keep)..];
    let padded: Vec<f64> = if shown.len() % 2 == 1 {
        std::iter::once(0.0).chain(shown.iter().copied()).collect()
    } else {
        shown.to_vec()
    };
    let paint = options.color.unwrap_or(BrailleColor::By(&heat_color));
    for (row, line) in braille_bits(&padded, options.ceiling, rows)
        .iter()
        .enumerate()
    {
        let x = i32::from(rect.x) + i32::from(rect.width) - line.len() as i32;
        for (cell, &bits) in line.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let color = match paint {
                BrailleColor::Fixed(color) => color,
                BrailleColor::By(by) => by(cell_share(&padded, cell, row, options.ceiling, rows)),
            };
            let glyph = braille_glyph(bits).to_string();
            text(
                buf,
                x + cell as i32,
                i32::from(rect.y) + row as i32,
                &glyph,
                &color_ink(color),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use super::*;
    use crate::ui::screen::Screen;
    use crate::view::expected::assert_scene;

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

    #[test]
    fn heat_runs_from_green_when_idle_to_red_when_full() {
        assert_eq!(heat_color(0.0), 0x6cbf84);
        assert_eq!(heat_color(1.0), 0xef7b7b);
        assert_eq!(heat_color(0.5), 0xe5c07b);
    }

    fn draw(width: u16, rows: u16, values: &[f64], ceiling: f64) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, width, rows));
        let area = buf.area;
        draw_braille(&mut buf, area, values, &BrailleOptions::new(ceiling));
        buf
    }

    #[test]
    fn drawing_right_aligns_the_newest_values_in_braille_cells() {
        let text = Screen::from_buffer(&draw(4, 1, &[1.0, 2.0, 3.0, 4.0], 4.0)).text;
        let line = &text[0];
        assert!(line.starts_with("  "), "{line:?}");
        assert_eq!(line.chars().count(), 4);
        assert!(
            line.chars()
                .skip(2)
                .all(|c| ('\u{2800}'..='\u{28ff}').contains(&c))
        );
    }

    #[test]
    fn a_one_row_strip_takes_its_colour_from_the_value_not_the_row() {
        let buf = draw(2, 1, &[1.0, 1.0, 4.0, 4.0], 4.0);
        assert_ne!(buf[(0, 0)].fg, buf[(1, 0)].fg);
    }

    #[test]
    fn a_taller_strip_matches_0_1_0_cell_for_cell() {
        let buf = draw(6, 3, &[1.0, 2.0, 3.0, 9.0, 12.0, 5.0, 7.0], 12.0);
        assert_scene(&buf, "charts", "braille");
    }

    #[test]
    fn a_fixed_colour_paints_every_dot_alike() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        let area = buf.area;
        let options = BrailleOptions {
            ceiling: 4.0,
            color: Some(BrailleColor::Fixed(0x123456)),
        };
        draw_braille(&mut buf, area, &[1.0, 1.0, 4.0, 4.0], &options);
        assert_eq!(buf[(0, 0)].fg, buf[(1, 0)].fg);
    }

    #[test]
    fn an_empty_rect_draws_nothing() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        draw_braille(
            &mut buf,
            Rect::new(0, 0, 0, 1),
            &[4.0],
            &BrailleOptions::new(4.0),
        );
        assert_eq!(Screen::from_buffer(&buf).text, [""]);
    }
}
