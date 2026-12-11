//! A field of tall grass, flowers and butterflies (`meadow.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, hypot, pow, sin};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::{Mood, darkness};
use crate::wallpaper::paint::{band, clamp01, disc, fbm, hash, noise, pick, smoothstep};
use crate::wallpaper::places::sky::{
    Cloud, draw_clouds, draw_sky, draw_stars, draw_sun_and_moon, plan_clouds,
};
use crate::wallpaper::scenery::draw_fireflies;
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::touches::{Touch, Touches};
use std::f64::consts::PI;

const HILLS: [u32; 3] = [0x7d9f8c, 0x6f9480, 0x8aab97];
const TREE_TONES: [u32; 3] = [0x5f8a6c, 0x4f7c5e, 0x739c7c];
const FIELD: [u32; 7] = [
    0xb4cf7c, 0x9fc46c, 0x88b65d, 0x72a64f, 0x5e9443, 0x4c8238, 0x3e722f,
];
const BLADE_TONES: [u32; 4] = [0x2f5e24, 0x3d6e2c, 0x4f8536, 0x67a044];
const PETALS: [u32; 5] = [0xf4f1e6, 0xf6d24f, 0xe88cb5, 0xa98ee0, 0xf2a34a];
const BLOOM_TONES: [u32; 4] = [0xf6f3ea, 0xf3c94a, 0xec8fb7, 0xb79cf0];
const WINGS: [u32; 6] = [0xf08a24, 0xf4d35e, 0x5aa0e6, 0xf6f3ea, 0xe98ab8, 0xb58be8];
const SEED_COLOR: u32 = 0xf2f4ee;
const FLEE_SECONDS: f64 = 6.0;

/// Far butterflies are specks drifting slowly near the horizon; near ones are big and quick and pass in
/// front of the tall grass.
struct Depth {
    reach: f64,
    speed: f64,
    flap: f64,
    band: (f64, f64),
}

const DEPTHS: [Depth; 3] = [
    Depth {
        reach: 14.0,
        speed: 1.4,
        flap: 3.0,
        band: (0.02, 0.3),
    },
    Depth {
        reach: 26.0,
        speed: 3.2,
        flap: 4.0,
        band: (0.2, 0.75),
    },
    Depth {
        reach: 40.0,
        speed: 7.0,
        flap: 5.0,
        band: (0.45, 0.95),
    },
];

struct Blade {
    x: f64,
    y: f64,
    tall: f64,
    color: u32,
    lean: f64,
}

struct Bloom {
    x: f64,
    y: f64,
    stem: f64,
    color: u32,
}

struct Butterfly {
    depth: usize,
    x: f64,
    y: f64,
    dir: f64,
    ry: f64,
    rate: f64,
    phase: f64,
    color: u32,
}

struct Seed {
    x: f64,
    y: f64,
    speed: f64,
    phase: f64,
}

/// `ground` is 0 where the sky shows through; `sheen` marks the grass that turns pale when a gust passes.
struct Layout {
    width: usize,
    height: usize,
    horizon: f64,
    ground: Vec<u32>,
    sheen: Vec<bool>,
    blades: Vec<Blade>,
    blooms: Vec<Bloom>,
    butterflies: Vec<Butterfly>,
    seeds: Vec<Seed>,
    clouds: Vec<Cloud>,
}

fn plan(width: usize, height: usize) -> Layout {
    let (w, h) = (width as f64, height as f64);
    let horizon = js_max(1.0, js_round(h * 0.3));
    let mut land = Canvas::new(width, height);
    let hill_top = |x: f64| horizon - js_round(1.0 + fbm(x * 0.03, 1.0, 60.0) * h * 0.16);
    let mut sheen = vec![false; width * height];
    for x in 0..width {
        let xf = x as f64;
        let first = js_max(0.0, hill_top(xf));
        for y in (first as usize)..height {
            let yf = y as f64;
            let depth = clamp01((yf - horizon) / (h - horizon));
            let patch = fbm(xf * (0.03 + depth * 0.06), yf * 0.14, 61.0) - 0.5;
            let color = if yf < horizon {
                band(&HILLS, 0.5 + patch * 0.6, xf, yf, 0.6)
            } else {
                band(&FIELD, pow(depth, 0.8) + patch * 0.3, xf, yf, 1.3)
            };
            land.set(xf, yf, color);
            if yf > horizon && hash(xf * 0.37 + yf * 7.9) < 0.18 + depth * 0.25 {
                sheen[y * width + x] = true;
            }
        }
    }
    for index in 0..js_round(w / 8.0) as usize {
        let index = index as f64;
        let x = hash(index + 0.13) * w;
        let radius = 1.0 + hash(index + 0.29) * 1.6;
        disc(
            &mut land,
            x,
            hill_top(x.floor()) - radius * 0.5,
            radius,
            |px, py, _, dx, dy| {
                band(
                    &TREE_TONES,
                    clamp01(0.5 + (dx + dy) / (radius * 2.0)),
                    px,
                    py,
                    1.0,
                )
            },
        );
    }
    scatter_flowers(&mut land, w, h, horizon);
    let reach = js_max(3.0, js_round(h * 0.3));
    let blades = plan_blades(width, h, reach);
    let bloom_count = js_max(2.0, js_round(w / 26.0));
    let blooms = (0..bloom_count as usize)
        .map(|index| {
            let index = index as f64;
            Bloom {
                x: (index + 0.3 + hash(index + 0.61) * 0.4) * (w / bloom_count),
                y: h - 1.0 - (hash(index + 0.63) * 2.0).floor(),
                stem: js_max(3.0, js_round(reach * (0.5 + hash(index + 0.65) * 0.5))),
                color: *pick(&BLOOM_TONES, index * 3.0 + 1.0),
            }
        })
        .collect();
    let seeds = (0..js_max(3.0, js_round(w / 16.0)) as usize)
        .map(|index| {
            let index = index as f64;
            Seed {
                x: hash(index + 0.71) * w,
                y: horizon * 0.6 + hash(index + 0.73) * (h - horizon * 0.6) * 0.8,
                speed: 2.0 + hash(index + 0.77) * 4.0,
                phase: hash(index + 0.79) * 50.0,
            }
        })
        .collect();
    Layout {
        width,
        height,
        horizon,
        ground: land.pixels,
        sheen,
        blades,
        blooms,
        butterflies: plan_butterflies(w, h, horizon),
        seeds,
        clouds: plan_clouds(width, height, 0.04, 0.18),
    }
}

fn scatter_flowers(land: &mut Canvas, w: f64, h: f64, horizon: f64) {
    let flowers = js_round(w * (h - horizon) / 40.0);
    let mut index = 0.0;
    while index < flowers {
        let depth = pow(hash(index + 0.41), 0.8);
        let y = (horizon + 1.0 + depth * (h - horizon - 1.0)).floor();
        let x = (hash(index + 0.57) * w).floor();
        let color = *pick(
            &PETALS,
            noise(x * 0.05, y * 0.05, 62.0) * PETALS.len() as f64 * 1.6,
        );
        land.set(
            x,
            y,
            if depth < 0.35 {
                mix(color, FIELD[1], 0.4)
            } else {
                color
            },
        );
        if depth > 0.6 && hash(index + 0.77) > 0.5 {
            land.set(x - 1.0, y, color);
            land.set(x + 1.0, y, color);
            land.set(x, y - 1.0, color);
            land.set(
                x,
                y,
                if color == 0xf6d24f {
                    0xc0702a
                } else {
                    0xf6d24f
                },
            );
        }
        index += 1.0;
    }
}

fn plan_blades(width: usize, h: f64, reach: f64) -> Vec<Blade> {
    let mut blades = Vec::new();
    for x in 0..width {
        let x = x as f64;
        for row in 0..2 {
            let row = f64::from(row);
            if hash(x * 0.91 + row * 5.3) > 0.7 {
                continue;
            }
            let rows = if row == 0.0 { 1.0 } else { 0.6 };
            blades.push(Blade {
                x,
                y: h - 1.0 - (hash(x * 2.07 + row) * reach * 0.35).floor() - row * 2.0,
                tall: 2.0 + (hash(x * 1.31 + row) * js_min(9.0, reach * 0.6) * rows).floor(),
                color: *pick(
                    &BLADE_TONES,
                    hash(x * 2.71 + row) * BLADE_TONES.len() as f64,
                ),
                lean: (hash(x * 3.3 + row) - 0.5) * 0.8,
            });
        }
    }
    blades
}

fn plan_butterflies(w: f64, h: f64, horizon: f64) -> Vec<Butterfly> {
    let counts = [
        js_max(2.0, js_round(w / 40.0)),
        js_max(2.0, js_round(w / 45.0)),
        js_max(1.0, js_round(w / 90.0)),
    ];
    let mut butterflies = Vec::new();
    for (depth, count) in counts.into_iter().enumerate() {
        let (from, to) = DEPTHS[depth].band;
        for index in 0..count as usize {
            let seed = depth as f64 * 37.0 + index as f64;
            butterflies.push(Butterfly {
                depth,
                x: hash(seed + 0.15) * (w + 40.0),
                y: horizon + (from + hash(seed + 0.35) * (to - from)) * (h - horizon),
                dir: if hash(seed + 0.45) > 0.5 { 1.0 } else { -1.0 },
                ry: (1.0 + hash(seed + 0.75) * 3.0) * (1.0 + depth as f64 * 0.6),
                rate: 0.25 + hash(seed + 0.95) * 0.35,
                phase: hash(seed + 0.05) * 100.0,
                color: *pick(&WINGS, seed),
            });
        }
    }
    butterflies
}

/// How hard the wind blows at a column: gusts roll across the field from left to right.
fn gust(x: f64, seconds: f64) -> f64 {
    smoothstep(sin(x * 0.045 - seconds * 1.1 + sin(seconds * 0.17) * 2.0) * 0.5 + 0.5)
        * (0.6 + 0.4 * sin(seconds * 0.31))
}

/// The grass a gust passes over turns its pale undersides up, in two steps so few cells change at once.
fn draw_sheen(canvas: &mut Canvas, layout: &Layout, seconds: f64) {
    let (width, height) = (layout.width, layout.height);
    let first = layout.horizon as usize + 1;
    for x in 0..width {
        let lift = js_round(gust(x as f64, seconds) * 2.0) / 2.0;
        if lift <= 0.0 {
            continue;
        }
        for y in first..height {
            if !layout.sheen[y * width + x] {
                continue;
            }
            let (xf, yf) = (x as f64, y as f64);
            canvas.set(xf, yf, mix(canvas.get(xf, yf), 0xe4f0b0, lift * 0.32));
        }
    }
}

fn draw_blades(canvas: &mut Canvas, layout: &Layout, seconds: f64) {
    for blade in &layout.blades {
        let wind =
            js_round(gust(blade.x, seconds) * 2.2 + sin(seconds * 0.9 + blade.x * 0.2) * 0.5);
        let mut step = 0.0;
        while step < blade.tall {
            let share = step / blade.tall;
            canvas.set(
                blade.x + js_round((blade.lean + wind) * share * share * 1.6),
                blade.y - step,
                if share > 0.7 {
                    mix(blade.color, 0xb8d880, 0.3)
                } else {
                    blade.color
                },
            );
            step += 1.0;
        }
    }
}

const BLOOM_PETALS: [(f64, f64); 8] = [
    (-1.0, 0.0),
    (1.0, 0.0),
    (0.0, -1.0),
    (0.0, 1.0),
    (-1.0, -1.0),
    (1.0, -1.0),
    (-2.0, 0.0),
    (2.0, 0.0),
];

fn draw_blooms(canvas: &mut Canvas, layout: &Layout, seconds: f64) {
    for bloom in &layout.blooms {
        let wind = gust(bloom.x, seconds) * 2.4 + sin(seconds * 0.8 + bloom.x) * 0.4;
        let mut x = bloom.x;
        let mut step = 0.0;
        while step < bloom.stem {
            x = bloom.x + wind * pow(step / bloom.stem, 2.0);
            canvas.set(x, bloom.y - step, 0x3d6e2c);
            step += 1.0;
        }
        let top = bloom.y - bloom.stem;
        for (dx, dy) in BLOOM_PETALS {
            let color = if dy == -1.0 && dx != 0.0 {
                mix(bloom.color, 0xffffff, 0.3)
            } else {
                bloom.color
            };
            canvas.set(x + dx, top + dy, color);
        }
        let heart = if bloom.color == 0xf3c94a {
            0xb8642a
        } else {
            0xf3c94a
        };
        canvas.set(x, top, heart);
    }
}

fn draw_seeds(canvas: &mut Canvas, layout: &Layout, seconds: f64) {
    let span = layout.width as f64 + 10.0;
    for seed in &layout.seeds {
        let drift = seconds * seed.speed * (0.5 + gust(seed.x, seconds));
        let x = ((seed.x + drift) % span + span) % span - 5.0;
        let y = seed.y + sin(seconds * 0.7 + seed.phase) * 3.0;
        canvas.set(x, y, mix(canvas.get(x, y), SEED_COLOR, 0.8));
    }
}

/// How far the clicks have pushed a butterfly: away from each click, quickly, then drifting back on course.
fn fled(x: f64, y: f64, reach: f64, touches: &[Touch]) -> (f64, f64, bool) {
    let (mut dx, mut dy, mut fear) = (0.0, 0.0, false);
    for touch in touches {
        let away = hypot(x - touch.x, (y - touch.y) * 1.6);
        if away > reach {
            continue;
        }
        let spread = if touch.age < 0.6 {
            smoothstep(touch.age / 0.6)
        } else {
            1.0 - smoothstep((touch.age - 0.6) / (FLEE_SECONDS - 0.6))
        };
        let push = spread * (1.0 - away / reach) * reach;
        let angle = if away < 0.5 {
            -PI / 2.0
        } else {
            atan2(y - touch.y, x - touch.x)
        };
        dx += cos(angle) * push * 1.3;
        dy += sin(angle) * push * 0.6 - push * 0.5;
        fear = fear || touch.age < 1.5;
    }
    (dx, dy, fear)
}

struct Where {
    x: f64,
    y: f64,
    beat: f64,
}

fn locate(fly: &Butterfly, layout: &Layout, seconds: f64, touches: &[Touch]) -> Where {
    let Depth {
        speed, reach, flap, ..
    } = DEPTHS[fly.depth];
    let span = layout.width as f64 + 40.0;
    let time = seconds * fly.rate + fly.phase;
    let surge = 0.6 + 0.4 * sin(time * 0.7);
    let travel = fly.x + fly.dir * seconds * speed * surge + sin(time * 1.3) * 6.0;
    let base_x = (travel % span + span) % span - 20.0;
    let base_y = fly.y
        + sin(time * 1.9 + 1.0) * fly.ry
        + sin(seconds * 6.0 + fly.phase) * (0.4 + fly.depth as f64 * 0.3);
    let (dx, dy, fear) = fled(base_x, base_y, reach, touches);
    let rate = if fear { flap * 2.5 } else { flap };
    Where {
        x: js_round(base_x + dx),
        y: js_round(js_max(2.0, js_min(layout.height as f64 - 1.0, base_y + dy))),
        beat: (seconds * rate + fly.phase).floor() % 4.0,
    }
}

/// One pixel of a wing: its offset from the body and which tone it takes.
#[derive(Clone, Copy)]
struct Wing {
    dx: f64,
    dy: f64,
    tone: usize,
}

/// Reads a wing picture into pixels around the body, which sits at the bottom of the middle column. `0` is the
/// wing, `1` its shade, `2` its pale tip, `.` empty.
fn wings_from(rows: &[&str]) -> Vec<Wing> {
    let middle = (rows[0].len() / 2) as f64;
    let count = rows.len() as f64;
    let mut wings = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, cell) in row.chars().enumerate() {
            if let Some(tone) = cell.to_digit(10) {
                wings.push(Wing {
                    dx: x as f64 - middle,
                    dy: y as f64 - count + 1.0,
                    tone: tone as usize,
                });
            }
        }
    }
    wings
}

type Shapes = [[Vec<Wing>; 4]; 3];

/// Wing pictures for each beat at each depth: open, half, shut, half.
fn shapes() -> Shapes {
    [
        [
            wings_from(&["0.0"]),
            wings_from(&["0.0", "..."]),
            wings_from(&[".0.", "..."]),
            wings_from(&["0.0", "..."]),
        ],
        [
            wings_from(&["2...2", "00.00", ".1.1."]),
            wings_from(&[".2.2.", ".0.0.", ".1.1."]),
            wings_from(&["..2..", "..0..", "....."]),
            wings_from(&[".2.2.", ".0.0.", ".1.1."]),
        ],
        [
            wings_from(&[
                ".22.....22.",
                "2000...0002",
                ".0000.0000.",
                "..110.011..",
                "..11...11..",
                "...........",
            ]),
            wings_from(&[
                "..22...22..",
                "...00.00...",
                "...00.00...",
                "....1.1....",
                "...........",
            ]),
            wings_from(&["2", "0", "0", "0", "."]),
            wings_from(&[
                "..22...22..",
                "...00.00...",
                "...00.00...",
                "....1.1....",
                "...........",
            ]),
        ],
    ]
}

fn draw_butterflies(
    canvas: &mut Canvas,
    layout: &Layout,
    shapes: &Shapes,
    seconds: f64,
    touches: &[Touch],
    depth: usize,
) {
    let haze = if depth == 0 { 0.35 } else { 0.0 };
    for fly in layout.butterflies.iter().filter(|fly| fly.depth == depth) {
        let Where { x, y, beat } = locate(fly, layout, seconds, touches);
        let tones = [
            fly.color,
            mix(fly.color, 0x1c1a24, 0.4),
            mix(fly.color, 0xffffff, 0.35),
        ]
        .map(|tone| mix(tone, 0xc8dcc0, haze));
        if (0.0..4.0).contains(&beat) {
            for wing in &shapes[depth][beat as usize] {
                canvas.set(x + wing.dx, y + wing.dy, tones[wing.tone]);
            }
        }
        let body = depth + if depth == 2 { 2 } else { 0 };
        for segment in 0..body {
            canvas.set(x, y - segment as f64, 0x2a2430);
        }
    }
}

fn draw_sparks(canvas: &mut Canvas, touches: &[Touch], mood: Mood) {
    let dark = darkness(&mood, 0.45);
    if dark <= 0.0 {
        return;
    }
    for touch in touches {
        for spark in 0..4 {
            let spark = f64::from(spark);
            let rise = touch.age * (3.0 + spark);
            let blink = js_max(0.0, sin(touch.age * 3.0 + spark * 1.7))
                * (1.0 - touch.age / FLEE_SECONDS)
                * dark;
            canvas.light(
                touch.x + sin(touch.age * 1.3 + spark * 2.0) * (2.0 + spark),
                touch.y - rise,
                mix(0x1a2a20, 0xfff6a8, blink),
            );
        }
    }
}

/// A field worked out once per size, painted far to near: small butterflies far off, gusts rolling through the
/// grass, then tall grass and flowers up front with the nearest butterflies passing before them. Fireflies take
/// over at night. A click scatters the butterflies.
pub struct Meadow {
    layout: Option<Layout>,
    shapes: Shapes,
    touches: Touches,
    shown: Vec<Touch>,
}

pub fn create() -> Box<dyn Scene> {
    Box::new(Meadow {
        layout: None,
        shapes: shapes(),
        touches: Touches::new(FLEE_SECONDS),
        shown: Vec::new(),
    })
}

impl Scene for Meadow {
    fn id(&self) -> &str {
        "meadow"
    }

    fn name(&self) -> &str {
        "Meadow"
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
        self.touches.add(f64::from(x), f64::from(y));
    }

    fn busy(&self) -> bool {
        self.touches.busy()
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
        for (pixel, &ground) in canvas.pixels.iter_mut().zip(&layout.ground) {
            if ground != 0 {
                *pixel = ground;
            }
        }
        draw_sheen(canvas, layout, seconds);
        self.shown = self.touches.at(seconds);
        let flying = mood.daylight > 0.35 && mood.rain < 0.5;
        if flying {
            for depth in [0, 1] {
                draw_butterflies(canvas, layout, &self.shapes, seconds, &self.shown, depth);
            }
        }
        draw_blades(canvas, layout, seconds);
        draw_blooms(canvas, layout, seconds);
        if flying {
            draw_butterflies(canvas, layout, &self.shapes, seconds, &self.shown, 2);
        }
        if mood.rain < 0.5 {
            draw_seeds(canvas, layout, seconds);
        }
    }

    fn lights(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood) {
        draw_fireflies(canvas, seconds, mood);
        draw_sparks(canvas, &self.shown, mood);
    }
}
