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

fn pulse(i: usize, t: f64) -> f64 {
    0.65 + 0.35 * sin(t * 0.9 + i as f64 * 2.1)
}

/// Where on mushroom `i`'s cap a pixel falls: across it from -1 to 1, up it from 0 to 1, and
/// whether this is its underside.
struct OnCap {
    i: usize,
    across: f64,
    up: f64,
    under: bool,
}

enum Hit {
    Cap(OnCap),
    /// Across the stem from -1 to 1.
    Stem {
        across: f64,
    },
}

fn hit(x: f64, y: f64, t: f64) -> Option<Hit> {
    for (i, s) in SHROOMS.iter().enumerate().rev() {
        let cx = s.x + 0.35 * sin(t * 0.45 + i as f64 * 1.7);
        let dome = s.cap_r * 0.8;
        let dy = s.cap_y - (y + 0.5);
        if (-0.5..=dome).contains(&dy) {
            let half = s.cap_r * clamp(1.0 - pow(dy.max(0.0) / dome, 2.0)).sqrt();
            if (x + 0.5 - cx).abs() <= half + 0.2 {
                return Some(Hit::Cap(OnCap {
                    i,
                    across: (x + 0.5 - cx) / s.cap_r,
                    up: dy / dome,
                    under: dy < 0.0,
                }));
            }
        }
        let sx = cx + sin((y - s.cap_y) * 0.35 + i as f64) * 0.5 * (y - s.cap_y) / 6.0;
        let on_stem = y + 0.5 > s.cap_y && y + 0.5 < ground_at(s.x) + 0.5;
        if on_stem && (x + 0.5 - sx).abs() <= s.stem_w {
            return Some(Hit::Stem {
                across: (x + 0.5 - sx) / s.stem_w,
            });
        }
    }
    None
}

/// The strongest cap glow reaching the pixel at night, and its colour.
fn glow(x: f64, y: f64, t: f64) -> (f64, &'static str) {
    let mut strongest = (0.0, "#000000");
    for (i, s) in SHROOMS.iter().enumerate() {
        let d = hypot(x + 0.5 - s.x, (y + 0.5 - s.cap_y) * 1.3) - s.cap_r;
        if d > 0.0 && d < 5.0 {
            let k = pow(1.0 - d / 5.0, 2.0) * 0.35 * pulse(i, t);
            if k > strongest.0 {
                strongest = (k, CAP_GLOW[s.kind]);
            }
        }
    }
    strongest
}

fn cap(x: f64, y: f64, on: &OnCap, night: bool, t: f64) -> Rgb {
    let OnCap {
        i,
        across,
        up,
        under,
    } = *on;
    let kind = SHROOMS[i].kind;
    let pulse = pulse(i, t);
    let spot =
        hsh(((x - SHROOMS[i].x) * 0.7).floor(), y, 90.0 + i as f64) < 0.22 && !under && up > 0.15;
    if night {
        let mut col = if under {
            mix("#1a1028", CAP_GLOW[kind], 0.55 * pulse)
        } else {
            mix(
                "#1a1430",
                CAP_GLOW[kind],
                (0.12 + 0.25 * (1.0 - up)) * pulse,
            )
        };
        if spot {
            col = mix(col, CAP_GLOW[kind], 0.75 * pulse);
        }
        return col;
    }
    let [dark, light] = CAP_DAY[kind];
    let mut col = if under {
        mix(dark, "#2a1a30", 0.45)
    } else {
        mix(light, dark, clamp(0.3 + across * 0.5 + (1.0 - up) * 0.1))
    };
    if !under && across < -0.2 && up > 0.4 {
        col = mix(col, "#ffffff", 0.18);
    }
    if spot {
        col = mix(col, "#f4ecdc", 0.6);
    }
    col
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let g = ground_at(x);
    let (glow_at, glow_col) = if night {
        glow(x, y, t)
    } else {
        (0.0, "#000000")
    };
    match hit(x, y, t) {
        Some(Hit::Cap(on)) => return cap(x, y, &on, night, t),
        Some(Hit::Stem { across }) => {
            return if night {
                mix("#2a2440", "#3a3456", clamp(-across))
            } else {
                mix("#e2d8c4", "#a8987c", clamp(0.5 + across * 0.6))
            };
        }
        None => {}
    }
    if y + 0.5 >= g {
        let mut col = if night {
            mix("#1c1830", "#100c1c", clamp((y - g) / 3.0))
        } else {
            mix("#5a4a7a", "#3a3058", clamp((y - g) / 3.0))
        };
        if at.speck(95.0) < 0.18 {
            col = mix(col, if night { "#2e2848" } else { "#7a6a9a" }, 0.5);
        }
        if night {
            col = mix(col, glow_col, glow_at * 1.4);
        }
        return col;
    }
    let mut col;
    if night {
        col = vgrad(y, "#05060e", "#1c1430", 1.2);
        col = stars(at, col, g - 2.0, 81.0, 0.06, t);
        col = mix(col, glow_col, glow_at);
    } else {
        col = vgrad(y, "#3e4c7c", "#b89ab8", 1.3);
        let planet = hypot(x + 0.5 - 52.0, y + 0.5 - 3.0);
        if planet < 3.2 {
            let side = if x + 0.5 < 51.4 { "#e8dcec" } else { "#9a8cb4" };
            col = mix(col, side, 0.55);
        }
    }
    for i in 0..9 {
        let i = f64::from(i);
        let life = (t * 0.05 + i * 0.113) % 1.0;
        let sx = 22.0 + hsh(i, 1.0, 96.0) * 32.0 + sin(t * 0.4 + i) * 1.5;
        let sy = 13.0 - life * 12.0;
        if sx < 33.0 && sy < 7.0 {
            continue;
        }
        let glow = CAP_GLOW[i as usize % 3];
        let fade = sin(life * PI);
        let d = hypot(x + 0.5 - sx, y + 0.5 - sy);
        if d < 0.75 {
            let (ink, share) = if night {
                (glow, 0.9)
            } else {
                ("#f4eee0", 0.55)
            };
            col = mix(col, ink, share * fade);
        } else if night && d < 2.0 {
            col = mix(col, glow, 0.15 * (1.0 - d / 2.0) * fade);
        }
    }
    col
}
