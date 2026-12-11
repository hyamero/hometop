//! A red bridge over a stream under autumn maples (`maple.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{cos, hypot, sin};
use crate::core::num::{js_min, js_round, truthy};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::fish::FishKind;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::{band, clamp01, fbm, hash, pick};
use crate::wallpaper::pond::{Place, PondScene};
use crate::wallpaper::scenery::{Shore, ShoreShape, draw_fireflies, shoreline};
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::swimmers::{Area, Point};
use std::f64::consts::PI;

const WATER: [u32; 5] = [0x050f0f, 0x081716, 0x0c201e, 0x112a27, 0x173430];
const GROUND: [u32; 4] = [0x1c170e, 0x282012, 0x352a17, 0x43361d];
const MOSS: [u32; 2] = [0x2f3d18, 0x435622];
const LITTER: [u32; 4] = [0xb8321e, 0xe0602a, 0xd89a2a, 0x8e2216];
/// Marks a canopy pixel, so that even a black one counts as a leaf.
const LEAF_MARK: u32 = 0x100_0000;
const CANOPY_SHADE: u8 = 1;
const BRIDGE_SHADE: u8 = 2;
const DECK_WIDTH: f64 = 9.0;

struct Leaf {
    x: f64,
    y: f64,
    color: u32,
    big: bool,
    turn: f64,
    sunk: bool,
}

struct Canopy {
    cx: f64,
    cy: f64,
    radius: f64,
    tones: [u32; 5],
    seed: f64,
}

struct Twinkle {
    at: usize,
    phase: f64,
}

pub struct Layout {
    width: usize,
    height: usize,
    shore: Shore,
    deck_left: f64,
    base: Vec<u32>,
    /// The water pixels that glint now and then.
    twinkles: Vec<Twinkle>,
    /// Canopy pixels, drawn over everything, each marked with `LEAF_MARK`.
    leaf_at: Vec<u32>,
    shade: Vec<u8>,
    floating: Vec<Leaf>,
}

impl Layout {
    /// How high the bridge's arch rises over a row, 0 at the banks to 1 midstream.
    fn arch(&self, y: f64) -> f64 {
        sin(PI * clamp01((y + 0.5) / self.height as f64))
    }
}

fn ground_at(shore: &Shore, x: f64, y: f64) -> u32 {
    let (high, low) = shore.shore_at(x);
    if y >= high && y < low {
        let edge = js_min(y - high, low - 1.0 - y);
        let depth = js_min(1.0, edge / 6.0) * 0.75 + (fbm(x * 0.04, y * 0.1, 63.0) - 0.5) * 0.35;
        return band(&WATER, depth, x, y, 0.8);
    }
    if y >= high - 1.0 && y < low + 1.0 {
        return 0x120e08;
    }
    let mut color = band(&GROUND, fbm(x * 0.22, y * 0.4, 64.0), x, y, 1.0);
    if fbm(x * 0.1, y * 0.2, 65.0) > 0.6 {
        color = MOSS[usize::from(hash(x * 1.3 + y * 2.9) > 0.5)];
    }
    if hash(x * 7.3 + y * 1.9) > 0.9 {
        color = *pick(&LITTER, hash(x * 2.1 + y * 5.3) * LITTER.len() as f64);
    }
    color
}

fn plan_canopies(width: usize, height: usize, leaf_at: &mut [u32], shade: &mut [u8]) {
    let (w, h) = (width as f64, height as f64);
    let canopies = [
        Canopy {
            cx: w - 4.0,
            cy: -2.0,
            radius: js_min(20.0, h * 0.5),
            tones: [0x4a100c, 0x7e1c12, 0xb0301c, 0xd85428, 0xf28a44],
            seed: 3.0,
        },
        Canopy {
            cx: 6.0,
            cy: h + 1.0,
            radius: js_min(13.0, h * 0.34),
            tones: [0x5a3a0e, 0x966012, 0xc8901e, 0xeabc36, 0xf8de6a],
            seed: 8.0,
        },
    ];
    for tree in &canopies {
        for y in 0..height {
            let yf = y as f64;
            for x in 0..width {
                let xf = x as f64;
                let reach = hypot(xf - tree.cx, (yf - tree.cy) * 1.25) / tree.radius;
                if reach > 0.7 + 0.45 * fbm(xf * 0.18, yf * 0.3, tree.seed) {
                    continue;
                }
                if reach > 0.6 && fbm(xf * 0.5, yf * 0.8, tree.seed + 2.0) > 0.66 {
                    continue;
                }
                let light = -(xf - tree.cx + (yf - tree.cy)) / tree.radius;
                let tone =
                    0.45 + light * 0.3 + (fbm(xf * 0.35, yf * 0.6, tree.seed + 1.0) - 0.5) * 0.8;
                leaf_at[y * width + x] = band(&tree.tones, tone, xf, yf, 1.0) | LEAF_MARK;
                if x + 4 < width && y + 5 < height {
                    shade[(y + 5) * width + x + 4] = CANOPY_SHADE;
                }
            }
        }
    }
}

fn plan(width: usize, height: usize) -> Layout {
    let (w, h) = (width as f64, height as f64);
    let shape = ShoreShape {
        top: (1.5, 4.0),
        bottom: (1.5, 3.5),
        corner: 6.0,
    };
    let shore = shoreline(width, height, 61.0, shape);
    let deck_left = js_round(w * 0.3) - 4.0;
    let mut base = vec![0; width * height];
    let mut twinkles = Vec::new();
    for y in 0..height {
        let yf = y as f64;
        for x in 0..width {
            let xf = x as f64;
            let at = y * width + x;
            base[at] = ground_at(&shore, xf, yf);
            let phase = hash(xf * 7.13 + yf * 13.7);
            if phase > 0.994 && shore.in_water(xf, yf) {
                twinkles.push(Twinkle { at, phase });
            }
        }
    }
    let mut leaf_at = vec![0; width * height];
    let mut shade = vec![0; width * height];
    plan_canopies(width, height, &mut leaf_at, &mut shade);
    let mut layout = Layout {
        width,
        height,
        shore,
        deck_left,
        base,
        twinkles,
        leaf_at,
        shade,
        floating: Vec::new(),
    };
    for y in 0..height.saturating_sub(2) {
        let off = js_round(2.0 + layout.arch(y as f64) * 4.0);
        for column in 0..DECK_WIDTH as usize {
            let sx = deck_left + column as f64 + off;
            if sx >= 0.0 && sx < w {
                layout.shade[(y + 2) * width + sx as usize] = BRIDGE_SHADE;
            }
        }
    }
    layout.floating = plan_floating(&layout, w, h);
    layout
}

fn plan_floating(layout: &Layout, w: f64, h: f64) -> Vec<Leaf> {
    let mut floating = Vec::new();
    let mut index = 0.0;
    while (floating.len() as f64) < js_round((w * h) / 420.0) && index < 600.0 {
        let at = index;
        index += 1.0;
        let x = hash(at + 700.0) * w;
        let y = hash(at + 710.0) * h;
        let deck = x > layout.deck_left - 2.0 && x < layout.deck_left + DECK_WIDTH + 2.0;
        if !layout.shore.in_water(x, y) || deck {
            continue;
        }
        floating.push(Leaf {
            x,
            y,
            color: *pick(&LITTER, at),
            big: hash(at + 720.0) > 0.6,
            turn: at,
            sunk: hash(at + 730.0) > 0.72,
        });
    }
    floating
}

#[derive(Clone, Copy)]
enum LeafPaint {
    Solid,
    Sunken,
    Shadowed(f64),
}

impl LeafPaint {
    fn over(self, below: u32, tone: u32) -> u32 {
        match self {
            LeafPaint::Solid => tone,
            LeafPaint::Sunken => mix(below, tone, 0.3),
            LeafPaint::Shadowed(strength) => mix(below, 0x000000, strength),
        }
    }
}

struct MapleLeaf {
    big: bool,
    turn: f64,
    color: u32,
    paint: LeafPaint,
}

fn maple_leaf(canvas: &mut Canvas, x: f64, y: f64, leaf: MapleLeaf) {
    let color = leaf.color;
    let light = mix(color, 0xffffff, 0.2);
    let dark = mix(color, 0x000000, 0.25);
    let small = [
        (0.0, -1.0, light),
        (-1.0, 0.0, light),
        (0.0, 0.0, mix(color, 0x000000, 0.12)),
        (1.0, 0.0, dark),
        (0.0, 1.0, dark),
        (1.0, 2.0, 0x5a2a14),
    ];
    let big = [
        (0.0, -2.0, light),
        (-2.0, -1.0, light),
        (2.0, -1.0, color),
        (-1.0, 1.0, color),
        (1.0, 1.0, dark),
    ];
    let extra = if leaf.big { &big[..] } else { &[] };
    for &(dx, dy, tone) in small.iter().chain(extra) {
        let (mut rx, mut ry): (f64, f64) = (dx, dy);
        let mut quarter = 0.0;
        while quarter < leaf.turn {
            (rx, ry) = (-ry, rx);
            quarter += 1.0;
        }
        let below = canvas.get(x + rx, y + ry);
        canvas.set(x + rx, y + ry, leaf.paint.over(below, tone));
    }
}

const FALL_SECONDS: f64 = 6.0;
const FALLING: usize = 3;
const SPLASH: f64 = 0.22;

fn falling_spot(layout: &Layout, cycle: f64, index: f64) -> Point {
    let (w, h) = (layout.width as f64, layout.height as f64);
    (
        8.0 + hash(cycle * 7.7 + index * 3.1) * (w - 16.0),
        6.0 + hash(cycle * 5.3 + index * 1.7) * (h - 12.0),
    )
}

fn under(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    canvas.pixels.copy_from_slice(&layout.base);
    for &Twinkle { at, phase } in &layout.twinkles {
        if sin(seconds * 1.6 + phase * 900.0) > 0.55 {
            canvas.pixels[at] = mix(layout.base[at], 0x8fc8c0, 0.35);
        }
    }
    for leaf in &layout.floating {
        if leaf.sunk {
            let sunken = MapleLeaf {
                big: leaf.big,
                turn: leaf.turn % 4.0,
                color: leaf.color,
                paint: LeafPaint::Sunken,
            };
            maple_leaf(canvas, leaf.x + 0.5, leaf.y, sunken);
        }
    }
}

fn surface(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    for (index, leaf) in layout.floating.iter().enumerate() {
        if leaf.sunk {
            continue;
        }
        let index = index as f64;
        let x = leaf.x + sin(seconds * 0.07 + index) * 3.0;
        let y = leaf.y + cos(seconds * 0.05 + index * 1.3) * 1.2;
        let turn = (seconds * 0.08 + index * 0.37).floor() % 4.0;
        let painted = |paint| MapleLeaf {
            big: leaf.big,
            turn,
            color: leaf.color,
            paint,
        };
        maple_leaf(canvas, x + 1.0, y + 1.0, painted(LeafPaint::Shadowed(0.4)));
        maple_leaf(canvas, x, y, painted(LeafPaint::Solid));
    }
    for index in 0..FALLING {
        let index = index as f64;
        let clock = seconds / FALL_SECONDS + index / FALLING as f64;
        let age = clock % 1.0;
        if age > SPLASH {
            continue;
        }
        let (lx, ly) = falling_spot(layout, clock.floor() - 1.0, index);
        if !layout.shore.in_water(lx, ly) {
            continue;
        }
        let radius = 0.8 + (age / SPLASH) * 4.0;
        for step in 0..24 {
            let angle = (f64::from(step) / 24.0) * PI * 2.0;
            let px = lx + cos(angle) * radius;
            let py = ly + sin(angle) * radius * 0.75;
            if layout.shore.in_water(px, py) {
                let fade = 0.4 * (1.0 - age / SPLASH);
                canvas.set(px, py, mix(canvas.get(px, py), 0xbfe0da, fade));
            }
        }
    }
}

fn draw_bridge(canvas: &mut Canvas, layout: &Layout) {
    let left = layout.deck_left;
    let h = layout.height as f64;
    for y in 0..layout.height {
        let yf = y as f64;
        let slope = cos(PI * clamp01((yf + 0.5) / h));
        let lift = layout.arch(yf);
        for column in 0..DECK_WIDTH as usize {
            let color = if column == 0 {
                mix(0xd8483a, 0xff8a6a, lift * 0.2)
            } else if column == DECK_WIDTH as usize - 1 {
                mix(0xa82c22, 0x5a140e, 0.2 - lift * 0.2)
            } else {
                let plank = if y % 3 == 2 {
                    0x5e3c22
                } else if hash((yf / 3.0).floor() * 3.1) > 0.5 {
                    0x9a6a40
                } else {
                    0x8a5c36
                };
                let toward = if slope > 0.0 { 0xffe2b4 } else { 0x000000 };
                mix(plank, toward, slope.abs() * 0.2)
            };
            canvas.set(left + column as f64, yf, color);
        }
        if y % 6 == 3 {
            canvas.set(left - 1.0, yf, 0x6a1a12);
            canvas.set(left + DECK_WIDTH, yf, 0x4a120c);
            canvas.set(left, yf, 0xf0c860);
        }
        if !layout.shore.in_water(left + 4.0, yf) {
            let shaded = if slope < 0.0 { 0.2 } else { 0.0 };
            canvas.set(left - 2.0, yf, mix(0x6a6a64, 0x000000, shaded));
            canvas.set(left + DECK_WIDTH + 1.0, yf, 0x4a4a46);
        }
    }
}

fn draw_falling(canvas: &mut Canvas, seconds: f64, layout: &Layout) {
    for index in 0..FALLING {
        let index = index as f64;
        let clock = seconds / FALL_SECONDS + index / FALLING as f64;
        let fall = 1.0 - clock % 1.0;
        if fall < 0.06 {
            continue;
        }
        let (lx, ly) = falling_spot(layout, clock.floor(), index);
        let x = lx - fall * 10.0 + sin(fall * 12.0 + index) * 2.0;
        let y = ly - fall * 6.0;
        let color = *pick(&LITTER, clock.floor() + index);
        let turn = (fall * 24.0).floor() % 4.0;
        let shadow = MapleLeaf {
            big: false,
            turn,
            color,
            paint: LeafPaint::Shadowed(0.35),
        };
        maple_leaf(canvas, x + fall * 6.0, y + fall * 8.0, shadow);
        let flutter = if truthy((fall * 40.0).floor() % 2.0) {
            color
        } else {
            mix(color, 0x000000, 0.25)
        };
        let leaf = MapleLeaf {
            big: false,
            turn,
            color: flutter,
            paint: LeafPaint::Solid,
        };
        maple_leaf(canvas, x, y, leaf);
    }
}

fn top(canvas: &mut Canvas, seconds: f64, mood: Mood, layout: &Layout) {
    let width = canvas.width;
    for (pixel, &shade) in canvas.pixels.iter_mut().zip(&layout.shade) {
        if shade != 0 {
            let strength = if shade == BRIDGE_SHADE { 0.6 } else { 0.42 };
            *pixel = mix(*pixel & 0xffffff, 0x000000, strength);
        }
    }
    draw_bridge(canvas, layout);
    for (at, &leaf) in layout.leaf_at.iter().enumerate() {
        if leaf == 0 {
            continue;
        }
        let x = (at % width) as f64;
        let y = (at / width) as f64;
        let twinkle = hash(x * 3.3 + y * 8.1);
        let lit = twinkle > 0.96 && sin(seconds * 2.0 + twinkle * 60.0) > 0.5;
        canvas.set(x, y, if lit { mix(leaf, 0xffd090, 0.35) } else { leaf });
    }
    draw_falling(canvas, seconds, layout);
    draw_fireflies(canvas, seconds, mood);
}

/// Ducks on a stream under a red bridge and two autumn maples, with leaves falling into the water.
pub struct Maple;

impl Place for Maple {
    type Layout = Layout;
    const ID: &'static str = "maple";
    const NAME: &'static str = "Maple bridge";
    const FISH: FishKind = FishKind::Ducks;

    fn plan(width: usize, height: usize) -> Layout {
        plan(width, height)
    }

    fn area(layout: &Layout) -> Area {
        layout.shore.area
    }

    fn under(canvas: &mut Canvas, seconds: f64, _mood: Mood, layout: &mut Layout) {
        under(canvas, seconds, layout);
    }

    fn offset(_layout: &Layout, _x: f64, _y: f64, deep: f64) -> Point {
        (1.5 + deep * 2.5, 2.0 + deep * 2.5)
    }

    fn shadow(layout: &Layout, x: f64, y: f64, color: u32) -> u32 {
        if layout.shore.in_water(x, y) {
            mix(color, 0x010404, 0.5)
        } else {
            color
        }
    }

    fn sink(_layout: &Layout, _x: f64, _y: f64, deep: f64) -> (u32, f64) {
        (0x0a1c1c, 0.05 + deep * 0.45)
    }

    fn wet(layout: &Layout, x: f64, y: f64) -> bool {
        layout.shore.in_water(x, y)
    }

    fn surface(canvas: &mut Canvas, seconds: f64, _mood: Mood, layout: &Layout) {
        surface(canvas, seconds, layout);
    }

    fn top(canvas: &mut Canvas, seconds: f64, mood: Mood, layout: &Layout) {
        top(canvas, seconds, mood, layout);
    }
}

pub fn create() -> Box<dyn Scene> {
    Box::new(PondScene::<Maple>::new())
}
