//! Lava world: rivers with hot cores and drifting crust run down a cone to a glowing lake, a
//! fountain plays at the crater under a lit ash plume, and cracked basalt glows from below.

use super::*;
use crate::core::jsmath::{exp, hypot};

/// The volcano's peak column, the crater's rim row and the crater's half width.
const PEAK: f64 = 63.0;
const RIM: f64 = 6.5;
const CRATER: f64 = 2.2;

/// The two lava rivers: which side they run down, how far they lean out, their wiggle's phase and
/// the row they stop at.
const FLOWS: [[f64; 4]; 2] = [[-1.0, 0.78, 0.0, 99.0], [1.0, 0.32, 1.7, 13.0]];

fn cone_y(fx: f64) -> f64 {
    let d = (fx - PEAK).abs();
    if d < CRATER {
        return RIM + 0.6 * (1.0 - d / CRATER);
    }
    RIM + pow(d - CRATER, 1.18) * 0.48 + 0.6 * noise(fx * 0.3, 1.0, 12.0)
}

fn flow_x(fy: f64, dir: f64, lean: f64, phase: f64) -> f64 {
    PEAK + dir * (0.8 + (fy - RIM) * lean) + 0.9 * sin(fy * 0.55 + phase)
}

/// Lava's colour at heat `k`, from dark crust to white-hot.
fn heat(k: f64) -> Rgb {
    if k > 0.8 {
        mix("#ffe68a", "#fffbe0", (k - 0.8) / 0.2)
    } else if k > 0.5 {
        mix("#ff8a24", "#ffe68a", (k - 0.5) / 0.3)
    } else if k > 0.2 {
        mix("#b0300e", "#ff8a24", (k - 0.2) / 0.3)
    } else {
        mix("#3a0c06", "#b0300e", k / 0.2)
    }
}

/// How near the cell lies to the cracks between basalt slabs: the gap between its nearest and
/// second-nearest slab centres, and the slab it lies in.
fn slabs(fx: f64, fy: f64) -> (f64, [f64; 2]) {
    let cell = 3.2;
    let (gx, gy) = (fx / cell, fy / (cell * 0.7));
    let (mut f1, mut f2) = (9.0, 9.0);
    for b in [-1.0, 0.0, 1.0].map(|d| gy.floor() + d) {
        for a in [-1.0, 0.0, 1.0].map(|d| gx.floor() + d) {
            let d = hypot(gx - a - hsh(a, b, 60.0), gy - b - hsh(a, b, 61.0));
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f2 - f1, [gx.floor(), gy.floor()])
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let [fx, fy] = at.cell;
    let ground = 18.2 + 0.8 * noise(fx * 0.12, 3.0, 14.0);
    let surface = cone_y(fx).min(ground);
    let glow = if night { 1.0 } else { 0.7 };

    let mut river: f64 = 0.0;
    let mut nearest: f64 = 99.0;
    if fy >= RIM - 0.5 && fy < ground + 1.5 {
        for [dir, lean, phase, stop] in FLOWS {
            let cx = flow_x(fy, dir, lean, phase);
            let half = 0.6 + (fy - RIM) * 0.07;
            let d = (fx + 0.5 - cx).abs();
            nearest = nearest.min(d - half);
            if d < half && fy >= surface - 0.5 && fy <= stop {
                let crust = noise(fx * 0.6, fy * 0.5 - t * 1.6, 21.0 + dir);
                let crusted = if crust > 0.62 { 0.55 } else { 0.0 };
                let hot = clamp(1.0 - d / half * 0.55 - crusted + 0.15 * sin(fy * 0.8 - t * 3.0));
                river = river.max(hot);
            }
        }
    }
    let lake = hypot((fx - 57.0) / 9.0, (fy - 20.6) / 1.6);
    if lake < 1.0 && fy >= ground - 0.5 {
        let crusted = if noise(fx * 0.4 - t * 0.3, fy, 25.0) > 0.6 {
            0.45
        } else {
            0.0
        };
        river = river.max(clamp(1.0 - lake * 0.6 - crusted));
    }
    if river > 0.0 {
        return heat(river);
    }

    if (fx - PEAK).abs() < CRATER && fy >= RIM - 0.5 && fy < cone_y(fx) + 0.5 {
        return heat(0.85 + 0.15 * sin(t * 4.0 + fx));
    }
    for k in 0..7 {
        let k = f64::from(k);
        let clock = t * 1.3 + k * 0.37;
        let slot = clock.floor();
        let age = clock - slot;
        let vx = (hsh(slot, k, 51.0) - 0.5) * 5.0;
        let vy = 5.0 + hsh(slot, k, 52.0) * 4.0;
        let px = PEAK + vx * age;
        let py = RIM - vy * age + 7.0 * age * age;
        if [js_round(px), js_round(py)] == at.snap && py < RIM {
            return heat(0.95 - age * 0.6);
        }
    }

    if fy >= surface {
        let (crack, slab) = slabs(fx, fy);
        let on_cone = fy < ground;
        let mut c = if on_cone {
            let tones = if night {
                ["#120808", "#1c0c0a", "#26120e"]
            } else {
                ["#2a1a18", "#3a2420", "#4a2e28"]
            };
            let v = clamp(0.5 - (fx - PEAK) * 0.03 + noise(fx * 0.4, fy * 0.4, 13.0) * 0.3);
            hex(band(&tones, v, at, 0.8))
        } else {
            let tones = if night {
                ["#0c0606", "#160a08"]
            } else {
                ["#241614", "#32201c"]
            };
            hex(band(&tones, noise(fx * 0.3, fy * 0.6, 15.0), at, 0.8))
        };
        let pulse = 0.6 + 0.4 * sin(t * 1.5 + hsh(slab[0], slab[1], 62.0) * 6.0);
        if crack < 0.09 && !on_cone {
            c = mix(c, "#ff6a1a", 0.75 * pulse * glow);
        }
        if nearest < 3.0 {
            c = mix(c, "#ff7a2a", (1.0 - nearest / 3.0) * 0.35 * glow);
        }
        if lake < 1.8 {
            c = mix(c, "#ff8a2a", (1.0 - lake / 1.8) * 0.4 * glow);
        }
        return c;
    }

    let mut c = if night {
        at.gradient("#060204", "#2a0c06", 1.4)
    } else {
        at.gradient("#2a1c2a", "#d07a4a", 1.6)
    };
    let plume_x = PEAK - (RIM - fy) * 1.1;
    let spread = 1.5 + (RIM - fy) * 0.7;
    if fy < RIM + 0.5 {
        let d = (fx - plume_x + 2.0 * sin(fy * 0.4 + t * 0.3)).abs() / spread;
        let puff = noise(fx * 0.25 + t * 0.15, fy * 0.35 - t * 0.2, 71.0);
        let dense = clamp((1.0 - d) * 1.4 + (puff - 0.5) * 1.2);
        if dense > 0.2 {
            let lit = clamp(1.0 - (RIM - fy) / 6.0);
            let ash = if night {
                mix("#1a0e0c", "#c0441a", lit * 0.85)
            } else {
                mix(mix("#4a3a38", "#7a6660", puff), "#d86a30", lit * 0.5)
            };
            c = mix(c, ash, clamp(dense * 1.2));
        }
    }
    let halo = hypot(fx - PEAK, (fy - RIM) * 1.3);
    c = mix(
        c,
        "#ff7020",
        (if night { 0.4 } else { 0.22 }) * exp(-halo / 6.0),
    );
    let ember = hsh(at.snap[0], (at.snap[1] + t * 2.5).floor(), 77.0);
    if ember < 0.012 && hypot(fx - PEAK, fy - RIM) < 18.0 {
        c = mix(c, "#ffb040", if night { 0.95 } else { 0.6 });
    }
    if night && ember > 0.995 {
        c = mix(c, "#5a5a6a", 0.4);
    }
    c
}
