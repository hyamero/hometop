use super::*;
use crate::core::jsmath::{cos, exp, hypot, log};

/// Rock spires: centre, base, height and half-width.
const SPIRES: [[f64; 4]; 4] = [
    [29.0, 12.2, 6.5, 1.5],
    [33.5, 12.6, 4.5, 1.1],
    [41.0, 12.3, 8.2, 1.9],
    [45.5, 12.8, 4.0, 1.0],
];

struct Sun {
    x: f64,
    y: f64,
    r: f64,
    ink: &'static str,
    halo: &'static str,
}

const SUNS: [Sun; 2] = [
    Sun {
        x: 37.0,
        y: 2.6,
        r: 1.9,
        ink: "#fff8e6",
        halo: "#ffe8b0",
    },
    Sun {
        x: 47.5,
        y: 5.2,
        r: 1.25,
        ink: "#ffc488",
        halo: "#ff9a5a",
    },
];

/// Where on a spire a pixel falls: across it from -1 to 1 and down it from 0 at the tip.
fn spire_at(x: f64, y: f64) -> Option<(f64, f64)> {
    for [cx, base, height, w] in SPIRES {
        let top = base - height;
        let r = (y + 0.5 - top) / height;
        if r < 0.0 || y + 0.5 > base + 0.5 {
            continue;
        }
        let half = if r < 0.14 {
            w * 1.25
        } else if r < 0.24 {
            w * 0.55
        } else {
            w * (0.6 + 0.5 * r)
        };
        let d = x + 0.5 - cx;
        if d.abs() <= half {
            return Some((d / half, r));
        }
    }
    None
}

/// A spiral galaxy rising over the ridge.
fn galaxy(at: Sample, col: Rgb, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let (gx, gy) = (x + 0.5 - 38.0, y + 0.5 - 4.0);
    let ux = gx * cos(0.3) + gy * sin(0.3);
    let uy = (-gx * sin(0.3) + gy * cos(0.3)) * 2.4;
    let rr = hypot(ux, uy);
    if rr >= 13.0 {
        return col;
    }
    let angle = atan2(uy, ux);
    let arm = pow(
        0.5 + 0.5 * cos(angle * 2.0 - log(rr + 0.6) * 2.8 + t * 0.015),
        2.5,
    );
    let core = exp(-rr / 2.0);
    let dust = if uy > 0.0 && uy < 1.6 && ux.abs() < 7.0 {
        0.45
    } else {
        0.0
    };
    let light = mix("#7a5ab0", "#f6e8d4", core);
    let mut col = mix(
        col,
        light,
        clamp((arm * 0.7 * (1.0 - rr / 13.0) + core * 1.1) * (1.0 - dust)),
    );
    if arm > 0.55 && at.speck(66.0) < 0.3 {
        col = mix(col, "#b8c8ff", 0.3 * (0.6 + 0.4 * sin(t * 2.0 + x)));
    }
    col
}

fn night_pixel(at: Sample, ridge: f64, floor: f64, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    if let Some((across, _)) = spire_at(x, y) {
        return hex(if across < -0.4 { "#1e1830" } else { "#0e0a16" });
    }
    if y >= floor {
        return mix("#1a1422", "#0e0a14", clamp((y - floor) / 4.0));
    }
    if y >= ridge {
        return mix("#221a2e", "#18121e", clamp((y - ridge) / 3.0));
    }
    let mut col = galaxy(at, vgrad(y, "#05040c", "#201428", 1.3), t);
    if y >= ridge - 2.0 {
        col = mix(col, "#5a2a3a", 0.3 * (1.0 - (ridge - y) / 2.0));
    }
    stars(at, col, ridge, 67.0, 0.05, t)
}

fn sand(x: f64, y: f64, floor: f64, t: f64) -> Rgb {
    let mut c = mix("#d49a66", "#b07a4c", clamp((y - floor) / 4.0));
    for [cx, base, ..] in SPIRES {
        let dy = y + 0.5 - base;
        if dy < 0.0 {
            continue;
        }
        let first = cx - dy * 3.2 - (x + 0.5);
        let second = cx - dy * 1.6 - (x + 0.5);
        if first.abs() < 0.9 && dy < 4.0 {
            c = mix(c, "#8a4e34", 0.45 * (1.0 - dy / 5.0));
        }
        if second.abs() < 0.8 && dy < 4.0 {
            c = mix(c, "#9a5230", 0.3 * (1.0 - dy / 5.0));
        }
    }
    if hsh((x - t * 5.0).floor(), y, 68.0) < 0.035 && y < floor + 1.5 {
        c = mix(c, "#f6d0a0", 0.5);
    }
    if ((x * 0.6 + y * 2.0).floor() % 4.0 + 4.0) % 4.0 == 0.0 {
        c = mix(c, "#e8b47e", 0.18);
    }
    c
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let heat = if !night && y > 8.0 && y < 11.0 {
        0.5
    } else {
        0.0
    };
    let sx = if night {
        x
    } else {
        x + sin(t * 4.0 + y * 1.7) * heat
    };
    let ridge = 10.0 + 0.5 * sin(sx * 0.25) + 0.3 * sin(sx * 0.7 + 1.0);
    let floor = 12.0 + 0.35 * sin(x * 0.18 + 2.0);
    if night {
        return night_pixel(at, ridge, floor, t);
    }
    if let Some((across, down)) = spire_at(x, y) {
        let strata = if (y + 0.5).floor() % 3.0 == 0.0 {
            0.12
        } else {
            0.0
        };
        let mut c = hex(if across < -0.25 {
            "#d0875a"
        } else if across < 0.45 {
            "#a8623c"
        } else {
            "#7a4028"
        });
        if down < 0.14 {
            c = mix(c, "#5a3020", 0.25);
        }
        return mix(c, "#5a3020", strata);
    }
    if y >= floor {
        return sand(x, y, floor, t);
    }
    if y >= ridge {
        return mix("#d0a47e", "#bc8e6a", clamp((y - ridge) / 2.0));
    }
    let mut col = vgrad(y, "#4a6488", "#e0b88c", 1.5);
    for sun in &SUNS {
        let d = hypot(x + 0.5 - sun.x, y + 0.5 - sun.y);
        if d <= sun.r {
            return mix(sun.ink, "#ffffff", 0.3 * (1.0 - d / sun.r));
        }
        if d < sun.r * 4.5 {
            col = mix(col, sun.halo, pow(1.0 - d / (sun.r * 4.5), 2.0) * 0.5);
        }
    }
    col
}
