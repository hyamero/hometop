use super::*;

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let hill = 9.5 + ((x - 36.0) / 11.0).powi(2) * 2.5;
    let dome = hypot(x - 36.0, y - 9.0) <= 2.6 && y <= 9.0;
    let slit_x = 36.0 + js_round(1.4 * sin(t * 0.15));
    let slit = x == slit_x && (6.0..=8.0).contains(&y);
    let base = (34.0..=38.0).contains(&x) && y == 10.0;
    if night {
        if slit {
            return mix("#803a36", "#c05a50", 0.5 + 0.5 * sin(t * 0.8));
        }
        if dome || base {
            return hex(if x < 36.0 { "#3a3f4a" } else { "#2a2e38" });
        }
        if y >= hill {
            return mix("#0f1418", "#090c0f", (y - hill) / 5.0);
        }
        let mut col = vgrad(y, "#04060d", "#141a2a", 1.0);
        let (head_x, head_y) = (44.0, 2.0);
        if x == head_x && y == head_y {
            return hex("#e6f0f0");
        }
        if x < head_x && y <= head_y + 1.0 {
            let along = head_x - x;
            let off = y - (head_y - along * 0.07);
            if off.abs() < 0.6 + along * 0.02 && along < 26.0 {
                col = mix(
                    col,
                    "#a8d0d0",
                    0.55 * pow(1.0 - along / 26.0, 1.3)
                        * (0.85 + 0.15 * sin(t * 3.0 - along * 0.6)),
                );
            }
        }
        return stars(x, y, col, hill - 1.0, 23.0, 0.04, t);
    }
    if slit {
        return hex("#3a3f48");
    }
    if dome {
        return hex(if x < 36.0 { "#e4e6e8" } else { "#c2c6cc" });
    }
    if base {
        return hex("#9aa0a8");
    }
    if y >= hill {
        let ground = mix("#6e7452", "#565c40", (y - hill) / 4.0);
        return if hsh(x, y, 51.0) < 0.15 {
            mix(ground, "#8c8a62", 0.3)
        } else {
            ground
        };
    }
    let mut col = vgrad(y, "#3d6690", "#9fb8cc", 1.3);
    let cloud = ((17.0 + t * 0.5) % 84.0) - 14.0;
    if (5.0..=6.0).contains(&y) && (x - cloud).abs() < 11.0 {
        col = mix(col, "#e8edf0", 0.25 * (1.0 - (x - cloud).abs() / 11.0));
    }
    col
}
