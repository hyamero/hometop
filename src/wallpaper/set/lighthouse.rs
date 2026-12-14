use super::*;
use crate::core::jsmath::cos;

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let sea_y = 10.0;
    let cliff = if (29.0..=52.0).contains(&x) {
        7.4 + 0.25 * (x - 40.0).powi(2) / 9.0
    } else {
        99.0
    };
    let tower = (37.0..=39.0).contains(&x) && y >= 3.0 && y < cliff;
    let lamp = (37.0..=39.0).contains(&x) && y == 2.0;
    if night {
        let mut col = vgrad(y, "#060912", "#1a2336", 1.3);
        col = stars(x, y, col, sea_y, 3.0, 0.035, t);
        let th = t * 0.7;
        let c = cos(th);
        let len = 34.0 * c.abs();
        let dir = if c < 0.0 { -1.0 } else { 1.0 };
        let facing = sin(th).max(0.0);
        let dx = (x - 38.0) * dir;
        let dy = y - 2.0;
        if dx > 1.0 && dx < len && (dy + dx * 0.03).abs() <= dx * 0.06 + 0.5 {
            col = mix(
                col,
                "#f3d98a",
                0.24 * (1.0 - dx / 34.0) * (0.4 + 0.6 * c.abs()),
            );
        }
        if lamp {
            return mix("#a08850", "#fff2b8", 0.35 + 0.65 * facing);
        }
        if (36.0..=40.0).contains(&x) && y == 2.0 {
            return mix(col, "#f6dc8c", 0.2 + 0.4 * facing);
        }
        if tower {
            return hex(if y % 3.0 != 0.0 { "#2a2f3a" } else { "#3a2a2e" });
        }
        if y >= cliff {
            return mix("#141a20", "#0c1014", (y - cliff) / 6.0);
        }
        if y >= sea_y {
            let mut sea = mix("#0d1626", "#070b14", (y - sea_y) / 6.0);
            if hsh(x, y, 7.0 + (t * 2.0).floor()) < 0.03 && x < 34.0 {
                sea = mix(sea, "#5b6a88", 0.6);
            }
            if x < 37.0
                && 38.0 - x < len * 0.6
                && dir < 0.0
                && y <= sea_y + 1.0
                && (x + (t * 3.0).floor()) % 3.0 == 0.0
            {
                sea = mix(sea, "#f3d98a", 0.18 * c.abs());
            }
            return sea;
        }
        return col;
    }
    let mut col = vgrad(y, "#3f6283", "#8ba3b8", 1.1);
    let cloud = ((18.0 + t * 0.4) % 80.0) - 10.0;
    if y == 7.0 && (x - cloud).abs() <= 8.0 {
        col = mix(col, "#c9d3dc", 0.22 * (1.0 - (x - cloud).abs() / 9.0));
    }
    for i in 0..2 {
        let i = f64::from(i);
        let gx = js_round(((t * (2.2 + i * 0.6) + i * 33.0) % 76.0) - 8.0);
        let gy = js_round(7.0 + i * 1.5 + sin(t * 1.3 + i) * 0.6);
        let up = (t * 3.0 + i).floor() % 2.0 == 0.0;
        let wing_row = if up { gy - 1.0 } else { gy };
        let wing = (x == gx - 1.0 || x == gx + 1.0) && y == wing_row;
        let body = x == gx && y == if up { gy } else { gy - 1.0 };
        if wing || body {
            col = mix(col, "#22303c", 0.55);
        }
    }
    if lamp {
        return hex("#e8d9a8");
    }
    if tower {
        return hex(if y % 3.0 != 0.0 { "#e6e2d8" } else { "#a85a4c" });
    }
    if y >= cliff {
        return mix(
            mix("#5d6b4c", "#4a4338", clamp((y - cliff) / 2.0)),
            "#3b3530",
            (y - cliff) / 8.0,
        );
    }
    if y >= sea_y {
        let mut sea = mix("#356281", "#28485f", (y - sea_y) / 6.0);
        if hsh(x, y, 9.0 + (t * 1.5).floor()) < 0.05 {
            sea = mix(sea, "#9fbccc", 0.3);
        }
        return sea;
    }
    col
}
