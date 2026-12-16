//! The red planet the robots work on: a mesa, a ridge, a plain and dunes under a dusty sky.

use super::*;
use crate::core::jsmath::hypot;

const MESA_LEFT: f64 = 30.0;
const MESA_RIGHT: f64 = 47.0;
const MESA_TOP: f64 = 4.6;

fn mesa_top(x: f64) -> f64 {
    let c = x + 0.5;
    if !(MESA_LEFT..=MESA_RIGHT).contains(&c) {
        return 99.0;
    }
    if c < MESA_LEFT + 3.0 {
        return MESA_TOP + (MESA_LEFT + 3.0 - c) * 1.9;
    }
    if c > MESA_RIGHT - 4.0 {
        return MESA_TOP + (c - (MESA_RIGHT - 4.0)) * 1.5;
    }
    MESA_TOP
}

fn ridge_y(x: f64) -> f64 {
    8.6 + 0.7 * noise(x * 0.12, 0.0, 4.0) + 0.35 * sin(x * 0.45)
}

fn plain_y(x: f64) -> f64 {
    10.6 + 0.25 * sin(x * 0.3)
}

fn dune_y(x: f64) -> f64 {
    12.9 + 0.8 * sin(x * 0.11 + 2.2) + 0.35 * sin(x * 0.37)
}

/// The ground at depth `d` below its edge, from `base` to `deep`.
fn ground(base: &str, deep: &str, d: f64) -> Rgb {
    mix(base, deep, clamp(d))
}

struct Land {
    top: f64,
    ridge: f64,
    plain: f64,
    dune: f64,
}

fn night_land(at: Sample, land: &Land, t: f64) -> Rgb {
    let Sample {
        x,
        y,
        pixel: [px, py],
        ..
    } = at;
    let Land {
        top,
        ridge,
        plain,
        dune,
    } = *land;
    if y >= dune {
        return ground("#24140f", "#160c09", (y - dune) / 3.0);
    }
    if y >= plain || y >= top {
        let mut c = if y >= top && y < plain {
            let face = if x < 38.0 { "#2c1914" } else { "#1e110d" };
            ground(face, "#1a0f0c", (y - top) / 7.0)
        } else {
            ground("#29170f", "#20120c", (y - plain) / 2.0)
        };
        if y >= top && y < top + 1.0 && x < 40.0 {
            c = mix(c, "#5a3a40", 0.35);
        }
        let hd = hypot(x + 0.5 - 22.0, y + 0.5 - 11.5);
        if hd < 6.0 && y >= 10.0 {
            c = mix(c, "#ffc870", 0.16 * (1.0 - hd / 6.0));
        }
        return c;
    }
    if y >= ridge {
        return mix("#2a1a1e", "#22151a", (y - ridge) / 2.0);
    }
    let col = vgrad(y, "#05050d", "#2a1a24", 1.6);
    let moon_x = 30.0 + (t * 0.9) % 40.0;
    let moon_y = 5.2 - (moon_x - 30.0) * 0.1;
    if hypot((x + 0.5 - moon_x) / 1.5, y + 0.5 - moon_y) < 1.0 {
        let moon = mix("#3a3230", "#cbbfb0", clamp((moon_x - x - 0.2) * 0.9 + 0.5));
        let emerging = clamp((moon_x - 30.0) / 5.0);
        return mix(col, moon, emerging);
    }
    if px == 52.0 && py == 1.0 {
        return hex("#d8d0c4");
    }
    if px == 45.0 && py == 2.0 {
        return mix("#4a78c0", "#9cc4f0", 0.5 + 0.5 * sin(t * 1.7));
    }
    stars(at, col, ridge, 17.0, 0.06, t)
}

pub(super) fn land(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let land = Land {
        top: mesa_top(x),
        ridge: ridge_y(x),
        plain: plain_y(x),
        dune: dune_y(x),
    };
    if night {
        return night_land(at, &land, t);
    }
    let Land {
        top,
        ridge,
        plain,
        dune,
    } = land;
    if y >= dune {
        let mut c = mix("#b2603a", "#7a3a22", clamp((y - dune) / 3.5));
        if ((x * 0.5 + y * 1.3).floor() % 3.0 + 3.0) % 3.0 == 0.0 {
            c = mix(c, "#d08458", 0.3);
        }
        if at.speck(61.0) < 0.07 {
            c = mix(c, "#4a2414", 0.55);
        }
        return c;
    }
    if y >= plain || y >= top {
        let mut c;
        if y >= top && y < plain {
            let strata = ["#c27a4e", "#a85e3a", "#b86e46", "#94502e"];
            let layer = ((y - top + 0.3 * sin(x * 0.4)).floor() % 4.0 + 4.0) % 4.0;
            let tone = strata[layer as usize];
            let face = if x + 0.5 > MESA_RIGHT - 4.0 {
                0.35
            } else if x + 0.5 < MESA_LEFT + 3.0 {
                -0.15
            } else {
                0.0
            };
            c = if face > 0.0 {
                mix(tone, "#5a2a18", face)
            } else {
                mix(tone, "#e0a070", -face)
            };
            if y < top + 1.0 {
                c = mix(c, "#e8b088", 0.35);
            }
        } else {
            c = mix("#c47a4c", "#a8603a", clamp((y - plain) / 2.5));
        }
        return c;
    }
    if y >= ridge {
        return mix("#d89870", "#c68660", clamp((y - ridge) / 2.0));
    }
    let mut col = vgrad(y, "#5e4048", "#d4986e", 1.2);
    col = mix(
        col,
        "#e8b890",
        noise(x * 0.1 - t * 0.05, y * 0.4, 8.0) * 0.12 * (y / HEIGHT as f64),
    );
    let sun = hypot(x - 50.0, y - 2.0);
    if sun < 0.75 {
        return hex("#fbf6ea");
    }
    if sun < 5.0 {
        col = mix(col, "#b4cade", 0.55 * pow(1.0 - sun / 5.0, 1.4));
    }
    col
}
