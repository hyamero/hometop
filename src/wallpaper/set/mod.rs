//! The day and night wallpaper scenes: nine 58 × 16 pixel paintings animated by time.

mod ice;
mod koi;
mod lava;
mod orbit;
mod red;
mod ringed;
mod spore;
mod storm;
mod twin;

use crate::core::jsmath::{atan2, pow, sin};
use crate::core::num::{js_round, to_int32};

pub const WIDTH: usize = 58;
pub const HEIGHT: usize = 16;

pub struct Scene {
    pub id: &'static str,
    pub name: &'static str,
    pub day_note: &'static str,
    pub night_note: &'static str,
}

pub const SCENES: [Scene; 9] = [
    Scene {
        id: "koi",
        name: "Koi pond",
        day_note: "a koi circles · light ripples on the stones",
        night_note: "a lantern drifts · moonlight on the water",
    },
    Scene {
        id: "orbit",
        name: "Orbit",
        day_note: "sunrise on the planet's edge · rays turn",
        night_note: "city lights twinkle · a satellite passes",
    },
    Scene {
        id: "ringed",
        name: "Ringed giant",
        day_note: "bands drift · a moon circles",
        night_note: "a thin crescent · the rings in its shadow",
    },
    Scene {
        id: "red",
        name: "Red planet",
        day_note: "a dust devil wanders · a rover crawls past",
        night_note: "a moon races by · the rover's lights sweep",
    },
    Scene {
        id: "ice",
        name: "Ice moon",
        day_note: "a geyser erupts · the giant hangs low",
        night_note: "cracks glow · the plume glitters",
    },
    Scene {
        id: "lava",
        name: "Lava world",
        day_note: "lava pulses downhill · ash drifts",
        night_note: "embers burst · cracks glow",
    },
    Scene {
        id: "spore",
        name: "Spore forest",
        day_note: "spores drift · the caps sway",
        night_note: "caps glow and pulse · spores float",
    },
    Scene {
        id: "twin",
        name: "Twin suns",
        day_note: "two suns, two shadows · sand blows",
        night_note: "a spiral galaxy rises · stars twinkle",
    },
    Scene {
        id: "storm",
        name: "Storm giant",
        day_note: "a storm turns · a moon's shadow crosses",
        night_note: "lightning flickers on the night side",
    },
];

/// Row-major `WIDTH` × `HEIGHT` colours as `0xRRGGBB`, rounded and clamped like the JavaScript bake.
pub fn paint(scene: usize, night: bool, seconds: f64) -> Vec<u32> {
    let pixel: fn(f64, f64, bool, f64) -> Rgb = match scene % SCENES.len() {
        0 => return packed(&koi::frame(night, seconds)),
        1 => orbit::pixel,
        2 => ringed::pixel,
        3 => red::pixel,
        4 => ice::pixel,
        5 => lava::pixel,
        6 => spore::pixel,
        7 => twin::pixel,
        _ => storm::pixel,
    };
    let mut frame = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            frame.push(pixel(x as f64, y as f64, night, seconds));
        }
    }
    packed(&frame)
}

pub use koi::Pond;

/// How many times finer than `WIDTH` × `HEIGHT` scene `scene` can paint.
pub fn finest(scene: usize) -> f64 {
    if scene.is_multiple_of(SCENES.len()) {
        koi::FINEST
    } else {
        1.0
    }
}

/// `length` pixels painted `scale` times finer.
pub fn scaled(length: usize, scale: f64) -> usize {
    (length as f64 * scale).round() as usize
}

impl Pond {
    /// Row-major colours as `0xRRGGBB`, `width()` pixels to a row.
    pub fn paint(&mut self, night: bool, seconds: f64) -> Vec<u32> {
        packed(&self.frame(night, seconds))
    }

    pub fn width(&self) -> usize {
        self.size().0
    }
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

fn hash1(seed: f64) -> f64 {
    let value = sin(seed * 12.9898 + 78.233) * 43758.5453;
    value - value.floor()
}

fn smooth(v: f64) -> f64 {
    let q = clamp(v);
    q * q * (3.0 - 2.0 * q)
}

fn noise(x: f64, y: f64, seed: f64) -> f64 {
    let (ix, iy) = (x.floor(), y.floor());
    let (sx, sy) = (smooth(x - ix), smooth(y - iy));
    let at = |cx: f64, cy: f64| hash1(cx * 157.1 + cy * 311.7 + seed * 74.7);
    let (a, b, c, d) = (
        at(ix, iy),
        at(ix + 1.0, iy),
        at(ix, iy + 1.0),
        at(ix + 1.0, iy + 1.0),
    );
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

const BAYER: [f64; 16] = [
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
];

/// Picks a tone for `v` with ordered dithering, so neighbouring tones interleave.
fn band(tones: &[&'static str], v: f64, x: f64, y: f64, spread: f64) -> &'static str {
    let at = ((to_int32(y.floor()) & 3) * 4 + (to_int32(x.floor()) & 3)) as usize;
    let threshold = (BAYER[at] + 0.5) / 16.0 - 0.5;
    let last = (tones.len() - 1) as f64;
    let index = js_round(clamp(v) * last + threshold * spread).clamp(0.0, last);
    tones[index as usize]
}

type Normal = [f64; 3];

/// The surface normal of a sphere at a pixel's centre, or `None` off its disc.
fn sphere(x: f64, y: f64, cx: f64, cy: f64, r: f64) -> Option<Normal> {
    let nx = (x + 0.5 - cx) / r;
    let ny = (y + 0.5 - cy) / r;
    let q = nx * nx + ny * ny;
    (q <= 1.0).then(|| [nx, ny, (1.0 - q).sqrt()])
}

fn light_of(n: Normal, light: Normal) -> f64 {
    n[0] * light[0] + n[1] * light[1] + n[2] * light[2]
}

/// How lit a point is, easing from dark to light across a band `soft` wide around the terminator.
fn terminator(lambert: f64, soft: f64) -> f64 {
    smooth((lambert + soft * 0.5) / soft)
}

fn longitude(n: Normal) -> f64 {
    atan2(n[0], n[2])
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
