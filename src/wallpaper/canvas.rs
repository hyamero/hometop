//! The pixels a wallpaper paints.

const COLOR: u32 = 0x00ff_ffff;

/// `0xrrggbb` pixels, row by row. Built-in scenes and wallpaper scripts share it.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        Canvas {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    fn index(&self, x: f64, y: f64) -> Option<usize> {
        let column = x.floor();
        let row = y.floor();
        let inside =
            column >= 0.0 && row >= 0.0 && column < self.width as f64 && row < self.height as f64;
        inside.then(|| row as usize * self.width + column as usize)
    }

    pub fn get(&self, x: f64, y: f64) -> u32 {
        self.index(x, y).map_or(0, |at| self.pixels[at])
    }

    pub fn set(&mut self, x: f64, y: f64, color: u32) {
        if let Some(at) = self.index(x, y) {
            self.pixels[at] = color & COLOR;
        }
    }

    pub fn fill(&mut self, color: u32) {
        self.pixels.fill(color & COLOR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_coordinates_are_ignored() {
        let mut canvas = Canvas::new(4, 4);
        canvas.set(-1.0, 0.0, 0xffffff);
        canvas.set(4.0, 2.0, 0xffffff);
        canvas.set(1.6, 2.2, 0xabcdef);
        assert_eq!(canvas.pixels.iter().filter(|&&pixel| pixel != 0).count(), 1);
        assert_eq!(canvas.get(1.0, 2.0), 0xabcdef);

        let mut canvas = Canvas::new(4, 4);
        canvas.fill(0x123456);
        canvas.set(f64::NAN, 0.0, 0xffffff);
        canvas.set(0.0, f64::NAN, 0xffffff);
        canvas.set(f64::INFINITY, 0.0, 0xffffff);
        canvas.set(0.0, f64::NEG_INFINITY, 0xffffff);
        assert!(canvas.pixels.iter().all(|&pixel| pixel == 0x123456));
        assert_eq!(canvas.get(f64::NAN, 0.0), 0);
        assert_eq!(canvas.get(0.0, f64::NAN), 0);
    }

    #[test]
    fn set_and_fill_keep_only_the_colour_bits() {
        let mut canvas = Canvas::new(2, 1);
        canvas.fill(0xff12_3456);
        assert_eq!(canvas.pixels, [0x123456, 0x123456]);
        canvas.set(1.0, 0.0, 0x0100_0000 | 0xabcdef);
        assert_eq!(canvas.pixels[1], 0xabcdef);
    }
}
