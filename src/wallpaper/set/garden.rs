use super::*;

struct Rock {
    x: f64,
    y: f64,
    a: f64,
    b: f64,
}

const ROCKS: [Rock; 3] = [
    Rock {
        x: 12.0,
        y: 12.0,
        a: 3.5,
        b: 1.8,
    },
    Rock {
        x: 41.0,
        y: 12.0,
        a: 2.5,
        b: 1.5,
    },
    Rock {
        x: 46.0,
        y: 11.0,
        a: 1.5,
        b: 1.0,
    },
];

const MAPLE: [[f64; 3]; 3] = [[40.0, 2.0, 4.2], [45.0, 1.0, 3.4], [36.0, 3.0, 2.6]];

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let wall = y <= 6.0;
    let roof = y <= 1.0;
    let maple = MAPLE
        .iter()
        .any(|&[mx, my, r]| hypot(x - mx, (y - my) * 1.3) < r - 0.6 * hsh(x, y, 61.0));
    let trunk = x == 41.0 && (4.0..=6.0).contains(&y);
    let lantern = (y == 7.0 && (29.0..=33.0).contains(&x))
        || (y == 8.0 && (30.0..=32.0).contains(&x))
        || ((y == 9.0 || y == 10.0) && x == 31.0);
    let light = x == 31.0 && y == 8.0;
    let mut rock = None;
    for r in &ROCKS {
        if ((x - r.x) / r.a).powi(2) + ((y - r.y) / r.b).powi(2) <= 1.0 && y <= r.y {
            rock = Some(r.x);
        }
    }
    let d = ROCKS
        .iter()
        .map(|r| hypot((x - r.x) / r.a, (y - r.y) / r.b))
        .fold(f64::INFINITY, f64::min);
    let lines = if d < 2.6 {
        (d * 1.6).floor() % 2.0 == 0.0
    } else {
        y % 2.0 == 0.0
    };
    if night {
        let f = 0.85 + 0.15 * sin(t * 9.0) * sin(t * 3.7);
        let mut col;
        if light {
            return mix("#c89850", "#f6cc80", f);
        }
        if lantern {
            col = hex("#34322d");
        } else if trunk {
            col = hex("#140e0c");
        } else if maple {
            col = hex(if hsh(x, y, 62.0) > 0.3 {
                "#2e1612"
            } else {
                "#3c1d16"
            });
        } else if roof {
            col = hex("#0d0e10");
        } else if wall {
            col = mix("#24221e", "#1b1a17", y / 6.0);
        } else if let Some(rx) = rock {
            col = hex(if x < rx { "#1a1c1f" } else { "#26292c" });
        } else {
            col = mix("#3e4250", "#33363f", (y - 7.0) / 8.0);
            if lines {
                col = mix(col, "#262830", 0.45);
            }
            let g = hypot(x - 31.0, (y - 8.0) * 1.4);
            if g < 7.0 {
                col = mix(col, "#f0c070", (1.0 - g / 7.0).powi(2) * 0.4 * f);
            }
        }
        for k in 0..3 {
            let k = f64::from(k);
            let fx = js_round(18.0 + k * 13.0 + 4.0 * sin(t * 0.4 + k * 2.0));
            let fy = js_round(9.5 + 3.0 * sin(t * 0.53 + k * 1.3));
            let glow = sin(t * 1.6 + k * 2.1).max(0.0);
            if x == fx && y == fy && glow > 0.1 {
                return mix(col, "#d8e88a", 0.85 * glow);
            }
        }
        return col;
    }
    let p = (t * 0.06) % 1.0;
    if x == js_round(42.0 - p * 14.0 + sin(t * 1.5) * 1.2) && y == js_round(4.0 + p * 11.0) {
        return hex("#d9784c");
    }
    if light {
        return hex("#e0d6bc");
    }
    if lantern {
        return hex("#8c877c");
    }
    if trunk {
        return hex("#4a3428");
    }
    if maple {
        return hex(if hsh(x, y, 62.0) > 0.3 {
            "#b0553a"
        } else {
            "#c96e48"
        });
    }
    if roof {
        return hex("#3b3836");
    }
    if wall {
        return mix("#6a6358", "#5e574d", y / 6.0);
    }
    if let Some(rx) = rock {
        return hex(if x < rx { "#5a5852" } else { "#77746c" });
    }
    if (x == 22.0 && y == 10.0) || (x == 35.0 && y == 13.0) {
        return hex("#c96e48");
    }
    let sand = mix("#c4bba8", "#b2a893", (y - 7.0) / 8.0);
    if lines {
        mix(sand, "#a39a86", 0.4)
    } else {
        sand
    }
}
