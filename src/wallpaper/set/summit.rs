use super::*;

fn cloud_top(x: f64, t: f64) -> f64 {
    9.4 - 0.9 * sin(x / 4.2 + t * 0.12) - 0.5 * sin(x / 1.9 + t * 0.25 + 1.0)
}

pub(super) fn pixel(x: f64, y: f64, night: bool, t: f64) -> Rgb {
    let peak = 2.5 + (x - 37.0).abs() * 0.62 + 0.4 * sin(x * 1.3);
    let shoulder = 6.5 + (x - 26.0).abs() * 0.5;
    let mountain = y >= peak.min(shoulder);
    let snow = mountain && y < peak + 2.2 - 0.6 * sin(x);
    let ct = cloud_top(x, t);
    if night {
        if y >= ct {
            let c = mix("#5b6680", "#2b3346", clamp((y - ct) / 4.0));
            return if y - ct < 0.9 {
                mix(c, "#7c87a2", 0.35)
            } else {
                c
            };
        }
        if snow {
            return hex(if x > 37.0 { "#8c95a8" } else { "#5c6478" });
        }
        if mountain {
            return hex(if x > 37.0 { "#161b26" } else { "#10141c" });
        }
        let mut col = vgrad(y, "#050812", "#1b2234", 1.0);
        col = stars(x, y, col, 9.0, 17.0, 0.045, t);
        let halo = Halo {
            ink: "#3c4660",
            radius: 7.0,
            strength: 0.5,
        };
        return disc(x, y, [47.5, 3.5], 1.6, "#e3ddca", col, halo);
    }
    if y >= ct {
        return mix("#e7ecf0", "#a8b6c4", clamp((y - ct) / 4.0));
    }
    if snow {
        return hex(if x < 37.0 { "#eef2f5" } else { "#b8c4d0" });
    }
    if mountain {
        return hex(if x < 37.0 { "#6c6a72" } else { "#4b4b56" });
    }
    let sky = vgrad(y, "#3a5f86", "#a9bfd0", 1.4);
    let halo = Halo {
        ink: "#f4efdc",
        radius: 6.0,
        strength: 0.22,
    };
    disc(x, y, [47.5, 2.5], 1.6, "#f4efdc", sky, halo)
}
