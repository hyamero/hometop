//! Leaves, flowers, lights and shores the scenes share (`scenery.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, hypot, pow, sin};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{disc, fbm, hash};
use crate::wallpaper::swimmers::{Area, Point};
use std::f64::consts::PI;

/// Dark, mid, base and light.
pub type Tones4 = [u32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub notch: f64,
}

pub struct PadShadow {
    pub dx: f64,
    pub dy: f64,
    pub paint: fn(f64, f64, u32) -> u32,
}

pub fn draw_pad(canvas: &mut Canvas, pad: Pad, tones: Tones4, shadow: Option<&PadShadow>) {
    let [dark, mid, base, light] = tones;
    if let Some(shadow) = shadow {
        disc(
            canvas,
            pad.x + shadow.dx,
            pad.y + shadow.dy,
            pad.radius,
            |x, y, color, _, _| (shadow.paint)(x, y, color),
        );
    }
    disc(canvas, pad.x, pad.y, pad.radius, |_, _, color, dx, dy| {
        let distance = hypot(dx, dy);
        let turn = (((atan2(dy, dx) - pad.notch + PI * 3.0) % (PI * 2.0)) - PI).abs();
        if turn < 0.34 && distance > 0.7 {
            return color;
        }
        let lit = -(dx + dy) / (pad.radius * 1.41);
        if distance > pad.radius - 1.0 {
            return if lit > 0.15 { base } else { dark };
        }
        if lit > 0.32 {
            light
        } else if lit < -0.4 {
            mid
        } else {
            base
        }
    });
}

const PETALS: [(f64, f64); 4] = [(0.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

/// After dark the petals keep a little light, so they still read against the black water.
pub fn draw_blossom(canvas: &mut Canvas, x: f64, y: f64, big: bool, night: f64) {
    let petal = 0xf3f5ec;
    let shade = 0xc4cdbd;
    let glows = night > 0.3;
    let mut put = |px: f64, py: f64, color: u32| {
        if glows {
            canvas.light(px, py, mix(color, 0x5a6c96, 0.55));
        } else {
            canvas.set(px, py, color);
        }
    };
    for (dx, dy) in PETALS {
        let color = if dy > 0.0 || dx > 0.0 {
            mix(petal, shade, 0.4)
        } else {
            petal
        };
        put(x + dx, y + dy, color);
    }
    if big {
        for (dx, dy) in CORNERS {
            let color = if dx + dy > 0.0 {
                shade
            } else {
                mix(petal, shade, 0.3)
            };
            put(x + dx, y + dy, color);
        }
    }
    if glows {
        canvas.light(x, y, 0xffe08a);
    } else {
        canvas.set(x, y, 0xffd45a);
    }
}

pub fn draw_fireflies(canvas: &mut Canvas, seconds: f64, mood: Mood) {
    let dark = js_max(0.0, (0.6 - mood.daylight) / 0.6);
    if dark <= 0.0 {
        return;
    }
    let (width, height) = (canvas.width as f64, canvas.height as f64);
    for index in 0..9 {
        let index = f64::from(index);
        let blink = js_max(0.0, sin(seconds * 1.7 + index * 2.3)) * dark;
        if blink < 0.15 {
            continue;
        }
        let x = hash(index + 50.0) * width + sin(seconds * 0.35 + index * 2.0) * 5.0;
        let y = hash(index + 80.0) * height + cos(seconds * 0.28 + index) * 3.0;
        canvas.light(x, y, mix(0x1a2a20, 0xfff6a8, blink));
        canvas.light(x + 1.0, y, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
        canvas.light(x, y - 1.0, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
    }
}

pub struct ShoreShape {
    pub top: (f64, f64),
    pub bottom: (f64, f64),
    pub corner: f64,
}

/// A pond's banks, top and bottom, worked out once per size.
pub struct Shore {
    width: usize,
    height: f64,
    top: Vec<f64>,
    bottom: Vec<f64>,
    /// Where fish swim: the water band across the middle of the pond.
    pub area: Area,
}

impl Shore {
    /// The first water row and the first bank row below the water, per column.
    pub fn shore_at(&self, x: f64) -> Point {
        let column = js_max(0.0, js_min(self.width as f64 - 1.0, js_round(x)));
        if column.is_nan() {
            return (0.0, self.height);
        }
        let column = column as usize;
        (
            self.top.get(column).copied().unwrap_or(0.0),
            self.bottom.get(column).copied().unwrap_or(self.height),
        )
    }

    pub fn in_water(&self, x: f64, y: f64) -> bool {
        let (high, low) = self.shore_at(x);
        y >= high && y < low
    }
}

pub fn shoreline(width: usize, height: usize, seed: f64, shape: ShoreShape) -> Shore {
    let (w, h) = (width as f64, height as f64);
    let corner = |x: f64| pow(js_max(0.0, 1.0 - js_min(x, w - 1.0 - x) / 24.0), 2.0);
    let top: Vec<f64> = (0..width)
        .map(|x| {
            let x = x as f64;
            shape.top.0 + fbm(x * 0.07, 0.5, seed) * shape.top.1 + corner(x) * shape.corner
        })
        .collect();
    let bottom: Vec<f64> = (0..width)
        .map(|x| {
            let x = x as f64;
            h - (shape.bottom.0
                + fbm(x * 0.07, 3.5, seed + 1.0) * shape.bottom.1
                + corner(x) * shape.corner)
        })
        .collect();
    let from = js_round(w * 0.2);
    let to = js_max(from + 1.0, js_round(w * 0.8));
    let span = (from as usize).min(width)..(to as usize).min(width);
    let highest = top[span.clone()]
        .iter()
        .fold(f64::INFINITY, |low, &value| js_min(low, value));
    let lowest = bottom[span]
        .iter()
        .fold(f64::NEG_INFINITY, |high, &value| js_max(high, value));
    Shore {
        width,
        height: h,
        top,
        bottom,
        area: Area {
            x: 0.0,
            y: highest + 1.0,
            width: w,
            height: js_max(8.0, lowest - highest - 2.0),
        },
    }
}
