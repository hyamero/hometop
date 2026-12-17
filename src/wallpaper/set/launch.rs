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

/// The rocket's shape in cells: the core's half-width and nose, the boosters' offset, half-width
/// and nose, and the engine bells under them.
const CORE_HALF: f64 = 1.5;
const CORE_NOSE: f64 = 4.5;
const BOOSTER_AT: f64 = 2.35;
const BOOSTER_HALF: f64 = 0.85;
const BOOSTER_NOSE: f64 = 2.2;
const BELL: f64 = 0.9;

#[derive(Clone, Copy)]
enum Part {
    Core,
    Booster,
    Band,
    Cap,
    Engines,
    Bell,
}

impl Part {
    /// Its colour on the lit side and in shade, by day and by night.
    fn ink(self, night: bool) -> [&'static str; 2] {
        match (self, night) {
            (Part::Core, false) => ["#f6f5f0", "#9c9a94"],
            (Part::Core, true) => ["#b4b4bc", "#3a3a42"],
            (Part::Booster, false) => ["#e6e2d8", "#8e8a80"],
            (Part::Booster, true) => ["#a4a29a", "#36342e"],
            (Part::Band, false) => ["#34353a", "#141418"],
            (Part::Band, true) => ["#1c1c20", "#0c0c0e"],
            (Part::Cap, false) => ["#5a5a60", "#222226"],
            (Part::Cap, true) => ["#2c2c30", "#101012"],
            (Part::Engines, false) => ["#76777c", "#34353a"],
            (Part::Engines, true) => ["#3a3a40", "#18181c"],
            (Part::Bell, false) => ["#6a6460", "#24221f"],
            (Part::Bell, true) => ["#2e2c2a", "#0e0e0e"],
        }
    }
}

/// The engine bells: their centres and how wide their mouths open.
const BELLS: [(f64, f64); 3] = [(X, 0.75), (X - BOOSTER_AT, 0.55), (X + BOOSTER_AT, 0.55)];

/// The part of a rocket whose engine section ends at `bottom` covering (`px`, `py`), and how far
/// across that part the point lies, from -1 at its left edge to 1 at its right.
fn rocket(px: f64, py: f64, bottom: f64) -> Option<(Part, f64)> {
    let h = bottom - py;
    if h < 0.0 {
        let below = -h / BELL;
        return BELLS.iter().find_map(|&(cx, mouth)| {
            let half = mouth * (0.45 + 0.55 * below);
            let u = (px - cx) / half;
            (below <= 1.0 && u.abs() <= 1.0).then_some((Part::Bell, u))
        });
    }
    for cx in [X - BOOSTER_AT, X + BOOSTER_AT] {
        let k = (BOOSTER - h) / BOOSTER_NOSE;
        let half = BOOSTER_HALF * clamp(k);
        let u = (px - cx) / half.max(1e-6);
        if h <= BOOSTER && u.abs() <= 1.0 {
            let part = if k < 1.0 {
                Part::Cap
            } else if h < 0.9 {
                Part::Engines
            } else if (BOOSTER - 3.0..BOOSTER - 2.6).contains(&h) {
                Part::Band
            } else {
                Part::Booster
            };
            return Some((part, u));
        }
    }
    let k = clamp((CORE - h) / CORE_NOSE);
    let half = CORE_HALF * (1.0 - (1.0 - k).powi(2)).sqrt();
    let u = (px - X) / half.max(1e-6);
    if h > CORE || u.abs() > 1.0 {
        return None;
    }
    let band = CORE * 0.52;
    let part = if h < 1.1 {
        Part::Engines
    } else if (band..band + 0.5).contains(&h) {
        Part::Band
    } else {
        Part::Core
    };
    Some((part, u))
}

/// A burning engine's plume at (`px`, `py`), if the point is in it: white at the nozzle, through
/// yellow to orange at its tip, tapering as it goes.
fn flame(px: f64, py: f64, bottom: f64, lift: f64, t: f64) -> Option<Rgb> {
    let exit = bottom + BELL;
    BELLS.iter().find_map(|&(cx, mouth)| {
        let j = py - exit;
        let flicker = hsh((t * 10.0).floor(), f64::from(to_int32(cx * 2.0)), 5.0);
        let long = if cx == X { 5.0 } else { 3.5 } + (5.0f64).min(lift * 0.4) + flicker;
        let k = j / long;
        let half = mouth * (1.0 + 0.5 * k) * (1.0 - k * k).max(0.0).sqrt();
        let across = (px - cx).abs() / half.max(1e-6);
        if !(0.0..1.0).contains(&k) || across > 1.0 {
            return None;
        }
        let heat = (1.0 - k) * (1.0 - 0.45 * across * across);
        Some(if heat > 0.55 {
            mix("#ffd26a", "#fffbe8", clamp((heat - 0.55) / 0.3))
        } else {
            mix("#ff7a28", "#ffd26a", clamp((heat - 0.15) / 0.4))
        })
    })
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
    let sunk = (1.0 - clamp(phase / RISE)).powi(3) * (CORE + BELL + 1.0);
    let to_pixel = |v: f64| (v / at.step).round() * at.step;
    let bottom = PAD - BELL - to_pixel(lift) + to_pixel(sunk);
    let burn = since > -2.5;
    let engines = if since > 0.0 {
        clamp(1.0 - lift / 24.0)
    } else {
        0.0
    };

    let (px, py) = (fx + 0.5, fy + 0.5);
    let above_pad = py < PAD;
    if let Some((part, u)) = rocket(px, py, bottom).filter(|_| above_pad) {
        let [lit, shade] = part.ink(night);
        let mut c = mix(
            shade,
            lit,
            clamp(0.62 - 0.7 * u) * (1.0 - u * u).sqrt().sqrt(),
        );
        if night {
            c = mix(c, "#ffffff", 0.1 * clamp(1.0 - (fx - 52.0).abs() / 14.0));
        }
        if night && since > 0.0 {
            c = mix(
                c,
                "#ffb050",
                0.3 * clamp(1.0 - (bottom - py) / 12.0) * engines,
            );
        }
        return c;
    }
    if since > 0.0
        && above_pad
        && let Some(c) = flame(px, py, bottom, lift, t)
    {
        return c;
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
        if sy == arm && sx > X + 2.0 && sx < TOWER && lift < 1.0 && sunk <= 0.0 {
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
