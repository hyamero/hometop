//! Launch pad: a slim two-booster rocket beside a lattice tower. Each cycle a rocket rises into
//! place out of a silo under the pad; at ignition steam boils out of the flame trench and the
//! engines light, it climbs away, and the smoke clears before the next one rises.

use super::*;
use crate::core::jsmath::hypot;

/// The rocket's centre column, the pad's row, and how long the stages are.
const X: f64 = 61.0;
const PAD: f64 = 19.0;
const CORE: f64 = 16.0;
const BOOSTER: f64 = 10.0;
/// Seconds in a launch cycle, and when in it the engines light.
const CYCLE: f64 = 40.0;
const IGNITE: f64 = 18.0;
/// Seconds the next rocket takes to rise into place out of the silo under the pad.
const RISE: f64 = 5.0;
/// Seconds after ignition when the smoke starts to clear, and how long it takes.
const CLEARING: f64 = 12.0;
const CLEARED_IN: f64 = 8.0;
const TOWER: f64 = X + 6.0;

/// The part of the rocket standing on row `base` that covers the cell, if any.
fn rocket(fx: f64, fy: f64, base: f64) -> Option<&'static str> {
    let top = base - CORE + 1.0;
    let k = fy - top;
    if fy > base || k < 0.0 {
        return None;
    }
    let half_nose = if k < 4.0 {
        [0.5, 1.0, 1.5, 2.0][k as usize]
    } else {
        2.0
    };
    let across = fx + 0.5 - X;
    if across.abs() <= half_nose && fy <= base - 1.0 {
        let side = if across < -1.0 {
            0
        } else if across > 1.0 {
            2
        } else {
            1
        };
        if k == 8.0 {
            return Some("band");
        }
        if fy >= base - 2.0 {
            return Some(if side == 2 { "engS" } else { "eng" });
        }
        return Some(["lit", "mid", "shade"][side]);
    }
    for bx in [X - 4.0, X + 2.0] {
        if fx != bx && fx != bx + 1.0 {
            continue;
        }
        let booster_top = base - BOOSTER;
        if fy < booster_top || fy > base {
            continue;
        }
        if fy == booster_top {
            let tip = bx + if bx < X { 1.0 } else { 0.0 };
            return (fx == tip).then_some("tip");
        }
        if fy == base {
            return Some("nozzle");
        }
        return Some(if fx == bx { "boost" } else { "boostS" });
    }
    None
}

fn rocket_ink(part: &str, night: bool) -> &'static str {
    let (day, dark) = match part {
        "lit" => ("#f4f3ee", "#a8a8b0"),
        "mid" => ("#e2e0da", "#8a8a92"),
        "shade" => ("#a8a6a0", "#4a4a52"),
        "band" => ("#26272c", "#141418"),
        "eng" => ("#55565c", "#2a2a30"),
        "engS" => ("#3a3b40", "#1c1c20"),
        "boost" => ("#dcd8ce", "#8a8880"),
        "boostS" => ("#a8a49a", "#4a4842"),
        "tip" => ("#3a3a40", "#1c1c20"),
        _ => ("#2a2a2e", "#141418"),
    };
    if night { dark } else { day }
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let [sx, sy] = at.snap;
    let phase = t % CYCLE;
    let since = phase - IGNITE;
    let lift = if since > 1.5 {
        (40.0f64).min((since - 1.5).powi(2) * 0.25)
    } else {
        0.0
    };
    let sunk = js_round((1.0 - clamp(phase / RISE)).powi(3) * (CORE + 1.0));
    let base = PAD - 1.0 - js_round(lift) + sunk;
    let burn = since > -2.5;
    let engines = if since > 0.0 {
        clamp(1.0 - lift / 24.0)
    } else {
        0.0
    };

    if let Some(part) = rocket(sx, sy, base).filter(|_| sy < PAD) {
        let mut c = hex(rocket_ink(part, night));
        if night {
            c = mix(c, "#ffffff", 0.1 * clamp(1.0 - (fx - 52.0).abs() / 14.0));
        }
        if night && since > 0.0 {
            c = mix(c, "#ffb050", 0.3 * clamp(1.0 - (base - sy) / 12.0));
        }
        return c;
    }
    if since > 0.0 {
        for (fx0, len) in [(X - 0.5, 5.0), (X - 2.5, 3.0), (X + 2.5, 3.0)] {
            let fj = sy - base - 1.0;
            let flicker = js_round(hsh((t * 10.0).floor(), f64::from(to_int32(fx0)), 5.0));
            let long = len + (5.0f64).min(lift * 0.4) + flicker;
            if fj >= 0.0 && fj < long && (sx + 0.5 - fx0 - 0.5).abs() <= 1.1 - fj / long {
                let k = fj / long;
                return hex(if k < 0.3 {
                    "#fffbe8"
                } else if k < 0.65 {
                    "#ffd26a"
                } else {
                    "#ff8a30"
                });
            }
        }
    }
    let mut cloud = 0.0;
    if burn {
        let age = since + 2.5;
        let reach = (22.0f64).min(3.0 + age * 3.0);
        let dx = (fx - X) / reach;
        let dy = (fy - (PAD - 0.5)) / (2.0f64).max(reach * 0.3);
        let lump = noise(fx * 0.3 + t * 0.5, fy * 0.45 - t * 0.2, 31.0);
        cloud = clamp((1.05 - hypot(dx, dy) + (lump - 0.5) * 0.7) * 2.4);
        cloud *= clamp(1.0 - (since - CLEARING) / CLEARED_IN);
        if fy > PAD + 1.0 {
            cloud = 0.0;
        }
    }

    if (TOWER..=TOWER + 3.0).contains(&sx) && (1.0..PAD).contains(&sy) {
        let column = sx == TOWER || sx == TOWER + 3.0;
        let brace = (sy + sx - TOWER) % 4.0 == 0.0 || (sy - (sx - TOWER)) % 4.0 == 0.0;
        if column || brace || sy % 4.0 == 0.0 {
            return hex(if night {
                "#2a2c34"
            } else if sx == TOWER + 3.0 {
                "#5a5e66"
            } else {
                "#8a8e96"
            });
        }
    }
    if sx == TOWER + 1.0 && sy == 0.0 {
        return hex(match (night, t % 2.0 < 0.4) {
            (true, true) => "#ff4a3a",
            (true, false) => "#3a1414",
            (false, _) => "#8a8e96",
        });
    }
    for arm in [5.0, 11.0] {
        if sy == arm && sx > X + 2.0 && sx < TOWER && lift < 1.0 && sunk == 0.0 {
            return hex(if night { "#22242a" } else { "#6a6e76" });
        }
    }

    if sy >= PAD {
        let on_pad = (sx - X).abs() < 9.0;
        let mut c = if on_pad {
            hex(match (night, sy == PAD) {
                (true, true) => "#2a2a30",
                (false, true) => "#b8b4ac",
                (true, false) => "#1a1a20",
                (false, false) => "#8a867e",
            })
        } else if night {
            at.gradient("#14141c", "#0c0c12", 1.0)
        } else {
            let grass = ["#7a8a5a", "#8a9a64", "#9aa872"];
            hex(band(&grass, noise(fx * 0.3, fy * 0.6, 9.0), at, 0.8))
        };
        if night && burn {
            let lit = if since > 0.0 { engines } else { 0.2 };
            c = mix(c, "#ff9a40", 0.5 * clamp(1.0 - (fx - X).abs() / 20.0) * lit);
        }
        if cloud > 0.2 {
            c = mix(
                c,
                if night { "#d8a070" } else { "#f4f2ee" },
                clamp(cloud) * 0.85,
            );
        }
        return c;
    }
    if cloud > 0.15 {
        let lit = clamp(1.0 - (PAD - fy) / 7.0) * if since > 0.0 { engines } else { 0.15 };
        let shade = if noise(fx * 0.5, fy * 0.7 - t * 0.4, 33.0) > 0.55 {
            0.18
        } else {
            0.0
        };
        if night {
            return mix(mix("#4a4652", "#ffb060", lit * 0.85), "#000000", shade);
        }
        return mix(mix("#fbfaf6", "#c8c6c4", shade * 3.0), "#ffe0a0", lit * 0.3);
    }

    let hill = 16.0 - 1.4 * noise(fx * 0.08, 0.0, 4.0) - 0.8 * sin(fx * 0.11 + 1.0);
    if fy >= hill {
        let mut c = if night {
            hex("#0e0e18")
        } else {
            mix("#7a8aa4", "#9aa4b4", (fy - hill) / 3.0)
        };
        if night {
            c = mix(
                c,
                "#ff9a40",
                0.18 * clamp(1.0 - (fx - X).abs() / 30.0) * engines,
            );
        }
        return c;
    }
    if !night {
        let mut c = at.gradient("#4a78b4", "#e8c8a8", 1.7);
        let sd = hypot(fx - 22.0, (fy - 15.0) * 1.4);
        if sd < 10.0 {
            c = mix(c, "#fff0d8", 0.45 * (1.0 - sd / 10.0).powi(2));
        }
        return c;
    }
    let mut c = at.gradient("#04050c", "#141428", 1.3);
    for (bx, dir) in [(46.0, 1.0), (80.0, -1.0)] {
        let along = (PAD - fy) / 16.0;
        let off = fx - (bx + dir * along * 14.0);
        if along > 0.0 && along < 1.2 && off.abs() < 0.6 + along * 1.6 {
            c = mix(c, "#c8d4ff", 0.12 * (1.0 - along / 1.2));
        }
    }
    let d = hypot(fx - X, (fy - PAD) * 1.5);
    c = mix(c, "#ff8a30", 0.2 * clamp(1.0 - d / 22.0) * engines);
    at.stars(c, 41.0, 0.04, t)
}
