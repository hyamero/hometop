//! Gas panning under twinkling stars (`nebula.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{cos, pow, sin};
use crate::core::num::js_round;
use crate::wallpaper::canvas::{Canvas, LIT};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, clamp01, fbm, hash, noise, smoothstep, through};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::touches::Touches;
use std::f64::consts::PI;

const SPACE: [u32; 3] = [0x05071a, 0x080b22, 0x0b0e2a];
const GAS: [u32; 9] = [
    0x0b0e2a, 0x161437, 0x261a4d, 0x3d1f63, 0x5e2673, 0x8a347f, 0xbb5486, 0xe58a8c, 0xfac7a8,
];
const COOL_GAS: [u32; 5] = [0x0b0e2a, 0x0f1d3c, 0x14324f, 0x1b4d62, 0x2a6f78];
const STAR_TINTS: [u32; 4] = [0xffffff, 0xcfe0ff, 0xfff0d0, 0xffd7c2];
/// Pixels the gas pans across, there and back, over `PAN_SECONDS`.
const PAN: usize = 24;
const PAN_SECONDS: f64 = 1800.0;
const FLARE_SECONDS: f64 = 1.6;
const METEOR_EVERY: f64 = 23.0;
const METEOR_SECONDS: f64 = 0.7;

struct Star {
    x: f64,
    y: f64,
    tint: u32,
    rate: f64,
    phase: f64,
    big: bool,
}

struct Layout {
    width: usize,
    height: usize,
    sky: Vec<u32>,
    stars: Vec<Star>,
}

fn plan(width: usize, height: usize) -> Layout {
    let wide = width + PAN;
    let (w, h, wide_f) = (width as f64, height as f64, wide as f64);
    let mut sky = vec![0; wide * height];
    let scale = 1.0 / f64::max(28.0, f64::min(wide_f, h * 2.4) * 0.38);
    for y in 0..height {
        let yf = y as f64;
        for x in 0..wide {
            let xf = x as f64;
            let u = xf * scale;
            let v = yf * scale * 1.9;
            let warp_x = fbm(u * 0.7 + 3.1, v * 0.7, 5.0) - 0.5;
            let warp_y = fbm(u * 0.7, v * 0.7 + 8.4, 6.0) - 0.5;
            let river = clamp01(
                1.0 - (yf / h - 0.5 - (xf / wide_f - 0.5) * 0.5 - warp_y * 0.9).abs() * 2.4,
            );
            let body = fbm(u + warp_x * 2.4, v + warp_y * 2.4, 7.0);
            let strands =
                1.0 - (fbm(u * 2.6 + warp_x * 4.0, v * 2.6 + warp_y * 4.0, 9.0) - 0.5).abs() * 2.0;
            let fine = noise(u * 7.0 + warp_y * 3.0, v * 7.0, 17.0);
            let dust = smoothstep((fbm(u * 2.1 + warp_y * 3.0, v * 2.1, 11.0) - 0.56) * 6.0);
            let warm = clamp01(
                (body * river * 1.5 - 0.22) * 1.9 * (0.55 + pow(strands, 3.0) * 0.8)
                    + (fine - 0.5) * 0.12,
            ) * (1.0 - dust * 0.9);
            let cool = clamp01(
                (fbm(u * 0.9 + 9.0, v * 0.9 + warp_x * 2.0, 13.0) - 0.45)
                    * 1.8
                    * (0.6 + strands * 0.5),
            ) * (1.0 - warm * 1.6)
                * (1.0 - dust * 0.6);
            let mut color = band(&SPACE, noise(u * 3.0, v * 3.0, 2.0), xf, yf, 1.0);
            if cool > 0.05 {
                color = band(&COOL_GAS, cool, xf, yf, 1.2);
            }
            if warm > 0.05 {
                color = band(&GAS, warm, xf, yf, 1.2);
            }
            if hash(xf * 0.731 + yf * 17.13) > 0.992 {
                color = mix(color, 0x9aa4c8, 0.35 + hash(xf + yf * 3.1) * 0.4);
            }
            sky[y * wide + x] = color | LIT;
        }
    }
    let count = f64::max(3.0, js_round(w * h / 160.0)) as usize;
    let stars = (0..count)
        .map(|index| {
            let index = index as f64;
            Star {
                x: (hash(index + 0.11) * w).floor(),
                y: (hash(index + 0.37) * h).floor(),
                tint: STAR_TINTS[(hash(index + 0.53) * STAR_TINTS.len() as f64).floor() as usize],
                rate: 0.4 + hash(index + 0.71) * 1.6,
                phase: hash(index + 0.89) * PI * 2.0,
                big: hash(index + 0.97) > 0.93,
            }
        })
        .collect();
    Layout {
        width,
        height,
        sky,
        stars,
    }
}

/// Stars only step between a few brightnesses, so most frames leave most of them where they were.
fn twinkle(star: &Star, seconds: f64) -> f64 {
    js_round((0.55 + 0.45 * sin(seconds * star.rate + star.phase)) * 3.0) / 3.0
}

fn draw_star(canvas: &mut Canvas, star: &Star, seconds: f64) {
    let glow = twinkle(star, seconds);
    let under = canvas.get(star.x, star.y);
    canvas.light(star.x, star.y, mix(under, star.tint, 0.35 + glow * 0.65));
    if !star.big {
        return;
    }
    let arm = mix(under, star.tint, glow * 0.45);
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let (x, y) = (star.x + dx, star.y + dy);
        canvas.light(x, y, mix(canvas.get(x, y), arm, 0.8));
    }
}

fn draw_flare(canvas: &mut Canvas, x: f64, y: f64, age: f64) {
    let life = 1.0 - age / FLARE_SECONDS;
    let reach = 2.0 + smoothstep(age / 0.35) * 6.0;
    let core = smoothstep(life * 1.4);
    for step in through(-reach.ceil(), reach.ceil()) {
        let fade = core * pow(1.0 - step.abs() / (reach + 1.0), 1.5);
        canvas.light(x + step, y, mix(canvas.get(x + step, y), 0xfff4e6, fade));
        let down = y + step * 0.5;
        canvas.light(x, down, mix(canvas.get(x, down), 0xfff4e6, fade));
    }
    let ring = 1.5 + (age / FLARE_SECONDS) * 9.0;
    for step in 0..28 {
        let angle = (f64::from(step) / 28.0) * PI * 2.0;
        let px = x + cos(angle) * ring;
        let py = y + sin(angle) * ring * 0.5;
        canvas.light(px, py, mix(canvas.get(px, py), 0xf6b9a4, life * 0.6));
    }
}

fn draw_meteor(canvas: &mut Canvas, seconds: f64) {
    let round = (seconds / METEOR_EVERY).floor();
    let age = seconds - round * METEOR_EVERY - hash(round + 0.3) * (METEOR_EVERY - METEOR_SECONDS);
    if age < 0.0 || age > METEOR_SECONDS {
        return;
    }
    let (width, height) = (canvas.width as f64, canvas.height as f64);
    let share = age / METEOR_SECONDS;
    let start_x = hash(round + 0.5) * width * 0.7 + width * 0.2;
    let start_y = hash(round + 0.7) * height * 0.4;
    let length = f64::max(8.0, width * 0.18);
    let head_x = start_x - share * length;
    let head_y = start_y + share * length * 0.35;
    for trail in 0..7 {
        let trail = f64::from(trail);
        let fade = (1.0 - trail / 7.0) * (1.0 - share * 0.5);
        let px = head_x + trail * 1.2;
        let py = head_y - trail * 0.42;
        canvas.light(px, py, mix(canvas.get(px, py), 0xffffff, fade));
    }
}

/// Gas worked out once per size, panning a pixel at a time, under twinkling stars. A click flares a star.
pub struct Nebula {
    layout: Option<Layout>,
    flares: Touches,
}

pub fn create() -> Box<dyn Scene> {
    Box::new(Nebula {
        layout: None,
        flares: Touches::new(FLARE_SECONDS),
    })
}

impl Scene for Nebula {
    fn id(&self) -> &str {
        "nebula"
    }

    fn name(&self) -> &str {
        "Nebula"
    }

    fn water(&self) -> bool {
        false
    }

    fn snows(&self) -> bool {
        false
    }

    fn touches(&self) -> bool {
        true
    }

    fn touch(&mut self, x: i32, y: i32) {
        self.flares.add(f64::from(x), f64::from(y));
    }

    fn busy(&self) -> bool {
        self.flares.busy()
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, _mood: Mood) {
        let stale = self
            .layout
            .as_ref()
            .is_none_or(|layout| layout.width != canvas.width || layout.height != canvas.height);
        if stale {
            self.layout = Some(plan(canvas.width, canvas.height));
        }
        let Some(layout) = &self.layout else { return };
        let (width, height) = (layout.width, layout.height);
        let wide = width + PAN;
        let pan = PAN as f64;
        let offset = js_round(((1.0 - cos((seconds / PAN_SECONDS) * PI * 2.0)) / 2.0) * pan);
        if !offset.is_nan() {
            let offset = offset as usize;
            for y in 0..height {
                let from = y * wide + offset;
                canvas.pixels[y * width..(y + 1) * width]
                    .copy_from_slice(&layout.sky[from..from + width]);
            }
        }
        for star in &layout.stars {
            draw_star(canvas, star, seconds);
        }
        draw_meteor(canvas, seconds);
        for flare in self.flares.at(seconds) {
            draw_flare(canvas, flare.x, flare.y, flare.age);
        }
    }
}
