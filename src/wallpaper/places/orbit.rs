//! A planet's lit edge and a sunrise over it (`orbit.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, exp, hypot, pow, sin, sqrt};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::{Canvas, LIT};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, clamp01, hash, noise, through};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::touches::Touches;

const SPACE: u32 = 0x0b0a12;
const SKY: [u32; 7] = [
    SPACE, 0x1a1238, 0x2c1a6e, 0x4a33b8, 0x8c7ae0, 0xcfc4f4, 0xf6f1fb,
];
const RIM: [u32; 6] = [0x0c0b10, 0x1c100d, 0x3d1d12, 0x73391b, 0xb86a3a, 0xe9c4a0];
const RAYS: [u32; 5] = [0x3a1a10, 0x6b3518, 0xa8622f, 0xd9a070, 0xf6e2c8];
const PULSE_SECONDS: f64 = 2.4;
const PULSE_SPEED: f64 = 46.0;

struct Layout {
    width: usize,
    height: usize,
    base: Vec<u32>,
    /// The planet's centre and radius, and the sun sitting on its edge.
    cx: f64,
    cy: f64,
    radius: f64,
    sun_x: f64,
    sun_y: f64,
    reach: f64,
}

fn plan(width: usize, height: usize) -> Layout {
    let (w, h) = (width as f64, height as f64);
    let radius = js_max(w * 1.15, h * 3.0);
    let cx = w * 0.58;
    let cy = h * 0.6 + radius;
    let sun_x = w * 0.28;
    let sun_y = cy - sqrt(js_max(0.0, radius * radius - pow(sun_x - cx, 2.0)));
    let thick = js_max(2.0, h * 0.09);
    let reach = js_max(6.0, js_min(w * 0.2, h * 0.75));
    let mut base = vec![0; width * height];
    for y in 0..height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let edge = hypot(xf + 0.5 - cx, yf + 0.5 - cy) - radius;
            let near = exp(-(xf - sun_x).abs() / (w * 0.55));
            let mut color;
            if edge > 0.0 {
                let glow = exp(-edge / thick) * (0.62 + 0.38 * near)
                    + (noise(xf * 0.3, yf * 0.3, 90.0) - 0.5) * 0.06;
                color = band(&SKY, glow, xf, yf, 1.1);
                if glow < 0.08 && hash(xf * 0.917 + yf * 13.7) > 0.988 {
                    color = mix(SPACE, 0xc8c8e0, 0.3 + hash(xf + yf * 2.3) * 0.5);
                }
            } else {
                color = band(
                    &RIM,
                    exp(edge / (thick * 0.22)) * (0.5 + 0.5 * near),
                    xf,
                    yf,
                    1.0,
                );
            }
            let core = exp(-hypot(xf + 0.5 - sun_x, (yf + 0.5 - sun_y) * 1.4) / (reach * 0.16));
            if core > 0.04 {
                color = mix(color, 0xfff8ee, clamp01(core * 1.6));
            }
            base[y * width + x] = color | LIT;
        }
    }
    Layout {
        width,
        height,
        base,
        cx,
        cy,
        radius,
        sun_x,
        sun_y,
        reach,
    }
}

/// Rays step between a few strengths, so a slow turn rewrites only the cells at their edges.
fn draw_rays(canvas: &mut Canvas, layout: &Layout, seconds: f64) {
    let Layout {
        sun_x,
        sun_y,
        reach,
        ..
    } = *layout;
    let turn = seconds * 0.035;
    let bottom = js_min(canvas.height as f64, (sun_y + reach).ceil());
    let right = js_min(canvas.width as f64, (sun_x + reach).ceil());
    for y in through(js_max(0.0, (sun_y - reach).floor()), bottom - 1.0) {
        for x in through(js_max(0.0, (sun_x - reach).floor()), right - 1.0) {
            let dx = x + 0.5 - sun_x;
            let dy = y + 0.5 - sun_y;
            let distance = hypot(dx, dy) / reach;
            if distance >= 1.0 {
                continue;
            }
            let angle = atan2(dy, dx);
            let spokes = pow(
                0.5 + 0.5 * cos(angle * 11.0 + turn + noise(angle * 3.0, 0.0, 91.0) * 2.0),
                1.5,
            );
            let fine = pow(0.5 + 0.5 * cos(angle * 27.0 - turn * 1.7), 3.0);
            let halo = pow(1.0 - distance, 2.2);
            let strength = js_round(
                (halo * 0.55 + (spokes * 0.6 + fine * 0.25) * pow(1.0 - distance, 1.4)) * 5.0,
            ) / 5.0;
            if strength < 0.1 {
                continue;
            }
            let ray = band(&RAYS, strength, x, y, 0.8);
            canvas.light(x, y, mix(canvas.get(x, y), ray, js_min(0.85, strength)));
        }
    }
}

/// Two glints run along the planet's edge away from where it was clicked.
fn draw_pulse(canvas: &mut Canvas, layout: &Layout, x: f64, y: f64, age: f64) {
    let Layout { cx, cy, radius, .. } = *layout;
    let start = atan2(y - cy, x - cx);
    let fade = 1.0 - age / PULSE_SECONDS;
    for side in [-1.0, 1.0] {
        for trail in 0..8 {
            let trail = f64::from(trail);
            let angle = start + (side * (age * PULSE_SPEED - trail * 1.2)) / radius;
            let px = cx + cos(angle) * (radius + 1.0);
            let py = cy + sin(angle) * (radius + 1.0);
            canvas.light(
                px,
                py,
                mix(canvas.get(px, py), 0xffffff, fade * (1.0 - trail / 8.0)),
            );
        }
    }
}

/// A planet's lit edge and a sunrise over it, worked out once per size, with the rays turning slowly. A click
/// sends glints along the edge.
pub struct Orbit {
    layout: Option<Layout>,
    pulses: Touches,
}

pub fn create() -> Box<dyn Scene> {
    Box::new(Orbit {
        layout: None,
        pulses: Touches::new(PULSE_SECONDS),
    })
}

impl Scene for Orbit {
    fn id(&self) -> &str {
        "orbit"
    }

    fn name(&self) -> &str {
        "Orbit"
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
        self.pulses.add(f64::from(x), f64::from(y));
    }

    fn busy(&self) -> bool {
        self.pulses.busy()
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
        canvas.pixels.copy_from_slice(&layout.base);
        draw_rays(canvas, layout, seconds);
        for pulse in self.pulses.at(seconds) {
            draw_pulse(canvas, layout, pulse.x, pulse.y, pulse.age);
        }
    }
}
