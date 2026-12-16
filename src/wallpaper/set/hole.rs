use super::*;
use crate::core::jsmath::{atan2, exp, hypot};

/// The hole sits on the right edge, so about half its shadow and ring run off the scene.
const CX: f64 = 57.5;
const CY: f64 = 7.6;
const SHADOW: f64 = 4.9;
const RING: f64 = 2.9;
/// The disk's thin far end, low on the left, and how it climbs towards the hole.
const DISK_X: f64 = 6.0;
const DISK_Y: f64 = 13.4;
const DISK_TILT: f64 = 0.12;
const PLANET: [f64; 3] = [33.0, 5.6, 1.7];

/// Gold that cools from white-hot at 0 to dull ember at 1.
fn gold(k: f64) -> Rgb {
    if k < 0.3 {
        mix("#fff6e4", "#f6d29a", k / 0.3)
    } else if k < 0.65 {
        mix("#f6d29a", "#d08a48", (k - 0.3) / 0.35)
    } else {
        mix("#d08a48", "#3a2014", (k - 0.65) / 0.35)
    }
}

fn sky(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let mut col = if night {
        vgrad(y, "#060505", "#0b0908", 1.0)
    } else {
        vgrad(y, "#0c0a16", "#1c1420", 1.0)
    };
    let d = hypot(x + 0.5 - CX, (y + 0.5 - CY) * 1.1);
    let haze = if night { "#3a2416" } else { "#6a4028" };
    col = mix(col, haze, exp(-(d - 8.0).max(0.0) / 7.0) * 0.45);
    let r = at.speck(180.0);
    if x < 33.0 && (1.0..=6.0).contains(&y) {
        return col;
    }
    let twinkle = 0.7 + 0.3 * sin(t * 2.0 + at.speck(181.0) * 20.0);
    if r < 0.006 {
        return mix(col, "#f4ecdc", 0.7 * twinkle);
    }
    if r < 0.03 {
        return mix(col, "#8a8070", (if night { 0.35 } else { 0.2 }) * twinkle);
    }
    col
}

/// Where the disk's mid-line runs at `x`, how thick it is there, and how far along it is.
struct Disk {
    mid: f64,
    half: f64,
    u: f64,
}

fn disk_at(x: f64) -> Disk {
    let u = clamp((x + 0.5 - DISK_X) / (CX - DISK_X));
    Disk {
        mid: DISK_Y - (x + 0.5 - DISK_X) * DISK_TILT,
        half: 0.3 + 1.6 * pow(u, 1.6),
        u,
    }
}

fn streaks(a: f64, b: f64, seed: f64) -> f64 {
    0.62 + 0.38 * noise(a, b, seed)
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let (px, py) = (x + 0.5, y + 0.5);
    let (dx, dy) = (px - CX, py - CY);
    let d = hypot(dx, dy);
    let glow = if night { 1.0 } else { 0.9 };

    let disk = disk_at(x);
    let off = (py - disk.mid) / disk.half;
    if px > DISK_X && off.abs() < 1.0 {
        let bright = pow(disk.u, 1.3) * (1.0 - 0.55 * off * off);
        let s = streaks(px * 0.22 - t * 0.5, off * 7.0 + disk.u * 3.0, 190.0);
        let hot = clamp((disk.u - 0.75) / 0.25) * (1.0 - off.abs());
        let behind = sky(at, night, t);
        let share = (0.35 + bright * 0.9) * s * glow * (0.55 + 0.45 * disk.u);
        let c = mix(behind, gold(1.0 - bright * 0.95), clamp(share));
        return mix(c, "#fffaf0", hot * 0.6);
    }

    if d < SHADOW {
        return hex("#000000");
    }
    if d < SHADOW + 0.35 {
        return mix("#fff4dc", "#ffffff", 0.5 * glow);
    }
    let a = atan2(dy, dx);
    let width = RING * (0.55 + 0.45 * sin(a).abs());
    if d < SHADOW + 0.35 + width {
        let k = (d - SHADOW - 0.35) / width;
        let s = streaks(a * 18.0 + t * 0.4, k * 4.0, 191.0);
        return mix(
            "#000000",
            gold(0.1 + k * 0.85),
            clamp((1.15 - k * 0.8) * s * glow),
        );
    }

    let flare = clamp(
        1.0 - hypot(
            (px - (CX - SHADOW - 2.5)) / 7.0,
            (py - disk.mid + 1.4) / 2.6,
        ),
    );
    let col = mix(sky(at, night, t), "#f2c890", flare * 0.45 * glow);

    let [planet_x, planet_y, planet_r] = PLANET;
    if hypot(px - planet_x, py - planet_y) < planet_r {
        let lit = clamp(0.35 + (px - planet_x) / planet_r) * 0.9;
        return mix("#0c0a0a", "#d8a878", lit);
    }
    col
}
