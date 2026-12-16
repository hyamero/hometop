//! The day and night wallpaper scenes: ten 58 × 16 pixel paintings animated by time, which also
//! paint half again as fine.

mod hole;
mod ice;
mod koi;
mod lava;
mod orbit;
mod red;
mod ringed;
mod shallows;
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

pub const SCENES: [Scene; 10] = [
    Scene {
        id: "koi",
        name: "Koi pond",
        day_note: "three koi over clear sand · light nets the floor",
        night_note: "the shallows turn blue · fireflies on the shore",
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
    Scene {
        id: "hole",
        name: "Black hole",
        day_note: "the disk sweeps in · light rings the dark",
        night_note: "a planet drifts past the glow",
    },
];

/// Row-major `WIDTH` × `HEIGHT` colours as `0xRRGGBB`, rounded and clamped like the JavaScript bake.
pub fn paint(scene: usize, night: bool, seconds: f64) -> Vec<u32> {
    let Some(pixel) = painter(scene) else {
        return packed(&koi::frame(night, seconds));
    };
    let mut frame = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            frame.push(pixel(Sample::pixel(x as f64, y as f64), night, seconds));
        }
    }
    packed(&frame)
}

type Painter = fn(Sample, bool, f64) -> Rgb;

/// The function that paints scene `scene` one point at a time, or `None` for the koi pond, which
/// paints whole frames: the old pond at the scenes' size, the clear shallows on the fine canvas.
fn painter(scene: usize) -> Option<Painter> {
    let pixel: Painter = match scene % SCENES.len() {
        0 => return None,
        1 => orbit::pixel,
        2 => ringed::pixel,
        3 => red::pixel,
        4 => ice::pixel,
        5 => lava::pixel,
        6 => spore::pixel,
        7 => twin::pixel,
        8 => storm::pixel,
        _ => hole::pixel,
    };
    Some(pixel)
}

/// The finer canvas the scenes paint once the window is at least as wide: half again their width,
/// and a little shorter than half again their height.
pub const FINE_WIDTH: usize = 87;
pub const FINE_HEIGHT: usize = 20;

const FINE_SCALE: f64 = FINE_WIDTH as f64 / WIDTH as f64;

/// How many of the fine canvas's rows each scene drops from its top to fit, keeping its subject
/// in the frame; the rest come off the bottom.
const FINE_CROP: [usize; 10] = [2, 4, 2, 2, 4, 3, 0, 0, 4, 2];

/// A fine pixel holds less than a scene pixel of sky, so stars are scattered more thinly per pixel.
const FINE_STARS: f64 = 1.0 / 1.8;

/// Paints the scenes on the fine canvas, keeping the koi pond, whose koi swim on from frame to
/// frame.
#[derive(Default)]
pub struct Fine {
    pond: Option<shallows::Pond>,
}

impl Fine {
    /// Row-major `FINE_WIDTH` × `FINE_HEIGHT` colours as `0xRRGGBB`.
    pub fn paint(&mut self, scene: usize, night: bool, seconds: f64) -> Vec<u32> {
        let top = FINE_CROP[scene % SCENES.len()];
        let Some(pixel) = painter(scene) else {
            let pond = self.pond.get_or_insert_with(shallows::Pond::new);
            return pond.paint(night, seconds, top);
        };
        let mut frame = Vec::with_capacity(FINE_WIDTH * FINE_HEIGHT);
        for j in top..top + FINE_HEIGHT {
            for i in 0..FINE_WIDTH {
                frame.push(pixel(Sample::fine(i, j), night, seconds));
            }
        }
        packed(&frame)
    }
}

/// A point a scene is painted at: where it lies in the scene's coordinates, the scene pixel it
/// rounds to, which sprites snap to, and the cell of the canvas being painted, which dither,
/// specks and stars follow so a finer canvas gets finer grain rather than larger.
#[derive(Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    pixel: [f64; 2],
    cell: [f64; 2],
    stars: f64,
}

impl Sample {
    fn pixel(x: f64, y: f64) -> Sample {
        Sample {
            x,
            y,
            pixel: [x, y],
            cell: [x, y],
            stars: 1.0,
        }
    }

    /// The centre of fine pixel (`i`, `j`), counting rows from the uncropped canvas's top.
    fn fine(i: usize, j: usize) -> Sample {
        let x = (i as f64 + 0.5) / FINE_SCALE - 0.5;
        let y = (j as f64 + 0.5) / FINE_SCALE - 0.5;
        Sample {
            x,
            y,
            pixel: [js_round(x), js_round(y)],
            cell: [i as f64, j as f64],
            stars: FINE_STARS,
        }
    }

    /// A steady random value for this cell of the canvas.
    fn speck(&self, seed: f64) -> f64 {
        hsh(self.cell[0], self.cell[1], seed)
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

fn stars(at: Sample, col: Rgb, below: f64, seed: f64, rate: f64, t: f64) -> Rgb {
    let Sample { x, y, .. } = at;
    if y >= below || (x < 33.0 && (1.0..=6.0).contains(&y)) {
        return col;
    }
    let r = at.speck(seed);
    let rate = rate * 0.45 * at.stars;
    let twinkle = 0.7 + 0.3 * sin(t * 2.2 + at.speck(seed + 90.0) * 20.0);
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
fn band(tones: &[&'static str], v: f64, at: Sample, spread: f64) -> &'static str {
    let [x, y] = at.cell;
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

    fn differences(id: &str, want: &[u32], got: &[u32], width: usize, label: &str) -> Vec<String> {
        assert_eq!(got.len(), want.len());
        got.iter()
            .zip(want)
            .enumerate()
            .filter(|(_, (g, w))| g != w)
            .map(|(i, (g, w))| {
                format!(
                    "{id} {label} x={} y={}: got {g:06x}, want {w:06x}",
                    i % width,
                    i / width
                )
            })
            .collect()
    }

    /// The boards draw the koi pond every eighth of a second from the start, so its koi have swum
    /// as far as they would on screen; the other scenes need only the one frame.
    fn paint_as_the_boards_do(scene: usize, night: bool, t: f64) -> Vec<u32> {
        let mut fine = Fine::default();
        if painter(scene).is_some() {
            return fine.paint(scene, night, t);
        }
        let mut frame = Vec::new();
        let mut seconds = 0.0;
        while seconds <= t {
            frame = fine.paint(scene, night, seconds);
            seconds += 0.125;
        }
        frame
    }

    #[test]
    fn the_fine_canvas_matches_the_frames_baked_from_the_boards() {
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../../tests/golden/fine-scenes.json")).unwrap();
        let mut differing = Vec::new();
        for baked in &fixture.scenes {
            let index = SCENES.iter().position(|s| s.id == baked.id).unwrap();
            for (night, frames) in [(false, &baked.day), (true, &baked.night)] {
                for (&t, frame) in fixture.times.iter().zip(frames) {
                    let got = paint_as_the_boards_do(index, night, t);
                    let label = format!("night={night} t={t}");
                    differing.extend(differences(
                        &baked.id,
                        &unpack(frame),
                        &got,
                        FINE_WIDTH,
                        &label,
                    ));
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

    #[test]
    fn paint_matches_the_frames_baked_from_the_first_nine_scenes() {
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../../tests/golden/scenes.json")).unwrap();
        assert_eq!(fixture.scenes.len(), 9);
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
