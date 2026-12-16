mod fine;

use super::*;
use crate::core::jsmath::{cos, hypot};
pub(super) use fine::Frame;

struct Pattern {
    base: &'static str,
    spots: &'static [(usize, &'static str)],
    fin: &'static str,
}

/// A kohaku: white with red patches.
const KOHAKU: Pattern = Pattern {
    base: "#f5f0e6",
    spots: &[
        (1, "#e24a30"),
        (2, "#e24a30"),
        (5, "#e24a30"),
        (6, "#e24a30"),
    ],
    fin: "#dcd6cc",
};

/// An ogon: orange, lighter on the head.
const OGON: Pattern = Pattern {
    base: "#f39a2b",
    spots: &[(0, "#f8b850"), (1, "#f6a83a")],
    fin: "#f2b46a",
};

const RADII: [f64; 10] = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5];

#[derive(Clone, Copy)]
struct Loop {
    centre: [f64; 2],
    radii: [f64; 2],
    speed: f64,
    start: f64,
}

/// The koi, painted in order: a kohaku on a wide loop through the pond, and an ogon circling the
/// other way on a small loop low on the left.
const SCHOOL: [(Loop, &Pattern); 2] = [
    (
        Loop {
            centre: [35.0, 9.6],
            radii: [13.0, 5.2],
            speed: 0.1,
            start: 0.0,
        },
        &KOHAKU,
    ),
    (
        Loop {
            centre: [12.0, 12.6],
            radii: [6.0, 1.2],
            speed: -0.14,
            start: 1.0,
        },
        &OGON,
    ),
];

const PADS: [[f64; 3]; 4] = [
    [5.0, 9.0, 1.8],
    [27.0, 7.2, 1.4],
    [51.0, 4.0, 2.4],
    [30.0, 15.0, 1.4],
];

struct Part {
    x: f64,
    y: f64,
    r: f64,
    ax: f64,
    ay: f64,
}

/// The koi's body discs from head to tail; `nth` sets its sway apart from the other koi's.
fn spine(swim: &Loop, nth: f64, t: f64) -> Vec<Part> {
    let at = |u: f64| {
        [
            swim.centre[0] + swim.radii[0] * cos(u),
            swim.centre[1] + swim.radii[1] * sin(u),
        ]
    };
    let mut u = swim.start + swim.speed * t;
    let [mut px, mut py] = at(u);
    let mut parts = Vec::with_capacity(RADII.len());
    let step = 0.01 * swim.speed.signum();
    for (i, &r) in RADII.iter().enumerate() {
        let [nx, ny] = at(u - step * 4.0);
        let dist = hypot(px - nx, py - ny);
        let len = if dist == 0.0 { 1.0 } else { dist };
        let ax = (px - nx) / len;
        let ay = (py - ny) / len;
        let sway = sin(t * 6.0 - i as f64 * 0.8 + nth) * (i as f64 / RADII.len() as f64) * 0.8;
        parts.push(Part {
            x: px - ay * sway,
            y: py + ax * sway,
            r,
            ax,
            ay,
        });
        let mut gone = 0.0;
        while gone < 1.35 {
            let [qx, qy] = at(u - step);
            gone += hypot(qx - px, qy - py);
            u -= step;
            px = qx;
            py = qy;
        }
    }
    parts
}

fn cell(x: f64, y: f64) -> Option<usize> {
    let inside = x >= 0.0 && x < WIDTH as f64 && y >= 0.0 && y < HEIGHT as f64;
    inside.then(|| y as usize * WIDTH + x as usize)
}

fn paint_koi(px: &mut [Rgb], parts: &[Part], pattern: &Pattern, nth: f64, t: f64, night: bool) {
    let tone = |c: Rgb| if night { mix(c, "#0a1a1e", 0.5) } else { c };
    let flick = sin(t * 6.0 + nth) * 0.7;
    let mut seen = [false; WIDTH * HEIGHT];
    let last = parts.len() - 1;
    for (at, reach, back, spread) in [(last, 2.5, 0.5, 2.2), (2, 2.0, 0.0, 3.4)] {
        let part = &parts[at];
        let (bx, by) = (-part.ax, -part.ay);
        for side in [-1.0, 1.0] {
            let mut s = 0.0;
            while s <= reach {
                let out = (spread + flick) * side * (s / reach);
                let fx = (part.x + bx * (back + s) - by * out).floor();
                let fy = (part.y + by * (back + s) + bx * out).floor();
                s += 0.5;
                let Some(i) = cell(fx, fy) else { continue };
                if seen[i] {
                    continue;
                }
                seen[i] = true;
                px[i] = mix(px[i], tone(hex(pattern.fin)), 0.6);
            }
        }
    }
    for (i, part) in parts.iter().enumerate().rev() {
        let col = pattern
            .spots
            .iter()
            .find(|(spot, _)| *spot == i)
            .map_or(pattern.base, |&(_, c)| c);
        let r = part.r;
        let mut iy = (part.y - r).floor() - 1.0;
        while iy <= (part.y + r).floor() + 1.0 {
            let mut ix = (part.x - r).floor() - 1.0;
            while ix <= (part.x + r).floor() + 1.0 {
                let dx = ix + 0.5 - part.x;
                let dy = iy + 0.5 - part.y;
                if dx * dx + dy * dy <= r * r
                    && let Some(c) = cell(ix, iy)
                {
                    let lit = -(dx + dy) / (r * 1.41);
                    px[c] = tone(if lit > 0.4 {
                        mix(col, "#ffffff", 0.14)
                    } else if lit < -0.5 {
                        mix(col, "#101418", 0.16)
                    } else {
                        hex(col)
                    });
                }
                ix += 1.0;
            }
            iy += 1.0;
        }
    }
}

/// Mossy rocks along the pond's edges: centre and radius.
const ROCKS: [[f64; 3]; 5] = [
    [1.5, 14.5, 3.2],
    [6.0, 16.0, 2.6],
    [55.0, 12.5, 3.4],
    [50.5, 16.0, 2.4],
    [57.0, 6.0, 2.6],
];

/// The pond bed with its moving light: depth shading, pebbles and mossy rocks, drifting caustics
/// by day and moonlit ripples by night.
fn water(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let depth = clamp(
        0.55 + 0.35 * noise(x * 0.07, y * 0.12, 41.0)
            - 0.25 * clamp((x - 40.0) / 18.0)
            - 0.2 * clamp((y - 11.0) / 5.0),
    );
    let mut col = if night {
        mix("#0c2024", "#040c10", depth)
    } else {
        mix("#4a8478", "#1c3c40", depth)
    };
    let pebble = noise(x * 0.45, y * 0.8, 42.0);
    if pebble > 0.68 {
        col = mix(
            col,
            if night { "#122a2c" } else { "#6a9a84" },
            (1.0 - depth) * 0.22,
        );
    } else if pebble < 0.25 {
        col = mix(col, if night { "#020608" } else { "#142a2c" }, 0.14);
    }
    for [rx, ry, rr] in ROCKS {
        let d = hypot(x + 0.5 - rx, (y + 0.5 - ry) * 1.2);
        if d < rr {
            let lit = (rx - x - 0.5 + ry - y - 0.5) / rr;
            let mut rock = hex(if lit > 0.3 {
                "#7a8a78"
            } else if lit < -0.3 {
                "#3a463c"
            } else {
                "#5a6a5a"
            });
            if noise(x * 0.6, y * 0.6, 43.0) > 0.55 {
                rock = mix(rock, "#5a7a3a", 0.6);
            }
            return if night {
                mix(rock, "#05090c", 0.72)
            } else {
                rock
            };
        }
        if d < rr + 1.2 {
            let shade = if night { "#020406" } else { "#14282a" };
            col = mix(col, shade, 0.35 * (1.0 - (d - rr) / 1.2));
        }
    }
    if night {
        let ripple = sin(x * 0.55 + sin(y * 0.8 + t * 0.3) * 1.6 + t * 0.4)
            * sin(y * 0.9 - x * 0.2 - t * 0.25);
        return mix(col, "#16323a", ripple.max(0.0) * 0.3);
    }
    let v = noise(x * 0.32 + t * 0.12, y * 0.6 - t * 0.08, 44.0)
        + 0.5 * noise(x * 0.5 - t * 0.1, y * 0.9 + t * 0.07, 45.0);
    let line = (v - 0.75).abs();
    if line < 0.06 {
        mix(
            col,
            "#a8dcc8",
            (1.0 - line / 0.06) * 0.3 * (1.0 - depth * 0.6),
        )
    } else {
        col
    }
}

pub(super) fn frame(night: bool, t: f64) -> Vec<Rgb> {
    let mut px = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            px.push(water(x as f64, y as f64, night, t));
        }
    }
    let bodies: Vec<_> = SCHOOL
        .iter()
        .enumerate()
        .map(|(nth, (swim, _))| spine(swim, nth as f64, t))
        .collect();
    let shade = if night { "#030809" } else { "#152c2e" };
    let mut shadow = [false; WIDTH * HEIGHT];
    for part in bodies.iter().flatten() {
        let Part { x, y, r, .. } = *part;
        let mut iy = (y + 1.5 - r).floor();
        while iy <= (y + 1.5 + r).floor() {
            let mut ix = (x + 1.5 - r).floor();
            while ix <= (x + 1.5 + r).floor() {
                let (dx, dy) = (ix + 0.5 - x - 1.5, iy + 0.5 - y - 1.5);
                if dx.powi(2) + dy.powi(2) <= r * r
                    && let Some(c) = cell(ix, iy)
                {
                    shadow[c] = true;
                }
                ix += 1.0;
            }
            iy += 1.0;
        }
    }
    for (c, _) in shadow.iter().enumerate().filter(|(_, on)| **on) {
        px[c] = mix(px[c], shade, 0.35);
    }
    for (nth, (body, (_, pattern))) in bodies.iter().zip(SCHOOL).enumerate() {
        paint_koi(&mut px, body, pattern, nth as f64, t, night);
    }
    let lx = 30.0 + 12.0 * sin(t * 0.04);
    let ly = 12.5 + 1.2 * sin(t * 0.07);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (x, y) = (x as f64, y as f64);
            let c = y as usize * WIDTH + x as usize;
            for [cx, cy, r] in PADS {
                let d = hypot(x + 0.5 - cx, y + 0.5 - cy);
                if d <= r {
                    px[c] = if cx == 51.0 && d < 1.1 {
                        hex(if night { "#c9a0b0" } else { "#eeb0c0" })
                    } else {
                        let rim = d < r - 0.8;
                        hex(match (night, rim) {
                            (true, true) => "#16281c",
                            (true, false) => "#1f3524",
                            (false, true) => "#5a8a44",
                            (false, false) => "#6e9c52",
                        })
                    };
                }
            }
            if night {
                let mut col = px[c];
                let d = hypot(x - 45.0, (y - 4.0) * 1.3);
                if d < 3.2 && sin(y * 2.2 + x * 0.3 + t * 1.2).abs() > 0.25 {
                    col = mix(col, "#d8d2c0", (1.0 - d / 3.2) * 0.7);
                }
                let g = hypot(x - lx, y - ly);
                let f = 0.9 + 0.1 * sin(t * 8.0) * sin(t * 2.9);
                if g <= 0.8 {
                    col = mix("#c89850", "#f6cc80", f);
                } else if g < 7.0 {
                    col = mix(col, "#f0c070", (1.0 - g / 7.0).powi(2) * 0.45 * f);
                }
                px[c] = col;
            }
        }
    }
    extras(&mut px, night, t);
    px
}

/// Reeds and cattails at the pond's edges: foot, base row and height.
const REEDS: [[f64; 3]; 7] = [
    [53.5, 15.0, 6.0],
    [54.5, 15.0, 8.0],
    [56.0, 15.0, 5.0],
    [57.0, 14.5, 7.0],
    [1.0, 12.0, 5.0],
    [2.2, 12.5, 7.0],
    [3.4, 12.8, 4.0],
];

/// The stone lantern on the right-hand rock: the foot of its post.
const LANTERN: [f64; 2] = [55.0, 10.0];

/// Paints `col` at the pixel nearest (`x`, `y`), or blends it in by `share`.
fn put(px: &mut [Rgb], x: f64, y: f64, col: Rgb, share: Option<f64>) {
    let Some(at) = cell(js_round(x), js_round(y)) else {
        return;
    };
    px[at] = match share {
        Some(k) => mix(px[at], col, k),
        None => col,
    };
}

/// The life around the pond: a white lotus on the middle pad, a stone lantern lit at night, reeds
/// and cattails, a dragonfly by day and fireflies by night.
fn extras(px: &mut [Rgb], night: bool, t: f64) {
    for (dx, dy, c) in [
        (0.0, -1.0, "#fbf8f2"),
        (-1.0, 0.0, "#f2ece4"),
        (1.0, 0.0, "#e8e0d6"),
        (0.0, 0.0, "#ffd860"),
    ] {
        let petal = if night {
            mix(c, "#2a3040", 0.55)
        } else {
            hex(c)
        };
        put(px, 27.0 + dx, 7.0 + dy, petal, None);
    }
    let [lx, ly] = LANTERN;
    let light = if night { "#ffd070" } else { "#3a3a36" };
    for (dx, dy, c) in [
        (0.0, -3.0, "#8a8a84"),
        (-1.0, -2.0, "#7a7a74"),
        (0.0, -2.0, "#9a9a94"),
        (1.0, -2.0, "#6a6a64"),
        (0.0, -1.0, light),
        (0.0, 0.0, "#7a7a74"),
    ] {
        let stone = if night && c != "#ffd070" {
            mix(c, "#0a0c10", 0.6)
        } else {
            hex(c)
        };
        put(px, lx + dx, ly + dy, stone, None);
    }
    if night {
        let flicker = 0.85 + 0.15 * sin(t * 5.0);
        for y in 0..HEIGHT {
            for x in 44..WIDTH {
                let d = hypot(x as f64 - lx, (y as f64 - ly + 1.0) * 1.2);
                if d > 0.8 && d < 6.0 {
                    let at = y * WIDTH + x;
                    px[at] = mix(px[at], "#f0b860", (1.0 - d / 6.0).powi(2) * 0.4 * flicker);
                }
            }
        }
    }
    for (i, [rx, base, tall]) in REEDS.into_iter().enumerate() {
        let sway = sin(t * 0.8 + i as f64) * 0.4;
        let mut k = 0.0;
        while k < tall {
            let stem = match (night, k > tall - 3.0) {
                (true, _) => "#16261a",
                (false, true) => "#7aa84a",
                (false, false) => "#4a7a34",
            };
            put(px, rx + sway * (k / tall), base - k, hex(stem), None);
            k += 1.0;
        }
        if i % 2 == 0 {
            let (head, tip) = if night {
                ("#2a1e14", "#2a1e14")
            } else {
                ("#6a3e1e", "#7a4a24")
            };
            put(px, rx + sway, base - tall, hex(head), None);
            put(px, rx + sway, base - tall - 1.0, hex(tip), None);
        }
    }
    if night {
        for i in 0..6 {
            let i = f64::from(i);
            let blink = sin(t * 1.6 + i * 2.3).max(0.0);
            if blink < 0.2 {
                continue;
            }
            let fx = 36.0 + hsh(i, 1.0, 120.0) * 20.0 + sin(t * 0.3 + i) * 2.0;
            let fy = 7.0 + hsh(i, 2.0, 120.0) * 7.0 + cos(t * 0.25 + i);
            put(px, fx, fy, hex("#fff2a0"), Some(blink * 0.9));
        }
        return;
    }
    let dx = 42.0 + 6.0 * sin(t * 0.33) + 2.0 * sin(t * 1.7);
    let dy = 4.5 + 1.5 * sin(t * 0.41);
    put(px, dx, dy, hex("#2a8ac8"), None);
    put(px, dx - 1.0, dy, hex("#1a5a8a"), None);
    put(px, dx - 2.0, dy, hex("#1a5a8a"), None);
    if (t * 12.0).floor() % 2.0 != 0.0 {
        put(px, dx, dy - 1.0, hex("#e8f4ff"), Some(0.7));
        put(px, dx - 1.0, dy - 1.0, hex("#e8f4ff"), Some(0.5));
    }
}
