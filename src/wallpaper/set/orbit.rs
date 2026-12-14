use super::*;
use crate::core::jsmath::{atan2, cos, exp};

const SPACE: &str = "#0b0a12";
const SKY: [&str; 7] = [
    SPACE, "#1a1238", "#2c1a6e", "#4a33b8", "#8c7ae0", "#cfc4f4", "#f6f1fb",
];
const RIM: [&str; 6] = [
    "#0c0b10", "#1c100d", "#3d1d12", "#73391b", "#b86a3a", "#e9c4a0",
];
const RAYS: [&str; 5] = ["#3a1a10", "#6b3518", "#a8622f", "#d9a070", "#f6e2c8"];
const BAYER: [f64; 16] = [
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
];
const REACH: f64 = 9.5;

fn hash1(seed: f64) -> f64 {
    let value = sin(seed * 12.9898 + 78.233) * 43758.5453;
    value - value.floor()
}

fn smooth(v: f64) -> f64 {
    let q = clamp(v);
    q * q * (3.0 - 2.0 * q)
}

fn noise(x: f64, y: f64, seed: f64) -> f64 {
    let (ix, iy) = (x.floor(), y.floor());
    let (sx, sy) = (smooth(x - ix), smooth(y - iy));
    let at = |cx: f64, cy: f64| hash1(cx * 157.1 + cy * 311.7 + seed * 74.7);
    let (a, b, c, d) = (
        at(ix, iy),
        at(ix + 1.0, iy),
        at(ix, iy + 1.0),
        at(ix + 1.0, iy + 1.0),
    );
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

/// Picks a tone for `v` with ordered dithering, so neighbouring tones interleave.
fn band(tones: &[&'static str], v: f64, x: f64, y: f64, spread: f64) -> &'static str {
    let at = ((y as i32 & 3) * 4 + (x as i32 & 3)) as usize;
    let threshold = (BAYER[at] + 0.5) / 16.0 - 0.5;
    let last = (tones.len() - 1) as f64;
    let index = js_round(clamp(v) * last + threshold * spread).clamp(0.0, last);
    tones[index as usize]
}

struct Planet {
    radius: f64,
    cx: f64,
    cy: f64,
    sun_x: f64,
    sun_y: f64,
    thick: f64,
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
        thick: (h * 0.09).max(2.0),
    }
}

fn night_pixel(x: f64, y: f64, edge: f64, t: f64) -> Rgb {
    if edge > 0.0 {
        let mut col = hex(SPACE);
        if edge < 1.1 {
            col = mix(col, "#6a9ae6", 0.9 - 0.3 * edge);
        } else if edge < 3.0 {
            col = mix(col, "#24366e", 0.7 * (1.0 - (edge - 1.1) / 1.9));
        }
        let curtain = noise(x * 0.35 + t * 0.15, 0.0, 7.0) * (0.6 + 0.4 * sin(t * 0.5 + x * 0.4));
        if (1.0..5.0).contains(&edge) && x > 30.0 && x < 52.0 {
            col = mix(
                col,
                "#3fbf8f",
                clamp(curtain * (1.0 - (edge - 1.0) / 4.0)) * 0.65,
            );
        }
        let sx = (t * 2.4) % 90.0 - 16.0;
        let sy = 1.5 + sx * 0.04;
        if x == js_round(sx) && y == js_round(sy) {
            return hex("#e8ecf4");
        }
        return stars(x, y, col, 99.0, 29.0, 0.05, t);
    }
    let rim = if edge > -1.0 { "#1a2238" } else { "#131826" };
    let ground = mix(rim, "#0a0c14", clamp(-edge / 6.0));
    let land = noise(x * 0.22, y * 0.45, 3.0) > 0.48;
    let city = land && hsh(x, y, 31.0) < 0.16 + 0.2 * noise(x * 0.5, y, 9.0);
    if city {
        let twinkle = 0.6 + 0.4 * sin(t * (1.5 + hsh(x, y, 32.0) * 2.0) + hsh(x, y, 33.0) * 9.0);
        let light = if hsh(x, y, 34.0) < 0.75 {
            "#e9b86a"
        } else {
            "#f3e2b8"
        };
        let share = (0.35 + 0.4 * hsh(x, y, 35.0)) * twinkle * clamp(1.0 + edge / 9.0);
        return mix(ground, light, share);
    }
    if land {
        mix(ground, "#1c2430", 0.5)
    } else {
        ground
    }
}

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let Planet {
        radius,
        cx,
        cy,
        sun_x,
        sun_y,
        thick,
    } = planet();
    let edge = hypot(x + 0.5 - cx, y + 0.5 - cy) - radius;
    if night {
        return night_pixel(x, y, edge, t);
    }
    let near = exp(-(x - sun_x).abs() / (WIDTH as f64 * 0.55));
    let mut col;
    if edge > 0.0 {
        let glow = exp(-edge / thick) * (0.62 + 0.38 * near)
            + (noise(x * 0.3, y * 0.3, 90.0) - 0.5) * 0.06;
        col = hex(band(&SKY, glow, x, y, 1.1));
        if glow < 0.08 && hash1(x * 0.917 + y * 13.7) > 0.988 {
            col = mix(SPACE, "#c8c8e0", 0.3 + hash1(x + y * 2.3) * 0.5);
        }
    } else {
        let v = exp(edge / (thick * 0.22)) * (0.5 + 0.5 * near);
        col = hex(band(&RIM, v, x, y, 1.0));
    }
    let core = exp(-hypot(x + 0.5 - sun_x, (y + 0.5 - sun_y) * 1.4) / (REACH * 0.16));
    if core > 0.04 {
        col = mix(col, "#fff8ee", clamp(core * 1.6));
    }
    let (dx, dy) = (x + 0.5 - sun_x, y + 0.5 - sun_y);
    let dist = hypot(dx, dy) / REACH;
    if dist < 1.0 {
        let turn = t * 0.035;
        let angle = atan2(dy, dx);
        let spokes = pow(
            0.5 + 0.5 * cos(angle * 11.0 + turn + noise(angle * 3.0, 0.0, 91.0) * 2.0),
            1.5,
        );
        let fine = pow(0.5 + 0.5 * cos(angle * 27.0 - turn * 1.7), 3.0);
        let reach =
            pow(1.0 - dist, 2.2) * 0.55 + (spokes * 0.6 + fine * 0.25) * pow(1.0 - dist, 1.4);
        let strength = js_round(reach * 5.0) / 5.0;
        if strength >= 0.1 {
            col = mix(col, band(&RAYS, strength, x, y, 0.8), strength.min(0.85));
        }
    }
    col
}
