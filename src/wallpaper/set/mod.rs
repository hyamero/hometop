//! The day and night wallpaper scenes: ten 58 × 16 pixel paintings animated by time.

mod dunes;
mod garden;
mod harbor;
mod koi;
mod lighthouse;
mod observatory;
mod orbit;
mod pines;
mod summit;
mod viaduct;

use crate::core::jsmath::{hypot, pow, sin};
use crate::core::num::{js_round, to_int32};

pub const WIDTH: usize = 58;
pub const HEIGHT: usize = 16;

pub struct Scene {
    pub id: &'static str,
    pub name: &'static str,
    pub day_note: &'static str,
    pub night_note: &'static str,
}

pub const SCENES: [Scene; 10] = [
    Scene {
        id: "lighthouse",
        name: "Lighthouse",
        day_note: "gulls glide · waves glint",
        night_note: "beam sweeps the sky · sea sparkles",
    },
    Scene {
        id: "dunes",
        name: "Dunes",
        day_note: "heat shimmer · sand drifts off crests",
        night_note: "caravan crosses · stars twinkle",
    },
    Scene {
        id: "pines",
        name: "Northern pines",
        day_note: "chimney smoke · snow sifts",
        night_note: "aurora ripples · window flickers",
    },
    Scene {
        id: "viaduct",
        name: "Viaduct",
        day_note: "train crosses with steam · river glints",
        night_note: "lit carriages cross · lights in the river",
    },
    Scene {
        id: "harbor",
        name: "Harbor",
        day_note: "ferry crosses · ripples in the reflection",
        night_note: "windows switch on and off · tower blinks",
    },
    Scene {
        id: "summit",
        name: "Summit",
        day_note: "cloud sea rolls slowly past the peak",
        night_note: "moonlit clouds roll · stars twinkle",
    },
    Scene {
        id: "garden",
        name: "Stone garden",
        day_note: "a maple leaf drifts down",
        night_note: "lantern flickers · fireflies wander",
    },
    Scene {
        id: "koi",
        name: "Koi pond",
        day_note: "koi circle · ripples spread",
        night_note: "a lantern drifts · koi glint",
    },
    Scene {
        id: "observatory",
        name: "Observatory",
        day_note: "clouds drift · the dome turns",
        night_note: "a comet hangs · the slit glows red",
    },
    Scene {
        id: "orbit",
        name: "Orbit",
        day_note: "sunrise on the planet's edge · rays turn",
        night_note: "city lights twinkle · a satellite passes",
    },
];

/// Row-major `WIDTH` × `HEIGHT` colours as `0xRRGGBB`, rounded and clamped like the JavaScript bake.
pub fn paint(scene: usize, night: bool, seconds: f64) -> Vec<u32> {
    let pixel: fn(f64, f64, bool, f64) -> Rgb = match scene % SCENES.len() {
        0 => lighthouse::pixel,
        1 => dunes::pixel,
        2 => pines::pixel,
        3 => viaduct::pixel,
        4 => harbor::pixel,
        5 => summit::pixel,
        6 => garden::pixel,
        7 => return packed(&koi::frame(night, seconds)),
        8 => observatory::pixel,
        _ => orbit::pixel,
    };
    let mut frame = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            frame.push(pixel(x as f64, y as f64, night, seconds));
        }
    }
    packed(&frame)
}

fn packed(frame: &[Rgb]) -> Vec<u32> {
    let channel = |v: f64| js_round(v.clamp(0.0, 255.0)) as u32;
    frame
        .iter()
        .map(|c| channel(c[0]) << 16 | channel(c[1]) << 8 | channel(c[2]))
        .collect()
}

type Rgb = [f64; 3];

/// A colour given either as `#rrggbb` or as channels already mixed.
trait Ink {
    fn rgb(self) -> Rgb;
}

impl Ink for &str {
    fn rgb(self) -> Rgb {
        let channel =
            |from: usize| f64::from(u8::from_str_radix(&self[from..from + 2], 16).unwrap_or(0));
        [channel(1), channel(3), channel(5)]
    }
}

impl Ink for Rgb {
    fn rgb(self) -> Rgb {
        self
    }
}

fn hex(s: &str) -> Rgb {
    s.rgb()
}

fn mix(a: impl Ink, b: impl Ink, k: f64) -> Rgb {
    let (a, b) = (a.rgb(), b.rgb());
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// Matches the JS `Math.imul` and `>>>` chain, so the same pixels twinkle.
fn hsh(x: f64, y: f64, seed: f64) -> f64 {
    let (x, y, seed) = (to_int32(x), to_int32(y), to_int32(seed));
    let sum = x
        .wrapping_mul(374761393)
        .wrapping_add(y.wrapping_mul(668265263))
        .wrapping_add(seed.wrapping_mul(1442695041)) as u32;
    let n = (sum ^ (sum >> 13)).wrapping_mul(1274126177);
    f64::from((n ^ (n >> 16)) & 0xffff) / 65535.0
}

fn clamp(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn vgrad(y: f64, top: &str, bottom: &str, k: f64) -> Rgb {
    mix(top, bottom, pow(clamp(y / (HEIGHT - 1) as f64), k))
}

fn stars(x: f64, y: f64, col: Rgb, below: f64, seed: f64, rate: f64, t: f64) -> Rgb {
    if y >= below || (x < 33.0 && (1.0..=6.0).contains(&y)) {
        return col;
    }
    let r = hsh(x, y, seed);
    let rate = rate * 0.45;
    let twinkle = 0.7 + 0.3 * sin(t * 2.2 + hsh(x, y, seed + 90.0) * 20.0);
    if r < rate * 0.3 {
        return mix(col, "#cfd4e0", 0.7 * twinkle);
    }
    if r < rate {
        return mix(col, "#7d869c", 0.4 * twinkle);
    }
    col
}

struct Halo {
    ink: &'static str,
    radius: f64,
    strength: f64,
}

fn disc(x: f64, y: f64, centre: [f64; 2], r: f64, ink: &str, col: Rgb, halo: Halo) -> Rgb {
    let d = hypot(x - centre[0], y - centre[1]);
    if d <= r {
        return hex(ink);
    }
    if d < halo.radius {
        return mix(
            col,
            halo.ink,
            pow(1.0 - d / halo.radius, 2.0) * halo.strength,
        );
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        times: Vec<f64>,
        scenes: Vec<Baked>,
    }

    #[derive(Deserialize)]
    struct Baked {
        id: String,
        day: Vec<String>,
        night: Vec<String>,
    }

    fn unpack(frame: &str) -> Vec<u32> {
        (0..frame.len())
            .step_by(6)
            .map(|at| u32::from_str_radix(&frame[at..at + 6], 16).unwrap())
            .collect()
    }

    #[test]
    fn paint_matches_the_baked_frames() {
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../../tests/golden/scenes.json")).unwrap();
        assert_eq!(fixture.scenes.len(), SCENES.len());
        let mut differing = Vec::new();
        for (index, baked) in fixture.scenes.iter().enumerate() {
            assert_eq!(baked.id, SCENES[index].id);
            for (night, frames) in [(false, &baked.day), (true, &baked.night)] {
                for (&t, frame) in fixture.times.iter().zip(frames) {
                    let want = unpack(frame);
                    let got = paint(index, night, t);
                    assert_eq!(got.len(), WIDTH * HEIGHT);
                    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                        if g != w {
                            differing.push(format!(
                                "{} night={night} t={t} x={} y={}: got {g:06x}, want {w:06x}",
                                baked.id,
                                i % WIDTH,
                                i / WIDTH
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            differing.is_empty(),
            "{} pixels differ:\n{}",
            differing.len(),
            differing.join("\n")
        );
    }
}
