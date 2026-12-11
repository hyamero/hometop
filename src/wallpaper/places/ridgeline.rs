//! Mountain ranges under a sky that follows the clock (`ridgeline.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{pow, sin};
use crate::core::num::{js_max, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, clamp01, fbm, hash, noise};
use crate::wallpaper::places::sky::{
    Cloud, draw_clouds, draw_sky, draw_stars, draw_sun_and_moon, plan_clouds,
};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::touches::Touches;

struct Range {
    top: f64,
    rise: f64,
    scale: f64,
    /// Lit, shade and haze.
    tones: [u32; 3],
    snow: Option<u32>,
    trees: bool,
}

const RANGES: [Range; 4] = [
    Range {
        top: 0.5,
        rise: 0.3,
        scale: 0.016,
        tones: [0xaab9d8, 0x8f9fc4, 0xc6d2e8],
        snow: Some(0xf2f6fb),
        trees: false,
    },
    Range {
        top: 0.64,
        rise: 0.22,
        scale: 0.028,
        tones: [0x6a7fa6, 0x55678f, 0x8fa2c4],
        snow: None,
        trees: false,
    },
    Range {
        top: 0.76,
        rise: 0.14,
        scale: 0.05,
        tones: [0x4b6b6c, 0x3b5759, 0x6f8c8c],
        snow: None,
        trees: true,
    },
    Range {
        top: 0.88,
        rise: 0.09,
        scale: 0.08,
        tones: [0x335a3f, 0x264a33, 0x46704e],
        snow: None,
        trees: true,
    },
];
const PINE: [u32; 2] = [0x1d3a2a, 0x16301f];
const FLIGHT: f64 = 4.0;
const FLOCK_EVERY: f64 = 41.0;
const SKY: u32 = 0;

struct Layout {
    width: usize,
    height: usize,
    horizon: f64,
    land: Vec<u32>,
    clouds: Vec<Cloud>,
}

fn ridge_height(range: &Range, index: f64, x: f64, height: f64) -> f64 {
    let peaks = 1.0 - (fbm(x * range.scale, index * 7.3, 30.0 + index) - 0.5).abs() * 2.0;
    js_round(
        height * (range.top - range.rise * pow(peaks, 2.2))
            + (noise(x * 0.25, index, 40.0) - 0.5) * 0.8,
    )
}

fn plan(width: usize, height: usize) -> Layout {
    let h = height as f64;
    let mut land = vec![SKY; width * height];
    for (at, range) in RANGES.iter().enumerate() {
        let index = at as f64;
        let tops: Vec<f64> = (0..width + 4)
            .map(|x| ridge_height(range, index, x as f64 - 1.0, h))
            .collect();
        for x in 0..width {
            let top = tops[x + 1];
            let facing = tops[x + 3] - tops[x.saturating_sub(1)];
            let depth = h * range.rise * 1.3;
            let xf = x as f64;
            let first = js_max(0.0, top);
            for y in (first as usize)..height {
                let yf = y as f64;
                let below = (yf - top) / depth;
                let lit = facing > 0.0 || (facing == 0.0 && hash(xf + yf * 0.37 + index) > 0.5);
                let near = if lit { range.tones[0] } else { range.tones[1] };
                let mut color = band(
                    &[near, range.tones[2]],
                    clamp01((below - 0.4) * 2.2),
                    xf,
                    yf,
                    1.0,
                );
                if let Some(snow) = range.snow
                    && yf - top < 3.0 + noise(xf * 0.3, index, 50.0) * 3.0
                    && top < h * (range.top - range.rise * 0.7)
                {
                    color = if lit {
                        snow
                    } else {
                        mix(snow, range.tones[1], 0.35)
                    };
                }
                land[y * width + x] = color;
            }
        }
        if range.trees {
            plant_trees(&mut land, width, height, &tops, index);
        }
    }
    let horizon = js_max(1.0, js_round(h * (RANGES[0].top + 0.02)));
    let clouds = plan_clouds(width, height, 0.06, 0.22);
    Layout {
        width,
        height,
        horizon,
        land,
        clouds,
    }
}

fn plant_trees(land: &mut [u32], width: usize, height: usize, tops: &[f64], index: f64) {
    let mut x = 0;
    while x < width {
        let xf = x as f64;
        let base = tops[x + 1] + 1.0;
        let reach = if index == 3.0 { 5.0 } else { 3.0 };
        let tall = 2.0 + (hash(xf * 3.1 + index) * reach).floor();
        let mut step = 0.0;
        while step < tall {
            let half = ((step / tall) * 1.6).floor();
            let mut dx = -half;
            while dx <= half {
                let px = xf + dx;
                let py = base - tall + step;
                if px >= 0.0 && px < width as f64 && py >= 0.0 && py < height as f64 {
                    land[py as usize * width + px as usize] =
                        if dx > 0.0 { PINE[1] } else { PINE[0] };
                }
                dx += 1.0;
            }
            step += 1.0;
        }
        x += 2 + (hash(xf * 1.7 + index) * 3.0).floor() as usize;
    }
}

fn draw_bird(canvas: &mut Canvas, x: f64, y: f64, flap: bool, color: u32) {
    canvas.set(x, y, color);
    let wing = if flap { y - 1.0 } else { y };
    canvas.set(x - 1.0, wing, color);
    canvas.set(x + 1.0, wing, color);
}

fn draw_flight(canvas: &mut Canvas, x: f64, y: f64, age: f64, color: u32) {
    for bird in 0..3 {
        let bird = f64::from(bird);
        let lag = bird * 0.18;
        if age < lag {
            continue;
        }
        let time = age - lag;
        let flap = (time * 7.0 + bird).floor() % 2.0 == 0.0;
        draw_bird(
            canvas,
            js_round(x + bird * 2.0 + time * 14.0),
            js_round(y - bird + -time * 7.0 + sin(time * 5.0 + bird) * 0.6),
            flap,
            color,
        );
    }
}

/// Ranges worked out once per size under a sky that follows the clock, with drifting clouds. A click puts up
/// birds.
pub struct Ridgeline {
    layout: Option<Layout>,
    birds: Touches,
}

pub fn create() -> Box<dyn Scene> {
    Box::new(Ridgeline {
        layout: None,
        birds: Touches::new(FLIGHT),
    })
}

impl Scene for Ridgeline {
    fn id(&self) -> &str {
        "ridgeline"
    }

    fn name(&self) -> &str {
        "Ridgeline"
    }

    fn water(&self) -> bool {
        false
    }

    fn snows(&self) -> bool {
        true
    }

    fn touches(&self) -> bool {
        true
    }

    fn touch(&mut self, x: i32, y: i32) {
        self.birds.add(f64::from(x), f64::from(y));
    }

    fn busy(&self) -> bool {
        self.birds.busy()
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood) {
        let stale = self
            .layout
            .as_ref()
            .is_none_or(|layout| layout.width != canvas.width || layout.height != canvas.height);
        if stale {
            self.layout = Some(plan(canvas.width, canvas.height));
        }
        let Some(layout) = &self.layout else { return };
        let horizon = layout.horizon;
        draw_sky(canvas, 0.0, horizon, mood);
        draw_stars(canvas, horizon, seconds, mood);
        draw_sun_and_moon(canvas, horizon, mood);
        draw_clouds(canvas, &layout.clouds, seconds, mood);
        for (pixel, &ground) in canvas.pixels.iter_mut().zip(&layout.land) {
            if ground != SKY {
                *pixel = ground;
            }
        }
        let ink = mix(0x10141c, 0x2a3140, mood.daylight);
        let width = canvas.width as f64;
        let round = (seconds / FLOCK_EVERY).floor();
        let flock_age = seconds - round * FLOCK_EVERY - 6.0;
        if (0.0..FLIGHT).contains(&flock_age) {
            draw_flight(
                canvas,
                js_round(hash(round + 0.2) * width * 0.5),
                js_round(horizon * (0.5 + hash(round + 0.4) * 0.4)),
                flock_age,
                ink,
            );
        }
        for touch in self.birds.at(seconds) {
            draw_flight(canvas, touch.x, touch.y, touch.age, ink);
        }
    }
}
