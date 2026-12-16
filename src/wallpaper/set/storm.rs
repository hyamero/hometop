//! Storm giant: a banded ice giant filling the lower right with a great spiral storm on its face, a
//! small moon and its shadow, and a glowing rim of air, a spiral galaxy wheeling behind; aurora and
//! lightning by night.

use super::*;
use crate::core::jsmath::{atan2, cos, exp, hypot, log};

const GIANT: [f64; 3] = [66.0, 50.0, 41.0];
const EYE: [f64; 3] = [70.0, 17.0, 4.2];
const MOON: [f64; 3] = [11.0, 17.5, 2.4];
const BANDS: [&str; 8] = [
    "#0a1c4a", "#143a86", "#1e5cb8", "#3a8ad8", "#6ec0ec", "#b8e6f6", "#4ad0d0", "#1e5cb8",
];

fn band_at(n: i64) -> &'static str {
    BANDS[n.rem_euclid(BANDS.len() as i64) as usize]
}

fn giant(at: Sample, nx: f64, ny: f64, nz: f64, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (px, py) = (fx + 0.5, fy + 0.5);
    let lat = ny * 7.5;
    let lon = atan2(nx, nz) * 3.0 + t * 0.05;
    let warp = noise(lon * 1.6, lat * 1.2, 81.0) * 1.3 + noise(lon * 4.0, lat * 3.0, 82.0) * 0.35;
    let n = (lat + warp).floor() as i64;
    let mut c = mix(band_at(n), band_at(n + 1), clamp((lat + warp) % 1.0) * 0.5);
    let [ex0, ey0, er0] = EYE;
    let ex = px - ex0;
    let ey = (py - ey0) * 1.6;
    let er = hypot(ex, ey);
    if er < er0 * 2.2 {
        let angle = atan2(ey, ex) + log(er + 0.3) * 2.4 - t * 0.6;
        let arm = 0.5 + 0.5 * sin(angle * 2.0);
        let fade = clamp(1.0 - er / (er0 * 2.2));
        c = mix(c, "#e8f6ff", arm * fade * 0.75);
        if er < 1.1 {
            c = mix("#06143a", "#1a3a7a", er / 1.1);
        }
    }
    let shadow = hypot(px - 52.0, py - 19.5);
    if shadow < 2.6 {
        c = mix(c, "#020814", 0.5 * pow(clamp(1.0 - shadow / 2.6), 0.6));
    }
    let light = clamp(-nx * 0.55 - ny * 0.55 + nz * 0.62);
    let shade = if night {
        pow(clamp((light - 0.5) * 2.0), 1.5) * 0.8 + 0.03
    } else {
        0.35 + light * 0.75
    };
    c = mix("#010308", c, shade);
    let rim = pow(1.0 - nz, 3.0);
    let rim_light = if night {
        clamp(light * 2.0 - 0.6)
    } else {
        0.4 + light * 0.6
    };
    c = mix(c, "#9ef0ff", rim * rim_light * 0.8);
    if night {
        c = lightning(c, px, py, t);
    }
    c
}

/// Seconds between chances of lightning, and the share of chances that flash.
const LIGHTNING_EVERY: f64 = 2.3;
const LIGHTNING_ODDS: f64 = 0.45;

/// Sheet lightning on the night side: now and then a patch of cloud flickers twice, faint and
/// blue, its shape broken up by the clouds.
fn lightning(col: Rgb, px: f64, py: f64, t: f64) -> Rgb {
    let slot = (t / LIGHTNING_EVERY).floor();
    if hsh(slot, 3.0, 86.0) >= LIGHTNING_ODDS {
        return col;
    }
    let age = t - slot * LIGHTNING_EVERY;
    let bx = 46.0 + hsh(slot, 1.0, 86.0) * 34.0;
    let by = 12.0 + hsh(slot, 2.0, 86.0) * 10.0;
    let d = hypot((px - bx) / 1.4, py - by);
    if d >= 3.0 {
        return col;
    }
    let second = if age > 0.18 {
        0.6 * exp(-(age - 0.18) * 12.0)
    } else {
        0.0
    };
    let flash = exp(-age * 9.0) + second;
    let shape = noise(px * 0.5, py * 0.8, 87.0 + slot);
    mix(
        col,
        "#a8c4ff",
        clamp(flash * (1.0 - d / 3.0) * (0.3 + 0.7 * shape) * 0.55),
    )
}

/// A tilted spiral galaxy centred on (`gx0`, `gy0`): its core, two dust-lane arms and blue star
/// clusters along them.
fn galaxy(at: Sample, col: Rgb, gx0: f64, gy0: f64, size: f64, tilt: f64, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (gx, gy) = (fx + 0.5 - gx0, fy + 0.5 - gy0);
    let ux = gx * cos(tilt) + gy * sin(tilt);
    let uy = (-gx * sin(tilt) + gy * cos(tilt)) * 2.6;
    let rr = hypot(ux, uy) / size;
    if rr >= 1.0 {
        return col;
    }
    let angle = atan2(uy, ux);
    let arm = pow(
        0.5 + 0.5 * cos(angle * 2.0 - log(rr * size + 0.6) * 2.8 + t * 0.015),
        2.5,
    );
    let core = exp(-rr * size / 2.2);
    let dust = if uy > 0.0 && uy < 1.8 && ux.abs() < size * 0.55 {
        0.4
    } else {
        0.0
    };
    let glow = mix("#7a5ab0", "#f6e8d4", core);
    let mut col = mix(
        col,
        glow,
        clamp((arm * 0.75 * (1.0 - rr) + core * 1.1) * (1.0 - dust)),
    );
    if arm > 0.55 && at.speck(66.0) < 0.3 {
        col = mix(col, "#b8c8ff", 0.35 * (0.6 + 0.4 * sin(t * 2.0 + fx)));
    }
    col
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (px, py) = (fx + 0.5, fy + 0.5);
    let [cx, cy, r] = GIANT;
    let (dx, dy) = (px - cx, py - cy);
    let d = hypot(dx, dy);
    if d < r {
        let nz = (1.0 - (d / r).powi(2)).max(0.0).sqrt();
        return giant(at, dx / r, dy / r, nz, night, t);
    }
    let [mx0, my0, mr] = MOON;
    if hypot(px - mx0, py - my0) < mr {
        let mx = (px - mx0) / mr;
        let my = (py - my0) / mr;
        let mz = (1.0 - mx * mx - my * my).max(0.0).sqrt();
        let lit = clamp(-mx * 0.6 - my * 0.5 + mz * 0.6);
        let rock = if at.speck(88.0) < 0.25 {
            "#8a8a9a"
        } else {
            "#c4c4d0"
        };
        return mix("#06070c", rock, if night { lit * 0.35 + 0.05 } else { lit });
    }
    let mut c = if night {
        at.gradient("#020308", "#060a18", 1.0)
    } else {
        at.gradient("#0a1030", "#18245a", 1.0)
    };
    let nebula = if night { "#1a0c30" } else { "#3a2a6a" };
    c = mix(c, nebula, noise(fx * 0.06, fy * 0.12, 89.0) * 0.5);
    let above = d - r;
    let air = if night { "#1a5aa0" } else { "#4ab8f0" };
    c = mix(c, air, exp(-above / 1.6) * if night { 0.35 } else { 0.6 });
    if night && above < 4.5 && dx > -18.0 && dx < 14.0 {
        let wave = 0.5 + 0.5 * sin(dx * 0.3 + t * 0.8 + sin(dx * 0.11 - t * 0.4) * 2.0);
        let k = pow(clamp(1.0 - above / 4.5), 1.5) * wave * clamp(1.0 - (dx + 2.0).abs() / 16.0);
        c = mix(c, mix("#5af0a0", "#c060f0", clamp(above / 4.5)), k * 0.6);
    }
    c = galaxy(at, c, 31.0, 14.5, 15.0, 0.28, t);
    at.stars(c, 87.0, 0.08, t)
}
