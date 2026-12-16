//! The koi pond drawn at the fine canvases' own resolution: the same bed, koi, pads and life as
//! the 58 × 16 pond, each shape traced per fine pixel instead of per scene pixel. The koi keep
//! their body and a translucent forked tail, without side fins.

use super::*;
use crate::core::jsmath::{atan2, hypot};

/// How far a koi's tail reaches behind its last body disc, and how wide it fans.
const TAIL_BACK: f64 = 0.5;
const TAIL_REACH: f64 = 2.5;
const TAIL_SPREAD: f64 = 2.2;
/// How far the koi swim higher than in the 58 × 16 pond, so the fine canvas's crop and the
/// window's bottom fade don't hide them at the low end of their loops.
const RISE: f64 = 0.8;

struct Fish {
    parts: Vec<Part>,
    pattern: &'static Pattern,
    /// Where the tail starts, the way it points, the way across it, and how wide it opens.
    tail: [f64; 2],
    back: [f64; 2],
    across: [f64; 2],
    spread: f64,
    /// A box round the body, its shadow and its tail: left, top, right, bottom.
    bounds: [f64; 4],
}

impl Fish {
    fn new(swim: &Loop, pattern: &'static Pattern, nth: f64, t: f64) -> Fish {
        let raised = Loop {
            centre: [swim.centre[0], swim.centre[1] - RISE],
            ..*swim
        };
        let parts = spine(&raised, nth, t);
        let last = &parts[parts.len() - 1];
        let back = [-last.ax, -last.ay];
        let reach = TAIL_BACK + TAIL_REACH + TAIL_SPREAD + 0.7;
        let bounds = parts.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], p| {
                [
                    l.min(p.x - p.r),
                    t.min(p.y - p.r),
                    r.max(p.x + p.r + 1.5),
                    b.max(p.y + p.r + 1.5),
                ]
            },
        );
        let bounds = [
            bounds[0].min(last.x - reach),
            bounds[1].min(last.y - reach),
            bounds[2].max(last.x + reach),
            bounds[3].max(last.y + reach),
        ];
        Fish {
            bounds,
            tail: [last.x + back[0] * TAIL_BACK, last.y + back[1] * TAIL_BACK],
            across: [-back[1], back[0]],
            back,
            spread: TAIL_SPREAD + sin(t * 6.0 + nth) * 0.7,
            parts,
            pattern,
        }
    }

    fn near(&self, x: f64, y: f64) -> bool {
        let [l, t, r, b] = self.bounds;
        (l..=r).contains(&x) && (t..=b).contains(&y)
    }

    /// Whether (`x`, `y`) lies in the tail: a fan widening behind the body, forked at its end.
    fn in_tail(&self, x: f64, y: f64) -> bool {
        let (dx, dy) = (x - self.tail[0], y - self.tail[1]);
        let along = dx * self.back[0] + dy * self.back[1];
        let out = (dx * self.across[0] + dy * self.across[1]).abs();
        if !(0.0..=TAIL_REACH).contains(&along) {
            return false;
        }
        let width = self.spread.abs() * along / TAIL_REACH;
        let fork = along > TAIL_REACH * 0.85 && out < width * 0.25;
        out <= width && !fork
    }

    /// The body's colour at (`x`, `y`): its pattern from the frontmost disc there, shaded like a
    /// tube across the spine, lit from the upper left and darker towards the outline.
    fn body(&self, at: Sample, x: f64, y: f64) -> Option<Rgb> {
        let inside = |p: &Part| (x - p.x).powi(2) + (y - p.y).powi(2) <= p.r * p.r;
        let (i, _) = self.parts.iter().enumerate().find(|(_, p)| inside(p))?;
        let col = self
            .pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == i)
            .map_or(self.pattern.base, |&(_, c)| c);
        let core = self
            .parts
            .iter()
            .map(|p| (p.r - hypot(x - p.x, y - p.y), p))
            .max_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        let across = ((x - core.x) * -core.ay + (y - core.y) * core.ax) / core.r;
        let facing = -core.ay * -0.7 + core.ax * -0.7;
        let lit = across * facing.signum();
        let mut c = hex(col);
        c = mix(c, "#ffffff", 0.18 * clamp((lit - 0.1) / 0.5));
        c = mix(c, "#101418", 0.22 * clamp((-lit - 0.2) / 0.6));
        c = mix(c, "#2a1c14", 0.2 * clamp((across.abs() - 0.78) / 0.22));
        if at.speck(130.0 + i as f64) < 0.06 && across.abs() < 0.7 {
            c = mix(c, "#ffffff", 0.12);
        }
        Some(c)
    }

    fn in_shadow(&self, x: f64, y: f64) -> bool {
        self.parts
            .iter()
            .any(|p| (x - p.x - 1.5).powi(2) + (y - p.y - 1.5).powi(2) <= p.r * p.r)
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
            if fish.in_tail(x, y) {
                col = mix(col, self.tone(fish.pattern.fin), 0.45);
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
