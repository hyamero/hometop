use super::*;
use crate::core::jsmath::cos;

struct Pattern {
    base: &'static str,
    spots: &'static [(usize, &'static str)],
    fin: &'static str,
}

const PATTERNS: [Pattern; 3] = [
    Pattern {
        base: "#f5f0e6",
        spots: &[
            (1, "#e24a30"),
            (2, "#e24a30"),
            (5, "#e24a30"),
            (6, "#e24a30"),
        ],
        fin: "#dcd6cc",
    },
    Pattern {
        base: "#f39a2b",
        spots: &[(0, "#f8b850"), (1, "#f6a83a")],
        fin: "#f2b46a",
    },
    Pattern {
        base: "#2a2a30",
        spots: &[
            (1, "#f2efe8"),
            (3, "#d9442e"),
            (4, "#d9442e"),
            (7, "#f2efe8"),
        ],
        fin: "#55555e",
    },
];

const RADII: [f64; 10] = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5];

struct Fish {
    centre: [f64; 2],
    radii: [f64; 2],
    speed: f64,
    start: f64,
    pattern: usize,
}

// The second koi starts 3.14 rad round the loop, not π; clippy rejects the literal.
const SCHOOL: [Fish; 3] = [
    Fish {
        centre: [37.5, 9.5],
        radii: [11.0, 3.0],
        speed: 0.13,
        start: 0.0,
        pattern: 0,
    },
    Fish {
        centre: [37.5, 9.5],
        radii: [11.0, 3.0],
        speed: 0.13,
        start: 314.0 / 100.0,
        pattern: 2,
    },
    Fish {
        centre: [12.5, 12.6],
        radii: [8.0, 1.2],
        speed: -0.14,
        start: 1.0,
        pattern: 1,
    },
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

fn spine(fish: &Fish, t: f64, idx: f64) -> Vec<Part> {
    let at = |u: f64| {
        [
            fish.centre[0] + fish.radii[0] * cos(u),
            fish.centre[1] + fish.radii[1] * sin(u),
        ]
    };
    let mut u = fish.start + fish.speed * t;
    let [mut px, mut py] = at(u);
    let mut parts = Vec::with_capacity(RADII.len());
    let step = 0.01 * fish.speed.signum();
    for (i, &r) in RADII.iter().enumerate() {
        let [nx, ny] = at(u - step * 4.0);
        let dist = hypot(px - nx, py - ny);
        let len = if dist == 0.0 { 1.0 } else { dist };
        let ax = (px - nx) / len;
        let ay = (py - ny) / len;
        let sway = sin(t * 6.0 - i as f64 * 0.8 + idx) * (i as f64 / RADII.len() as f64) * 0.8;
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

fn paint_koi(px: &mut [Rgb], parts: &[Part], pattern: &Pattern, idx: f64, t: f64, night: bool) {
    let tone = |c: Rgb| if night { mix(c, "#0a1a1e", 0.5) } else { c };
    let flick = sin(t * 6.0 + idx) * 0.7;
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

pub(super) fn frame(night: bool, t: f64) -> Vec<Rgb> {
    let mut px = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (x, y) = (x as f64, y as f64);
            let ripple = sin(x * 0.55 + sin(y * 0.8 + t * 0.3) * 1.6 + t * 0.4)
                * sin(y * 0.9 - x * 0.2 - t * 0.25);
            px.push(if night {
                mix(
                    vgrad(y, "#061014", "#0a1a1e", 1.0),
                    "#16323a",
                    ripple.max(0.0) * 0.35,
                )
            } else {
                mix(
                    vgrad(y, "#2c5652", "#22464a", 1.0),
                    "#4a7c74",
                    ripple.max(0.0) * 0.4,
                )
            });
        }
    }
    let bodies: Vec<Vec<Part>> = SCHOOL
        .iter()
        .enumerate()
        .map(|(i, fish)| spine(fish, t, i as f64))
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
    for (i, parts) in bodies.iter().enumerate() {
        paint_koi(
            &mut px,
            parts,
            &PATTERNS[SCHOOL[i].pattern],
            i as f64,
            t,
            night,
        );
    }
    let lx = 30.0 + 12.0 * sin(t * 0.04);
    let ly = 12.5 + 1.2 * sin(t * 0.07);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (x, y) = (x as f64, y as f64);
            let c = y as usize * WIDTH + x as usize;
            for [cx, cy, r] in PADS {
                let d = hypot(x + 0.5 - cx, y + 0.5 - cy);
                let notch = x + 0.5 > cx && (y + 0.5 - cy).abs() < 0.7;
                if d <= r && !notch {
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
    px
}
