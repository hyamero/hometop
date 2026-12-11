//! A clear, shallow pond over sand and pebbles, running dry up a beach.

use crate::core::color::mix;
use crate::core::jsmath::{cos, hypot, sin};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::fish::FishKind;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, disc, ellipse, fbm, hash, pick};
use crate::wallpaper::pond::{Place, PondScene};
use crate::wallpaper::scenery::{Pad, draw_fireflies, draw_pad};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::swimmers::{Area, Point};
use std::f64::consts::PI;

const PEBBLE_TONES: [u32; 5] = [0x8a877c, 0x6c675b, 0xa69c86, 0x7a8784, 0x9a7f68];
const SAND: [u32; 4] = [0x8f7a52, 0xa68f63, 0xbca476, 0xd2bb8a];
const DRY: [u32; 3] = [0xb9a77c, 0xd0be90, 0xe2d2a6];
const GRASS: [u32; 3] = [0x2d5a24, 0x4a8a34, 0x78b84a];
const PAD_TONES: [u32; 4] = [0x1f5a26, 0x2f7a30, 0x4aa443, 0x86d465];

struct Weed {
    x: f64,
    y: f64,
    seed: f64,
    blades: f64,
}

struct Tuft {
    x: f64,
    y: f64,
    seed: f64,
}

pub struct Layout {
    width: usize,
    height: usize,
    /// Water depth per pixel: below 0 is dry sand, 1 is the deep corner. Stored as `f32`: the
    /// golden frames were drawn from depths rounded to single precision.
    depth: Vec<f32>,
    /// The sand and pebbles under the water.
    floor: Vec<u32>,
    /// The water's colour over each wet pixel, and how much of it covers the floor; dry pixels hold the
    /// beach.
    water: Vec<u32>,
    cover: Vec<f64>,
    beach: Vec<u32>,
    weeds: Vec<Weed>,
    pads: Vec<Pad>,
    tufts: Vec<Tuft>,
}

impl Layout {
    fn depth_at(&self, x: f64, y: f64) -> f64 {
        let row = js_max(0.0, js_min(self.height as f64 - 1.0, js_round(y)));
        let column = js_max(0.0, js_min(self.width as f64 - 1.0, js_round(x)));
        if row.is_nan() || column.is_nan() {
            return 0.0;
        }
        self.depth
            .get(row as usize * self.width + column as usize)
            .map_or(0.0, |&deep| f64::from(deep))
    }
}

fn plan_floor(width: usize, height: usize, depth_at: impl Fn(f64, f64) -> f64) -> Vec<u32> {
    let (w, h) = (width as f64, height as f64);
    let mut floor = Canvas::new(width, height);
    for y in 0..height {
        let y = y as f64;
        for x in 0..width {
            let x = x as f64;
            let grain = fbm(x * 0.3, y * 0.6, 17.0) * 0.7 + hash(x * 1.7 + y * 3.1) * 0.3;
            floor.set(x, y, band(&SAND, grain, x, y, 0.9));
        }
    }
    let (mut index, mut pebbles) = (0.0, 0.0);
    while pebbles < (w * h) / 55.0 && index < 4000.0 {
        let x = hash(index + 1.3) * w;
        let y = hash(index + 2.9) * h;
        let at = index;
        index += 1.0;
        if hash(at + 4.1) < depth_at(x, y) * 1.1 {
            continue;
        }
        pebbles += 1.0;
        let color = *pick(&PEBBLE_TONES, at);
        let rx = 0.8 + hash(at + 5.5) * 1.3;
        let ry = 0.6 + hash(at + 6.7) * 0.8;
        ellipse(&mut floor, x, y, rx, ry, |_, _, _, nx, ny| {
            let lit = -nx * 0.6 - ny * 0.8;
            if lit > 0.35 {
                mix(color, 0xffffff, 0.25)
            } else if lit < -0.35 {
                mix(color, 0x000000, 0.3)
            } else {
                color
            }
        });
    }
    floor.pixels
}

fn plan(width: usize, height: usize) -> Layout {
    let (w, h) = (width as f64, height as f64);
    let mut depth = vec![0.0f32; width * height];
    for y in 0..height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let value = (xf / w) * 0.85 + (1.0 - yf / h) * 0.75 - 0.42
                + (fbm(xf * 0.045, yf * 0.1, 31.0) - 0.5) * 0.45;
            depth[y * width + x] = value as f32;
        }
    }
    let mut layout = Layout {
        width,
        height,
        depth,
        floor: Vec::new(),
        water: vec![0; width * height],
        cover: vec![0.0; width * height],
        beach: vec![0; width * height],
        weeds: Vec::new(),
        pads: Vec::new(),
        tufts: Vec::new(),
    };
    layout.floor = plan_floor(width, height, |x, y| layout.depth_at(x, y));
    for y in 0..height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let at = y * width + x;
            let deep = f64::from(layout.depth[at]);
            if deep >= 0.0 {
                layout.water[at] = mix(0x3fa89a, 0x0a2f45, js_min(1.0, deep * 1.1));
                layout.cover[at] = 0.12 + js_min(1.0, deep) * 0.85;
                continue;
            }
            let dune = band(&DRY, fbm(xf * 0.4, yf * 0.7, 51.0), xf, yf, 0.8);
            layout.beach[at] = if deep > -0.07 {
                mix(dune, 0x6f6248, 0.45)
            } else {
                dune
            };
        }
    }
    layout.weeds = plan_weeds(&layout, w, h);
    layout.pads = plan_pads(&layout, w, h);
    layout.tufts = plan_tufts(&layout, w, h);
    layout
}

fn plan_weeds(layout: &Layout, w: f64, h: f64) -> Vec<Weed> {
    let mut weeds = Vec::new();
    let mut index = 0.0;
    while (weeds.len() as f64) < js_round(w / 16.0) && index < 400.0 {
        let x = hash(index + 71.0) * w;
        let y = hash(index + 73.0) * h;
        let deep = layout.depth_at(x, y);
        if (0.25..=0.75).contains(&deep) {
            weeds.push(Weed {
                x,
                y,
                seed: index,
                blades: 3.0 + (hash(index + 75.0) * 3.0).floor(),
            });
        }
        index += 1.0;
    }
    weeds
}

fn plan_pads(layout: &Layout, w: f64, h: f64) -> Vec<Pad> {
    let mut pads: Vec<Pad> = Vec::new();
    let mut index = 0.0;
    while (pads.len() as f64) < js_max(3.0, js_round(w / 30.0)) && index < 400.0 {
        let x = hash(index + 91.0) * w;
        let y = hash(index + 93.0) * h;
        let at = index;
        index += 1.0;
        if layout.depth_at(x, y) < 0.3 || pads.iter().any(|pad| hypot(pad.x - x, pad.y - y) < 12.0)
        {
            continue;
        }
        pads.push(Pad {
            x,
            y,
            radius: 2.4 + hash(at + 95.0) * 2.6,
            notch: hash(at + 97.0) * PI * 2.0,
        });
    }
    pads
}

fn plan_tufts(layout: &Layout, w: f64, h: f64) -> Vec<Tuft> {
    let mut tufts = Vec::new();
    let mut index = 0.0;
    while index < 400.0 && (tufts.len() as f64) < js_round(w / 12.0) {
        let x = hash(index + 111.0) * w;
        let y = hash(index + 113.0) * h;
        if layout.depth_at(x, y) <= -0.08 {
            tufts.push(Tuft { x, y, seed: index });
        }
        index += 1.0;
    }
    tufts
}

fn draw_weeds(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    for weed in &layout.weeds {
        let mut blade = 0.0;
        while blade < weed.blades {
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
            blade += 1.0;
        }
    }
}

fn under(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    let width = canvas.width;
    canvas.pixels.copy_from_slice(&layout.floor);
    draw_weeds(canvas, seconds, layout);
    let time = seconds * 0.9;
    for y in 0..canvas.height {
        let yf = y as f64;
        for x in 0..width {
            let deep = layout
                .depth
                .get(y * width + x)
                .map_or(-1.0, |&deep| f64::from(deep));
            if deep < 0.0 {
                continue;
            }
            let xf = x as f64;
            let caustic = (sin(xf * 0.33 + time + sin(yf * 0.29 + time * 0.6) * 1.7)
                + sin(yf * 0.47 - time * 0.7 + sin(xf * 0.19 - time * 0.4) * 1.4))
            .abs();
            if caustic < 0.3 {
                let light = 0.6 * (1.0 - js_min(1.0, deep));
                canvas.set(xf, yf, mix(canvas.get(xf, yf), 0xfff6d6, light));
            }
        }
    }
    for pad in &layout.pads {
        let deep = js_max(0.0, layout.depth_at(pad.x, pad.y));
        disc(
            canvas,
            pad.x + 1.0 + deep * 6.0,
            pad.y + 1.0 + deep * 4.0,
            pad.radius,
            |_, _, color, _, _| mix(color, 0x0a1410, 0.5),
        );
    }
}

fn veil(canvas: &mut Canvas, layout: &Layout) {
    for (at, pixel) in canvas.pixels.iter_mut().enumerate() {
        let cover = layout.cover.get(at).copied().unwrap_or(0.0);
        if cover > 0.0 {
            *pixel = mix(
                *pixel & 0xffffff,
                layout.water.get(at).copied().unwrap_or(0),
                cover,
            );
        }
    }
}

fn surface(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    for pad in &layout.pads {
        let drifted = Pad {
            x: pad.x + sin(seconds * 0.1 + pad.notch) * 0.5,
            ..*pad
        };
        draw_pad(canvas, drifted, PAD_TONES, None);
    }
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    let mut index = 0.0;
    while index < (w * h) / 160.0 {
        let x = hash(index + 801.0) * w;
        let y = hash(index + 803.0) * h;
        let at = index;
        index += 1.0;
        if layout.depth_at(x, y) < 0.05 {
            continue;
        }
        let shine = sin(seconds * 2.2 + hash(at + 805.0) * 40.0);
        if shine > 0.82 {
            canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.75));
        } else if shine > 0.6 {
            canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.3));
        }
    }
}

fn top(canvas: &mut Canvas, seconds: f64, mood: Mood, layout: &Layout) {
    let width = canvas.width;
    for y in 0..canvas.height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let at = y * width + x;
            let beach = layout.beach.get(at).copied().unwrap_or(0);
            if beach != 0 {
                canvas.set(xf, yf, beach);
                continue;
            }
            let deep = layout.depth.get(at).map_or(1.0, |&deep| f64::from(deep));
            if deep < 0.04 && sin(seconds * 1.4 + xf * 0.2 + yf * 0.3) > 0.2 {
                canvas.set(xf, yf, mix(canvas.get(xf, yf), 0xf2fbf6, 0.55));
            }
        }
    }
    for tuft in &layout.tufts {
        for blade in 0..5 {
            let blade = f64::from(blade);
            let angle = -PI / 2.0 + (blade - 2.0) * 0.45 + sin(seconds * 1.2 + tuft.seed) * 0.08;
            let mut step: f64 = 0.0;
            while step <= 3.5 {
                let tone = GRASS[js_min(2.0, (step / 1.3).floor()) as usize];
                canvas.set(
                    tuft.x + cos(angle) * step,
                    tuft.y + sin(angle) * step * 0.8,
                    tone,
                );
                step += 0.5;
            }
        }
    }
    draw_fireflies(canvas, seconds, mood);
}

/// Fish over sand and pebbles in clear water that runs dry up a beach.
pub struct Shallows;

impl Place for Shallows {
    type Layout = Layout;
    const ID: &'static str = "shallows";
    const NAME: &'static str = "Clear shallows";
    const FISH: FishKind = FishKind::Mixed;

    fn plan(width: usize, height: usize) -> Layout {
        plan(width, height)
    }

    fn area(layout: &Layout) -> Area {
        let (w, h) = (layout.width as f64, layout.height as f64);
        Area {
            x: w * 0.3,
            y: 0.0,
            width: w * 0.7,
            height: h * 0.85,
        }
    }

    fn under(canvas: &mut Canvas, seconds: f64, _mood: Mood, layout: &mut Layout) {
        under(canvas, seconds, layout);
    }

    fn offset(layout: &Layout, x: f64, y: f64, _deep: f64) -> Point {
        let deep = js_max(0.0, layout.depth_at(x, y));
        (1.0 + deep * 7.0, 1.0 + deep * 5.0)
    }

    fn shadow(_layout: &Layout, _x: f64, _y: f64, color: u32) -> u32 {
        mix(color, 0x0a1410, 0.5)
    }

    fn sink(layout: &Layout, x: f64, y: f64, deep: f64) -> (u32, f64) {
        let shallow = js_min(0.2, js_max(0.0, layout.depth_at(x, y)) * 0.2);
        (0x0a2f45, shallow + deep * 0.15)
    }

    fn wet(layout: &Layout, x: f64, y: f64) -> bool {
        layout.depth_at(x, y) >= 0.0
    }

    fn veil(canvas: &mut Canvas, _seconds: f64, _mood: Mood, layout: &Layout) {
        veil(canvas, layout);
    }

    fn surface(canvas: &mut Canvas, seconds: f64, _mood: Mood, layout: &Layout) {
        surface(canvas, seconds, layout);
    }

    fn top(canvas: &mut Canvas, seconds: f64, mood: Mood, layout: &Layout) {
        top(canvas, seconds, mood, layout);
    }
}

pub fn create() -> Box<dyn Scene> {
    Box::new(PondScene::<Shallows>::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unrounded(x: f64, y: f64, w: f64, h: f64) -> f64 {
        (x / w) * 0.85 + (1.0 - y / h) * 0.75 - 0.42 + (fbm(x * 0.045, y * 0.1, 31.0) - 0.5) * 0.45
    }

    #[test]
    fn depth_is_kept_rounded_to_f32_as_0_1_0s_float32_array_keeps_it() {
        let layout = plan(40, 20);
        let mut rounded = 0;
        for y in 0..20 {
            for x in 0..40 {
                let (xf, yf) = (f64::from(x), f64::from(y));
                let exact = unrounded(xf, yf, 40.0, 20.0);
                assert_eq!(layout.depth_at(xf, yf), f64::from(exact as f32));
                rounded += usize::from(layout.depth_at(xf, yf) != exact);
            }
        }
        assert!(rounded > 700, "{rounded} of 800 depths rounded");
    }

    #[test]
    fn depth_off_the_canvas_reads_the_nearest_edge_and_nan_reads_nothing() {
        let layout = plan(10, 6);
        assert_eq!(layout.depth_at(-5.0, 2.0), layout.depth_at(0.0, 2.0));
        assert_eq!(layout.depth_at(3.0, 99.0), layout.depth_at(3.0, 5.0));
        assert_eq!(layout.depth_at(f64::NAN, 2.0), 0.0);
        assert!(Shallows::wet(&layout, f64::NAN, 2.0));
    }
}
