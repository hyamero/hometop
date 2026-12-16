use super::*;
use crate::core::jsmath::{cos, hypot};

struct Pattern {
    base: &'static str,
    spots: &'static [(usize, &'static str)],
    fin: &'static str,
}

/// A kohaku: white with red patches.
const KOHAKU: Pattern = Pattern {
    base: "#f5f0e6",
    spots: &[
        (1, "#e24a30"),
        (2, "#e24a30"),
        (5, "#e24a30"),
        (6, "#e24a30"),
    ],
    fin: "#dcd6cc",
};

const RADII: [f64; 10] = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5];

struct Loop {
    centre: [f64; 2],
    radii: [f64; 2],
    speed: f64,
}

const SWIM: Loop = Loop {
    centre: [35.0, 9.6],
    radii: [13.0, 5.2],
    speed: 0.1,
};

const PADS: [[f64; 3]; 4] = [
    [5.0, 9.0, 1.8],
    [27.0, 7.2, 1.4],
    [51.0, 4.0, 2.4],
    [30.0, 15.0, 1.4],
];

struct Part {
    x: f64,
    y: f64,
    r: f64,
    ax: f64,
    ay: f64,
}

fn spine(swim: &Loop, t: f64) -> Vec<Part> {
    let at = |u: f64| {
        [
            swim.centre[0] + swim.radii[0] * cos(u),
            swim.centre[1] + swim.radii[1] * sin(u),
        ]
    };
    let mut u = swim.speed * t;
    let [mut px, mut py] = at(u);
    let mut parts = Vec::with_capacity(RADII.len());
    let step = 0.01 * swim.speed.signum();
    for (i, &r) in RADII.iter().enumerate() {
        let [nx, ny] = at(u - step * 4.0);
        let dist = hypot(px - nx, py - ny);
        let len = if dist == 0.0 { 1.0 } else { dist };
        let ax = (px - nx) / len;
        let ay = (py - ny) / len;
        let sway = sin(t * 6.0 - i as f64 * 0.8) * (i as f64 / RADII.len() as f64) * 0.8;
        parts.push(Part {
            x: px - ay * sway,
            y: py + ax * sway,
            r,
            ax,
            ay,
        });
        let mut gone = 0.0;
        while gone < 1.35 {
            let [qx, qy] = at(u - step);
            gone += hypot(qx - px, qy - py);
            u -= step;
            px = qx;
            py = qy;
        }
    }
    parts
}

fn cell(x: f64, y: f64) -> Option<usize> {
    let inside = x >= 0.0 && x < WIDTH as f64 && y >= 0.0 && y < HEIGHT as f64;
    inside.then(|| y as usize * WIDTH + x as usize)
}

fn paint_koi(px: &mut [Rgb], parts: &[Part], pattern: &Pattern, t: f64, night: bool) {
    let tone = |c: Rgb| if night { mix(c, "#0a1a1e", 0.5) } else { c };
    let flick = sin(t * 6.0) * 0.7;
    let mut seen = [false; WIDTH * HEIGHT];
    let last = parts.len() - 1;
    for (at, reach, back, spread) in [(last, 2.5, 0.5, 2.2), (2, 2.0, 0.0, 3.4)] {
        let part = &parts[at];
        let (bx, by) = (-part.ax, -part.ay);
        for side in [-1.0, 1.0] {
            let mut s = 0.0;
            while s <= reach {
                let out = (spread + flick) * side * (s / reach);
                let fx = (part.x + bx * (back + s) - by * out).floor();
                let fy = (part.y + by * (back + s) + bx * out).floor();
                s += 0.5;
                let Some(i) = cell(fx, fy) else { continue };
                if seen[i] {
                    continue;
                }
                seen[i] = true;
                px[i] = mix(px[i], tone(hex(pattern.fin)), 0.6);
            }
        }
    }
    for (i, part) in parts.iter().enumerate().rev() {
        let col = pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == i)
            .map_or(pattern.base, |&(_, c)| c);
        let r = part.r;
        let mut iy = (part.y - r).floor() - 1.0;
        while iy <= (part.y + r).floor() + 1.0 {
            let mut ix = (part.x - r).floor() - 1.0;
            while ix <= (part.x + r).floor() + 1.0 {
                let dx = ix + 0.5 - part.x;
                let dy = iy + 0.5 - part.y;
                if dx * dx + dy * dy <= r * r
                    && let Some(c) = cell(ix, iy)
                {
                    let lit = -(dx + dy) / (r * 1.41);
                    px[c] = tone(if lit > 0.4 {
                        mix(col, "#ffffff", 0.14)
                    } else if lit < -0.5 {
                        mix(col, "#101418", 0.16)
                    } else {
                        hex(col)
                    });
                }
                ix += 1.0;
            }
            iy += 1.0;
        }
    }
}

/// Mossy rocks along the pond's edges: centre and radius.
const ROCKS: [[f64; 3]; 5] = [
    [1.5, 14.5, 3.2],
    [6.0, 16.0, 2.6],
    [55.0, 12.5, 3.4],
    [50.5, 16.0, 2.4],
    [57.0, 6.0, 2.6],
];

/// A point of the pond bed: a rock, which hides everything over the water, or open water and
/// how deep it is.
#[derive(Clone, Copy)]
enum Bed {
    Rock(Rgb),
    Open { col: Rgb, depth: f64 },
}

/// The still pond bed: depth shading, pebbles and mossy rocks.
fn bed(x: f64, y: f64, night: bool) -> Bed {
    let depth = clamp(
        0.55 + 0.35 * noise(x * 0.07, y * 0.12, 41.0)
            - 0.25 * clamp((x - 40.0) / 18.0)
            - 0.2 * clamp((y - 11.0) / 5.0),
    );
    let mut col = if night {
        mix("#0c2024", "#040c10", depth)
    } else {
        mix("#4a8478", "#1c3c40", depth)
    };
    let pebble = noise(x * 0.45, y * 0.8, 42.0);
    if pebble > 0.68 {
        col = mix(
            col,
            if night { "#122a2c" } else { "#6a9a84" },
            (1.0 - depth) * 0.22,
        );
    } else if pebble < 0.25 {
        col = mix(col, if night { "#020608" } else { "#142a2c" }, 0.14);
    }
    for [rx, ry, rr] in ROCKS {
        let d = hypot(x + 0.5 - rx, (y + 0.5 - ry) * 1.2);
        if d < rr {
            let lit = (rx - x - 0.5 + ry - y - 0.5) / rr;
            let mut rock = hex(if lit > 0.3 {
                "#7a8a78"
            } else if lit < -0.3 {
                "#3a463c"
            } else {
                "#5a6a5a"
            });
            if noise(x * 0.6, y * 0.6, 43.0) > 0.55 {
                rock = mix(rock, "#5a7a3a", 0.6);
            }
            return Bed::Rock(if night {
                mix(rock, "#05090c", 0.72)
            } else {
                rock
            });
        }
        if d < rr + 1.2 {
            let shade = if night { "#020406" } else { "#14282a" };
            col = mix(col, shade, 0.35 * (1.0 - (d - rr) / 1.2));
        }
    }
    Bed::Open { col, depth }
}

/// The moving light on open water: drifting caustics by day, moonlit ripples by night.
fn surface(col: Rgb, depth: f64, x: f64, y: f64, night: bool, t: f64) -> Rgb {
    if night {
        let ripple = sin(x * 0.55 + sin(y * 0.8 + t * 0.3) * 1.6 + t * 0.4)
            * sin(y * 0.9 - x * 0.2 - t * 0.25);
        return mix(col, "#16323a", ripple.max(0.0) * 0.3);
    }
    let v = noise(x * 0.32 + t * 0.12, y * 0.6 - t * 0.08, 44.0)
        + 0.5 * noise(x * 0.5 - t * 0.1, y * 0.9 + t * 0.07, 45.0);
    let line = (v - 0.75).abs();
    if line < 0.06 {
        mix(
            col,
            "#a8dcc8",
            (1.0 - line / 0.06) * 0.3 * (1.0 - depth * 0.6),
        )
    } else {
        col
    }
}

/// Where each of the three petals floats at `t`, leaving out those over the greeting.
fn petals(t: f64) -> impl Iterator<Item = (f64, f64)> {
    (0..3).filter_map(move |i| {
        let i = f64::from(i);
        let px = (t * 0.18 + i * 21.0) % 70.0 - 6.0 + sin(t * 0.3 + i) * 1.2;
        let py = 9.0 + i * 2.3 + sin(t * 0.25 + i * 2.0) * 1.2;
        (!(px < 33.0 && py < 7.0)).then_some((px, py))
    })
}

/// The pond bed with its moving light and a few petals on the surface.
fn water(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let (col, depth) = match bed(x, y, night) {
        Bed::Rock(rock) => return rock,
        Bed::Open { col, depth } => (col, depth),
    };
    let col = surface(col, depth, x, y, night, t);
    for (px, py) in petals(t) {
        if px.floor() == x && py.floor() == y {
            return hex(if night { "#8a6a76" } else { "#f6c8d4" });
        }
        if px.floor() + 1.0 == x && py.floor() == y {
            return hex(if night { "#6a5260" } else { "#e8a8b8" });
        }
    }
    col
}

pub(super) fn frame(night: bool, t: f64) -> Vec<Rgb> {
    let mut px = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            px.push(water(x as f64, y as f64, night, t));
        }
    }
    let body = spine(&SWIM, t);
    let shade = if night { "#030809" } else { "#152c2e" };
    let mut shadow = [false; WIDTH * HEIGHT];
    for part in &body {
        let Part { x, y, r, .. } = *part;
        let mut iy = (y + 1.5 - r).floor();
        while iy <= (y + 1.5 + r).floor() {
            let mut ix = (x + 1.5 - r).floor();
            while ix <= (x + 1.5 + r).floor() {
                let (dx, dy) = (ix + 0.5 - x - 1.5, iy + 0.5 - y - 1.5);
                if dx.powi(2) + dy.powi(2) <= r * r
                    && let Some(c) = cell(ix, iy)
                {
                    shadow[c] = true;
                }
                ix += 1.0;
            }
            iy += 1.0;
        }
    }
    for (c, _) in shadow.iter().enumerate().filter(|(_, on)| **on) {
        px[c] = mix(px[c], shade, 0.35);
    }
    paint_koi(&mut px, &body, &KOHAKU, t, night);
    let lx = 30.0 + 12.0 * sin(t * 0.04);
    let ly = 12.5 + 1.2 * sin(t * 0.07);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (x, y) = (x as f64, y as f64);
            let c = y as usize * WIDTH + x as usize;
            for [cx, cy, r] in PADS {
                let d = hypot(x + 0.5 - cx, y + 0.5 - cy);
                let notch = x + 0.5 > cx && (y + 0.5 - cy).abs() < 0.7;
                if d <= r && !notch {
                    px[c] = if cx == 51.0 && d < 1.1 {
                        hex(if night { "#c9a0b0" } else { "#eeb0c0" })
                    } else {
                        let rim = d < r - 0.8;
                        hex(match (night, rim) {
                            (true, true) => "#16281c",
                            (true, false) => "#1f3524",
                            (false, true) => "#5a8a44",
                            (false, false) => "#6e9c52",
                        })
                    };
                }
            }
            if night {
                let mut col = px[c];
                let d = hypot(x - 45.0, (y - 4.0) * 1.3);
                if d < 3.2 && sin(y * 2.2 + x * 0.3 + t * 1.2).abs() > 0.25 {
                    col = mix(col, "#d8d2c0", (1.0 - d / 3.2) * 0.7);
                }
                let g = hypot(x - lx, y - ly);
                let f = 0.9 + 0.1 * sin(t * 8.0) * sin(t * 2.9);
                if g <= 0.8 {
                    col = mix("#c89850", "#f6cc80", f);
                } else if g < 7.0 {
                    col = mix(col, "#f0c070", (1.0 - g / 7.0).powi(2) * 0.45 * f);
                }
                px[c] = col;
            }
        }
    }
    px
}

/// The fine canvas holds the frame half again as wide and as tall; the rows that do not fit are
/// cut evenly from its top and bottom, so the pond keeps its proportions.
const FINE_SCALE: f64 = FINE_WIDTH as f64 / WIDTH as f64;

/// The fine canvas's pixels, as the frame's coordinates of their centres.
struct Grid {
    width: usize,
    height: usize,
    /// How far down the frame the canvas's top edge sits.
    top: f64,
}

impl Grid {
    fn new() -> Grid {
        let cut = HEIGHT as f64 * FINE_SCALE - FINE_HEIGHT as f64;
        Grid {
            width: FINE_WIDTH,
            height: FINE_HEIGHT,
            top: cut / 2.0 / FINE_SCALE,
        }
    }

    fn centre(&self, i: usize, j: usize) -> (f64, f64) {
        let s = FINE_SCALE;
        ((i as f64 + 0.5) / s, (j as f64 + 0.5) / s + self.top)
    }

    /// The fine pixels whose centres may fall between frame coordinates `lo` and `hi`, on an
    /// axis `count` long whose first pixel starts at frame coordinate `start`.
    fn span(lo: f64, hi: f64, start: f64, count: usize) -> std::ops::Range<usize> {
        let from = ((lo - start) * FINE_SCALE).floor().max(0.0) as usize;
        let to = (((hi - start) * FINE_SCALE).ceil().max(0.0) as usize).min(count);
        from..to.max(from)
    }

    /// Calls `each` with the index and centre of every fine pixel in the box around `x0..x1`,
    /// `y0..y1`.
    fn each_in(&self, x: (f64, f64), y: (f64, f64), mut each: impl FnMut(usize, f64, f64)) {
        for j in Grid::span(y.0, y.1, self.top, self.height) {
            for i in Grid::span(x.0, x.1, 0.0, self.width) {
                let (cx, cy) = self.centre(i, j);
                each(j * self.width + i, cx, cy);
            }
        }
    }
}

/// The koi pond painted finer than the frame: the same shapes sampled at more points, with
/// petals as ellipses, fins as thin fans, and veined, notched pads. The bed and the pads
/// never move, so they are painted once for each size and light.
pub struct Pond {
    grid: Grid,
    night: Option<bool>,
    bed: Vec<Bed>,
    pads: Vec<Option<Rgb>>,
    water: Vec<Rgb>,
    water_at: Option<f64>,
}

impl Default for Pond {
    fn default() -> Pond {
        Pond::new()
    }
}

/// The light on the water drifts so slowly that it steps only this many times a second, while the
/// koi swims at the wallpaper's full rate.
const SURFACE_STEPS: f64 = 4.0;

impl Pond {
    pub fn new() -> Pond {
        Pond {
            grid: Grid::new(),
            night: None,
            bed: Vec::new(),
            pads: Vec::new(),
            water: Vec::new(),
            water_at: None,
        }
    }

    fn keep_still(&mut self, night: bool) {
        if self.night == Some(night) {
            return;
        }
        self.night = Some(night);
        let grid = &self.grid;
        let s = FINE_SCALE;
        let mut bed = Vec::with_capacity(grid.width * grid.height);
        let mut pads = Vec::with_capacity(grid.width * grid.height);
        for j in 0..grid.height {
            for i in 0..grid.width {
                let (x, y) = grid.centre(i, j);
                bed.push(self::bed(x - 0.5 / s, y - 0.5 / s, night));
                pads.push(pad(x, y, night));
            }
        }
        self.bed = bed;
        self.pads = pads;
        self.water_at = None;
    }

    fn keep_water(&mut self, night: bool, t: f64) {
        let at = (t * SURFACE_STEPS).floor() / SURFACE_STEPS;
        if self.water_at == Some(at) {
            return;
        }
        self.water_at = Some(at);
        let grid = &self.grid;
        let s = FINE_SCALE;
        self.water = self
            .bed
            .iter()
            .enumerate()
            .map(|(i, bed)| match *bed {
                Bed::Rock(rock) => rock,
                Bed::Open { col, depth } => {
                    let (x, y) = grid.centre(i % grid.width, i / grid.width);
                    surface(col, depth, x - 0.5 / s, y - 0.5 / s, night, at)
                }
            })
            .collect();
    }

    pub(super) fn frame(&mut self, night: bool, t: f64) -> Vec<Rgb> {
        self.keep_still(night);
        self.keep_water(night, t);
        let grid = &self.grid;
        let mut px = self.water.clone();
        fine_petals(grid, &mut px, night, t);
        let body = spine(&SWIM, t);
        fine_shadow(grid, &mut px, &body, night);
        fine_koi(grid, &mut px, &body, &KOHAKU, t, night);
        for (pixel, pad) in px.iter_mut().zip(&self.pads) {
            if let Some(pad) = pad {
                *pixel = *pad;
            }
        }
        if night {
            moonlight(grid, &mut px, t);
            lantern(grid, &mut px, t);
        }
        px
    }
}

fn fine_petals(grid: &Grid, px: &mut [Rgb], night: bool, t: f64) {
    for (qx, qy) in petals(t) {
        let (ex, ey) = (qx + 1.0, qy + 0.5);
        grid.each_in((ex - 1.1, ex + 1.1), (ey - 0.6, ey + 0.6), |at, x, y| {
            let d = ((x - ex) / 1.1).hypot((y - ey) / 0.6);
            if d < 1.0 {
                px[at] = hex(match (night, x < ex, d < 0.55) {
                    (true, true, _) => "#8a6a76",
                    (true, false, _) => "#6a5260",
                    (false, _, true) => "#f9d6de",
                    (false, _, false) => "#f0b4c4",
                });
            }
        });
    }
}

fn fine_shadow(grid: &Grid, px: &mut [Rgb], body: &[Part], night: bool) {
    let shade = if night { "#030809" } else { "#152c2e" };
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for part in body {
        x0 = x0.min(part.x + 1.5 - part.r);
        x1 = x1.max(part.x + 1.5 + part.r);
        y0 = y0.min(part.y + 1.5 - part.r);
        y1 = y1.max(part.y + 1.5 + part.r);
    }
    grid.each_in((x0, x1), (y0, y1), |at, x, y| {
        let under = body
            .iter()
            .any(|p| (x - p.x - 1.5).powi(2) + (y - p.y - 1.5).powi(2) <= p.r * p.r);
        if under {
            px[at] = mix(px[at], shade, 0.35);
        }
    });
}

fn fine_koi(grid: &Grid, px: &mut [Rgb], parts: &[Part], pattern: &Pattern, t: f64, night: bool) {
    let tone = |c: Rgb| if night { mix(c, "#0a1a1e", 0.5) } else { c };
    let flick = (t * 6.0).sin() * 0.7;
    let fin = tone(hex(pattern.fin));
    let last = parts.len() - 1;
    for (at, reach, back, spread) in [(last, 2.5, 0.5, 2.2), (2, 2.0, 0.0, 3.4)] {
        let part = &parts[at];
        let (ax, ay) = (part.ax, part.ay);
        for side in [-1.0, 1.0] {
            let rx = part.x - ax * back;
            let ry = part.y - ay * back;
            let tipx = part.x - ax * (back + reach) + ay * (spread + flick) * side;
            let tipy = part.y - ay * (back + reach) - ax * (spread + flick) * side;
            let (vx, vy) = (tipx - rx, tipy - ry);
            let len2 = vx * vx + vy * vy;
            let xs = (rx.min(tipx) - 0.6, rx.max(tipx) + 0.6);
            let ys = (ry.min(tipy) - 0.6, ry.max(tipy) + 0.6);
            grid.each_in(xs, ys, |i, x, y| {
                let u = clamp(((x - rx) * vx + (y - ry) * vy) / len2);
                let d = (x - rx - vx * u).hypot(y - ry - vy * u);
                if d < 0.35 + 0.25 * u {
                    px[i] = mix(px[i], fin, 0.35 + 0.3 * (1.0 - u));
                }
            });
        }
    }
    for (i, part) in parts.iter().enumerate().rev() {
        let col = pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == i)
            .map_or(pattern.base, |&(_, c)| c);
        let r = part.r;
        let xs = (part.x - r, part.x + r);
        let ys = (part.y - r, part.y + r);
        grid.each_in(xs, ys, |at, x, y| {
            let (dx, dy) = (x - part.x, y - part.y);
            if dx * dx + dy * dy > r * r {
                return;
            }
            let lit = -(dx + dy) / (r * 1.41);
            px[at] = tone(match lit {
                l if l > 0.45 => mix(col, "#ffffff", 0.2),
                l if l > 0.15 => mix(col, "#ffffff", 0.08),
                l if l < -0.55 => mix(col, "#101418", 0.2),
                l if l < -0.25 => mix(col, "#101418", 0.08),
                _ => hex(col),
            });
        });
    }
}

/// The lily pad, or the flower on the big one, over the pond at (`x`, `y`): each pad notched,
/// with veins fanning from its centre.
fn pad(x: f64, y: f64, night: bool) -> Option<Rgb> {
    let mut found = None;
    for [cx, cy, r] in PADS {
        let d = (x - cx).hypot(y - cy);
        let notch = x > cx && (y - cy).abs() < 0.18 + (x - cx) * 0.35;
        if d > r || notch {
            continue;
        }
        let vein = ((y - cy).atan2(x - cx) * 5.0).sin().abs() < 0.12 && d > 0.4;
        let flower = cx == 51.0 && d < 1.1;
        found = Some(hex(match (night, flower) {
            (true, true) if d < 0.45 => "#e0c080",
            (true, true) => "#c9a0b0",
            (false, true) if d < 0.45 => "#f6d870",
            (false, true) if d < 0.8 => "#f4c4d0",
            (false, true) => "#eeb0c0",
            (true, false) if vein => "#22382a",
            (true, false) if d < r - 0.5 => "#16281c",
            (true, false) => "#1f3524",
            (false, false) if vein => "#82ae64",
            (false, false) if d < r - 0.5 => "#5a8a44",
            (false, false) => "#6e9c52",
        }));
    }
    found
}

/// The moon's broken reflection on the water.
fn moonlight(grid: &Grid, px: &mut [Rgb], t: f64) {
    const REACH: f64 = 3.2;
    grid.each_in(
        (45.5 - REACH, 45.5 + REACH),
        (4.5 - 2.5, 4.5 + 2.5),
        |at, x, y| {
            let d = (x - 45.5).hypot((y - 4.5) * 1.3);
            if d < REACH && (y * 2.2 + x * 0.3 + t * 1.2).sin().abs() > 0.25 {
                px[at] = mix(px[at], "#d8d2c0", (1.0 - d / REACH) * 0.7);
            }
        },
    );
}

/// A floating lantern and its warm glow, flickering as it drifts.
fn lantern(grid: &Grid, px: &mut [Rgb], t: f64) {
    const GLOW: f64 = 7.0;
    let lx = 30.0 + 12.0 * (t * 0.04).sin() + 0.5;
    let ly = 12.5 + 1.2 * (t * 0.07).sin() + 0.5;
    let f = 0.9 + 0.1 * (t * 8.0).sin() * (t * 2.9).sin();
    grid.each_in(
        (lx - GLOW, lx + GLOW),
        (ly - GLOW, ly + GLOW),
        |at, x, y| {
            let g = (x - lx).hypot(y - ly);
            if g <= 0.8 {
                px[at] = mix("#c89850", "#f6cc80", f * (1.0 - g * 0.3));
            } else if g < GLOW {
                px[at] = mix(px[at], "#f0c070", (1.0 - g / GLOW).powi(2) * 0.45 * f);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fine pixel at frame point (`x`, `y`).
    fn at(pond: &Pond, x: f64, y: f64) -> usize {
        let i = (x * FINE_SCALE) as usize;
        let j = ((y - pond.grid.top) * FINE_SCALE) as usize;
        j * pond.grid.width + i
    }

    #[test]
    fn the_fine_pond_is_87_by_20_and_shows_the_flowers_heart() {
        let mut pond = Pond::new();
        assert_eq!((pond.grid.width, pond.grid.height), (87, 20));
        let heart = at(&pond, 50.7, 4.1);
        let petal = at(&pond, 50.8, 3.0);
        let day = pond.frame(false, 0.0);
        assert_eq!(day.len(), 87 * 20);
        assert_eq!((day[heart], day[petal]), (hex("#f6d870"), hex("#eeb0c0")));
        let night = pond.frame(true, 0.0);
        assert_eq!(
            night[heart],
            hex("#e0c080"),
            "the still layers follow the light"
        );
    }

    #[test]
    fn the_rows_that_do_not_fit_are_cut_evenly_from_the_top_and_bottom() {
        let pond = Pond::new();
        let top = pond.grid.centre(0, 0).1 - 0.5 / FINE_SCALE;
        let bottom = pond.grid.centre(0, FINE_HEIGHT - 1).1 + 0.5 / FINE_SCALE;
        assert!((top - (HEIGHT as f64 - bottom)).abs() < 1e-9);
        assert!((bottom - top - FINE_HEIGHT as f64 / FINE_SCALE).abs() < 1e-9);
    }

    #[test]
    fn each_pad_keeps_a_notch_open_to_the_water_on_its_right() {
        let [cx, cy, r] = PADS[0];
        assert!(pad(cx - r + 0.3, cy, false).is_some());
        assert!(pad(cx + r - 0.3, cy, false).is_none());
    }

    #[test]
    fn the_lantern_glows_only_at_night() {
        let mut pond = Pond::new();
        let lamp = at(&pond, 30.5, 13.0);
        let day = pond.frame(false, 0.0)[lamp];
        let night = pond.frame(true, 0.0)[lamp];
        assert!(night[0] > 150.0 && night[0] > night[2], "{night:?}");
        assert!(day[0] < 150.0, "{day:?}");
    }
}
