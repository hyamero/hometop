use super::*;
use crate::core::jsmath::{exp, hypot};

const CRATER_X: f64 = 38.0;

fn cone(x: f64) -> f64 {
    let off = (x + 0.5 - CRATER_X).abs();
    4.0 + off * 0.62 + if off < 1.6 { 0.8 } else { 0.0 }
}

fn lava_path(y: f64) -> f64 {
    CRATER_X + sin(y * 0.7) * 1.6 + (y - 5.0) * 0.55
}

fn rock(x: f64, y: f64, c: f64, plain: f64, night: bool, t: f64) -> Rgb {
    let heat = if night { 1.0 } else { 0.75 };
    let on_cone = y < plain;
    let mut col = if on_cone {
        let face = if x < CRATER_X { "#3a2a26" } else { "#241a18" };
        mix(face, "#1a1312", clamp((y - c) / 8.0))
    } else {
        mix("#1c1615", "#100c0c", clamp((y - plain) / 4.0))
    };
    if night {
        col = mix(col, "#000000", 0.35);
    }
    if y >= 5.0 && (x + 0.5 - lava_path(y)).abs() < 0.75 + (y - 5.0) * 0.05 {
        let flow = 0.55 + 0.45 * sin(y * 1.3 - t * 2.4);
        return mix("#8a2a10", "#ffb040", flow * heat);
    }
    if !on_cone {
        let crack = (noise(x * 0.3, y * 0.8, 33.0) - 0.5).abs() < 0.05;
        if crack {
            col = mix(col, "#ff7030", (0.35 + 0.3 * sin(t * 1.1 + x * 0.2)) * heat);
        }
        let pool = hypot((x + 0.5 - 45.0) * 0.5, y + 0.5 - 14.2);
        if pool < 1.3 {
            let churn = 0.5 + 0.3 * noise(x * 0.8 + t * 0.6, y, 34.0);
            return mix("#a03010", "#ffc050", churn * heat);
        }
        if pool < 2.6 {
            col = mix(col, "#ff6020", (1.0 - pool / 2.6) * 0.4 * heat);
        }
    }
    if y >= c && y < c + 1.2 && (x + 0.5 - CRATER_X).abs() < 1.4 {
        return mix("#c84a18", "#ffd070", (0.5 + 0.5 * sin(t * 3.0)) * heat);
    }
    col
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let c = cone(x);
    let plain = 11.5 + 0.4 * sin(x * 0.4);
    if y >= c.min(plain) {
        return rock(x, y, c, plain, night, t);
    }
    let mut col = if night {
        vgrad(y, "#0a0507", "#3a120a", 1.6)
    } else {
        vgrad(y, "#3e2a2c", "#8a5440", 1.4)
    };
    let glow = exp(-hypot(x + 0.5 - CRATER_X, (y + 0.5 - 4.0) * 1.4) / 4.0);
    col = mix(col, "#ff7a30", glow * if night { 0.5 } else { 0.25 });
    let sx = x + 0.5 - CRATER_X - (4.0 - y) * 0.9;
    let smoke = 4.0 - y > 0.0 && sx.abs() < 1.5 + (4.0 - y) * 0.5;
    if smoke {
        col = if night {
            mix(col, "#2a1414", 0.5)
        } else {
            let puff = noise(x * 0.5 - t * 0.6, y * 0.6 + t * 0.4, 35.0);
            mix(col, "#5a4a48", 0.4 + 0.3 * puff)
        };
    }
    if night {
        for i in 0..7 {
            let i = f64::from(i);
            let life = (t * 0.5 + i * 0.37) % 1.0;
            let spread = hsh(i, (t * 0.5 + i * 0.37).floor(), 36.0) - 0.5;
            let ex = CRATER_X + spread * 10.0 * life;
            let ey = 4.0 - 9.0 * life + 12.0 * life * life;
            if [ex.floor(), ey.floor()] == at.pixel {
                return mix("#ffd080", "#ff5020", life);
            }
        }
        return stars(at, col, 6.0, 37.0, 0.03, t);
    }
    if y > 5.0 && hsh((x - t * 1.5).floor(), (y + t * 0.8).floor(), 38.0) < 0.012 {
        col = mix(col, "#b0a8a4", 0.45);
    }
    col
}
