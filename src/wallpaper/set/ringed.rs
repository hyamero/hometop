use super::*;
use crate::core::jsmath::{cos, exp, hypot};

/// The planet on the canvas: centre, radius, the rings' tilt and how far they open towards us.
const CX: f64 = 62.0;
const CY: f64 = 12.0;
const R: f64 = 8.0;
const TILT: f64 = -0.26;
const OPEN: f64 = 0.27;
const MOON: [f64; 3] = [36.0, 16.0, 1.6];
/// The planet is a touch wider than tall.
const SQUASH: f64 = 1.08;
const BANDS: [&str; 7] = [
    "#f2e2bc", "#e0c48e", "#c89a5e", "#ead6aa", "#b8864e", "#f6ead0", "#d4ae74",
];

/// How far out in the ring plane a point lies, in planet radii, and whether it is the near half.
fn ring_at(dx: f64, dy: f64) -> (f64, bool) {
    let (c, s) = (cos(TILT), sin(TILT));
    let u = dx * c + dy * s;
    let v = -dx * s + dy * c;
    (hypot(u, v / OPEN) / R, v > 0.0)
}

/// How dense the rings are at `r`: a faint inner ring, a bright broad one, a dark division, then
/// the outer ring with a thin gap; 0 outside them.
fn ring_tone(r: f64) -> f64 {
    if !(1.22..=2.3).contains(&r) {
        return 0.0;
    }
    let fine = 0.9 + 0.1 * sin(r * 60.0);
    if r < 1.5 {
        return 0.28 * fine;
    }
    if r < 1.95 {
        return (0.85 + 0.15 * (r - 1.5) / 0.45) * fine;
    }
    if r < 2.03 {
        return 0.06;
    }
    if (r - 2.2).abs() < 0.02 {
        return 0.1;
    }
    0.62 * fine
}

fn band_at(n: i64) -> &'static str {
    BANDS[n.rem_euclid(BANDS.len() as i64) as usize]
}

/// A big banded planet whose rings shade its cloud tops and fall into its shadow; by night it is
/// backlit, a thin crescent inside glowing rings.
pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (px, py) = (fx + 0.5, fy + 0.5);
    let (dx, dy) = (px - CX, py - CY);
    let d = hypot(dx, dy * SQUASH);
    let (ring_r, front) = ring_at(dx, dy);
    let tone = ring_tone(ring_r);
    let sun = if night {
        [0.7, -0.1, -0.7]
    } else {
        [-0.62, -0.45, 0.64]
    };
    let ring_colour = |shadowed: bool| {
        let base = mix("#6a5a44", "#f0e0c0", clamp(tone));
        if night {
            let glow = mix("#d8c8a8", "#fff4e0", tone);
            return mix(
                "#05060a",
                glow,
                if shadowed { 0.03 } else { 0.15 + tone * 0.75 },
            );
        }
        if shadowed {
            mix(base, "#0a0a10", 0.75)
        } else {
            base
        }
    };
    let in_shadow = hypot(dx + sun[0] * R * 1.3, (dy + sun[1] * R * 1.3) * SQUASH) < R * 1.02;
    if tone > 0.0 && front {
        return ring_colour(in_shadow && !night);
    }
    if d < R {
        let nx = dx / R;
        let ny = dy * SQUASH / R;
        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
        let lat = ny * 5.2
            + 0.35 * noise(px * 0.15 + t * 0.03, ny * 9.0, 101.0)
            + 0.15 * sin(nx * 6.0 + t * 0.05);
        let n = lat.floor() as i64;
        let mut c = mix(band_at(n), band_at(n + 1), clamp(lat - lat.floor()) * 0.45);
        if ny < -0.78 {
            c = mix(c, "#8aa0b8", 0.35);
        }
        let (shadow_r, _) = ring_at(dx + sun[0] * 3.2, dy + sun[1] * 3.2);
        let lit = clamp(nx * sun[0] + ny * sun[1] + nz * sun[2]);
        if night {
            let rim = clamp((nx * 0.9 - ny * 0.15 - 0.05) * 1.6)
                * clamp(pow(1.0 - nz, 0.45) * 1.3 - 0.15);
            return mix(mix("#020204", c, 0.04), "#ffe8c8", rim * 0.9);
        }
        c = mix(
            mix("#06070c", c, 0.12 + lit * 0.95),
            "#fff6e0",
            pow(lit, 6.0) * 0.25,
        );
        if ring_tone(shadow_r) > 0.2 {
            c = mix(c, "#1a140c", 0.5);
        }
        return c;
    }
    if tone > 0.0 {
        return ring_colour(in_shadow && !night);
    }
    let [mx0, my0, mr] = MOON;
    if hypot(px - mx0, py - my0) < mr {
        let mx = (px - mx0) / mr;
        let my = (py - my0) / mr;
        let mz = (1.0 - mx * mx - my * my).max(0.0).sqrt();
        let lit = clamp(mx * sun[0] + my * sun[1] + mz * sun[2]);
        let rock = if at.speck(103.0) < 0.3 {
            "#a8a49c"
        } else {
            "#d8d4cc"
        };
        return mix(
            "#08080c",
            rock,
            if night { pow(lit, 2.0) * 0.9 } else { lit },
        );
    }
    let mut c = if night {
        at.gradient("#03040a", "#080a16", 1.0)
    } else {
        at.gradient("#060a1c", "#141a3a", 1.0)
    };
    let nebula = if night { "#1a0c24" } else { "#3a1e4a" };
    c = mix(c, nebula, pow(noise(fx * 0.05, fy * 0.1, 104.0), 2.0) * 0.6);
    let halo = if night { "#2a1c10" } else { "#2a3a6a" };
    c = mix(c, halo, exp(-(d - R).max(0.0) / 5.0) * 0.35);
    at.stars(c, 105.0, 0.07, t)
}
