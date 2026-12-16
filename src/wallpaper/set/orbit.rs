use super::*;
use crate::core::jsmath::{atan2, cos, exp, hypot};

struct Planet {
    radius: f64,
    cx: f64,
    cy: f64,
    sun_x: f64,
    sun_y: f64,
}

fn planet() -> Planet {
    let (w, h) = (WIDTH as f64, HEIGHT as f64);
    let radius = (w * 1.15).max(h * 3.0);
    let (cx, cy, sun_x) = (w * 0.5, h * 0.62 + radius, w * 0.68);
    Planet {
        radius,
        cx,
        cy,
        sun_x,
        sun_y: cy - (radius * radius - (sun_x - cx).powi(2)).sqrt(),
    }
}

/// The air over the limb at height `e`, in layers from the horizon up.
const WARM_AIR: [(f64, &str); 6] = [
    (0.0, "#fff0d0"),
    (0.5, "#ffb070"),
    (1.3, "#d0607a"),
    (2.4, "#5a3aa0"),
    (4.0, "#1a1438"),
    (8.0, "#07070f"),
];
const COOL_AIR: [(f64, &str); 6] = [
    (0.0, "#d8ecff"),
    (0.5, "#7ab0f0"),
    (1.3, "#3a5ac8"),
    (2.4, "#1e2470"),
    (4.0, "#0e1030"),
    (8.0, "#07070f"),
];

fn layered(stops: &[(f64, &str)], e: f64) -> Rgb {
    for pair in stops.windows(2) {
        let [(from, low), (to, high)] = [pair[0], pair[1]];
        if e <= to {
            return mix(low, high, (e - from) / (to - from));
        }
    }
    hex(stops[stops.len() - 1].1)
}

/// The scene's point at the canvas cell's centre.
fn point(at: Sample) -> (f64, f64) {
    (
        (at.cell[0] + 0.5) / FINE_SCALE,
        (at.cell[1] + 0.5) / FINE_SCALE,
    )
}

/// Sunrise over the limb: layered air, warm by the sun and blue away from it, a star-bright sun
/// with thin spikes, and the first light on the cloud tops below.
fn day(at: Sample, t: f64) -> Rgb {
    let Planet {
        radius,
        cx,
        cy,
        sun_x,
        sun_y,
        ..
    } = planet();
    let (px, py) = point(at);
    let edge = hypot(px - cx, py - cy) - radius;
    let near = exp(-(px - sun_x).abs() / 14.0);
    let (sdx, sdy) = (px - sun_x, py - sun_y);
    let sd = hypot(sdx, sdy);
    let mut c;
    if edge > 0.0 {
        let e = edge / (0.7 + near * 0.9);
        c = mix(
            layered(&COOL_AIR, e),
            layered(&WARM_AIR, e),
            clamp(near * 1.3),
        );
        if edge > 3.0 {
            let rate = 0.05 * clamp((edge - 3.0) / 4.0) * clamp(sd / 12.0);
            c = at.stars(c, 29.0, rate, t);
        }
    } else {
        let depth = clamp(-edge / 8.0);
        c = mix("#141018", "#05050a", depth);
        let cloud = noise(px * 0.35 + t * 0.02, py * 0.9, 44.0);
        let dawn = exp(-sdx.abs() / 10.0) * exp(edge / 1.8);
        if cloud > 0.55 {
            c = mix(c, "#ffb878", clamp((cloud - 0.55) * 2.5) * dawn * 0.9);
        }
        if edge > -0.8 {
            let rim = mix("#4a6ad0", "#ffc890", clamp(near * 1.4));
            c = mix(c, rim, 0.7 * (1.0 + edge / 0.8));
        }
    }
    let angle = atan2(sdy, sdx) + t * 0.02;
    let spike = pow(cos(angle * 2.0).abs(), 60.0) * exp(-sd / 6.0)
        + pow(cos(angle * 2.0 + std::f64::consts::PI / 4.0).abs(), 80.0) * exp(-sd / 4.0) * 0.5;
    let over_air = if edge > 0.0 { 0.9 } else { 0.2 };
    c = mix(c, "#fff4e0", clamp(exp(-sd / 1.6) * 1.4 + spike * over_air));
    if sd < 0.9 {
        return hex("#ffffff");
    }
    c
}

/// The night side: a thin bright limb with a green airglow, aurora curtains in rays, cities
/// clustered on the coasts, moonlit cloud, and a satellite blinking past.
fn night(at: Sample, t: f64) -> Rgb {
    let Planet { radius, cx, cy, .. } = planet();
    let fx = at.cell[0];
    let (px, py) = point(at);
    let edge = hypot(px - cx, py - cy) - radius;
    if edge > 0.0 {
        let mut c = at.gradient("#05060c", "#0a0c18", 1.0);
        c = mix(c, "#2a58b8", 0.6 * exp(-edge / 1.0));
        c = mix(c, "#3a9a64", 0.32 * exp(-((edge - 1.45) / 0.32).powi(2)));
        c = mix(c, "#b8dcff", limb(edge));
        if edge > 1.5 && edge < 6.5 && px > 26.0 && px < 56.0 {
            let ray = pow(noise(px * 0.7 + t * 0.12, t * 0.03, 7.0), 2.0)
                * (0.7 + 0.3 * sin(t * 0.4 + px * 0.25));
            let k = (edge - 1.5) / 5.0;
            let side = clamp(1.0 - (px - 41.0).abs() / 15.0);
            let hem = 0.6 + 0.8 * exp(-((edge - 1.9) / 0.4).powi(2));
            let curtain = mix("#4af0a0", "#b060e0", k);
            c = mix(
                c,
                curtain,
                clamp(ray * pow(1.0 - k, 1.6) * side * hem) * 0.75,
            );
        }
        let sx = (t * 3.6) % 140.0 - 20.0;
        let sy = 3.0 + sx * 0.06;
        let [snap_x, snap_y] = at.snap;
        if snap_x == js_round(sx) && snap_y == js_round(sy) {
            return hex(if t % 1.0 < 0.2 { "#ff5a4a" } else { "#f0f4ff" });
        }
        if snap_y == js_round(sy) && snap_x < js_round(sx) && snap_x > sx - 4.0 {
            c = mix(c, "#8890a8", 0.25 * (1.0 - (sx - fx) / 4.0));
        }
        return at.stars(c, 29.0, 0.06, t);
    }
    let depth = clamp(-edge / 9.0);
    let mut c = mix("#0e1424", "#05070e", depth);
    let land_noise = noise(px * 0.2, py * 0.42, 3.0);
    let land = land_noise > 0.48;
    if land {
        c = mix(c, "#141a22", 0.7);
    }
    let cloud = noise(px * 0.35 + t * 0.02, py * 0.8, 44.0);
    if cloud > 0.62 {
        c = mix(c, "#2a3448", (cloud - 0.62) * 1.6 * (1.0 - depth * 0.6));
    }
    if land {
        let coast = clamp(1.0 - (land_noise - 0.48) / 0.09);
        let cluster = noise(px * 1.1, py * 1.6, 9.0);
        let odds = 0.02 + coast * 0.16 + (cluster - 0.5).max(0.0) * 0.4;
        let haze = clamp((cluster - 0.45) * 2.0) * (0.4 + 0.6 * coast) * (1.0 - depth * 0.6);
        c = mix(c, "#4a3216", 0.45 * haze);
        if at.speck(31.0) < odds * 0.75 * (1.0 - depth * 0.7) && cloud < 0.7 {
            let twinkle =
                0.75 + 0.25 * sin(t * (1.5 + at.speck(32.0) * 2.0) + at.speck(33.0) * 9.0);
            let light = if at.speck(34.0) < 0.7 {
                "#ffc870"
            } else {
                "#fff2d0"
            };
            let share = (0.55 + 0.4 * at.speck(35.0)) * twinkle * (1.0 - depth * 0.45);
            return mix(c, light, share);
        }
    }
    if edge > -1.2 {
        c = mix(c, "#3a5aa0", 0.35 * (1.0 + edge / 1.2));
    }
    mix(c, "#b8dcff", limb(edge))
}

/// The thin bright line of air along the limb, wide enough that every pixel along it catches
/// some of it on either side of the edge.
fn limb(edge: f64) -> f64 {
    0.92 * exp(-(edge / 0.45).powi(2))
}

pub(super) fn pixel(at: Sample, is_night: bool, t: f64) -> Rgb {
    if is_night { night(at, t) } else { day(at, t) }
}
