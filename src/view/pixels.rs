//! A screen of half-cell pixels (`pixels.ts`): blocks of colour drawn as `▀` cells, two pixels a cell.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::ui::color::packed;
use crate::ui::draw::set_cell;
use crate::view::palette::WHITE;

const UPPER_HALF: char = '\u{2580}';
const PIXELS_PER_ROW: i32 = 2;
/// `styles.rgb`'s thresholds when none are given: each channel rounds to its nearest level.
const NEAREST: f64 = 0.5;

/// The pixels of one frame: the screen's columns across, twice its rows down, cleared each frame.
#[derive(Debug, Default)]
pub struct Pixels {
    pixels: Vec<u32>,
    across: i32,
    down: i32,
}

impl Pixels {
    pub fn begin(&mut self, screen: Rect) {
        let (columns, rows) = (i32::from(screen.width), i32::from(screen.height));
        if self.across != columns || self.down != rows * PIXELS_PER_ROW {
            self.across = columns;
            self.down = rows * PIXELS_PER_ROW;
            self.pixels = vec![0; (self.across * self.down) as usize];
        }
        self.pixels.fill(0);
    }

    /// Colours the pixels from (`left`, `top`) up to but not including (`right`, `bottom`).
    pub fn block(&mut self, left: i32, top: i32, right: i32, bottom: i32, color: u32) {
        for y in top.max(0)..bottom.min(self.down) {
            for x in left.max(0)..right.min(self.across) {
                self.pixels[(y * self.across + x) as usize] = color;
            }
        }
    }

    pub fn fill_cells(&mut self, rect: Rect, color: u32) {
        let (x, y) = (i32::from(rect.x), i32::from(rect.y));
        let right = x + i32::from(rect.width);
        let bottom = (y + i32::from(rect.height)) * PIXELS_PER_ROW;
        self.block(x, y * PIXELS_PER_ROW, right, bottom, color);
    }

    fn at(&self, index: i32) -> u32 {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.pixels.get(index))
            .copied()
            .unwrap_or(0)
    }

    /// Draws the pixels behind `rect`'s cells into `buf`.
    pub fn flush(&self, buf: &mut Buffer, rect: Rect) {
        for row in i32::from(rect.top())..i32::from(rect.bottom()) {
            for column in i32::from(rect.left())..i32::from(rect.right()) {
                let at = row * PIXELS_PER_ROW * self.across + column;
                let upper = self.at(at) & WHITE;
                let lower = self.at(at + self.across) & WHITE;
                let ink = packed(upper, lower, NEAREST, NEAREST);
                set_cell(buf, column, row, UPPER_HALF, &ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::draw::rgb_of;

    fn screen(columns: u16, rows: u16) -> (Pixels, Buffer) {
        let area = Rect::new(0, 0, columns, rows);
        let mut pixels = Pixels::default();
        pixels.begin(area);
        (pixels, Buffer::empty(area))
    }

    #[test]
    fn a_cell_shows_its_upper_pixel_as_text_and_its_lower_as_background() {
        let (mut pixels, mut buf) = screen(4, 2);
        pixels.block(1, 1, 2, 3, 0xff0000);
        let area = buf.area;
        pixels.flush(&mut buf, area);
        let cell = &buf[(1, 0)];
        assert_eq!(cell.symbol(), "▀");
        assert_eq!(rgb_of(cell.fg), Some(0x000000));
        assert_eq!(rgb_of(cell.bg), Some(0xff0000));
        assert_eq!(rgb_of(buf[(1, 1)].fg), Some(0xff0000));
        assert_eq!(rgb_of(buf[(1, 1)].bg), Some(0x000000));
        assert_eq!(rgb_of(buf[(0, 0)].bg), Some(0x000000));
    }

    #[test]
    fn colours_are_cut_to_32_levels_and_the_top_byte_is_dropped() {
        let (mut pixels, mut buf) = screen(1, 1);
        pixels.block(0, 0, 1, 1, 0x0139_d353);
        let area = buf.area;
        pixels.flush(&mut buf, area);
        assert_eq!(rgb_of(buf[(0, 0)].fg), Some(0x39d652));
    }

    #[test]
    fn blocks_are_clipped_to_the_screen_and_cleared_each_frame() {
        let (mut pixels, mut buf) = screen(2, 1);
        pixels.block(-5, -5, 50, 50, 0xffffff);
        let area = buf.area;
        pixels.flush(&mut buf, area);
        assert_eq!(rgb_of(buf[(1, 0)].bg), Some(0xffffff));
        pixels.begin(buf.area);
        let area = buf.area;
        pixels.flush(&mut buf, area);
        assert_eq!(rgb_of(buf[(1, 0)].bg), Some(0x000000));
    }

    #[test]
    fn fill_cells_covers_both_pixels_of_each_cell() {
        let (mut pixels, mut buf) = screen(3, 3);
        pixels.fill_cells(Rect::new(1, 1, 1, 1), 0x0a0a0a);
        let area = buf.area;
        pixels.flush(&mut buf, area);
        assert_eq!(rgb_of(buf[(1, 1)].fg), Some(0x080808));
        assert_eq!(rgb_of(buf[(1, 1)].bg), Some(0x080808));
        assert_eq!(rgb_of(buf[(1, 0)].bg), Some(0x000000));
        assert_eq!(rgb_of(buf[(1, 2)].fg), Some(0x000000));
    }
}
