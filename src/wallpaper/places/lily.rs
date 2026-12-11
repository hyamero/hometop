//! Koi under lily pads, with reeds and a dragonfly (`lily.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, hypot, sin, sqrt};
use crate::core::num::{js_max, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::fish::FishKind;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, disc, fbm, hash, pick, smoothstep};
use crate::wallpaper::pond::{Place, PondScene};
use crate::wallpaper::scenery::{Pad, PadShadow, Tones4, draw_blossom, draw_fireflies, draw_pad};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::swimmers::{Area, Point};
use std::f64::consts::PI;

const PAD_TONES: [Tones4; 3] = [
    [0x1c4a24, 0x2c6e30, 0x3f913b, 0x6cc256],
    [0x1a4428, 0x285f35, 0x367f42, 0x5fae5a],
    [0x24502a, 0x3a7a31, 0x52a03c, 0x88d063],
];
const WATER: [u32; 5] = [0x040c12, 0x07141b, 0x0b1d25, 0x10282f, 0x163338];

#[derive(Clone, Copy)]
struct LilyPad {
    pad: Pad,
    tones: Tones4,
    flower: bool,
    stem: f64,
    drift: f64,
}

struct Sparkle {
    x: f64,
    y: f64,
    phase: f64,
}

struct Sunken {
    x: f64,
    y: f64,
    radius: f64,
}

struct Weed {
    x: f64,
    y: f64,
    big: bool,
}

pub struct Layout {
    width: usize,
    height: usize,
    /// Darker channels winding through the water, added to its depth.
    channel: Vec<f64>,
    sparkles: Vec<Sparkle>,
    pads: Vec<LilyPad>,
    /// The pads where they have drifted to this frame.
    drifting: Vec<LilyPad>,
    sunken: Vec<Sunken>,
    weed: Vec<Weed>,
}

fn plan_pads(w: f64, h: f64) -> Vec<LilyPad> {
    let clusters = js_max(2.0, js_round((w * h) / 1800.0));
    let mut pads: Vec<LilyPad> = Vec::new();
    for cluster in 0..clusters as usize {
        let cluster = cluster as f64;
        let cx = ((cluster + 0.25 + hash(cluster + 1.0) * 0.5) / clusters) * w;
        let cy = (0.15 + hash(cluster + 7.0) * 0.7) * h;
        let spread = 7.0 + hash(cluster + 3.0) * 6.0;
        let count = 4.0 + (hash(cluster + 5.0) * 5.0).floor();
        let (mut placed, mut tries) = (0.0, 0.0);
        while placed < count && tries < 60.0 {
            let seed = cluster * 31.0 + tries;
            tries += 1.0;
            let angle = hash(seed + 0.1) * PI * 2.0;
            let reach = sqrt(hash(seed + 0.2)) * spread;
            let x = cx + cos(angle) * reach * 1.7;
            let y = cy + sin(angle) * reach * 0.75;
            let radius = 2.0 + hash(seed + 0.3) * 3.4;
            let crowded = pads.iter().any(|lily| {
                hypot(lily.pad.x - x, lily.pad.y - y) < (lily.pad.radius + radius) * 0.78
            });
            if crowded {
                continue;
            }
            placed += 1.0;
            pads.push(LilyPad {
                pad: Pad {
                    x,
                    y,
                    radius,
                    notch: hash(seed + 0.4) * PI * 2.0,
                },
                tones: *pick(&PAD_TONES, hash(seed + 0.5) * PAD_TONES.len() as f64),
                flower: hash(seed + 0.6) > 0.72,
                stem: hash(seed + 0.7) * PI * 2.0,
                drift: hash(seed + 0.8) * 6.0,
            });
        }
    }
    for index in 0..js_round((w * h) / 1500.0) as usize {
        let index = index as f64;
        pads.push(LilyPad {
            pad: Pad {
                x: hash(index + 200.0) * w,
                y: hash(index + 230.0) * h,
                radius: 1.4 + hash(index + 260.0) * 1.4,
                notch: hash(index + 290.0) * PI * 2.0,
            },
            tones: *pick(&PAD_TONES, index),
            flower: false,
            stem: hash(index + 320.0) * PI * 2.0,
            drift: hash(index + 350.0) * 6.0,
        });
    }
    pads
}

fn plan(width: usize, height: usize) -> Layout {
    let (w, h) = (width as f64, height as f64);
    let pads = plan_pads(w, h);
    let sunken = (0..js_round((w * h) / 1100.0) as usize)
        .map(|index| {
            let index = index as f64;
            Sunken {
                x: hash(index + 400.0) * w,
                y: hash(index + 430.0) * h,
                radius: 1.8 + hash(index + 460.0) * 2.2,
            }
        })
        .collect();
    let weed = if pads.is_empty() {
        Vec::new()
    } else {
        (0..js_round((w * h) / 400.0) as usize)
            .map(|index| {
                let index = index as f64;
                let chosen = (hash(index + 500.0) * pads.len() as f64).floor() as usize;
                let pad = pads.get(chosen).map_or(
                    Pad {
                        x: 0.0,
                        y: 0.0,
                        radius: 0.0,
                        notch: 0.0,
                    },
                    |lily| lily.pad,
                );
                let angle = hash(index + 530.0) * PI * 2.0;
                let reach = pad.radius + 1.0 + hash(index + 545.0) * 4.0;
                Weed {
                    x: pad.x + cos(angle) * reach * 1.4,
                    y: pad.y + sin(angle) * reach * 0.8,
                    big: hash(index + 560.0) > 0.7,
                }
            })
            .collect()
    };
    let mut channel = vec![0.0; width * height];
    let mut sparkles = Vec::new();
    for y in 0..height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            if (fbm(xf * 0.02, yf * 0.05, 9.0) - 0.5).abs() < 0.05 {
                channel[y * width + x] = 0.12;
            }
            let phase = hash(xf * 7.13 + yf * 13.7);
            if phase > 0.994 {
                sparkles.push(Sparkle {
                    x: xf,
                    y: yf,
                    phase,
                });
            }
        }
    }
    Layout {
        width,
        height,
        channel,
        sparkles,
        drifting: pads.clone(),
        pads,
        sunken,
        weed,
    }
}

fn under(canvas: &mut Canvas, seconds: f64, layout: &mut Layout) {
    let width = canvas.width;
    for y in 0..canvas.height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let depth = fbm(xf * 0.035 + seconds * 0.01, yf * 0.08, 3.0);
            let channel = layout.channel.get(y * width + x).copied().unwrap_or(0.0);
            canvas.set(
                xf,
                yf,
                band(&WATER, depth * 1.15 - 0.12 + channel, xf, yf, 0.8),
            );
        }
    }
    for &Sparkle { x, y, phase } in &layout.sparkles {
        if sin(seconds * 1.6 + phase * 900.0) > 0.55 {
            canvas.set(x, y, mix(canvas.get(x, y), 0x8fd0d8, 0.4));
        }
    }
    for leaf in &layout.sunken {
        disc(canvas, leaf.x, leaf.y, leaf.radius, |_, _, color, _, _| {
            mix(color, 0x24482c, 0.35)
        });
    }
    layout.drifting.clear();
    layout.drifting.extend(layout.pads.iter().map(|lily| {
        let mut drifted = *lily;
        drifted.pad.x = lily.pad.x + sin(seconds * 0.12 + lily.drift) * 0.6;
        drifted
    }));
    for lily in &layout.drifting {
        draw_stem(canvas, lily, seconds);
    }
}

fn draw_stem(canvas: &mut Canvas, lily: &LilyPad, seconds: f64) {
    if lily.pad.radius < 2.6 {
        return;
    }
    let length = lily.pad.radius * 2.2 + 4.0;
    let (mut x, mut y) = (lily.pad.x, lily.pad.y);
    let mut step = 0.0;
    while step < length {
        let bend = lily.stem + sin(step * 0.28 + lily.drift + seconds * 0.4) * 0.7;
        x += cos(bend) * 0.5;
        y += sin(bend) * 0.32;
        canvas.set(
            x,
            y,
            mix(0x7a3a2a, canvas.get(x, y), 0.35 + (step / length) * 0.45),
        );
        step += 0.5;
    }
}

const PAD_SHADOW: PadShadow = PadShadow {
    dx: 1.0,
    dy: 2.0,
    paint: |_, _, color| mix(color, 0x01060a, 0.55),
};

fn surface(canvas: &mut Canvas, mood: Mood, layout: &Layout) {
    for lily in &layout.drifting {
        draw_pad(canvas, lily.pad, lily.tones, Some(&PAD_SHADOW));
    }
    for speck in &layout.weed {
        canvas.set(speck.x, speck.y, 0x5aa83e);
        if speck.big {
            canvas.set(speck.x + 1.0, speck.y, 0x3f8a32);
        }
    }
    for lily in &layout.drifting {
        if lily.flower {
            let Pad { x, y, radius, .. } = lily.pad;
            draw_blossom(canvas, x - 0.5, y - 0.5, radius > 3.4, 1.0 - mood.daylight);
        }
    }
}

fn draw_reeds(canvas: &mut Canvas, seconds: f64) {
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    let blades = js_round(h * 0.45);
    for blade in 0..blades as usize {
        let blade = blade as f64;
        let angle = PI + 0.35 + (blade / blades) * 1.05 + (hash(blade + 600.0) - 0.5) * 0.12;
        let length = 9.0 + hash(blade + 630.0) * (h * 0.32);
        let sway = sin(seconds * 1.1 + blade);
        let mut step = 0.0;
        while step <= length {
            let bend = angle + sway * (step / length) * 0.1 + (step / length) * 0.25;
            canvas.set(
                w + 2.0 + cos(bend) * step,
                h + 2.0 + sin(bend) * step,
                mix(0x2a5a22, 0x7cc650, step / length),
            );
            step += 0.5;
        }
        if hash(blade + 660.0) <= 0.62 {
            continue;
        }
        let tip = angle + sway * 0.1 + 0.25;
        canvas.set(
            w + 2.0 + cos(tip) * length,
            h + 2.0 + sin(tip) * length,
            0x7d97ff,
        );
        canvas.set(
            w + 3.0 + cos(tip) * length,
            h + 2.0 + sin(tip) * length,
            0x4d64d8,
        );
    }
}

fn dragonfly_stop(w: f64, h: f64, stop: f64) -> Point {
    (
        10.0 + hash(stop * 3.1) * (w - 20.0),
        5.0 + hash(stop * 5.7) * (h - 10.0),
    )
}

fn draw_dragonfly(canvas: &mut Canvas, seconds: f64) {
    let (w, h) = (canvas.width as f64, canvas.height as f64);
    let clock = seconds * 0.22;
    let leg = clock.floor();
    let ease = smoothstep((clock - leg - 0.7) / 0.3);
    let (from_x, from_y) = dragonfly_stop(w, h, leg);
    let (to_x, to_y) = dragonfly_stop(w, h, leg + 1.0);
    let x = from_x + (to_x - from_x) * ease + sin(seconds * 3.1) * 0.6;
    let y = from_y + (to_y - from_y) * ease + cos(seconds * 2.3) * 0.4;
    let heading = atan2(to_y - from_y, to_x - from_x);
    let ax = cos(heading);
    let ay = sin(heading);
    for step in -2..=2 {
        let step = f64::from(step);
        let (sx, sy) = (x + ax * step + 3.0, y + ay * step + 4.0);
        canvas.set(sx, sy, mix(canvas.get(sx, sy), 0x000000, 0.35));
    }
    let wingbeat = if sin(seconds * 40.0) > 0.0 { 0.55 } else { 0.3 };
    for offset in [0.6, -0.6] {
        for side in [-1.0, 1.0] {
            for reach in 1..=2 {
                let reach = f64::from(reach);
                let wx = x + ax * offset - ay * side * reach;
                let wy = y + ay * offset + ax * side * reach * 0.8;
                canvas.set(wx, wy, mix(canvas.get(wx, wy), 0xd8f0f6, wingbeat));
            }
        }
    }
    for step in -2..=1 {
        let color = if step == 1 { 0x1d5a6a } else { 0x3cc0cf };
        let step = f64::from(step);
        canvas.set(x + ax * step, y + ay * step, color);
    }
}

/// Koi under drifting lily pads, reeds leaning in from a corner and a dragonfly hopping between spots.
pub struct Lily;

impl Place for Lily {
    type Layout = Layout;
    const ID: &'static str = "lily";
    const NAME: &'static str = "Lily cover";
    const FISH: FishKind = FishKind::Koi;

    fn plan(width: usize, height: usize) -> Layout {
        plan(width, height)
    }

    fn area(layout: &Layout) -> Area {
        Area {
            x: 0.0,
            y: 0.0,
            width: layout.width as f64,
            height: layout.height as f64,
        }
    }

    fn under(canvas: &mut Canvas, seconds: f64, _mood: Mood, layout: &mut Layout) {
        under(canvas, seconds, layout);
    }

    fn offset(_layout: &Layout, _x: f64, _y: f64, deep: f64) -> Point {
        (
            1.0 + (0.03 + deep * 0.5) * 3.0,
            2.0 + (0.03 + deep * 0.5) * 3.0,
        )
    }

    fn shadow(_layout: &Layout, _x: f64, _y: f64, color: u32) -> u32 {
        mix(color, 0x000000, 0.4)
    }

    fn sink(_layout: &Layout, _x: f64, _y: f64, deep: f64) -> (u32, f64) {
        (0x0a1c24, 0.03 + deep * 0.5)
    }

    fn surface(canvas: &mut Canvas, _seconds: f64, mood: Mood, layout: &Layout) {
        surface(canvas, mood, layout);
    }

    fn top(canvas: &mut Canvas, seconds: f64, mood: Mood, _layout: &Layout) {
        draw_reeds(canvas, seconds);
        draw_dragonfly(canvas, seconds);
        draw_fireflies(canvas, seconds, mood);
    }
}

pub fn create() -> Box<dyn Scene> {
    Box::new(PondScene::<Lily>::new())
}
