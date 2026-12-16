use super::*;
use crate::core::jsmath::{exp, hypot};

const CX: f64 = 53.0;
const CY: f64 = 26.0;
const R: f64 = 22.0;
/// A new chance of lightning every this many seconds.
const FLASH_EVERY: f64 = 1.4;

/// Lightning lighting the clouds near the pixel at night.
fn lightning(x: f64, y: f64, col: Rgb, t: f64) -> Rgb {
    let slot = (t / FLASH_EVERY).floor();
    let age = t - slot * FLASH_EVERY;
    let fx = 36.0 + hsh(slot, 1.0, 76.0) * 16.0;
    let fy = 7.0 + hsh(slot, 2.0, 76.0) * 8.0;
    let strikes = hsh(slot, 3.0, 76.0) < 0.7 && sphere(fx.floor(), fy.floor(), CX, CY, R).is_some();
    if !strikes {
        return col;
    }
    let d = hypot(x + 0.5 - fx, y + 0.5 - fy);
    let flicker = if !(0.08..=0.16).contains(&age) {
        1.0
    } else {
        0.4
    };
    let flash = exp(-age * 7.0) * flicker;
    if d < 3.0 {
        return mix(col, "#cfe0ff", clamp(flash * (1.0 - d / 3.0) * 1.4));
    }
    col
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let Some(n) = sphere(x, y, CX, CY, R) else {
        let edge = hypot(x + 0.5 - CX, y + 0.5 - CY) - R;
        let mut col = if night {
            vgrad(y, "#03040a", "#080c18", 1.0)
        } else {
            vgrad(y, "#0e1430", "#1c2858", 1.0)
        };
        if edge < 1.6 {
            let (ink, share) = if night {
                ("#1e3a6a", 0.5)
            } else {
                ("#6ab0e8", 0.6)
            };
            col = mix(col, ink, (1.0 - edge / 1.6) * share);
        }
        return stars(at, col, 99.0, 73.0, 0.05, t);
    };
    let (lat, lon) = (n[1], longitude(n));
    let direction = if (lat * 7.0).floor() % 2.0 != 0.0 {
        1.0
    } else {
        -1.0
    };
    let drift = direction * t * 0.012;
    let mut v = 0.5 + 0.5 * sin(lat * 10.0 + noise(lon * 2.5 + drift * 8.0, lat * 7.0, 74.0) * 0.9);
    let (sx, sy) = (44.5 - t * 0.02 % 1.0, 11.5);
    let sdx = (x + 0.5 - sx) / 3.8;
    let sdy = (y + 0.5 - sy) / 1.7;
    let sd = hypot(sdx, sdy);
    if sd < 1.3 {
        let a = atan2(sdy, sdx) + t * 0.35 + sd * 2.4;
        let storm = clamp(1.3 - sd);
        v += (0.5 + 0.5 * sin(a * 2.0) - v) * clamp(storm * 1.4);
    }
    let streak = noise(lon * 5.0 + t * 0.03, lat * 24.0, 75.0);
    let tones = ["#0e2050", "#183a7a", "#2a5aa4", "#4682c4", "#7ab0dc"];
    let mut tex = hex(band(&tones, v, at, 0.45));
    if sd < 1.0 {
        tex = mix(tex, "#06102a", 0.75 * smooth(1.0 - sd));
    }
    if sd > 0.9 && sd < 1.4 && sdx > 0.0 {
        tex = mix(tex, "#e8f4ff", 0.5);
    }
    if streak > 0.78 {
        tex = mix(tex, "#e8f4ff", (streak - 0.78) * 2.2);
    }
    let light = if night {
        [0.9, -0.2, -0.4]
    } else {
        [-0.5, -0.55, 0.67]
    };
    let lambert = light_of(n, light);
    let lit = if night {
        terminator(lambert, 0.25).max(0.16)
    } else {
        terminator(lambert, 1.3) * (0.5 + 0.5 * n[2])
    };
    let col = mix("#040610", tex, lit);
    if night {
        return lightning(x, y, col, t);
    }
    let mx = 34.0 + (t * 0.35) % 34.0;
    let my = 7.0 + (mx - 34.0) * 0.12;
    if hypot(x + 0.5 - mx, y + 0.5 - my) < 0.9 {
        return mix(col, "#020308", 0.85);
    }
    col
}
