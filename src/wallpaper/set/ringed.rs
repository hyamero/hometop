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
const BANDS: [&str; 8] = [
    "#f0dfb8", "#e4c896", "#cfa46c", "#ecdab2", "#c4966a", "#f4e6c4", "#d8b884", "#e8d2a4",
];

/// How far out in the ring plane a point lies, in planet radii, and whether it is the near half.
fn ring_at(dx: f64, dy: f64) -> (f64, bool) {
    let (c, s) = (cos(TILT), sin(TILT));
    let u = dx * c + dy * s;
    let v = -dx * s + dy * c;
    (hypot(u, v / OPEN) / R, v > 0.0)
}

/// The rings at `r` planet radii, with every edge blurred over `w`: how dense they are and their
/// colour. A faint grey inner ring, the bright broad ring, a dark division, then the outer ring
/// with a thin gap. Fine ringlets show only where a pixel is narrower than them.
fn ring(r: f64, w: f64) -> (f64, Rgb) {
    let above = |a: f64| clamp((r - a) / w + 0.5);
    let between = |a: f64, b: f64| above(a) * (1.0 - above(b));
    let inner = between(1.24, 1.52) * 0.3;
    let broad = between(1.52, 1.95) * (0.78 + 0.2 * clamp((r - 1.52) / 0.43));
    let outer = between(2.03, 2.3) * 0.62 * (1.0 - 0.7 * between(2.2, 2.23));
    let ringlets = 1.0 + 0.1 * sin(r * 40.0) * clamp(1.0 - w * 12.0);
    let colour = mix(
        mix("#9a8a70", "#f4e8cc", above(1.52)),
        "#d8c6a0",
        above(1.99),
    );
    (clamp((inner + broad + outer) * ringlets), colour)
}

fn band_at(n: i64) -> &'static str {
    BANDS[n.rem_euclid(BANDS.len() as i64) as usize]
}

/// The cloud tops at (`nx`, `ny`) on the disc: broad bands whose edges ripple and drift, with a
/// faint mottling inside them and a bluer pole.
fn clouds(px: f64, py: f64, nx: f64, ny: f64, t: f64) -> Rgb {
    let lat = ny * 5.2
        + 0.22 * noise(px * 0.12 + t * 0.03, ny * 9.0, 101.0)
        + 0.1 * sin(nx * 5.0 + ny * 20.0 + t * 0.05);
    let n = lat.floor() as i64;
    let edge = clamp((lat - lat.floor() - 0.7) / 0.3);
    let mut c = mix(band_at(n), band_at(n + 1), edge * edge * (3.0 - 2.0 * edge));
    let mottle = noise(px * 0.35 - t * 0.02, py * 1.2, 107.0);
    c = mix(c, "#fff6e0", (mottle - 0.6).max(0.0) * 0.4);
    c = mix(c, "#8a6a44", (0.4 - mottle).max(0.0) * 0.25);
    mix(c, "#9aaab8", clamp((-ny - 0.72) / 0.2) * 0.35)
}

/// A big banded planet whose rings shade its cloud tops and fall into its shadow; by night it is
/// backlit, a thin crescent inside glowing rings.
pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let (px, py) = (fx + 0.5, fy + 0.5);
    let (dx, dy) = (px - CX, py - CY);
    let d = hypot(dx, dy * SQUASH);
    let sun = if night {
        [0.7, -0.1, -0.7]
    } else {
        [-0.62, -0.45, 0.64]
    };

    let (ring_r, front) = ring_at(dx, dy);
    let w = hypot(
        ring_at(dx + at.step, dy).0 - ring_r,
        ring_at(dx, dy + at.step).0 - ring_r,
    )
    .max(1e-3);
    let (density, ring_ink) = ring(ring_r, w);
    let shadow_d = hypot(dx + sun[0] * R * 1.3, (dy + sun[1] * R * 1.3) * SQUASH);
    let shadowed = if night {
        0.0
    } else {
        clamp((R * 1.02 - shadow_d) / at.step + 0.5)
    };
    let over_rings = |c: Rgb| {
        if density <= 0.0 {
            return c;
        }
        if night {
            let glow = mix("#d8c8a8", "#fff4e0", density);
            return mix(c, glow, clamp(density * 1.1) * 0.85);
        }
        mix(c, mix(ring_ink, "#0a0a10", shadowed * 0.8), density * 0.95)
    };

    let mut c = sky(at, night, t, px, py, d);
    if !front {
        c = over_rings(c);
    }
    let cover = clamp((R - d) / at.step + 0.5);
    if cover > 0.0 {
        let nx = dx / R;
        let ny = dy * SQUASH / R;
        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
        let cloud = clouds(px, py, nx, ny, t);
        let disc = if night {
            let rim = clamp((nx * 0.9 - ny * 0.15 - 0.05) * 1.6)
                * clamp(pow(1.0 - nz, 0.45) * 1.3 - 0.15);
            let ringshine = 0.05 + 0.05 * clamp(ny);
            mix(mix("#020204", cloud, ringshine), "#ffe8c8", rim * 0.9)
        } else {
            let lit = clamp(nx * sun[0] + ny * sun[1] + nz * sun[2]);
            let mut disc = mix("#06070c", cloud, 0.1 + 0.95 * pow(lit, 0.9));
            disc = mix(disc, "#f0dcb0", pow(1.0 - nz, 4.0) * 0.25 * lit);
            let (shadow_r, _) = ring_at(dx + sun[0] * 3.2, dy + sun[1] * 3.2);
            let (shade, _) = ring(shadow_r, w);
            mix(disc, "#1a140c", 0.55 * clamp(shade * 1.3))
        };
        c = mix(c, disc, cover);
    }
    if front {
        c = over_rings(c);
    }
    c
}

/// The sky behind the planet: deep blue with a faint nebula, a glow round the planet, stars and a
/// small grey moon.
fn sky(at: Sample, night: bool, t: f64, px: f64, py: f64, d: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let mut c = if night {
        at.gradient("#03040a", "#080a16", 1.0)
    } else {
        at.gradient("#060a1c", "#141a3a", 1.0)
    };
    let nebula = if night { "#1a0c24" } else { "#3a1e4a" };
    c = mix(c, nebula, pow(noise(fx * 0.05, fy * 0.1, 104.0), 2.0) * 0.6);
    let halo = if night { "#2a1c10" } else { "#2a3a6a" };
    c = mix(c, halo, exp(-(d - R).max(0.0) / 5.0) * 0.35);
    c = at.stars(c, 105.0, 0.07, t);
    let [mx0, my0, mr] = MOON;
    let (mx, my) = ((px - mx0) / mr, (py - my0) / mr);
    let cover = clamp((mr - hypot(px - mx0, py - my0)) / at.step + 0.5);
    if cover <= 0.0 {
        return c;
    }
    let mz = (1.0 - mx * mx - my * my).max(0.0).sqrt();
    let sun = if night {
        [0.7, -0.1, -0.7]
    } else {
        [-0.62, -0.45, 0.64]
    };
    let lit = clamp(mx * sun[0] + my * sun[1] + mz * sun[2]);
    let rock = mix("#a8a49c", "#d8d4cc", noise(px * 1.4, py * 1.4, 103.0));
    let moon = mix(
        "#08080c",
        rock,
        if night { pow(lit, 2.0) * 0.9 } else { lit },
    );
    mix(c, moon, cover)
}
