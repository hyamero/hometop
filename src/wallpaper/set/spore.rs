//! Spore forest: rounded caps with spots, a lit rim and striped gills on flared, ringed stems,
//! mossy ground with grass and button mushrooms, hazy giants far off and rising spores; by night
//! it all glows.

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

const SHROOMS: [Shroom; 6] = [
    shroom(24.0, 9.5, 2.2, 0.6, 2),
    shroom(31.5, 6.5, 3.4, 0.9, 0),
    shroom(39.5, 4.2, 4.4, 1.2, 1),
    shroom(46.5, 7.8, 2.8, 0.8, 0),
    shroom(52.5, 10.0, 2.2, 0.6, 2),
    shroom(35.5, 10.5, 1.6, 0.5, 2),
];
/// Each kind's cap by day, dark then light.
const CAP_DAY: [[&str; 2]; 3] = [
    ["#2f8c84", "#5cc4b4"],
    ["#9a4a88", "#d27ab8"],
    ["#c08a3a", "#e8be6a"],
];
const CAP_GLOW: [&str; 3] = ["#5af0e0", "#ff78d8", "#ffc860"];

fn ground_at(x: f64) -> f64 {
    13.0 + 0.6 * sin(x * 0.17 + 0.6) + 0.3 * sin(x * 0.5)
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
    [7.0, 9.4, 3.2, 0.7],
    [15.5, 10.3, 2.3, 0.55],
    [56.0, 7.2, 2.8, 0.6],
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

fn pulse(i: usize, t: f64) -> f64 {
    0.65 + 0.35 * sin(t * 0.9 + i as f64 * 2.1)
}

/// A mushroom's cap or stem under the point, nearest mushrooms first.
fn mushroom(at: Sample, px: f64, py: f64, night: bool, t: f64) -> Option<Rgb> {
    for (i, s) in SHROOMS.iter().enumerate().rev() {
        let cx = s.x + 0.35 * sin(t * 0.45 + i as f64 * 1.7);
        let dome = s.cap_r * 0.78;
        let dy = s.cap_y - py;
        let glow = CAP_GLOW[s.kind];
        let [dark, light] = CAP_DAY[s.kind];
        let pulse = pulse(i, t);
        if dy >= -0.5 && dy <= dome {
            let rise = dy.max(0.0) / dome;
            let half = s.cap_r * clamp(1.0 - rise.powi(2)).sqrt() + 0.15;
            let (u, v) = ((px - cx) / s.cap_r, rise);
            if (px - cx).abs() <= half {
                if dy < 0.0 {
                    let gill = to_int32(at.snap[0]) & 1 == 0;
                    return Some(if night {
                        mix("#140c20", glow, 0.6 * pulse)
                    } else {
                        mix(dark, "#2a1a30", if gill { 0.55 } else { 0.35 })
                    });
                }
                let spot = SPOTS.iter().any(|&[su, sv, sr]| {
                    hypot((u - su) * s.cap_r, (v - sv) * dome) < sr * (1.4f64).min(s.cap_r * 0.45)
                });
                let lit = clamp(0.55 - u * 0.45 + v * 0.25);
                let rim = (px - cx).abs() > half - 0.5 || v < 0.1;
                if night {
                    let c = mix("#1a1430", glow, (0.14 + 0.3 * (1.0 - v)) * pulse);
                    return Some(if rim { mix(c, glow, 0.55 * pulse) } else { c });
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
            if night {
                return Some(mix("#2a2440", glow, 0.08 * pulse));
            }
            let su = (px - sx) / w;
            let ring = (along - 0.22).abs() < 0.05 + 0.02 * s.cap_r;
            let tones = ["#8a7c66", "#b8aa90", "#e2d8c4", "#f2ece0"];
            let c = hex(band(&tones, clamp(0.6 - su * 0.5), at, 0.2));
            return Some(if ring { mix(c, "#fffaf0", 0.35) } else { c });
        }
    }
    None
}

/// The strongest cap glow reaching the point by night, and its colour.
fn glow_at(px: f64, py: f64, t: f64) -> (f64, &'static str) {
    let mut glow = (0.0, "#000000");
    for (i, s) in SHROOMS.iter().enumerate() {
        let d = hypot(px - s.x, (py - s.cap_y) * 1.3) - s.cap_r;
        if d > 0.0 && d < 6.0 {
            let k = (1.0 - d / 6.0).powi(2) * 0.38 * pulse(i, t);
            if k > glow.0 {
                glow = (k, CAP_GLOW[s.kind]);
            }
        }
    }
    glow
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (px, py) = ((fx + 0.5) / FINE_SCALE, (fy + 0.5) / FINE_SCALE);
    let g = ground_at(px);
    if let Some(c) = mushroom(at, px, py, night, t) {
        return c;
    }
    let (glow, glow_col) = if night {
        glow_at(px, py, t)
    } else {
        (0.0, "#000000")
    };
    if !night {
        for (bx, kind) in BUTTONS {
            let by = ground_at(bx) - 0.45;
            if hypot((px - bx) / 0.75, (py - by) / 0.45) < 1.0 && py < by + 0.15 {
                return hex(CAP_DAY[kind][1]);
            }
            if (px - bx).abs() < 0.25 && py >= by && py < ground_at(bx) + 0.2 {
                return hex("#e2d8c4");
            }
        }
    }
    if py >= g {
        let deep = clamp((py - g) / 3.0);
        if night {
            return mix(mix("#1e1a34", "#0e0b1a", deep), glow_col, glow * 1.4);
        }
        let mut c = mix("#6a5a8c", "#3a3058", deep);
        if py - g < 0.5 {
            c = mix(c, "#8aa868", 0.55);
        }
        if at.speck(95.0) < 0.16 {
            c = mix(c, "#8a7aaa", 0.5);
        }
        return c;
    }
    let [snap_x, snap_y] = at.snap;
    if !night && g - py < 0.9 && hsh(snap_x, 0.0, 97.0) < 0.35 && snap_y >= (g * 1.5).floor() - 1.0
    {
        return hex("#7a9a5a");
    }
    let mut c = if night {
        at.gradient("#05060e", "#1c1430", 1.2)
    } else {
        at.gradient("#3e4c7c", "#c8a8c4", 1.3)
    };
    if night {
        c = mix(c, glow_col, glow);
    } else {
        let pd = hypot(px - 52.0, py - 3.0);
        if pd < 3.2 {
            c = mix(c, if px < 51.4 { "#ece2f0" } else { "#a092bc" }, 0.6);
        } else if pd < 5.0 {
            c = mix(c, "#e8dcf0", 0.12 * (1.0 - (pd - 3.2) / 1.8));
        }
        for [bx, cap_y, cap_r, stem_w] in FAR {
            let dy = cap_y - py;
            let dome = cap_r * 0.7;
            let in_cap = dy >= 0.0
                && dy <= dome
                && (px - bx).abs() <= cap_r * clamp(1.0 - (dy / dome).powi(2)).sqrt();
            let in_stem = py > cap_y && py < g + 1.0 && (px - bx).abs() <= stem_w;
            if in_cap || in_stem {
                c = mix(c, "#7a6a9c", 0.55);
            }
        }
    }
    for i in 0..if night { 6 } else { 14 } {
        let n = f64::from(i);
        let life = (t * 0.05 + n * 0.0713) % 1.0;
        let sx = 20.0 + hsh(n, 1.0, 96.0) * 36.0 + sin(t * 0.4 + n) * 1.5;
        let sy = 13.5 - life * 13.0;
        if sx < 33.0 && sy < 7.0 {
            continue;
        }
        if hypot(px - sx, py - sy) < 0.4 {
            let fade = sin(life * PI);
            let spore = if night {
                CAP_GLOW[i as usize % 3]
            } else {
                "#fbf6ea"
            };
            return mix(c, spore, (if night { 0.6 } else { 0.7 }) * fade);
        }
    }
    c
}
