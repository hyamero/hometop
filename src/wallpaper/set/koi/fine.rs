//! The koi pond drawn at the fine canvases' own resolution: the same bed, koi, pads and life as
//! the 58 × 16 pond, each shape traced per fine pixel instead of per scene pixel. The koi is one
//! smooth tapered body with translucent paired fins and a forked tail.

use super::*;
use crate::core::jsmath::{atan2, cos, hypot};

/// How wide the koi is at each spine disc on the fine canvases: slimmer than the 58 × 16 discs,
/// so it reads long and tapered rather than round.
const WIDTHS: [f64; 10] = [1.2, 1.55, 1.7, 1.65, 1.5, 1.3, 1.08, 0.85, 0.62, 0.45];
/// How far the tail reaches behind the last disc, and how wide it fans.
const TAIL_BACK: f64 = 0.3;
const TAIL_REACH: f64 = 2.3;
const TAIL_SPREAD: f64 = 1.5;
/// The paired fins: where along the spine they grow, how long and wide they are, and how far
/// they splay out from the body.
const FINS: [Fin; 2] = [
    Fin {
        at: 1.7,
        long: 2.1,
        wide: 0.8,
        splay: 0.95,
    },
    Fin {
        at: 4.6,
        long: 1.1,
        wide: 0.45,
        splay: 0.7,
    },
];
/// How far the koi swims higher than in the 58 × 16 pond, and how much flatter its loop is, so
/// the fine canvas's crop and the window's bottom fade don't hide it at either end.
const RISE: f64 = 0.3;
const FLATTER: f64 = 0.72;
/// The way the light falls on the koi: from the upper left and above.
const LIGHT: [f64; 3] = [-0.45, -0.5, 0.74];

struct Fin {
    at: f64,
    long: f64,
    wide: f64,
    splay: f64,
}

/// Where a point lies on the body: how far along the spine from the head, in discs, and its
/// offset from the spine as a share of the body's width there.
struct OnBody {
    along: f64,
    offset: [f64; 2],
}

struct Fish {
    parts: Vec<Part>,
    pattern: &'static Pattern,
    /// Where the tail starts, the way it points, the way across it, and how wide it opens.
    tail: [f64; 2],
    back: [f64; 2],
    across: [f64; 2],
    spread: f64,
    /// Each paired fin's root and the way it points, one per side.
    fins: Vec<([f64; 2], [f64; 2], &'static Fin)>,
    /// A box round the body, its fins, shadow and tail: left, top, right, bottom.
    bounds: [f64; 4],
}

impl Fish {
    fn new(swim: &Loop, pattern: &'static Pattern, nth: f64, t: f64) -> Fish {
        let raised = Loop {
            centre: [swim.centre[0], swim.centre[1] - RISE],
            radii: [swim.radii[0], swim.radii[1] * FLATTER],
            ..*swim
        };
        let parts = spine(&raised, nth, t);
        let last = &parts[parts.len() - 1];
        let back = [-last.ax, -last.ay];
        let mut fins = Vec::with_capacity(FINS.len() * 2);
        for (n, fin) in FINS.iter().enumerate() {
            let i = fin.at.floor() as usize;
            let (a, b, h) = (&parts[i], &parts[i + 1], fin.at.fract());
            let root = [a.x + (b.x - a.x) * h, a.y + (b.y - a.y) * h];
            let (ax, ay) = (a.ax + (b.ax - a.ax) * h, a.ay + (b.ay - a.ay) * h);
            let width = WIDTHS[i] + (WIDTHS[i + 1] - WIDTHS[i]) * h;
            for side in [-1.0, 1.0] {
                let beat = 0.3 * sin(t * 4.0 + nth + side + n as f64);
                let angle = -side * (fin.splay + beat);
                let (c, s) = (cos(angle), sin(angle));
                let way = [-ax * c + ay * s, -ax * s - ay * c];
                let out = [-ay * side, ax * side];
                fins.push((
                    [
                        root[0] + out[0] * width * 0.7,
                        root[1] + out[1] * width * 0.7,
                    ],
                    way,
                    fin,
                ));
            }
        }
        let reach = TAIL_BACK + TAIL_REACH + TAIL_SPREAD + 0.7;
        let bounds = parts.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], p| [l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)],
        );
        let margin = 2.0 + FINS[0].long;
        let bounds = [
            (bounds[0] - margin).min(last.x - reach),
            (bounds[1] - margin).min(last.y - reach),
            (bounds[2] + margin + 1.5).max(last.x + reach),
            (bounds[3] + margin + 1.5).max(last.y + reach),
        ];
        Fish {
            bounds,
            tail: [last.x + back[0] * TAIL_BACK, last.y + back[1] * TAIL_BACK],
            across: [-back[1], back[0]],
            back,
            spread: TAIL_SPREAD + sin(t * 6.0 + nth) * 0.6,
            fins,
            parts,
            pattern,
        }
    }

    fn near(&self, x: f64, y: f64) -> bool {
        let [l, t, r, b] = self.bounds;
        (l..=r).contains(&x) && (t..=b).contains(&y)
    }

    /// Where (`x`, `y`) lies on the body, if it does: the body is swept along the spine from
    /// disc to disc, its width easing between them, so it bends without gaps or lumps.
    fn on_body(&self, x: f64, y: f64) -> Option<OnBody> {
        let mut best: Option<(f64, OnBody)> = None;
        for (i, pair) in self.parts.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let (sx, sy) = (b.x - a.x, b.y - a.y);
            let length = sx * sx + sy * sy;
            let h = if length == 0.0 {
                0.0
            } else {
                clamp(((x - a.x) * sx + (y - a.y) * sy) / length)
            };
            let (cx, cy) = (a.x + sx * h, a.y + sy * h);
            let width = WIDTHS[i] + (WIDTHS[i + 1] - WIDTHS[i]) * h;
            let depth = width - hypot(x - cx, y - cy);
            if depth >= 0.0 && best.as_ref().is_none_or(|(d, _)| depth / width > *d) {
                let on = OnBody {
                    along: i as f64 + h,
                    offset: [(x - cx) / width, (y - cy) / width],
                };
                best = Some((depth / width, on));
            }
        }
        best.map(|(_, on)| on)
    }

    /// Whether (`x`, `y`) lies in the tail: a fan widening behind the body, forked at its end.
    fn in_tail(&self, x: f64, y: f64) -> bool {
        let (dx, dy) = (x - self.tail[0], y - self.tail[1]);
        let along = dx * self.back[0] + dy * self.back[1];
        let out = (dx * self.across[0] + dy * self.across[1]).abs();
        if !(0.0..=TAIL_REACH).contains(&along) {
            return false;
        }
        let k = along / TAIL_REACH;
        let width = 0.4 + self.spread.abs() * k;
        let fork = k > 0.8 && out < width * (k - 0.8) * 2.5;
        out <= width && !fork
    }

    /// Whether (`x`, `y`) lies in a paired fin: a rounded paddle, narrow at its root.
    fn in_fin(&self, x: f64, y: f64) -> bool {
        self.fins.iter().any(|&(root, way, fin)| {
            let (dx, dy) = (x - root[0], y - root[1]);
            let along = (dx * way[0] + dy * way[1]) / fin.long;
            let out = (-dx * way[1] + dy * way[0]).abs();
            (0.0..=1.0).contains(&along)
                && out <= fin.wide * (along.sqrt() * (1.0 - along.powi(4))).max(0.0)
        })
    }

    /// The body's colour at (`x`, `y`): its pattern by how far along the spine it lies, with
    /// gently wavering edges, shaded like a tube lit from the upper left.
    fn body(&self, at: Sample, x: f64, y: f64) -> Option<Rgb> {
        let OnBody { along, offset } = self.on_body(x, y)?;
        let [ox, oy] = offset;
        let rim = hypot(ox, oy).min(1.0);
        let oz = (1.0 - rim * rim).sqrt();
        let lit = ox * LIGHT[0] + oy * LIGHT[1] + oz * LIGHT[2];
        let patch = (along + 0.35 * sin((ox - oy) * 2.6 + along * 1.7))
            .round()
            .max(0.0) as usize;
        let col = self
            .pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == patch)
            .map_or(self.pattern.base, |&(_, c)| c);
        let mut c = hex(col);
        c = mix(c, "#ffffff", 0.22 * clamp((lit - 0.8) / 0.2));
        c = mix(c, "#101418", 0.3 * clamp((0.5 - lit) / 0.5));
        c = mix(c, "#2a1c14", 0.25 * clamp((rim - 0.86) / 0.14));
        if (2.0..5.5).contains(&along) && rim < 0.14 {
            c = mix(c, self.pattern.fin, 0.3);
        }
        if at.speck(130.0) < 0.05 && rim < 0.7 {
            c = mix(c, "#ffffff", 0.12);
        }
        Some(c)
    }

    fn in_shadow(&self, x: f64, y: f64) -> bool {
        self.on_body(x - 1.5, y - 1.5).is_some()
    }
}

/// What one frame of the pond shares across its pixels.
pub(in crate::wallpaper::set) struct Frame {
    night: bool,
    t: f64,
    fish: Vec<Fish>,
    /// The drifting lantern's light by night.
    light: [f64; 2],
    flicker: f64,
    reeds: [f64; REEDS.len()],
    dragonfly: [f64; 2],
    wings_up: bool,
    fireflies: Vec<[f64; 3]>,
}

impl Frame {
    pub(in crate::wallpaper::set) fn new(night: bool, t: f64) -> Frame {
        let fish = SCHOOL
            .iter()
            .enumerate()
            .map(|(nth, (swim, pattern))| Fish::new(swim, pattern, nth as f64, t))
            .collect();
        let fireflies = (0..6)
            .filter_map(|i| {
                let i = f64::from(i);
                let blink = sin(t * 1.6 + i * 2.3).max(0.0);
                (blink >= 0.2).then(|| {
                    [
                        36.0 + hsh(i, 1.0, 120.0) * 20.0 + sin(t * 0.3 + i) * 2.0 + 0.5,
                        7.0 + hsh(i, 2.0, 120.0) * 7.0 + cos(t * 0.25 + i) + 0.5,
                        blink,
                    ]
                })
            })
            .collect();
        Frame {
            night,
            t,
            fish,
            light: [30.0 + 12.0 * sin(t * 0.04), 12.5 + 1.2 * sin(t * 0.07)],
            flicker: 0.9 + 0.1 * sin(t * 8.0) * sin(t * 2.9),
            reeds: std::array::from_fn(|i| sin(t * 0.8 + i as f64) * 0.4),
            dragonfly: [
                42.0 + 6.0 * sin(t * 0.33) + 2.0 * sin(t * 1.7) + 0.5,
                4.5 + 1.5 * sin(t * 0.41) + 0.5,
            ],
            wings_up: (t * 12.0).floor() % 2.0 != 0.0,
            fireflies,
        }
    }

    fn tone(&self, c: impl Ink) -> Rgb {
        if self.night {
            mix(c, "#0a1a1e", 0.5)
        } else {
            c.rgb()
        }
    }

    pub(in crate::wallpaper::set) fn pixel(&self, at: Sample) -> Rgb {
        let night = self.night;
        let (x, y) = (at.x + 0.5, at.y + 0.5);
        let mut col = water(at.x, at.y, night, self.t);
        let near = || self.fish.iter().filter(|f| f.near(x, y));
        if near().any(|f| f.in_shadow(x, y)) {
            col = mix(col, if night { "#030809" } else { "#152c2e" }, 0.35);
        }
        for fish in near() {
            if fish.in_tail(x, y) || fish.in_fin(x, y) {
                col = mix(col, self.tone(mix(fish.pattern.fin, "#ffffff", 0.4)), 0.55);
            }
            if let Some(c) = fish.body(at, x, y) {
                col = self.tone(c);
            }
        }
        if let Some(c) = pad(x, y, night) {
            col = c;
        }
        if let Some(c) = lotus(x, y, night) {
            col = c;
        }
        if night {
            col = self.moonlight(col, at.x, at.y);
        }
        if let Some(c) = self.lantern(x, y) {
            return c;
        }
        if night {
            col = self.lantern_glow(col, at.x, at.y);
        }
        if let Some(c) = self.reed(x, y) {
            return c;
        }
        if night {
            self.fireflies(col, at, x, y)
        } else {
            self.dragonfly(col, x, y)
        }
    }

    fn moonlight(&self, col: Rgb, x: f64, y: f64) -> Rgb {
        let t = self.t;
        let mut col = col;
        let d = hypot(x - 45.0, (y - 4.0) * 1.3);
        if d < 3.2 {
            let ripple = 0.5 + 0.5 * sin(y * 4.4 + sin(x * 0.9 + t) * 1.2 + t * 1.2);
            col = mix(col, "#d8d2c0", pow(1.0 - d / 3.2, 1.5) * 0.65 * ripple);
        }
        let g = hypot(x - self.light[0], y - self.light[1]);
        if g <= 0.8 {
            return mix("#c89850", "#f6cc80", self.flicker);
        }
        if g < 7.0 {
            col = mix(
                col,
                "#f0c070",
                (1.0 - g / 7.0).powi(2) * 0.45 * self.flicker,
            );
        }
        col
    }

    /// The stone lantern on the right-hand rock: a knob, a broad curved roof, the light box with
    /// its window, and a post on a wide foot, in pale stone that stands out from the rock.
    fn lantern(&self, x: f64, y: f64) -> Option<Rgb> {
        let [lx, ly] = LANTERN;
        let u = x - (lx + 0.5);
        let v = y - (ly + 1.0);
        let stone = |lit: bool| {
            let c = if lit { "#c4beb0" } else { "#8a857a" };
            if self.night {
                mix(c, "#0a0c10", 0.6)
            } else {
                hex(c)
            }
        };
        let left = u < 0.0;
        if hypot(u / 0.4, (v + 4.1) / 0.4) <= 1.0 {
            return Some(stone(true));
        }
        if (-3.8..=-2.9).contains(&v) {
            let reach = 0.6 + (v + 3.8) * 1.6;
            if u.abs() <= reach {
                return Some(stone(v < -3.4 || left));
            }
        }
        if (-2.9..=-1.6).contains(&v) && u.abs() <= 0.75 {
            if u.abs() <= 0.42 && v > -2.65 && v < -1.85 {
                return Some(if self.night {
                    mix("#ffb850", "#ffe0a0", (self.flicker - 0.8) / 0.2)
                } else {
                    hex("#2a2824")
                });
            }
            return Some(stone(left));
        }
        if (-1.6..=-1.2).contains(&v) && u.abs() <= 1.0 {
            return Some(stone(v < -1.4));
        }
        if (-1.2..=-0.4).contains(&v) && u.abs() <= 0.36 {
            return Some(stone(left));
        }
        if (-0.4..=0.0).contains(&v) && u.abs() <= 0.8 {
            return Some(stone(left));
        }
        None
    }

    fn lantern_glow(&self, col: Rgb, x: f64, y: f64) -> Rgb {
        let [lx, ly] = LANTERN;
        let d = hypot(x - lx, (y - ly + 1.0) * 1.2);
        if d > 0.8 && d < 6.0 {
            let k = (1.0 - d / 6.0).powi(2) * 0.4 * (0.85 + 0.15 * sin(self.t * 5.0));
            return mix(col, "#f0b860", k);
        }
        col
    }

    /// Reeds and cattails: thin swaying stems, a leaf curving out from each foot, and brown heads
    /// on every other reed.
    fn reed(&self, x: f64, y: f64) -> Option<Rgb> {
        let night = self.night;
        for (i, [rx, base, tall]) in REEDS.into_iter().enumerate() {
            let sway = self.reeds[i];
            let (foot, bottom) = (rx + 0.5, base + 1.0);
            let k = bottom - y;
            if !(0.0..=tall + 2.0).contains(&k) {
                continue;
            }
            if i % 2 == 0 {
                let head = [foot + sway, bottom - tall - 0.6];
                if hypot((x - head[0]) / 0.42, (y - head[1]) / 1.05) <= 1.0 {
                    return Some(hex(match (night, y < head[1] - 0.6) {
                        (true, _) => "#2a1e14",
                        (false, true) => "#8a5a2c",
                        (false, false) => "#6a3e1e",
                    }));
                }
            }
            if k > tall {
                continue;
            }
            let stem = foot + sway * (k / tall);
            let leaf_dir = if i % 2 == 0 { 1.0 } else { -1.0 };
            let leaf = foot + leaf_dir * (k / tall).powi(2) * 2.2 + sway * 0.5 * (k / tall);
            let on_stem = (x - stem).abs() < 0.32;
            let on_leaf = k < tall * 0.7 && (x - leaf).abs() < 0.28;
            if on_stem || on_leaf {
                return Some(hex(match (night, k > tall - 3.0) {
                    (true, _) => "#16261a",
                    (false, true) => "#7aa84a",
                    (false, false) => "#4a7a34",
                }));
            }
        }
        None
    }

    /// The dragonfly: a slim blue body and two wings that flicker as they beat.
    fn dragonfly(&self, col: Rgb, x: f64, y: f64) -> Rgb {
        let [dx, dy] = self.dragonfly;
        let along = dx - x;
        if (-0.3..=2.6).contains(&along) && (y - dy).abs() < 0.28 {
            return hex(if along < 0.6 { "#2a8ac8" } else { "#1a5a8a" });
        }
        let lift = if self.wings_up { 0.75 } else { 0.35 };
        for (wx, share) in [(0.5, 0.7), (1.2, 0.5)] {
            if hypot((x - (dx - wx)) / 0.55, (y - (dy - lift)) / 0.28) <= 1.0 {
                return mix(col, "#e8f4ff", share);
            }
        }
        col
    }

    fn fireflies(&self, col: Rgb, at: Sample, x: f64, y: f64) -> Rgb {
        let mut col = col;
        for &[fx, fy, blink] in &self.fireflies {
            let core = [fx - 0.5, fy - 0.5].map(|v| js_round((v + 0.5) * FINE_SCALE - 0.5));
            if core == at.snap {
                return mix(col, "#fff2a0", blink * 0.9);
            }
            let d = hypot(x - fx, y - fy);
            if d < 1.3 {
                col = mix(col, "#fff2a0", 0.3 * (1.0 - d / 1.3).powi(2) * blink);
            }
        }
        col
    }
}

/// A lily pad: whole discs, lighter at the rim, with a sheen on the side facing the light and
/// faint veins; the far pad carries a pink flower.
fn pad(x: f64, y: f64, night: bool) -> Option<Rgb> {
    for [cx, cy, r] in PADS {
        let (dx, dy) = (x - cx, y - cy);
        let d = hypot(dx, dy);
        if d > r {
            continue;
        }
        if cx == 51.0 && d < 1.1 {
            let petal = sin(atan2(dy, dx) * 2.5).abs() > 0.5;
            let (bright, dim) = if night {
                ("#c9a0b0", "#a07c8c")
            } else {
                ("#eeb0c0", "#d890a4")
            };
            return Some(hex(match (d < 0.45, petal) {
                (true, _) => {
                    if night {
                        "#c8b060"
                    } else {
                        "#ffd860"
                    }
                }
                (false, true) => bright,
                (false, false) => dim,
            }));
        }
        let inner = d < r - 0.8;
        let mut c = hex(match (night, inner) {
            (true, true) => "#16281c",
            (true, false) => "#1f3524",
            (false, true) => "#5a8a44",
            (false, false) => "#6e9c52",
        });
        let vein = (atan2(dy, dx) * 7.0 / std::f64::consts::PI).fract().abs() < 0.12 && d > 0.3;
        if vein && inner {
            c = mix(c, if night { "#244030" } else { "#7aaa5c" }, 0.5);
        }
        if -(dx + dy) / r > 0.75 && d > r - 0.9 {
            c = mix(c, if night { "#2a4a34" } else { "#9cc47a" }, 0.5);
        }
        return Some(c);
    }
    None
}

/// The white lotus on the middle pad: four rounded petals round a golden heart.
fn lotus(x: f64, y: f64, night: bool) -> Option<Rgb> {
    let tone = |c: &str| {
        if night {
            mix(c, "#2a3040", 0.55)
        } else {
            hex(c)
        }
    };
    if hypot(x - 27.5, y - 7.5) <= 0.42 {
        return Some(tone("#ffd860"));
    }
    for (cx, cy, c) in [
        (27.5, 6.6, "#fbf8f2"),
        (26.6, 7.5, "#f2ece4"),
        (28.4, 7.5, "#e8e0d6"),
        (27.5, 8.2, "#f6f0e8"),
    ] {
        if hypot((x - cx) / 0.62, (y - cy) / 0.55) <= 1.0 {
            return Some(tone(c));
        }
    }
    None
}
