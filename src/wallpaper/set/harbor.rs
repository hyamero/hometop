use super::*;

struct Building {
    left: f64,
    width: f64,
    top: f64,
}

const BUILDINGS: [Building; 15] = [
    Building {
        left: 0.0,
        width: 3.0,
        top: 10.0,
    },
    Building {
        left: 3.0,
        width: 4.0,
        top: 9.0,
    },
    Building {
        left: 7.0,
        width: 3.0,
        top: 10.0,
    },
    Building {
        left: 10.0,
        width: 5.0,
        top: 8.0,
    },
    Building {
        left: 15.0,
        width: 3.0,
        top: 9.0,
    },
    Building {
        left: 18.0,
        width: 4.0,
        top: 10.0,
    },
    Building {
        left: 22.0,
        width: 4.0,
        top: 8.0,
    },
    Building {
        left: 26.0,
        width: 3.0,
        top: 7.0,
    },
    Building {
        left: 29.0,
        width: 4.0,
        top: 5.0,
    },
    Building {
        left: 33.0,
        width: 3.0,
        top: 3.0,
    },
    Building {
        left: 36.0,
        width: 4.0,
        top: 6.0,
    },
    Building {
        left: 40.0,
        width: 3.0,
        top: 4.0,
    },
    Building {
        left: 43.0,
        width: 5.0,
        top: 7.0,
    },
    Building {
        left: 48.0,
        width: 4.0,
        top: 8.0,
    },
    Building {
        left: 52.0,
        width: 6.0,
        top: 9.0,
    },
];

fn building(x: f64, y: f64) -> Option<&'static Building> {
    BUILDINGS
        .iter()
        .find(|b| x >= b.left && x < b.left + b.width && y >= b.top && y < 12.0)
}

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let water = 12.0;
    let ferry_x = (((t * 1.2) % 76.0) - 8.0).floor();
    if !night {
        if y == 12.0 && x >= ferry_x && x <= ferry_x + 5.0 {
            return hex("#2a3038");
        }
        if y == 11.0 && x >= ferry_x + 1.0 && x <= ferry_x + 3.0 {
            return hex("#e8e4dc");
        }
    }
    if y >= water {
        let ry = 2.0 * water - 1.0 - y;
        let above = pixel(x, ry, night, t);
        let wave = (sin(x * 0.9 + y * 2.1 - t * 1.5) + 1.0) / 2.0;
        return mix(
            if night { "#0a0f1a" } else { "#41607a" },
            above,
            0.45 * (1.0 - (y - water) / 5.0) * (0.6 + 0.4 * wave),
        );
    }
    let found = building(x, y);
    let spire = x == 34.0 && (1.0..3.0).contains(&y);
    if night {
        if spire {
            return hex(if y == 1.0 {
                if t % 2.4 < 0.5 { "#ef7b7b" } else { "#3a2226" }
            } else {
                "#141822"
            });
        }
        if let Some(b) = found {
            let slot = (x - b.left) % 2.0 == 0.0 && y % 2.0 == 1.0 && y > b.top;
            let lit = slot && hsh(x, y, 21.0 + ((t + hsh(x, y, 23.0) * 40.0) / 9.0).floor()) < 0.45;
            if lit {
                return mix("#e9c07a", "#cfd6e4", hsh(x, y, 22.0) * 0.5);
            }
            return mix("#141822", "#0e1118", ((x + b.left) % 2.0) * 0.5);
        }
        let mut col = vgrad(y, "#070a14", "#26233a", 1.3);
        col = mix(col, "#3a2a3a", ((y - 7.0) / 5.0).max(0.0) * 0.5);
        return stars(x, y, col, 6.0, 13.0, 0.025, t);
    }
    if spire {
        return hex("#5b6574");
    }
    if let Some(b) = found {
        let mut face = hex(if x - b.left < 1.0 {
            "#5a6270"
        } else {
            "#454c59"
        });
        if (x - b.left) % 2.0 == 1.0 && y % 2.0 == 0.0 && y > b.top {
            face = mix(face, "#d8c3a0", 0.35);
        }
        return face;
    }
    let mut col = vgrad(y, "#58789a", "#cdb79a", 1.4);
    let cloud = ((12.0 + t * 0.3) % 80.0) - 10.0;
    if (y == 3.0 || y == 4.0) && (x - cloud).abs() <= 8.0 && hsh(x, y, 14.0) < 0.7 {
        col = mix(col, "#dfe3e6", if y == 3.0 { 0.3 } else { 0.18 });
    }
    col
}
