//! The day and night wallpaper scenes, animated by time. Each paints an 87 × 24 pixel canvas, half
//! again as fine as the 58 × 16 scenes it grew from, cropped to the window's 87 × 20; on a window
//! narrower than that it paints 58 × 16.

mod hole;
mod koi;
mod launch;
mod lava;
mod orbit;
mod red;
mod ringed;
mod robots;
mod spore;
mod storm;

use crate::core::jsmath::{pow, sin};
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
        day_note: "two koi circle · a dragonfly darts over the pads",
        night_note: "the stone lantern glows · fireflies over the water",
    },
    Scene {
        id: "orbit",
        name: "Orbit",
        day_note: "sunrise over the limb · the first light on the clouds",
        night_note: "city lights twinkle · a satellite passes",
    },
    Scene {
        id: "ringed",
        name: "Ringed giant",
        day_note: "bands drift · the rings cast their shadow",
        night_note: "backlit · the rings glow, the planet a crescent",
    },
    Scene {
        id: "red",
        name: "Robot works",
        day_note: "a drone brings a girder · the panels catch the sun",
        night_note: "the weld sparks · eyes glow while they work",
    },
    Scene {
        id: "launch",
        name: "Launch pad",
        day_note: "the engine lights · a rocket climbs off the pad",
        night_note: "floodlights cross · the plume glows orange",
    },
    Scene {
        id: "lava",
        name: "Lava world",
        day_note: "lava fountains · rivers run to a glowing lake",
        night_note: "the plume burns from below · cracks pulse",
    },
    Scene {
        id: "spore",
        name: "Spore forest",
        day_note: "spores rise · the caps sway in the haze",
        night_note: "the caps glow in the dark · a few spores drift",
    },
    Scene {
        id: "storm",
        name: "Storm giant",
        day_note: "a great storm spins · a galaxy wheels behind",
        night_note: "a spiral galaxy rises · aurora over the pole",
    },
    Scene {
        id: "hole",
        name: "Black hole",
        day_note: "the disk sweeps in · light rings the dark",
        night_note: "a planet drifts past the glow",
    },
];

/// Row-major `WIDTH` × `HEIGHT` colours as `0xRRGGBB`.
pub fn paint(scene: usize, night: bool, seconds: f64) -> Vec<u32> {
    let Some(pixel) = painter(scene, night, seconds) else {
        return packed(&koi::frame(night, seconds));
    };
    let mut frame = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            frame.push(pixel(Sample::pixel(x as f64, y as f64)));
        }
    }
    packed(&frame)
}

type Painter = Box<dyn Fn(Sample) -> Rgb>;

/// What paints one frame of scene `scene` a point at a time, or `None` for the koi pond, which
/// paints whole frames.
fn painter(scene: usize, night: bool, t: f64) -> Option<Painter> {
    let pixel: fn(Sample, bool, f64) -> Rgb = match scene % SCENES.len() {
        0 => return None,
        1 => orbit::pixel,
        2 => ringed::pixel,
        3 => robots::pixel,
        4 => launch::pixel,
        5 => lava::pixel,
        6 => {
            let frame = spore::Frame::new(night, t);
            return Some(Box::new(move |at| frame.pixel(at)));
        }
        7 => storm::pixel,
        _ => hole::pixel,
    };
    Some(Box::new(move |at| pixel(at, night, t)))
}

/// A canvas finer than the scenes' 58 × 16 that they paint once the window is at least as wide:
/// its size and how many of its pixels span a scene pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    pub width: usize,
    pub height: usize,
    scale: f64,
    /// How thinly stars are scattered per pixel next to the scenes' own, since a finer pixel
    /// holds less sky.
    stars: f64,
}

/// Half again as fine as the scenes, a little shorter than half again as tall: the canvas the
/// design boards draw.
pub const FINE: Detail = Detail {
    width: 87,
    height: 20,
    scale: 1.5,
    stars: 1.0 / 1.8,
};

/// Half again as fine as `FINE`, for wide windows.
pub const FINER: Detail = Detail {
    width: 130,
    height: 30,
    scale: 2.25,
    stars: 1.0 / (1.8 * 1.8),
};

/// The finest canvas that fits a window `columns` pixels wide, if any does.
pub fn detail_for(columns: usize) -> Option<Detail> {
    [FINER, FINE]
        .into_iter()
        .find(|detail| columns >= detail.width)
}

const FINE_SCALE: f64 = 1.5;
/// The fine canvas's rows before the crop.
const FINE_ROWS: usize = HEIGHT * 3 / 2;

/// How many of the fine canvas's rows each scene drops from its top to fit, keeping its subject
/// in the frame; the rest come off the bottom.
const FINE_CROP: [usize; 9] = [2, 4, 2, 2, 2, 2, 0, 2, 2];

/// Row-major `detail.width` × `detail.height` colours as `0xRRGGBB`.
pub fn paint_fine(scene: usize, night: bool, seconds: f64, detail: Detail) -> Vec<u32> {
    let finer = detail.scale / FINE_SCALE;
    let top = js_round(FINE_CROP[scene % SCENES.len()] as f64 * finer) as usize;
    let mut frame = Vec::with_capacity(detail.width * detail.height);
    let Some(pixel) = painter(scene, night, seconds) else {
        let pond = koi::frame(night, seconds);
        let nearest = |v: usize, count: usize| {
            js_round((v as f64 + 0.5) / detail.scale - 0.5).clamp(0.0, (count - 1) as f64) as usize
        };
        for j in top..top + detail.height {
            for i in 0..detail.width {
                frame.push(pond[nearest(j, HEIGHT) * WIDTH + nearest(i, WIDTH)]);
            }
        }
        return packed(&frame);
    };
    for j in top..top + detail.height {
        for i in 0..detail.width {
            frame.push(pixel(Sample::fine(i, j, detail)));
        }
    }
    packed(&frame)
}

/// A point a scene is painted at. `x` and `y` place it in the scene's 58 × 16 coordinates and
/// `pixel` is the scene pixel it rounds to, which the old sprites snap to. `cell` places it on the
/// 87 × 24 canvas the newer scenes are drawn on, and `snap` is the cell it rounds to, which their
/// sprites snap to. `grain` is the pixel of the canvas being painted, which dither, specks and
/// stars follow, so a finer canvas gets finer grain rather than larger.
#[derive(Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    pixel: [f64; 2],
    cell: [f64; 2],
    snap: [f64; 2],
    grain: [f64; 2],
    stars: f64,
}

impl Sample {
    /// Scene pixel (`x`, `y`), on the fine cell nearest its centre.
    fn pixel(x: f64, y: f64) -> Sample {
        let cell = |v: f64| js_round((v + 0.5) * FINE_SCALE - 0.5);
        let cell = [cell(x), cell(y)];
        Sample {
            x,
            y,
            pixel: [x, y],
            cell,
            snap: cell,
            grain: cell,
            stars: 1.0,
        }
    }

    /// The centre of pixel (`i`, `j`) of a `detail` canvas, counting rows from the uncropped
    /// canvas's top.
    fn fine(i: usize, j: usize, detail: Detail) -> Sample {
        let (i, j) = (i as f64, j as f64);
        let scene = |v: f64| (v + 0.5) / detail.scale - 0.5;
        let (x, y) = (scene(i), scene(j));
        let cell = |v: f64| (v + 0.5) * FINE_SCALE / detail.scale - 0.5;
        let cell = [cell(i), cell(j)];
        Sample {
            x,
            y,
            pixel: [js_round(x), js_round(y)],
            cell,
            snap: cell.map(js_round),
            grain: [i, j],
            stars: detail.stars,
        }
    }

    /// A steady random value for this cell of the canvas.
    fn speck(&self, seed: f64) -> f64 {
        hsh(self.grain[0], self.grain[1], seed)
    }

    /// Whether the cell lies under the greeting and date, where nothing busy goes.
    fn under_greeting(&self) -> bool {
        self.cell[0] < 50.0 && self.cell[1] < 10.0
    }

    /// From `top` at the canvas's first row to `bottom` at its last, eased by `k`.
    fn gradient(&self, top: &str, bottom: &str, k: f64) -> Rgb {
        mix(
            top,
            bottom,
            pow(clamp(self.cell[1] / (FINE_ROWS - 1) as f64), k),
        )
    }

    /// Faint stars, sparser and dimmer than the old scenes' and none under the greeting.
    fn stars(&self, col: Rgb, seed: f64, rate: f64, t: f64) -> Rgb {
        let r = self.speck(seed);
        if self.under_greeting() {
            return col;
        }
        let rate = rate * self.stars / FINE.stars;
        let twinkle = 0.7 + 0.3 * sin(t * 2.2 + self.speck(seed + 90.0) * 20.0);
        if r < rate * 0.2 {
            return mix(col, "#e4e8f4", 0.7 * twinkle);
        }
        if r < rate * 0.75 {
            return mix(col, "#7d869c", 0.25 * twinkle);
        }
        col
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
fn band<T: Copy>(tones: &[T], v: f64, at: Sample, spread: f64) -> T {
    let [x, y] = at.grain;
    let at = ((to_int32(y.floor()) & 3) * 4 + (to_int32(x.floor()) & 3)) as usize;
    let threshold = (BAYER[at] + 0.5) / 16.0 - 0.5;
    let last = (tones.len() - 1) as f64;
    let index = js_round(clamp(v) * last + threshold * spread).clamp(0.0, last);
    tones[index as usize]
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

    #[test]
    fn the_fine_canvas_matches_the_frames_baked_from_the_boards() {
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../../tests/golden/fine-scenes.json")).unwrap();
        let mut differing = Vec::new();
        for baked in &fixture.scenes {
            let index = SCENES.iter().position(|s| s.id == baked.id).unwrap();
            for (night, frames) in [(false, &baked.day), (true, &baked.night)] {
                for (&t, frame) in fixture.times.iter().zip(frames) {
                    let got = paint_fine(index, night, t, FINE);
                    let label = format!("night={night} t={t}");
                    differing.extend(differences(
                        &baked.id,
                        &unpack(frame),
                        &got,
                        FINE.width,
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
}
