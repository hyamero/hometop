use super::*;

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let hills = 7.2 - 1.6 * sin(x / 8.0 + 0.5) - 0.7 * sin(x / 3.0 + 2.0);
    let deck = 10.0;
    let arch = y > deck && y < 15.0 && hypot((x % 8.0) - 3.5, y - 15.0) < 3.6;
    let pier = y >= deck && y < 15.0 && !arch;
    let o = (((t * 3.0) % (WIDTH as f64 + 31.0)) - 29.0).floor();
    let rel = x - o;
    let train = (0.0..=26.0).contains(&rel) && y == 9.0;
    let win = train && rel % 3.0 == 1.0 && rel > 2.0;
    let loco = (rel == 27.0 || rel == 28.0) && (y == 8.0 || y == 9.0);
    let mut steam: f64 = 0.0;
    for k in 0..5 {
        let p = (t * 0.9 + f64::from(k) / 5.0) % 1.0;
        if hypot(x - (o + 27.0 - p * 7.0), y - (7.5 - p * 4.0)) < 0.6 + p * 0.5 {
            steam = steam.max(1.0 - p);
        }
    }
    let river = y >= 15.0;
    if night {
        if loco {
            return hex(if x == o + 28.0 && y == 9.0 {
                "#f3d98a"
            } else {
                "#15181f"
            });
        }
        if win {
            return hex("#e9b26a");
        }
        if train {
            return hex("#14171d");
        }
        if pier {
            return hex(if y > deck { "#1d2028" } else { "#2a2e38" });
        }
        if river {
            let lit = rel % 3.0 == 1.0
                && rel > 2.0
                && rel < 27.0
                && hsh(x, y, 2.0 + (t * 3.0).floor()) < 0.75;
            return if lit {
                mix("#0b1220", "#e9b26a", 0.35)
            } else {
                hex("#0b1220")
            };
        }
        if arch {
            return mix("#141c2a", "#0e1420", (y - deck) / 5.0);
        }
        if y >= hills {
            return mix("#121a1c", "#0c1214", (y - hills) / 5.0);
        }
        let mut col = vgrad(y, "#060914", "#1a2234", 1.2);
        let halo = Halo {
            ink: "#56607a",
            radius: 5.0,
            strength: 0.4,
        };
        col = disc(x, y, [41.5, 2.5], 1.6, "#d8d2c0", col, halo);
        if steam != 0.0 {
            col = mix(col, "#56607a", 0.35 * steam);
        }
        return stars(x, y, col, hills, 5.0, 0.035, t);
    }
    if loco {
        return hex("#2b2f36");
    }
    if win {
        return hex("#d8dde2");
    }
    if train {
        return hex("#8a4a3c");
    }
    if pier {
        return hex(if y > deck { "#8f8578" } else { "#b0a494" });
    }
    if river {
        return if hsh(x, y, 4.0 + (t * 1.5).floor()) < 0.15 {
            mix("#4f7488", "#c6d4dc", 0.35)
        } else {
            hex("#4f7488")
        };
    }
    let mut col = if arch {
        mix("#a8b8c0", "#7d97a0", (y - deck) / 5.0)
    } else if y >= hills {
        mix("#5b7756", "#3f5a42", (y - hills) / 5.0)
    } else {
        vgrad(y, "#4d6f90", "#a3b6c2", 1.3)
    };
    if steam != 0.0 {
        col = mix(col, "#eef1f3", 0.55 * steam);
    }
    col
}
