//! The sky the land scenes share: gradient, stars, sun, moon and clouds (`sky.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{hypot, sin};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::{Mood, darkness};
use crate::wallpaper::paint::{band, hash, through, upward};

type Gradient = [u32; 3];

const DAY: Gradient = [0x3f7fc6, 0x7fb3e0, 0xcfe6f2];
const DUSK: Gradient = [0x2b3a7a, 0xb46a8a, 0xf2a35e];
const NIGHT: Gradient = [0x050a1c, 0x0b1430, 0x1c2850];
const OVERCAST: Gradient = [0x6c7a88, 0x8a96a2, 0xa9b2ba];
const TONES: usize = 7;

fn at(gradient: Gradient, share: f64) -> u32 {
    if share < 0.5 {
        mix(gradient[0], gradient[1], share * 2.0)
    } else {
        mix(gradient[1], gradient[2], share * 2.0 - 1.0)
    }
}

/// The sky's colours from the top down for a mood. Night and rain are painted here, not graded, so the sky
/// can glow at dusk.
pub fn sky_tones(mood: Mood) -> [u32; TONES] {
    std::array::from_fn(|index| {
        let share = index as f64 / (TONES - 1) as f64;
        let lit = mix(at(NIGHT, share), at(DAY, share), mood.daylight);
        let warmed = mix(lit, at(DUSK, share), mood.warmth * 0.85);
        mix(
            warmed,
            mix(at(OVERCAST, share), at(NIGHT, share), 1.0 - mood.daylight),
            mood.rain * 0.7,
        )
    })
}

/// Paints the sky from row `top` down to row `horizon` as lit pixels, so grading leaves it alone.
pub fn draw_sky(canvas: &mut Canvas, top: f64, horizon: f64, mood: Mood) {
    let list = sky_tones(mood);
    let span = js_max(1.0, horizon - top);
    for y in upward(top).take_while(|&y| y < horizon) {
        for x in 0..canvas.width {
            let x = x as f64;
            canvas.light(x, y, band(&list, (y - top) / span, x, y, 1.4));
        }
    }
}

/// Stars come out after dusk and twinkle in steps, so few change from one frame to the next.
pub fn draw_stars(canvas: &mut Canvas, horizon: f64, seconds: f64, mood: Mood) {
    let dark = darkness(&mood, 0.45) * (1.0 - mood.rain);
    if dark <= 0.0 {
        return;
    }
    let width = canvas.width as f64;
    let count = js_round(width * horizon / 90.0);
    for index in (0..).map(f64::from).take_while(|&index| index < count) {
        let x = (hash(index + 0.21) * width).floor();
        let y = (hash(index + 0.43) * horizon * 0.85).floor();
        let glow =
            js_round((0.6 + 0.4 * sin(seconds * (0.5 + hash(index + 0.6)) + index)) * 3.0) / 3.0;
        let share = dark * glow * (0.4 + hash(index + 0.8) * 0.6);
        canvas.light(x, y, mix(canvas.get(x, y), 0xf4f6ff, share));
    }
}

/// The sun sinks toward the horizon on the right as the light fades; the moon shows on the left in the dark.
pub fn draw_sun_and_moon(canvas: &mut Canvas, horizon: f64, mood: Mood) {
    let width = canvas.width as f64;
    let radius = js_max(1.5, js_min(4.0, horizon / 6.0));
    let clear = 1.0 - mood.rain * 0.8;
    if mood.daylight > 0.05 {
        let y = horizon
            - 1.0
            - (horizon * 0.75 - radius) * js_max(0.0, mood.daylight - mood.warmth * 0.35);
        let sun = mix(0xfff3c4, 0xffb060, mood.warmth);
        light_disc(canvas, width * 0.78, y, radius, |under, _, _| {
            mix(under, sun, clear * js_min(1.0, mood.daylight * 3.0))
        });
    }
    let dark = darkness(&mood, 0.35);
    if dark > 0.0 {
        light_disc(
            canvas,
            width * 0.2,
            horizon * 0.28,
            radius * 0.8,
            |under, dx, dy| {
                let shade = if hypot(dx + radius * 0.45, dy - radius * 0.2) < radius * 0.7 {
                    0.35
                } else {
                    1.0
                };
                mix(under, 0xe8ecf6, dark * clear * shade)
            },
        );
    }
}

fn light_disc(
    canvas: &mut Canvas,
    cx: f64,
    cy: f64,
    radius: f64,
    mut paint: impl FnMut(u32, f64, f64) -> u32,
) {
    light_ellipse(
        canvas,
        cx,
        cy,
        radius,
        radius,
        |_, _, under, down, across| paint(under, across * radius, down * radius),
    );
}

/// An ellipse of lit pixels; `down` and `across` run from -1 to 1 over it.
pub fn light_ellipse(
    canvas: &mut Canvas,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    mut paint: impl FnMut(f64, f64, u32, f64, f64) -> u32,
) {
    for y in through((cy - ry).floor(), (cy + ry).ceil()) {
        for x in through((cx - rx).floor(), (cx + rx).ceil()) {
            let across = (x + 0.5 - cx) / rx;
            let down = (y + 0.5 - cy) / ry;
            if across * across + down * down <= 1.0 {
                let under = canvas.get(x, y);
                canvas.light(x, y, paint(x, y, under, down, across));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puff {
    pub dx: f64,
    pub dy: f64,
    pub rx: f64,
    pub ry: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cloud {
    pub x: f64,
    pub y: f64,
    pub speed: f64,
    pub puffs: Vec<Puff>,
}

/// Clouds whose middles sit between `from` and `to` of the height, as shares from the top.
pub fn plan_clouds(width: usize, height: usize, from: f64, to: f64) -> Vec<Cloud> {
    let (width, height) = (width as f64, height as f64);
    let count = js_max(2.0, js_round(width / 38.0)) as usize;
    (0..count)
        .map(|index| {
            let index = index as f64;
            let size = 2.0 + hash(index + 0.4) * 3.0;
            let puffs = (0..3 + (hash(index + 0.5) * 4.0).floor() as usize)
                .map(|puff| {
                    let seed = index * 9.0 + puff as f64;
                    Puff {
                        dx: (hash(seed + 0.6) - 0.5) * size * 5.0,
                        dy: (hash(seed + 0.7) - 0.5) * size * 0.8,
                        rx: size * (1.0 + hash(seed + 0.8)),
                        ry: size * (0.5 + hash(seed + 0.9) * 0.4),
                    }
                })
                .collect();
            Cloud {
                x: hash(index + 0.1) * (width + 60.0),
                y: (from + hash(index + 0.2) * (to - from)) * height,
                speed: 0.25 + hash(index + 0.3) * 0.5,
                puffs,
            }
        })
        .collect()
}

fn cloud_color(mood: Mood) -> [u32; 2] {
    let lit = mix(
        mix(0x2a3352, 0xf4f8fb, mood.daylight),
        0xf6c2a4,
        mood.warmth * 0.8,
    );
    let wet = mix(lit, mix(0x3a4250, 0x9aa3ad, mood.daylight), mood.rain * 0.8);
    [wet, mix(wet, sky_tones(mood)[2], 0.45)]
}

/// Clouds drift right and wrap around, lit like the sky so grading leaves them alone.
pub fn draw_clouds(canvas: &mut Canvas, clouds: &[Cloud], seconds: f64, mood: Mood) {
    let tones = cloud_color(mood);
    let span = canvas.width as f64 + 60.0;
    for cloud in clouds {
        let x = js_round(((cloud.x + seconds * cloud.speed) % span + span) % span) - 30.0;
        let y = js_round(cloud.y);
        for puff in &cloud.puffs {
            light_ellipse(
                canvas,
                x + puff.dx,
                y + puff.dy,
                puff.rx,
                puff.ry,
                |px, py, _, down, _| band(&tones, down * 0.5 + 0.5, px, py, 1.0),
            );
        }
    }
}
