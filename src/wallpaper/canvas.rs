//! The pixels a wallpaper paints, light grading, rain and snow.

use crate::core::color::mix;
use crate::core::jsmath::{cos, sin};
use crate::core::num::{js_max, js_round};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{hash, upward};
use std::f64::consts::PI;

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

    /// A pixel that gives off its own light, such as a firefly: night and rain leave it as it is.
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
    let Mood {
        daylight,
        rain,
        warmth,
    } = mood;
    if daylight >= 1.0 && rain <= 0.0 && warmth <= 0.0 {
        for pixel in &mut canvas.pixels {
            *pixel &= COLOR;
        }
        return;
    }
    let grey = rain * 0.45;
    let dim = 1.0 - rain * 0.22;
    for pixel in &mut canvas.pixels {
        let drawn = *pixel;
        if drawn & LIT != 0 {
            *pixel = drawn & COLOR;
            continue;
        }
        let mut red = grade_channel((drawn >> 16) & 255, NIGHT.red, daylight, NIGHT.lift);
        let mut green = grade_channel((drawn >> 8) & 255, NIGHT.green, daylight, NIGHT.lift);
        let mut blue = grade_channel(drawn & 255, NIGHT.blue, daylight, NIGHT.lift * 2.0);
        let luma = red * 0.3 + green * 0.59 + blue * 0.11;
        red = (red + (luma - red) * grey) * dim + WARM.red * warmth;
        green = (green + (luma - green) * grey) * dim + WARM.green * warmth;
        blue = (blue + (luma - blue) * grey) * dim + WARM.blue * warmth;
        *pixel = (byte(red) << 16) | (byte(green) << 8) | byte(blue);
    }
}

const RIPPLE_SECONDS: f64 = 1.2;

/// Streaks over everything, and rings where drops land on water. Runs after `grade`.
pub fn rain(canvas: &mut Canvas, seconds: f64, mood: Mood, wet: Option<&dyn Fn(i32, i32) -> bool>) {
    if mood.rain <= 0.01 {
        return;
    }
    let width = canvas.width as f64;
    let height = canvas.height as f64;
    let streak = mix(0x5f6f80, 0xc8d8e4, mood.daylight);
    let drops = js_round(width * height / 90.0 * mood.rain);
    for index in upward(0.0).take_while(|&index| index < drops) {
        let speed = 38.0 + hash(index) * 20.0;
        let fall = height + 8.0;
        let y = (seconds * speed + hash(index + 0.7) * fall) % fall - 4.0;
        let x = hash(index + 0.5) * (width + 10.0) - y * 0.25;
        for trail in [0.0, 1.0, 2.0] {
            let px = x + trail * 0.25;
            let py = y - trail;
            let under = canvas.get(px, py);
            canvas.set(px, py, mix(under, streak, (0.5 - trail * 0.15) * mood.rain));
        }
    }
    let Some(wet) = wet else {
        return;
    };
    let rings = js_max(1.0, js_round(width * height / 400.0 * mood.rain));
    for index in upward(0.0).take_while(|&index| index < rings) {
        let clock = seconds + hash(index + 3.0) * RIPPLE_SECONDS;
        let cycle = (clock / RIPPLE_SECONDS).floor();
        let age = (clock % RIPPLE_SECONDS) / RIPPLE_SECONDS;
        let cx = hash(index * 13.0 + cycle * 7.3) * width;
        let cy = hash(index * 17.0 + cycle * 3.1) * height;
        let radius = 0.5 + age * 3.5;
        let steps = js_round(8.0 + radius * 6.0);
        for step in upward(0.0).take_while(|&step| step < steps) {
            let angle = step / steps * PI * 2.0;
            let px = cx + cos(angle) * radius;
            let py = cy + sin(angle) * radius * 0.8;
            let on_water =
                !px.is_nan() && !py.is_nan() && wet(px.floor() as i32, py.floor() as i32);
            if on_water {
                let under = canvas.get(px, py);
                canvas.set(px, py, mix(under, streak, (1.0 - age) * 0.55 * mood.rain));
            }
        }
    }
}

/// Runs after `grade`, in place of `rain` for scenes that snow.
pub fn snow(canvas: &mut Canvas, seconds: f64, mood: Mood) {
    if mood.rain <= 0.01 {
        return;
    }
    let width = canvas.width as f64;
    let height = canvas.height as f64;
    let flake = mix(0x9aa8c0, 0xf6f9ff, mood.daylight);
    let flakes = js_round(width * height / 70.0 * mood.rain);
    for index in upward(0.0).take_while(|&index| index < flakes) {
        let speed = 3.0 + hash(index) * 5.0;
        let fall = height + 4.0;
        let y = (seconds * speed + hash(index + 0.7) * fall) % fall - 2.0;
        let x = hash(index + 0.5) * width + sin(seconds * 0.9 + index) * 1.6;
        let under = canvas.get(x, y);
        canvas.set(x, y, mix(under, flake, 0.85 * mood.rain));
        if hash(index + 0.3) > 0.8 {
            let beside = canvas.get(x + 1.0, y);
            canvas.set(x + 1.0, y, mix(beside, flake, 0.45 * mood.rain));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::wallpaper::paint::hash;

    fn channels(color: u32) -> [u32; 3] {
        [(color >> 16) & 255, (color >> 8) & 255, color & 255]
    }

    fn mood(daylight: f64, rain: f64, warmth: f64) -> Mood {
        Mood {
            daylight,
            rain,
            warmth,
        }
    }

    /// Rain in the evening light, as the recorded wallpaper fixtures use it.
    pub(crate) const RAINY: Mood = Mood {
        daylight: 0.766_666_666_666_666_6,
        rain: 1.0,
        warmth: 0.466_666_666_666_666_7,
    };

    /// A canvas of hashed colours, as the recorded wallpaper fixtures build it.
    pub(crate) fn noisy(width: usize, height: usize) -> Canvas {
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
    pub(crate) fn checksum(pixels: &[u32]) -> u32 {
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
        grade(&mut canvas, mood(0.0, 0.0, 0.0));
        let [red, _, blue] = channels(canvas.get(0.0, 0.0));
        assert!(red < 0x80);
        assert!(blue > red);
    }

    #[test]
    fn lit_pixels_keep_their_colour_through_grading() {
        let mut canvas = Canvas::new(2, 1);
        canvas.fill(0xc0c0c0);
        canvas.light(1.0, 0.0, 0xfff3a0);
        grade(&mut canvas, mood(0.0, 0.0, 0.0));
        assert_eq!(canvas.get(1.0, 0.0), 0xfff3a0);
    }

    #[test]
    fn daylight_with_no_rain_leaves_pixels_as_drawn() {
        let mut canvas = Canvas::new(1, 1);
        canvas.fill(0x336699);
        grade(&mut canvas, mood(1.0, 0.0, 0.0));
        assert_eq!(canvas.get(0.0, 0.0), 0x336699);
    }

    #[test]
    fn snow_falls_only_when_the_mood_brings_weather() {
        let mut canvas = Canvas::new(40, 20);
        canvas.fill(0x203040);
        snow(&mut canvas, 3.0, mood(1.0, 0.0, 0.0));
        assert!(canvas.pixels.iter().all(|&pixel| pixel == 0x203040));
        snow(&mut canvas, 3.0, mood(1.0, 1.0, 0.0));
        let flakes: Vec<u32> = canvas
            .pixels
            .iter()
            .copied()
            .filter(|&pixel| pixel != 0x203040)
            .collect();
        assert!(flakes.len() > 5);
        assert!(
            flakes.iter().all(|&pixel| channels(pixel)[2] > 0x40),
            "flakes are pale"
        );
    }

    #[test]
    fn rain_rings_land_only_on_water() {
        let paint = |wet: Option<&dyn Fn(i32, i32) -> bool>| {
            let mut canvas = Canvas::new(80, 40);
            canvas.fill(0x203040);
            rain(&mut canvas, 2.5, mood(1.0, 1.0, 0.0), wet);
            canvas.pixels
        };
        assert_eq!(
            paint(Some(&|_, _| false)),
            paint(None),
            "no rings on dry land"
        );
        assert_ne!(paint(Some(&|_, _| true)), paint(None), "rings on water");
    }

    #[test]
    fn grading_matches_0_1_0() {
        let graded = |look: Mood| {
            let mut canvas = noisy(24, 12);
            canvas.light(3.0, 4.0, 0xfff3a0);
            grade(&mut canvas, look);
            checksum(&canvas.pixels)
        };
        assert_eq!(graded(mood(0.0, 0.0, 0.0)), 1_100_827_620);
        assert_eq!(graded(RAINY), 4_268_456_462);
        assert_eq!(graded(mood(0.3, 0.4, 0.9)), 2_990_756_761);
        assert_eq!(graded(mood(1.0, 0.0, 0.0)), 131_109_566);
    }

    #[test]
    fn rain_matches_0_1_0() {
        let rained = |seconds: f64, look: Mood, wet: Option<&dyn Fn(i32, i32) -> bool>| {
            let mut canvas = noisy(80, 40);
            rain(&mut canvas, seconds, look, wet);
            checksum(&canvas.pixels)
        };
        assert_eq!(rained(2.5, RAINY, None), 2_238_769_621);
        assert_eq!(rained(2.5, RAINY, Some(&|x, _| x < 40)), 3_079_087_885);
        assert_eq!(rained(2.5, RAINY, Some(&|_, _| true)), 2_612_075_401);
        let checkered = |x: i32, y: i32| (x + y) % 3 != 0;
        assert_eq!(
            rained(7.375, mood(0.2, 0.6, 0.0), Some(&checkered)),
            1_584_246_183
        );
    }

    #[test]
    fn snow_matches_0_1_0() {
        let snowed = |seconds: f64, look: Mood| {
            let mut canvas = noisy(40, 20);
            snow(&mut canvas, seconds, look);
            checksum(&canvas.pixels)
        };
        assert_eq!(snowed(3.0, RAINY), 1_278_683_301);
        assert_eq!(snowed(11.125, mood(0.1, 0.5, 0.0)), 1_686_069_137);
    }
}
