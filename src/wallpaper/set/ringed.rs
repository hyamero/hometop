use super::*;
use crate::core::jsmath::{cos, hypot};

const CX: f64 = 39.0;
const CY: f64 = 8.5;
const R: f64 = 6.2;
const TILT: f64 = 0.3;
/// How flat the rings look from here: their height over their width.
const RING_SQUASH: f64 = 0.27;
const MOON_ORBIT: f64 = 15.5;
const MOON_R: f64 = 1.25;

fn ring(q: f64, angle: f64, px: f64, py: f64, night: bool, t: f64) -> Rgb {
    let tone = if q < 1.5 {
        "#8c7a5e"
    } else if q < 1.72 {
        "#e2d0a8"
    } else if q < 1.95 {
        "#c4b08a"
    } else {
        "#94846a"
    };
    let grain = 0.82 + 0.18 * noise(q * 22.0, angle * 3.0 + t * 0.12, 4.0);
    let mut c = mix("#000000", tone, grain);
    if night {
        c = mix(c, "#000000", 0.45);
        let in_shadow = px < 0.0 && (py + px * 0.12).abs() < R * 0.95;
        if in_shadow {
            c = mix(c, "#000000", 0.75);
        }
    }
    c
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let (px, py) = (x + 0.5 - CX, y + 0.5 - CY);
    let u = px * cos(TILT) - py * sin(TILT);
    let v = px * sin(TILT) + py * cos(TILT);
    let q = hypot(u, v / RING_SQUASH) / R;
    let ring_hit = q > 1.32 && q < 2.15 && !(q > 1.72 && q < 1.8);
    let front = v > 0.0;
    let light = if night {
        [0.96, -0.12, -0.25]
    } else {
        [-0.55, -0.45, 0.7]
    };
    let moon_angle = t * 0.11;
    let mu = MOON_ORBIT * cos(moon_angle);
    let mv = MOON_ORBIT * RING_SQUASH * sin(moon_angle);
    let mx = CX + mu * cos(TILT) + mv * sin(TILT);
    let my = CY - mu * sin(TILT) + mv * cos(TILT);
    let moon_front = sin(moon_angle) > 0.0;
    let moon = hypot(x + 0.5 - mx, y + 0.5 - my) < MOON_R;
    let moon_col = || {
        let n = sphere(x, y, mx, my, MOON_R).unwrap_or([0.0, 0.0, 1.0]);
        mix("#2a2c34", "#b8b4ac", terminator(light_of(n, light), 0.6))
    };
    if moon && moon_front {
        return moon_col();
    }
    let planet = sphere(x, y, CX, CY, R);
    if ring_hit && (front || planet.is_none()) {
        return ring(q, atan2(v / RING_SQUASH, u), px, py, night, t);
    }
    if let Some(n) = planet {
        let lat = n[1] * cos(TILT) + n[0] * sin(TILT);
        let swirl = noise(longitude(n) * 2.2 + t * 0.05, lat * 5.0, 12.0) * 1.3;
        let tones = ["#6a4428", "#9a6a3e", "#c79a62", "#e4c690", "#f2e4c2"];
        let tex = band(&tones, 0.5 + 0.5 * sin(lat * 10.0 + swirl), at, 0.9);
        let lit = terminator(light_of(n, light), if night { 0.35 } else { 1.2 });
        let face = if night { 1.0 } else { 0.55 + 0.45 * n[2] };
        return mix("#0c0a10", tex, lit * face);
    }
    if moon {
        return moon_col();
    }
    let sky = if night {
        vgrad(y, "#04050b", "#0a0c18", 1.0)
    } else {
        vgrad(y, "#1c2552", "#2e3a6c", 1.0)
    };
    stars(at, sky, 99.0, 41.0, if night { 0.06 } else { 0.03 }, t)
}
