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

struct Rover {
    x: f64,
    y: f64,
}

fn night_pixel(at: Sample, land: &Land, rover: &Rover, habitat: bool, t: f64) -> Rgb {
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
    let Rover { x: rx, y: ry } = *rover;
    if py == ry - 1.0 && x >= rx - 1.0 && x <= rx + 1.0 {
        return hex("#2e2a2a");
    }
    if py == ry - 2.0 && px == rx {
        return hex("#3a3434");
    }
    if py == ry - 1.0 && px == rx + 2.0 {
        return hex("#fff0c8");
    }
    if habitat {
        if py == 10.0 && (px == 21.0 || px == 23.0) {
            return mix("#c08a40", "#ffd890", 0.7 + 0.3 * sin(t * 1.3 + x));
        }
        return hex(if x < 22.0 { "#2a2628" } else { "#221e20" });
    }
    if px == 22.0 && py == 8.0 {
        return hex(if t % 3.0 < 0.35 { "#ff6a4a" } else { "#3a2222" });
    }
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
        let dx = x + 0.5 - (rx + 2.0);
        if dx > 0.0 && dx < 9.0 && (y - ry + 1.0).abs() <= dx * 0.25 {
            c = mix(c, "#ffe0a0", 0.32 * (1.0 - dx / 9.0));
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
        return mix("#3a3230", "#cbbfb0", clamp((moon_x - x - 0.2) * 0.9 + 0.5));
    }
    if px == 52.0 && py == 1.0 {
        return hex("#d8d0c4");
    }
    if px == 45.0 && py == 2.0 {
        return mix("#4a78c0", "#9cc4f0", 0.5 + 0.5 * sin(t * 1.7));
    }
    stars(at, col, ridge, 17.0, 0.06, t)
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample {
        x,
        y,
        pixel: [px, py],
        ..
    } = at;
    let land = Land {
        top: mesa_top(x),
        ridge: ridge_y(x),
        plain: plain_y(x),
        dune: dune_y(x),
    };
    let rover_x = 4.0 + (t * 0.55) % 58.0;
    let rover = Rover {
        x: js_round(rover_x),
        y: js_round(plain_y(rover_x)),
    };
    let habitat = hypot(x + 0.5 - 22.0, (y + 0.5 - 11.0) * 1.5) < 2.3 && y <= 10.0;
    if night {
        return night_pixel(at, &land, &rover, habitat, t);
    }
    let Land {
        top,
        ridge,
        plain,
        dune,
    } = land;
    let Rover { x: rx, y: ry } = rover;
    if py == ry - 1.0 && x >= rx - 1.0 && x <= rx + 1.0 {
        return hex(if px == rx + 1.0 { "#d8d4cc" } else { "#ecead6" });
    }
    if py == ry - 2.0 && px == rx {
        return hex("#6a6460");
    }
    if py == ry && (px == rx - 1.0 || px == rx + 1.0) {
        return hex("#2a2422");
    }
    if habitat {
        return hex(if x >= 22.0 {
            "#b8b0a6"
        } else if py == 9.0 {
            "#f4f2ec"
        } else {
            "#e2ded4"
        });
    }
    if px == 22.0 && py == 8.0 {
        return hex("#d8d4cc");
    }
    let devil_x = 12.0 + 6.0 * sin(t * 0.09) + 2.0 * sin(t * 0.37);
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
        if py == ry && x < rx - 1.0 && x > rx - 12.0 && (px - rx) % 2.0 == 0.0 {
            c = mix(c, "#6a3220", 0.4 * (1.0 - (rx - x) / 12.0));
        }
        if py == plain.floor() + 1.0 && (x + 1.5 - devil_x).abs() < 2.2 {
            c = mix(c, "#7a3e26", 0.35);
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
    if y >= 5.0 && y < plain {
        let rise = (plain - y) / (plain - 5.0);
        let reach = 0.5 + rise * 1.9;
        let cx = devil_x + rise * 1.2 + sin(t * 2.2 + y * 0.9) * 0.5;
        let d = (x + 0.5 - cx).abs();
        if d < reach {
            let swirl = 0.6 + 0.4 * sin(y * 2.6 - t * 7.0 + (x - cx) * 1.4);
            col = mix(
                col,
                "#f0b88a",
                clamp((1.2 - d / reach) * swirl * (1.0 - rise * 0.4)),
            );
        }
    }
    col
}
