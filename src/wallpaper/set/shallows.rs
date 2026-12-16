//! The koi pond on the fine canvas: the Shallows board's clear shallows, drawn as that board draws
//! it, one canvas pixel per wallpaper pixel. Sand with pebbles and weeds deepens to teal and blue
//! towards the top right under a moving net of light, three koi roam it with shadows that fall
//! farther the deeper the water, and a dry, grassy shore fills the lower left.

use super::hash1 as hash;
use crate::core::jsmath::{atan2, cos, hypot, sin};
use crate::core::num::js_round;
use std::f64::consts::PI;

/// Set on a pixel that the grade leaves alone, as a firefly is.
const LIT: u32 = 0x100_0000;
const COLOR: u32 = 0xff_ffff;

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn mix(from: u32, to: u32, share: f64) -> u32 {
    let s = clamp01(share);
    let channel = |shift: u32| {
        let a = f64::from((from >> shift) & 255);
        let b = f64::from((to >> shift) & 255);
        (js_round(a + (b - a) * s) as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn fbm(x: f64, y: f64, seed: f64) -> f64 {
    super::noise(x, y, seed) * 0.65 + super::noise(x * 2.1 + 5.3, y * 2.1 + 1.7, seed + 1.0) * 0.35
}

const BAYER: [f64; 16] = [
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
];

fn band(tones: &[u32], value: f64, x: usize, y: usize, spread: f64) -> u32 {
    let threshold = (BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16.0 - 0.5;
    let last = (tones.len() - 1) as f64;
    let index = js_round(clamp01(value) * last + threshold * spread).clamp(0.0, last);
    tones[index as usize]
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Canvas {
        Canvas {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    fn index(&self, x: f64, y: f64) -> Option<usize> {
        let (column, row) = (x.floor(), y.floor());
        let inside =
            column >= 0.0 && row >= 0.0 && column < self.width as f64 && row < self.height as f64;
        inside.then(|| row as usize * self.width + column as usize)
    }

    fn get(&self, x: f64, y: f64) -> u32 {
        self.index(x, y).map_or(0, |at| self.pixels[at] & COLOR)
    }

    fn set(&mut self, x: f64, y: f64, color: u32) {
        if let Some(at) = self.index(x, y) {
            self.pixels[at] = color & COLOR;
        }
    }

    fn light(&mut self, x: f64, y: f64, color: u32) {
        if let Some(at) = self.index(x, y) {
            self.pixels[at] = (color & COLOR) | LIT;
        }
    }

    /// Repaints every pixel inside the circle with what `paint` makes of it, given the colour
    /// below and its offset from the centre.
    fn disc(&mut self, cx: f64, cy: f64, r: f64, paint: impl Fn(u32, f64, f64) -> u32) {
        let mut y = (cy - r).floor();
        while y <= (cy + r).ceil() {
            let mut x = (cx - r).floor();
            while x <= (cx + r).ceil() {
                let (dx, dy) = (x + 0.5 - cx, y + 0.5 - cy);
                if dx * dx + dy * dy <= r * r {
                    let below = self.get(x, y);
                    self.set(x, y, paint(below, dx, dy));
                }
                x += 1.0;
            }
            y += 1.0;
        }
    }

    fn ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, paint: impl Fn(f64, f64) -> u32) {
        let mut y = (cy - ry).floor();
        while y <= (cy + ry).ceil() {
            let mut x = (cx - rx).floor();
            while x <= (cx + rx).ceil() {
                let (nx, ny) = ((x + 0.5 - cx) / rx, (y + 0.5 - cy) / ry);
                if nx * nx + ny * ny <= 1.0 {
                    self.set(x, y, paint(nx, ny));
                }
                x += 1.0;
            }
            y += 1.0;
        }
    }
}

/// How deep the water is at each pixel, below zero on the shore, and the things placed by it.
struct Layout {
    width: usize,
    height: usize,
    depth: Vec<f32>,
    pebbles: Vec<Pebble>,
    weeds: Vec<Weed>,
    pads: Vec<Pad>,
    tufts: Vec<Tuft>,
    swim: Swim,
}

struct Pebble {
    x: f64,
    y: f64,
    rx: f64,
    ry: f64,
    color: u32,
}

struct Weed {
    x: f64,
    y: f64,
    seed: f64,
    blades: usize,
}

struct Pad {
    x: f64,
    y: f64,
    radius: f64,
    notch: f64,
}

struct Tuft {
    x: f64,
    y: f64,
    seed: f64,
}

/// The box the koi roam.
#[derive(Clone, Copy)]
struct Swim {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Layout {
    fn plan(width: usize, height: usize) -> Layout {
        let (w, h) = (width as f64, height as f64);
        let mut depth = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (x, y) = (x as f64, y as f64);
                let rough = (fbm(x * 0.045, y * 0.1, 31.0) - 0.5) * 0.45;
                depth.push(((x / w) * 0.85 + (1.0 - y / h) * 0.75 - 0.42 + rough) as f32);
            }
        }
        let mut layout = Layout {
            width,
            height,
            depth,
            pebbles: Vec::new(),
            weeds: Vec::new(),
            pads: Vec::new(),
            tufts: Vec::new(),
            swim: Swim {
                x: w * 0.3,
                y: 0.0,
                width: w * 0.7,
                height: h * 0.85,
            },
        };
        let colors = [0x8a877c, 0x6c675b, 0xa69c86, 0x7a8784, 0x9a7f68];
        let mut index = 0;
        while (layout.pebbles.len() as f64) < (w * h) / 55.0 && index < 4000 {
            let i = f64::from(index);
            let (x, y) = (hash(i + 1.3) * w, hash(i + 2.9) * h);
            if hash(i + 4.1) >= layout.at(x, y) * 1.1 {
                layout.pebbles.push(Pebble {
                    x,
                    y,
                    rx: 0.8 + hash(i + 5.5) * 1.3,
                    ry: 0.6 + hash(i + 6.7) * 0.8,
                    color: colors[index as usize % colors.len()],
                });
            }
            index += 1;
        }
        let mut index = 0;
        while (layout.weeds.len() as f64) < js_round(w / 16.0) && index < 400 {
            let i = f64::from(index);
            let (x, y) = (hash(i + 71.0) * w, hash(i + 73.0) * h);
            let d = layout.at(x, y);
            if (0.25..=0.75).contains(&d) {
                layout.weeds.push(Weed {
                    x,
                    y,
                    seed: i,
                    blades: 3 + (hash(i + 75.0) * 3.0).floor() as usize,
                });
            }
            index += 1;
        }
        let mut index = 0;
        while (layout.pads.len() as f64) < js_round(w / 30.0).max(3.0) && index < 400 {
            let i = f64::from(index);
            let (x, y) = (hash(i + 91.0) * w, hash(i + 93.0) * h);
            let crowded = layout.pads.iter().any(|p| hypot(p.x - x, p.y - y) < 12.0);
            if layout.at(x, y) >= 0.3 && !crowded {
                layout.pads.push(Pad {
                    x,
                    y,
                    radius: 2.4 + hash(i + 95.0) * 2.6,
                    notch: hash(i + 97.0) * PI * 2.0,
                });
            }
            index += 1;
        }
        let mut index = 0;
        while index < 400 && (layout.tufts.len() as f64) < js_round(w / 12.0) {
            let i = f64::from(index);
            let (x, y) = (hash(i + 111.0) * w, hash(i + 113.0) * h);
            if layout.at(x, y) <= -0.08 {
                layout.tufts.push(Tuft { x, y, seed: i });
            }
            index += 1;
        }
        layout
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        let row = js_round(y).clamp(0.0, (self.height - 1) as f64) as usize;
        let column = js_round(x).clamp(0.0, (self.width - 1) as f64) as usize;
        f64::from(self.depth[row * self.width + column])
    }

    fn pixel_depth(&self, x: usize, y: usize) -> f64 {
        f64::from(self.depth[y * self.width + x])
    }
}

const SHADE: u32 = 0x0a1410;
const DEEP_WATER: u32 = 0x0a2f45;

/// How far a shadow falls from what casts it at (`x`, `y`): farther the deeper the water.
fn shadow_offset(layout: &Layout, x: f64, y: f64) -> (f64, f64) {
    let d = layout.at(x, y).max(0.0);
    (1.0 + d * 7.0, 1.0 + d * 5.0)
}

/// How much bluer something at (`x`, `y`) looks, `deep` below the surface.
fn sinking(layout: &Layout, x: f64, y: f64, deep: f64) -> f64 {
    (layout.at(x, y).max(0.0) * 0.2).min(0.2) + deep * 0.15
}

fn under(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    const SAND: [u32; 4] = [0x8f7a52, 0xa68f63, 0xbca476, 0xd2bb8a];
    let (width, height) = (canvas.width, canvas.height);
    for y in 0..height {
        for x in 0..width {
            let (fx, fy) = (x as f64, y as f64);
            let grain = fbm(fx * 0.3, fy * 0.6, 17.0) * 0.7 + hash(fx * 1.7 + fy * 3.1) * 0.3;
            canvas.pixels[y * width + x] = band(&SAND, grain, x, y, 0.9);
        }
    }
    for pebble in &layout.pebbles {
        canvas.ellipse(pebble.x, pebble.y, pebble.rx, pebble.ry, |nx, ny| {
            let lit = -nx * 0.6 - ny * 0.8;
            if lit > 0.35 {
                mix(pebble.color, 0xffffff, 0.25)
            } else if lit < -0.35 {
                mix(pebble.color, 0x000000, 0.3)
            } else {
                pebble.color
            }
        });
    }
    for weed in &layout.weeds {
        for blade in 0..weed.blades {
            let blade = blade as f64;
            let length = 6.0 + hash(weed.seed * 7.0 + blade) * 7.0;
            let lean = hash(weed.seed * 3.0 + blade) * 1.2 - 0.6;
            let mut step = 0.0;
            while step <= length {
                let sway =
                    sin(seconds * 0.8 - step * 0.35 + weed.seed + blade) * (step / length) * 1.6;
                canvas.set(
                    weed.x + lean * step * 0.4 + sway + blade * 0.8,
                    weed.y - step * 0.5,
                    mix(0x2e6a34, 0x5fa64a, step / length),
                );
                step += 0.5;
            }
        }
    }
    let t = seconds * 0.9;
    for y in 0..height {
        for x in 0..width {
            let d = layout.pixel_depth(x, y);
            if d < 0.0 {
                continue;
            }
            let (fx, fy) = (x as f64, y as f64);
            let ripple = (sin(fx * 0.33 + t + sin(fy * 0.29 + t * 0.6) * 1.7)
                + sin(fy * 0.47 - t * 0.7 + sin(fx * 0.19 - t * 0.4) * 1.4))
            .abs();
            if ripple < 0.3 {
                let at = y * width + x;
                canvas.pixels[at] = mix(
                    canvas.pixels[at] & COLOR,
                    0xfff6d6,
                    0.6 * (1.0 - d.min(1.0)),
                );
            }
        }
    }
    for pad in &layout.pads {
        let d = layout.at(pad.x, pad.y).max(0.0);
        canvas.disc(
            pad.x + 1.0 + d * 6.0,
            pad.y + 1.0 + d * 4.0,
            pad.radius,
            |below, _, _| mix(below, SHADE, 0.5),
        );
    }
}

fn veil(canvas: &mut Canvas, layout: &Layout) {
    for (at, pixel) in canvas.pixels.iter_mut().enumerate() {
        let d = f64::from(layout.depth[at]);
        if d < 0.0 {
            continue;
        }
        let water = mix(0x3fa89a, DEEP_WATER, (d * 1.1).min(1.0));
        *pixel = mix(*pixel & COLOR, water, 0.12 + d.min(1.0) * 0.85);
    }
}

fn draw_pad(canvas: &mut Canvas, pad: &Pad, x: f64) {
    const DARK: u32 = 0x1f5a26;
    const MID: u32 = 0x2f7a30;
    const BASE: u32 = 0x4aa443;
    const LIGHT: u32 = 0x86d465;
    let r = pad.radius;
    canvas.disc(x, pad.y, r, |below, dx, dy| {
        let distance = hypot(dx, dy);
        let turn = (((atan2(dy, dx) - pad.notch + PI * 3.0) % (PI * 2.0)) - PI).abs();
        if turn < 0.34 && distance > 0.7 {
            return below;
        }
        let lit = -(dx + dy) / (r * 1.41);
        if distance > r - 1.0 {
            return if lit > 0.15 { BASE } else { DARK };
        }
        if lit > 0.32 {
            LIGHT
        } else if lit < -0.4 {
            MID
        } else {
            BASE
        }
    });
}

fn surface(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    for pad in &layout.pads {
        draw_pad(canvas, pad, pad.x + sin(seconds * 0.1 + pad.notch) * 0.5);
    }
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    let glints = (0..).map(f64::from).take_while(|&i| i < (w * h) / 160.0);
    for index in glints {
        let (x, y) = (hash(index + 801.0) * w, hash(index + 803.0) * h);
        if layout.at(x, y) < 0.05 {
            continue;
        }
        let shine = sin(seconds * 2.2 + hash(index + 805.0) * 40.0);
        if shine > 0.82 {
            canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.75));
        } else if shine > 0.6 {
            canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.3));
        }
    }
}

fn top(canvas: &mut Canvas, seconds: f64, daylight: f64, layout: &Layout) {
    const DRY: [u32; 3] = [0xb9a77c, 0xd0be90, 0xe2d2a6];
    const GRASS: [u32; 3] = [0x2d5a24, 0x4a8a34, 0x78b84a];
    let width = canvas.width;
    for y in 0..canvas.height {
        for x in 0..width {
            let d = layout.pixel_depth(x, y);
            if d >= 0.04 {
                continue;
            }
            let (fx, fy) = (x as f64, y as f64);
            let at = y * width + x;
            if d >= 0.0 {
                if sin(seconds * 1.4 + fx * 0.2 + fy * 0.3) > 0.2 {
                    canvas.pixels[at] = mix(canvas.pixels[at] & COLOR, 0xf2fbf6, 0.55);
                }
                continue;
            }
            let sand = band(&DRY, fbm(fx * 0.4, fy * 0.7, 51.0), x, y, 0.8);
            canvas.pixels[at] = if d > -0.07 {
                mix(sand, 0x6f6248, 0.45)
            } else {
                sand
            };
        }
    }
    for tuft in &layout.tufts {
        for blade in 0..5 {
            let angle =
                -PI / 2.0 + (f64::from(blade) - 2.0) * 0.45 + sin(seconds * 1.2 + tuft.seed) * 0.08;
            let mut step: f64 = 0.0;
            while step <= 3.5 {
                let tone = GRASS[((step / 1.3).floor() as usize).min(2)];
                canvas.set(
                    tuft.x + cos(angle) * step,
                    tuft.y + sin(angle) * step * 0.8,
                    tone,
                );
                step += 0.5;
            }
        }
    }
    fireflies(canvas, seconds, daylight);
}

fn fireflies(canvas: &mut Canvas, seconds: f64, daylight: f64) {
    let dark = ((0.6 - daylight) / 0.6).max(0.0);
    if dark <= 0.0 {
        return;
    }
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    for index in 0..9 {
        let i = f64::from(index);
        let blink = sin(seconds * 1.7 + i * 2.3).max(0.0) * dark;
        if blink < 0.15 {
            continue;
        }
        let x = hash(i + 50.0) * w + sin(seconds * 0.35 + i * 2.0) * 5.0;
        let y = hash(i + 80.0) * h + cos(seconds * 0.28 + i) * 3.0;
        canvas.light(x, y, mix(0x1a2a20, 0xfff6a8, blink));
        canvas.light(x + 1.0, y, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
        canvas.light(x, y - 1.0, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
    }
}

/// Darkens and blues the canvas towards night by `daylight`, leaving lit pixels as they are.
fn grade(canvas: &mut Canvas, daylight: f64) {
    let channel = |value: u32, scale: f64, lift: f64| {
        let v = f64::from(value) * (scale + (1.0 - scale) * daylight) + lift * (1.0 - daylight);
        js_round(v).clamp(0.0, 255.0) as u32
    };
    for pixel in &mut canvas.pixels {
        if *pixel & LIT != 0 {
            *pixel &= COLOR;
            continue;
        }
        let red = channel((*pixel >> 16) & 255, 0.28, 6.0);
        let green = channel((*pixel >> 8) & 255, 0.36, 6.0);
        let blue = channel(*pixel & 255, 0.62, 12.0);
        *pixel = (red << 16) | (green << 8) | blue;
    }
}

struct Pattern {
    base: u32,
    spots: &'static [(usize, u32)],
    fin: u32,
}

const PATTERNS: [Pattern; 3] = [
    Pattern {
        base: 0xf5f0e6,
        spots: &[(1, 0xe24a30), (2, 0xe24a30), (5, 0xe24a30), (6, 0xe24a30)],
        fin: 0xdcd6cc,
    },
    Pattern {
        base: 0xf39a2b,
        spots: &[(0, 0xf8b850), (1, 0xf6a83a)],
        fin: 0xf2b46a,
    },
    Pattern {
        base: 0xf5f0e6,
        spots: &[(0, 0xd8402c), (3, 0xd8402c), (4, 0xd8402c), (7, 0xd8402c)],
        fin: 0xe2dcd2,
    },
];

const RADII: [f64; 10] = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5];

struct Koi {
    index: f64,
    pattern: &'static Pattern,
    /// How far below the surface it swims, 0 to 1.
    deep: f64,
    speed: f64,
    across: f64,
    down: f64,
    swim: Swim,
}

impl Koi {
    fn school(swim: Swim) -> Vec<Koi> {
        PATTERNS
            .iter()
            .enumerate()
            .map(|(at, pattern)| {
                let index = at as f64;
                Koi {
                    index,
                    pattern,
                    deep: if at == 2 {
                        0.9
                    } else {
                        hash(index + 40.0) * 0.2
                    },
                    speed: 0.09 + hash(index + 11.0) * 0.05,
                    across: 1.0 + (at % 2) as f64 * 0.5,
                    down: 1.3 + (at % 3) as f64 * 0.4,
                    swim,
                }
            })
            .collect()
    }

    /// Where it is at `phase` of its roam.
    fn at(&self, phase: f64) -> (f64, f64) {
        let Swim {
            x,
            y,
            width,
            height,
        } = self.swim;
        let (cx, cy) = (x + width / 2.0, y + height / 2.0);
        let rx = (width / 2.0 - 10.0).max(0.0);
        let ry = (height / 2.0 - 4.0).max(0.0);
        (
            cx + rx * sin(phase * self.speed * self.across + self.index * 1.7),
            cy + ry * sin(phase * self.speed * self.down + self.index * 2.9),
        )
    }

    /// Its body discs from head to tail, one scene pixel apart along its path, swaying.
    fn body(&self, phase: f64, seconds: f64) -> Vec<Part> {
        let joints = RADII.len();
        let mut points = vec![self.at(phase)];
        let (mut last_x, mut last_y) = self.at(phase);
        let mut travelled = 0.0;
        let mut step = 1;
        while step <= 20000 && points.len() < joints + 1 {
            let (x, y) = self.at(phase - f64::from(step) * 0.01);
            let length = hypot(x - last_x, y - last_y);
            while length > 0.0
                && travelled + length >= points.len() as f64
                && points.len() < joints + 1
            {
                let share = (points.len() as f64 - travelled) / length;
                points.push((last_x + (x - last_x) * share, last_y + (y - last_y) * share));
            }
            travelled += length;
            last_x = x;
            last_y = y;
            step += 1;
        }
        while points.len() < joints + 1 {
            let (x, y) = points[points.len() - 1];
            let (bx, by) = if points.len() >= 2 {
                points[points.len() - 2]
            } else {
                (x + 1.0, y)
            };
            let dx = if x - bx == 0.0 { -1.0 } else { x - bx };
            points.push((x + dx, y + (y - by)));
        }
        (0..joints)
            .map(|segment| {
                let (x, y) = points[segment];
                let (nx, ny) = points[segment + 1];
                let distance = hypot(x - nx, y - ny);
                let length = if distance == 0.0 { 1.0 } else { distance };
                let (normal_x, normal_y) = (-(y - ny) / length, (x - nx) / length);
                let sway = sin(seconds * 6.0 - segment as f64 * 0.8 + self.index)
                    * (segment as f64 / joints as f64)
                    * 0.8;
                Part {
                    x: x + normal_x * sway,
                    y: y + normal_y * sway,
                    radius: RADII[segment],
                }
            })
            .collect()
    }
}

struct Part {
    x: f64,
    y: f64,
    radius: f64,
}

fn shadow(canvas: &mut Canvas, body: &[Part], dx: f64, dy: f64) {
    let mut seen = vec![false; canvas.pixels.len()];
    for part in body {
        let (cx, cy, r) = (part.x + dx, part.y + dy, part.radius);
        let mut y = (cy - r).floor();
        while y <= (cy + r).ceil() {
            let mut x = (cx - r).floor();
            while x <= (cx + r).ceil() {
                let (ex, ey) = (x + 0.5 - cx, y + 0.5 - cy);
                if ex * ex + ey * ey <= r * r
                    && let Some(at) = canvas.index(x, y)
                    && !seen[at]
                {
                    seen[at] = true;
                    canvas.pixels[at] = mix(canvas.pixels[at] & COLOR, SHADE, 0.5);
                }
                x += 1.0;
            }
            y += 1.0;
        }
    }
}

fn draw_koi(canvas: &mut Canvas, koi: &Koi, body: &[Part], seconds: f64, tint: u32, depth: f64) {
    let flick = sin(seconds * 6.0 + koi.index) * 0.7;
    let sink = |color: u32| mix(color, tint, depth);
    let fin_color = sink(koi.pattern.fin);
    let fin = |canvas: &mut Canvas, segment: usize, reach: f64, back: f64, spread: f64| {
        let part = &body[segment];
        let (next, sign) = match body.get(segment + 1) {
            Some(next) => (next, 1.0),
            None => (&body[segment - 1], -1.0),
        };
        let distance = hypot(next.x - part.x, next.y - part.y);
        let length = if distance == 0.0 { 1.0 } else { distance };
        let along_x = ((next.x - part.x) / length) * sign;
        let along_y = ((next.y - part.y) / length) * sign;
        for side in [-1.0, 1.0] {
            let mut step = 0.0;
            while step <= reach {
                let turn = if side == 1.0 { flick } else { -flick };
                let out = spread * side * (step / reach) + turn * (step / reach);
                let px = part.x + along_x * (back + step) - along_y * out;
                let py = part.y + along_y * (back + step) + along_x * out;
                canvas.set(px, py, mix(canvas.get(px, py), fin_color, 0.75));
                step += 0.5;
            }
        }
    };
    fin(canvas, RADII.len() - 1, 2.5, 0.5, 2.2);
    fin(canvas, 2, 2.0, 0.0, 3.4);
    for (segment, part) in body.iter().enumerate().rev() {
        let pattern = koi.pattern;
        let color = pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == segment)
            .map_or(pattern.base, |&(_, c)| c);
        let r = part.radius;
        canvas.disc(part.x, part.y, r, |_, dx, dy| {
            let lit = -(dx + dy) / (r * 1.41);
            sink(if lit > 0.4 {
                mix(color, 0xffffff, 0.14)
            } else if lit < -0.5 {
                mix(color, 0x101418, 0.16)
            } else {
                color
            })
        });
    }
}

/// The board's canvas: half again the scenes' width, and a whole half again their height, of
/// which the fine canvas keeps all but the top `FINE_CROP` rows.
const BOARD_WIDTH: usize = super::FINE_WIDTH;
const BOARD_HEIGHT: usize = super::HEIGHT * 3 / 2;

/// The koi swim on by the wallpaper's time, a step at most this long at a time, as the board
/// draws it every eighth of a second.
const LONGEST_STEP: f64 = 0.25;

pub(super) struct Pond {
    layout: Layout,
    school: Vec<Koi>,
    phase: f64,
    last: Option<f64>,
}

impl Pond {
    pub(super) fn new() -> Pond {
        let layout = Layout::plan(BOARD_WIDTH, BOARD_HEIGHT);
        let school = Koi::school(layout.swim);
        Pond {
            layout,
            school,
            phase: 0.0,
            last: None,
        }
    }

    /// Moves the koi on to `seconds`, slower by night.
    fn swim(&mut self, seconds: f64, daylight: f64) {
        let delta = self
            .last
            .map_or(0.0, |last| (seconds - last).clamp(0.0, LONGEST_STEP));
        self.last = Some(seconds);
        self.phase += delta * (0.45 + 0.55 * daylight) * 0.6;
    }

    /// The fine canvas at `seconds`: `FINE_WIDTH` × `FINE_HEIGHT` colours as `0xRRGGBB`.
    pub(super) fn paint(&mut self, night: bool, seconds: f64, crop: usize) -> Vec<u32> {
        let daylight = if night { 0.0 } else { 1.0 };
        self.swim(seconds, daylight);
        let layout = &self.layout;
        let mut canvas = Canvas::new(layout.width, layout.height);
        under(&mut canvas, seconds, layout);
        let bodies: Vec<_> = self
            .school
            .iter()
            .map(|koi| koi.body(self.phase, seconds))
            .collect();
        for body in &bodies {
            let (dx, dy) = shadow_offset(layout, body[0].x, body[0].y);
            shadow(&mut canvas, body, dx, dy);
        }
        veil(&mut canvas, layout);
        for (koi, body) in self.school.iter().zip(&bodies) {
            let depth = sinking(layout, body[0].x, body[0].y, koi.deep);
            draw_koi(&mut canvas, koi, body, seconds, DEEP_WATER, depth);
        }
        surface(&mut canvas, seconds, layout);
        top(&mut canvas, seconds, daylight, layout);
        grade(&mut canvas, daylight);
        let width = canvas.width;
        canvas.pixels[crop * width..(crop + super::FINE_HEIGHT) * width].to_vec()
    }
}
