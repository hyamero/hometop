use super::*;

const GIANT: [f64; 3] = [47.0, 15.0, 9.5];
/// A geyser cycle lasts this many seconds, erupting for the first `ERUPTING` of it.
const CYCLE: f64 = 16.0;
const ERUPTING: f64 = 0.62;

fn ice(at: Sample, ground: f64, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let crack = (noise(x * 0.35, y * 0.9, 5.0) - 0.5).abs() < 0.045
        || (noise(x * 0.18 + 9.0, y * 1.4, 6.0) - 0.5).abs() < 0.03;
    if night {
        let mut c = mix("#1a2a3c", "#0e1724", clamp((y - ground) / 4.0));
        if crack {
            c = mix(c, "#4ad0e0", 0.35 + 0.15 * sin(t * 0.8 + x * 0.3));
        }
        if at.speck(71.0 + (t * 1.5).floor()) < 0.02 {
            c = mix(c, "#cfe8f0", 0.5);
        }
        return c;
    }
    let mut c = mix("#d4e6ee", "#9cbccc", clamp((y - ground) / 4.5));
    if crack {
        c = mix(c, "#3a6a8a", 0.55);
    }
    c
}

/// How much of the geyser's plume covers the pixel, 0 to 1.
fn plume(x: f64, y: f64, t: f64) -> f64 {
    let phase = (t % CYCLE) / CYCLE;
    let on = if phase < ERUPTING { 1.0 } else { 0.0 };
    let sway = (11.0 - y) * 0.22 + sin(t * 0.6 + y * 0.4) * 0.4;
    let (centre, half) = (35.0 + sway, 0.5 + (11.0 - y) * 0.22);
    let dp = (x + 0.5 - centre).abs();
    if y < 2.0 || dp >= half + 0.6 {
        return 0.0;
    }
    let lift = noise(x * 0.6, y * 0.7 + t * 2.2, 13.0);
    let fade = clamp((y - 1.0) / 4.0) * on * clamp(phase.min(ERUPTING - phase) * 6.0);
    clamp((1.0 - dp / (half + 0.6)) * (0.4 + 0.8 * lift) * fade)
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    let ground = 11.0 + 0.4 * sin(x * 0.3) + 0.25 * sin(x * 0.9 + 1.0);
    if y >= ground {
        return ice(at, ground, night, t);
    }
    let covered = plume(x, y, t);
    let [gx, gy, gr] = GIANT;
    let mut col = match sphere(x, y, gx, gy, gr) {
        Some(n) => {
            let light = if night {
                [-0.9, -0.3, -0.3]
            } else {
                [-0.6, -0.5, 0.62]
            };
            let lat = n[1] * 0.96 - n[0] * 0.28;
            let swirl = noise(longitude(n) * 2.0 + t * 0.04, lat * 4.0, 21.0);
            let tones = ["#7a3a1e", "#b0602e", "#d8955a", "#efc690", "#f6e2c0"];
            let tex = band(&tones, 0.5 + 0.5 * sin(lat * 8.0 + swirl * 1.6), at, 0.9);
            let lit = terminator(light_of(n, light), if night { 0.3 } else { 1.0 });
            let face = if night { 0.9 } else { 0.6 + 0.4 * n[2] };
            mix(if night { "#06080e" } else { "#141a2a" }, tex, lit * face)
        }
        None => {
            let sky = if night {
                vgrad(y, "#03060c", "#0c1622", 1.0)
            } else {
                vgrad(y, "#183048", "#3a6480", 1.2)
            };
            stars(at, sky, 99.0, 53.0, if night { 0.06 } else { 0.02 }, t)
        }
    };
    if covered > 0.0 {
        let (ink, share) = if night {
            ("#9ad8e8", 0.55)
        } else {
            ("#f2fbff", 0.75)
        };
        col = mix(col, ink, covered * share);
    }
    if night && covered > 0.2 && at.speck(80.0 + (t * 4.0).floor()) < 0.15 {
        col = mix(col, "#ffffff", 0.6);
    }
    col
}
