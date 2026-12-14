use super::*;

fn pine(x: f64, y: f64, px: f64, base: f64, ht: f64) -> bool {
    y >= base - ht && y <= base && (x - px).abs() <= (y - base + ht) * 0.45 + 0.2
}

const PINES: [[f64; 3]; 8] = [
    [4.0, 12.0, 6.0],
    [9.0, 13.0, 7.0],
    [14.0, 12.0, 5.0],
    [44.0, 12.0, 6.0],
    [49.0, 13.0, 7.0],
    [53.0, 12.0, 5.0],
    [19.0, 11.0, 3.0],
    [26.0, 11.0, 3.0],
];

fn smoke(x: f64, y: f64, t: f64) -> f64 {
    for k in 0..4 {
        let k = f64::from(k);
        let p = (t * 0.35 + k / 4.0) % 1.0;
        let px = 38.0 + p * 5.0 + sin(t * 0.8 + k) * 0.6;
        let py = 6.0 - p * 6.0;
        if (x - px).abs() < 0.75 && (y - py).abs() < 0.75 {
            return 1.0 - p;
        }
    }
    0.0
}

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let ground = 11.2 + 0.6 * sin(x / 9.0 + 1.0);
    let tree = PINES.iter().any(|&[px, b, ht]| pine(x, y, px, b, ht));
    let cabin = (33.0..=39.0).contains(&x) && (9.0..=11.0).contains(&y);
    let roof = y == 8.0 && (x - 36.0).abs() <= 4.0;
    let win = x == 35.0 && y == 10.0;
    let chimney = x == 38.0 && y == 7.0;
    let puff = smoke(x, y, t);
    if night {
        let flick = 0.5 + 0.5 * sin(t * 7.0) * sin(t * 3.1);
        if win {
            return mix("#e0a058", "#f6cc88", flick);
        }
        if chimney {
            return hex("#1a1d22");
        }
        if roof {
            return hex("#1c2028");
        }
        if cabin {
            return hex("#2a2420");
        }
        if tree {
            return hex("#0c1512");
        }
        if y >= ground {
            let mut snow = mix("#2c3646", "#1d2532", (y - ground) / 4.0);
            let d = hypot(x - 35.0, y - 11.5);
            if d < 4.0 {
                snow = mix(
                    snow,
                    "#e9b26a",
                    (1.0 - d / 4.0).powi(2) * (0.3 + 0.08 * flick),
                );
            }
            return mix(snow, "#3fbf8f", 0.06 + 0.03 * sin(t * 0.6 + x * 0.2));
        }
        let mut col = vgrad(y, "#03070d", "#0c1622", 1.0);
        col = stars(x, y, col, 11.0, 4.0, 0.03, t);
        let wave = 3.2 + 1.6 * sin(x / 6.5 + t * 0.25) + 0.8 * sin(x / 2.7 + 1.0 - t * 0.4);
        if x > 8.0 {
            let k = (1.0 - (y - wave).abs() / 3.5).max(0.0)
                * (0.55 + 0.45 * sin(x * 1.7 + t * 0.6).powi(2));
            col = mix(
                col,
                if y > wave - 1.0 { "#3fbf8f" } else { "#5a7fd0" },
                k * 0.7,
            );
            if y < wave - 1.0 {
                col = mix(col, "#8a6fc8", k * 0.25);
            }
        }
        if puff != 0.0 {
            col = mix(col, "#56606c", 0.35 * puff);
        }
        return col;
    }
    if win {
        return hex("#3a3026");
    }
    if chimney {
        return hex("#4a3c34");
    }
    if roof {
        return hex("#e8ecef");
    }
    if cabin {
        return hex("#7a4b36");
    }
    if tree {
        return hex(if hsh(x, y, 6.0) > 0.18 {
            "#2e4a3e"
        } else {
            "#dfe6ea"
        });
    }
    let mut col = if y >= ground {
        mix("#d6dee5", "#a9b7c4", (y - ground) / 5.0)
    } else {
        vgrad(y, "#56708a", "#a6b6c4", 1.2)
    };
    if puff != 0.0 && y < ground {
        col = mix(col, "#e7ebee", 0.5 * puff);
    }
    for k in 0..6 {
        let k = f64::from(k);
        let fx = js_round(k * 9.0 + 5.0 + sin(t * 0.7 + k) * 1.2);
        let fy = ((t * 1.1 + k * 3.1) % 16.0).floor();
        if x == fx && y == fy && y < ground {
            return mix(col, "#f4f6f8", 0.7);
        }
    }
    col
}
