//! The pixels a wallpaper paints, and the light grading custom scenes get.

use crate::core::num::js_round;
use crate::wallpaper::mood::Mood;

/// Marks a pixel that gives off its own light, so grading leaves it as it is.
pub const LIT: u32 = 0x0100_0000;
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
        self.index(x, y).map_or(0, |at| self.pixels[at] & COLOR)
    }

    pub fn set(&mut self, x: f64, y: f64, color: u32) {
        if let Some(at) = self.index(x, y) {
            self.pixels[at] = color & COLOR;
        }
    }

    /// A pixel that gives off its own light, such as a firefly: night leaves it as it is.
    pub fn light(&mut self, x: f64, y: f64, color: u32) {
        if let Some(at) = self.index(x, y) {
            self.pixels[at] = (color & COLOR) | LIT;
        }
    }

    pub fn fill(&mut self, color: u32) {
        self.pixels.fill(color & COLOR);
    }
}

struct Night {
    red: f64,
    green: f64,
    blue: f64,
    lift: f64,
}

const NIGHT: Night = Night {
    red: 0.28,
    green: 0.36,
    blue: 0.62,
    lift: 6.0,
};

struct Warm {
    red: f64,
    green: f64,
    blue: f64,
}

const WARM: Warm = Warm {
    red: 46.0,
    green: 14.0,
    blue: -26.0,
};

fn grade_channel(value: u32, night_scale: f64, daylight: f64, lift: f64) -> f64 {
    f64::from(value) * (night_scale + (1.0 - night_scale) * daylight) + lift * (1.0 - daylight)
}

/// `Math.max(0, Math.min(255, Math.round(value)))` as a shift sees it, where NaN is 0.
fn byte(value: f64) -> u32 {
    let rounded = js_round(value);
    if rounded > 0.0 {
        rounded.min(255.0) as u32
    } else {
        0
    }
}

pub fn grade(canvas: &mut Canvas, mood: Mood) {
    let Mood { daylight, warmth } = mood;
    if daylight >= 1.0 && warmth <= 0.0 {
        for pixel in &mut canvas.pixels {
            *pixel &= COLOR;
        }
        return;
    }
    for pixel in &mut canvas.pixels {
        let drawn = *pixel;
        if drawn & LIT != 0 {
            *pixel = drawn & COLOR;
            continue;
        }
        let red =
            grade_channel((drawn >> 16) & 255, NIGHT.red, daylight, NIGHT.lift) + WARM.red * warmth;
        let green = grade_channel((drawn >> 8) & 255, NIGHT.green, daylight, NIGHT.lift)
            + WARM.green * warmth;
        let blue =
            grade_channel(drawn & 255, NIGHT.blue, daylight, NIGHT.lift * 2.0) + WARM.blue * warmth;
        *pixel = (byte(red) << 16) | (byte(green) << 8) | byte(blue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::jsmath::sin;

    fn channels(color: u32) -> [u32; 3] {
        [(color >> 16) & 255, (color >> 8) & 255, color & 255]
    }

    fn mood(daylight: f64, warmth: f64) -> Mood {
        Mood { daylight, warmth }
    }

    fn hash(seed: f64) -> f64 {
        let value = sin(seed * 12.9898 + 78.233) * 43758.5453;
        value - value.floor()
    }

    /// A canvas of hashed colours, as the recorded wallpaper fixtures build it.
    fn noisy(width: usize, height: usize) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let (x, y) = (x as f64, y as f64);
                canvas.set(x, y, (hash(x * 7.1 + y * 3.3) * 16_777_215.0) as u32);
            }
        }
        canvas
    }

    /// `sum` in the oracle: `h = (h + Math.imul(pixel, index + 1)) >>> 0`.
    fn checksum(pixels: &[u32]) -> u32 {
        pixels.iter().zip(1u32..).fold(0u32, |sum, (&pixel, at)| {
            sum.wrapping_add(pixel.wrapping_mul(at))
        })
    }

    #[test]
    fn set_ignores_pixels_outside_the_canvas() {
        let mut canvas = Canvas::new(4, 4);
        canvas.set(-1.0, 0.0, 0xffffff);
        canvas.set(4.0, 2.0, 0xffffff);
        canvas.set(1.6, 2.2, 0xabcdef);
        assert_eq!(canvas.pixels.iter().filter(|&&pixel| pixel != 0).count(), 1);
        assert_eq!(canvas.get(1.0, 2.0), 0xabcdef);
    }

    #[test]
    fn canvas_nan_coordinate_is_ignored() {
        let mut canvas = Canvas::new(4, 4);
        canvas.fill(0x123456);
        canvas.set(f64::NAN, 0.0, 0xffffff);
        canvas.set(0.0, f64::NAN, 0xffffff);
        canvas.light(f64::NAN, f64::NAN, 0xffffff);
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
        canvas.set(1.0, 0.0, LIT | 0xabcdef);
        assert_eq!(canvas.pixels[1], 0xabcdef);
        canvas.light(0.0, 0.0, 0xff00_0001);
        assert_eq!(canvas.pixels[0], LIT | 1);
        assert_eq!(canvas.get(0.0, 0.0), 1);
    }

    #[test]
    fn night_grading_darkens_and_cools_a_pixel() {
        let mut canvas = Canvas::new(1, 1);
        canvas.fill(0xc0c0c0);
        grade(&mut canvas, mood(0.0, 0.0));
        let [red, _, blue] = channels(canvas.get(0.0, 0.0));
        assert!(red < 0x80);
        assert!(blue > red);
    }

    #[test]
    fn lit_pixels_keep_their_colour_through_grading() {
        let mut canvas = Canvas::new(2, 1);
        canvas.fill(0xc0c0c0);
        canvas.light(1.0, 0.0, 0xfff3a0);
        grade(&mut canvas, mood(0.0, 0.0));
        assert_eq!(canvas.get(1.0, 0.0), 0xfff3a0);
    }

    #[test]
    fn full_daylight_leaves_pixels_as_drawn() {
        let mut canvas = Canvas::new(1, 1);
        canvas.fill(0x336699);
        grade(&mut canvas, mood(1.0, 0.0));
        assert_eq!(canvas.get(0.0, 0.0), 0x336699);
    }

    #[test]
    fn grading_matches_0_1_0() {
        let graded = |look: Mood| {
            let mut canvas = noisy(24, 12);
            canvas.light(3.0, 4.0, 0xfff3a0);
            grade(&mut canvas, look);
            checksum(&canvas.pixels)
        };
        assert_eq!(graded(mood(0.0, 0.0)), 1_100_827_620);
        assert_eq!(graded(mood(1.0, 0.0)), 131_109_566);
    }
}
