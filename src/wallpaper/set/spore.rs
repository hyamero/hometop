//! Spore forest: rounded caps with spots, a lit rim and striped gills on flared, ringed stems,
//! mossy ground with grass and button mushrooms, hazy giants far off and rising spores. By night
//! it all glows: the gills light the stems, the spots shine, moss and buttons glimmer on the
//! ground, and mist gathers under a crescent moon.

use super::*;
use crate::core::jsmath::hypot;
use std::f64::consts::PI;

struct Shroom {
    x: f64,
    cap_y: f64,
    cap_r: f64,
    stem_w: f64,
    kind: usize,
}

const fn shroom(x: f64, cap_y: f64, cap_r: f64, stem_w: f64, kind: usize) -> Shroom {
    Shroom {
        x,
        cap_y,
        cap_r,
        stem_w,
        kind,
    }
}

/// Back to front. The forest stands high enough on the canvas that its ground clears the
/// window's bottom fade.
const SHROOMS: [Shroom; 6] = [
    shroom(24.0, 7.5, 2.2, 0.6, 2),
    shroom(31.5, 4.6, 3.3, 0.9, 0),
    shroom(39.5, 4.0, 3.4, 1.1, 1),
    shroom(46.5, 5.8, 2.7, 0.8, 0),
    shroom(52.5, 8.0, 2.2, 0.6, 2),
    shroom(35.5, 8.6, 1.6, 0.5, 2),
];
/// Each kind's cap by day, dark then light.
const CAP_DAY: [[&str; 2]; 3] = [
    ["#2f8c84", "#5cc4b4"],
    ["#9a4a88", "#d27ab8"],
    ["#c08a3a", "#e8be6a"],
];
const CAP_GLOW: [&str; 3] = ["#5af0e0", "#ff78d8", "#ffc860"];

fn ground_at(x: f64) -> f64 {
    11.0 + 0.6 * sin(x * 0.17 + 0.6) + 0.3 * sin(x * 0.5)
}

/// The spots on a cap, across and up it as fractions of its size, and their radius.
const SPOTS: [[f64; 3]; 5] = [
    [-0.45, 0.45, 0.32],
    [0.1, 0.7, 0.28],
    [0.5, 0.35, 0.24],
    [-0.1, 0.25, 0.2],
    [0.35, 0.75, 0.16],
];
/// Giant mushrooms far off in the haze: column, cap row, cap radius, stem half width.
const FAR: [[f64; 4]; 3] = [
    [7.0, 7.6, 3.2, 0.7],
    [15.5, 8.4, 2.3, 0.55],
    [57.0, 5.4, 2.6, 0.6],
];
/// Small button mushrooms on the ground: column and kind.
const BUTTONS: [(f64, usize); 6] = [
    (20.5, 2),
    (27.0, 0),
    (43.5, 1),
    (49.5, 2),
    (55.0, 0),
    (11.0, 1),
];
/// The pale planet by day, the crescent moon by night: centre and radius.
const MOON: [f64; 3] = [54.5, 3.4, 1.9];

/// The point's place in a far-off giant mushroom, if it is in one.
fn in_far_giant(px: f64, py: f64, g: f64) -> bool {
    FAR.iter().any(|&[bx, cap_y, cap_r, stem_w]| {
        let dy = cap_y - py;
        let dome = cap_r * 0.7;
        let in_cap = dy >= 0.0
            && dy <= dome
            && (px - bx).abs() <= cap_r * clamp(1.0 - (dy / dome).powi(2)).sqrt();
        let in_stem = py > cap_y && py < g + 1.0 && (px - bx).abs() <= stem_w;
        in_cap || in_stem
    })
}

/// A small button mushroom on the ground under the point, if any.
fn button(px: f64, py: f64, night: bool, t: f64) -> Option<Rgb> {
    for (n, (bx, kind)) in BUTTONS.into_iter().enumerate() {
        let by = ground_at(bx) - 0.45;
        if hypot((px - bx) / 0.75, (py - by) / 0.45) < 1.0 && py < by + 0.15 {
            if night {
                let shimmer = 0.75 + 0.25 * sin(t * 1.3 + n as f64 * 1.9);
                return Some(mix("#1a1430", CAP_GLOW[kind], 0.6 * shimmer));
            }
            return Some(hex(CAP_DAY[kind][1]));
        }
        if (px - bx).abs() < 0.25 && py >= by && py < ground_at(bx) + 0.2 {
            return Some(hex(if night { "#2a2440" } else { "#e2d8c4" }));
        }
    }
    None
}

/// A spore rising this frame: where it is, how far it has faded in, and its colour.
struct Mote {
    x: f64,
    y: f64,
    fade: f64,
    glow: &'static str,
    /// The fine cell its bright core lights.
    core: [f64; 2],
}

/// What one frame of the forest shares across its pixels: each mushroom's sway and pulse, and the
/// spores in the air.
pub(super) struct Frame {
    night: bool,
    t: f64,
    sway: [f64; SHROOMS.len()],
    pulse: [f64; SHROOMS.len()],
    motes: Vec<Mote>,
}

impl Frame {
    pub(super) fn new(night: bool, t: f64) -> Frame {
        let sway = std::array::from_fn(|i| SHROOMS[i].x + 0.35 * sin(t * 0.45 + i as f64 * 1.7));
        let pulse = std::array::from_fn(|i| 0.65 + 0.35 * sin(t * 0.9 + i as f64 * 2.1));
        let motes = (0..if night { 8 } else { 14 })
            .filter_map(|i| {
                let n = f64::from(i);
                let life = (t * 0.05 + n * 0.0713) % 1.0;
                let x = 20.0 + hsh(n, 1.0, 96.0) * 36.0 + sin(t * 0.4 + n) * 1.5;
                let y = 11.5 - life * 11.0;
                (!(x < 33.0 && y < 6.0)).then(|| Mote {
                    x,
                    y,
                    fade: sin(life * PI),
                    glow: if night {
                        CAP_GLOW[i as usize % 3]
                    } else {
                        "#fbf6ea"
                    },
                    core: [x, y].map(|v| js_round((v + 0.5) * FINE_SCALE - 0.5)),
                })
            })
            .collect();
        Frame {
            night,
            t,
            sway,
            pulse,
            motes,
        }
    }

    pub(super) fn pixel(&self, at: Sample) -> Rgb {
        let (night, t) = (self.night, self.t);
        let [fx, fy] = at.cell;
        let (px, py) = ((fx + 0.5) / FINE_SCALE, (fy + 0.5) / FINE_SCALE);
        let g = ground_at(px);
        if let Some(c) = self.mushroom(at, px, py) {
            return c;
        }
        if let Some(c) = button(px, py, night, t) {
            return c;
        }
        if py >= g {
            return self.ground(at, py, g, px);
        }
        let [snap_x, snap_y] = at.snap;
        let blade =
            g - py < 0.9 && hsh(snap_x, 0.0, 97.0) < 0.35 && snap_y >= (g * 1.5).floor() - 1.0;
        if blade {
            return hex(if night { "#141022" } else { "#7a9a5a" });
        }
        let c = self.sky(at, px, py, g);
        self.spore(at, c, px, py).unwrap_or(c)
    }

    /// A mushroom's cap or stem under the point, nearest mushrooms first.
    fn mushroom(&self, at: Sample, px: f64, py: f64) -> Option<Rgb> {
        let night = self.night;
        for (i, s) in SHROOMS.iter().enumerate().rev() {
            let cx = self.sway[i];
            let dome = s.cap_r * 0.78;
            let dy = s.cap_y - py;
            let glow = CAP_GLOW[s.kind];
            let [dark, light] = CAP_DAY[s.kind];
            let pulse = self.pulse[i];
            if dy >= -0.5 && dy <= dome {
                let rise = dy.max(0.0) / dome;
                let half = s.cap_r * clamp(1.0 - rise.powi(2)).sqrt() + 0.15;
                let (u, v) = ((px - cx) / s.cap_r, rise);
                if (px - cx).abs() <= half {
                    let gill = to_int32(at.snap[0]) & 1 == 0;
                    if dy < 0.0 {
                        return Some(if night {
                            let bright = mix(glow, "#ffffff", 0.2);
                            mix("#140c20", bright, (if gill { 0.85 } else { 0.6 }) * pulse)
                        } else {
                            mix(dark, "#2a1a30", if gill { 0.55 } else { 0.35 })
                        });
                    }
                    let spot = SPOTS.iter().any(|&[su, sv, sr]| {
                        hypot((u - su) * s.cap_r, (v - sv) * dome)
                            < sr * (1.4f64).min(s.cap_r * 0.45)
                    });
                    let lit = clamp(0.55 - u * 0.45 + v * 0.25);
                    let rim = (px - cx).abs() > half - 0.5 || v < 0.1;
                    if night {
                        let mut c = mix("#1e1834", glow, (0.3 + 0.3 * (1.0 - v)) * pulse);
                        if rim {
                            c = mix(c, glow, 0.55 * pulse);
                        }
                        if spot {
                            c = mix(c, mix(glow, "#ffffff", 0.5), 0.7 * pulse);
                        }
                        return Some(c);
                    }
                    let tones = [
                        hex(dark),
                        mix(dark, light, 0.5),
                        hex(light),
                        mix(light, "#ffffff", 0.3),
                    ];
                    let mut c = band(&tones, lit, at, 0.7);
                    if rim {
                        c = mix(c, dark, 0.45);
                    }
                    if spot {
                        c = mix("#f6f0e2", "#d8ccb8", clamp(u + 0.3));
                    }
                    return Some(c);
                }
            }
            let base = ground_at(s.x);
            let down = py - s.cap_y;
            let along = down / (0.1f64).max(base - s.cap_y);
            let sx = cx + sin(down * 0.35 + i as f64) * 0.5 * down / 6.0;
            let w = s.stem_w * (1.0 + 0.35 * along * along);
            if py > s.cap_y && py < base + 0.3 && (px - sx).abs() <= w {
                let su = (px - sx) / w;
                if night {
                    let under_gills = clamp(1.0 - along * 1.8);
                    let side = clamp(0.7 - su * 0.4);
                    let c = mix("#221c38", glow, (0.06 + 0.4 * under_gills) * pulse);
                    return Some(mix(c, "#0e0a1a", 0.35 * (1.0 - side)));
                }
                let ring = (along - 0.22).abs() < 0.05 + 0.02 * s.cap_r;
                let tones = ["#8a7c66", "#b8aa90", "#e2d8c4", "#f2ece0"];
                let c = hex(band(&tones, clamp(0.6 - su * 0.5), at, 0.2));
                return Some(if ring { mix(c, "#fffaf0", 0.35) } else { c });
            }
        }
        None
    }

    /// Every cap's glow laid over `col` by night, nearest caps strongest, so neighbouring glows
    /// blend instead of meeting at a seam. The glow fills the space under a cap too.
    fn glowing(&self, col: Rgb, px: f64, py: f64, strength: f64) -> Rgb {
        SHROOMS.iter().enumerate().fold(col, |col, (i, s)| {
            let d = (hypot(px - s.x, (py - s.cap_y) * 1.3) - s.cap_r).max(0.0);
            if d >= 6.0 {
                return col;
            }
            let k = (1.0 - d / 6.0).powi(2) * 0.36 * self.pulse[i];
            mix(col, CAP_GLOW[s.kind], (k * strength).min(0.85))
        })
    }

    /// A rising spore under the point: a bright core on the fine grid and, by night, a soft halo.
    fn spore(&self, at: Sample, col: Rgb, px: f64, py: f64) -> Option<Rgb> {
        let night = self.night;
        let mut lit = None;
        for mote in &self.motes {
            if mote.core == at.snap {
                let bright = if night {
                    mix(mote.glow, "#ffffff", 0.4)
                } else {
                    hex(mote.glow)
                };
                return Some(mix(
                    col,
                    bright,
                    (if night { 0.95 } else { 0.75 }) * mote.fade,
                ));
            }
            let d = hypot(px - mote.x, py - mote.y);
            if night && d < 1.2 {
                let k = 0.3 * (1.0 - d / 1.2).powi(2) * mote.fade;
                lit = Some(mix(lit.unwrap_or(col), mote.glow, k));
            }
        }
        lit
    }

    fn ground(&self, at: Sample, py: f64, g: f64, px: f64) -> Rgb {
        let (night, t) = (self.night, self.t);
        let deep = clamp((py - g) / 3.0);
        if night {
            let mut c = mix("#1e1a34", "#0e0b1a", deep);
            if at.speck(95.0) < 0.035 {
                let moss = CAP_GLOW[(at.speck(96.0) * 3.0) as usize % 3];
                let shimmer = 0.6 + 0.4 * sin(t * 1.1 + at.speck(97.0) * 9.0);
                c = mix(c, moss, 0.45 * shimmer * (1.0 - deep * 0.6));
            }
            return self.glowing(c, px, py, 1.4);
        }
        let mut c = mix("#6a5a8c", "#3a3058", deep);
        if py - g < 0.5 {
            c = mix(c, "#8aa868", 0.55);
        }
        if at.speck(95.0) < 0.16 {
            c = mix(c, "#8a7aaa", 0.5);
        }
        c
    }

    fn sky(&self, at: Sample, px: f64, py: f64, g: f64) -> Rgb {
        let (night, t) = (self.night, self.t);
        let [mx, my, mr] = MOON;
        let pd = hypot(px - mx, py - my);
        if !night {
            let mut c = at.gradient("#3e4c7c", "#c8a8c4", 1.3);
            if pd < mr {
                c = mix(c, if px < mx - 0.6 { "#ece2f0" } else { "#a092bc" }, 0.6);
            } else if pd < mr + 1.8 {
                c = mix(c, "#e8dcf0", 0.12 * (1.0 - (pd - mr) / 1.8));
            }
            if in_far_giant(px, py, g) {
                c = mix(c, "#7a6a9c", 0.55);
            }
            return c;
        }
        let mut c = at.gradient("#05060e", "#1c1430", 1.2);
        if py < g - 3.0 {
            c = at.stars(c, 98.0, 0.07, t);
        }
        if pd < mr {
            let crescent = hypot(px - mx - 0.9, py - my + 0.3) > mr * 0.95;
            return mix(c, "#e8e2f4", if crescent { 0.85 } else { 0.08 });
        }
        if pd < mr + 3.0 {
            c = mix(c, "#4a4070", 0.18 * (1.0 - (pd - mr) / 3.0).powi(2));
        }
        if in_far_giant(px, py, g) {
            c = mix(c, "#0c0a18", 0.75);
        }
        let mist = clamp(1.0 - (g - py) / 2.5) * noise(px * 0.15 - t * 0.05, py * 0.5, 99.0);
        c = mix(c, "#3a2c5a", 0.4 * mist);
        self.glowing(c, px, py, 1.0)
    }
}
