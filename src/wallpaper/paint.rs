//! Noise, dithering and shapes the scenes paint with (`paint.ts`).

use crate::core::jsmath::{cos, hypot, pow, sin};
use crate::core::num::{js_max, js_min, js_round, to_int32, truthy};
use crate::wallpaper::canvas::Canvas;
use std::collections::HashSet;

/// `from`, `from + 1`, … as a JS `for` loop's `i++` counts them; bound it with `take_while`.
pub fn upward(from: f64) -> impl Iterator<Item = f64> {
    std::iter::successors(Some(from), |value| Some(value + 1.0))
}

/// `for (let i = from; i <= to; i++)`: nothing when either end is NaN.
pub fn through(from: f64, to: f64) -> impl Iterator<Item = f64> {
    upward(from).take_while(move |&value| value <= to)
}

pub fn hash(seed: f64) -> f64 {
    let value = sin(seed * 12.9898 + 78.233) * 43758.5453;
    value - value.floor()
}

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

pub fn smoothstep(value: f64) -> f64 {
    let t = clamp01(value);
    t * t * (3.0 - 2.0 * t)
}

/// Any index, wrapped into `list`, which must not be empty.
pub fn pick<T>(list: &[T], index: f64) -> &T {
    let length = list.len() as f64;
    let at = (index.floor() % length + length) % length;
    if at.is_nan() {
        &list[0]
    } else {
        &list[at as usize]
    }
}

pub fn noise(x: f64, y: f64, seed: f64) -> f64 {
    let ix = x.floor();
    let iy = y.floor();
    let sx = smoothstep(x - ix);
    let sy = smoothstep(y - iy);
    let at = |cx: f64, cy: f64| hash(cx * 157.1 + cy * 311.7 + seed * 74.7);
    let a = at(ix, iy);
    let b = at(ix + 1.0, iy);
    let c = at(ix, iy + 1.0);
    let d = at(ix + 1.0, iy + 1.0);
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

pub fn fbm(x: f64, y: f64, seed: f64) -> f64 {
    noise(x, y, seed) * 0.65 + noise(x * 2.1 + 5.3, y * 2.1 + 1.7, seed + 1.0) * 0.35
}

const BAYER: [f64; 16] = [
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
];

/// Picks a tone for a 0–1 value, dithering across tone edges in a 4×4 Bayer pattern so gradients stay
/// pixel-art flat. `tones` must not be empty.
pub fn band<T: Copy>(tones: &[T], value: f64, x: f64, y: f64, spread: f64) -> T {
    let cell = (to_int32(y.floor()) & 3) * 4 + (to_int32(x.floor()) & 3);
    let threshold = (BAYER[cell as usize] + 0.5) / 16.0 - 0.5;
    let last = (tones.len() - 1) as f64;
    let index = js_round(clamp01(value) * last + threshold * spread);
    let at = js_max(0.0, js_min(last, index));
    if at.is_nan() {
        tones[0]
    } else {
        tones[at as usize]
    }
}

/// `across` and `down` are the pixel's offset from the centre.
pub fn disc(
    canvas: &mut Canvas,
    cx: f64,
    cy: f64,
    radius: f64,
    mut paint: impl FnMut(f64, f64, u32, f64, f64) -> u32,
) {
    let reach = radius * radius;
    for y in through((cy - radius).floor(), (cy + radius).ceil()) {
        for x in through((cx - radius).floor(), (cx + radius).ceil()) {
            let dx = x + 0.5 - cx;
            let dy = y + 0.5 - cy;
            if dx * dx + dy * dy <= reach {
                let under = canvas.get(x, y);
                canvas.set(x, y, paint(x, y, under, dx, dy));
            }
        }
    }
}

/// `across` and `down` run from -1 to 1 over the ellipse.
pub fn ellipse(
    canvas: &mut Canvas,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    mut paint: impl FnMut(f64, f64, u32, f64, f64) -> u32,
) {
    for y in through((cy - ry).floor(), (cy + ry).ceil()) {
        for x in through((cx - rx).floor(), (cx + rx).ceil()) {
            let dx = (x + 0.5 - cx) / rx;
            let dy = (y + 0.5 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                let under = canvas.get(x, y);
                canvas.set(x, y, paint(x, y, under, dx, dy));
            }
        }
    }
}

/// An ellipse turned by `angle`; `along` and `across` run from -1 to 1 in its own frame.
pub fn blob(
    canvas: &mut Canvas,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    angle: f64,
    mut paint: impl FnMut(f64, f64, u32, f64, f64) -> u32,
) {
    let reach = js_max(rx, ry);
    let cos = cos(angle);
    let sin = sin(angle);
    for y in through((cy - reach).floor(), (cy + reach).ceil()) {
        for x in through((cx - reach).floor(), (cx + reach).ceil()) {
            let dx = x + 0.5 - cx;
            let dy = y + 0.5 - cy;
            let along = (dx * cos + dy * sin) / rx;
            let across = (-dx * sin + dy * cos) / ry;
            if along * along + across * across <= 1.0 {
                let under = canvas.get(x, y);
                canvas.set(x, y, paint(x, y, under, along, across));
            }
        }
    }
}

pub fn line(canvas: &mut Canvas, x0: f64, y0: f64, x1: f64, y1: f64, color: u32) {
    let steps = js_max(1.0, (hypot(x1 - x0, y1 - y0) * 2.0).ceil());
    for step in through(0.0, steps) {
        canvas.set(
            x0 + (x1 - x0) * step / steps,
            y0 + (y1 - y0) * step / steps,
            color,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

/// Darkens each pixel under a set of overlapping discs once, so where they overlap the shadow does not deepen.
pub fn shadow_of(
    canvas: &mut Canvas,
    rounds: impl IntoIterator<Item = Round>,
    dx: f64,
    dy: f64,
    mut paint: impl FnMut(f64, f64, u32) -> u32,
) {
    let mut seen = HashSet::new();
    for round in rounds {
        let cx = round.x + dx;
        let cy = round.y + dy;
        let reach = round.radius * round.radius;
        for y in through((cy - round.radius).floor(), (cy + round.radius).ceil()) {
            for x in through((cx - round.radius).floor(), (cx + round.radius).ceil()) {
                let ex = x + 0.5 - cx;
                let ey = y + 0.5 - cy;
                let key = (y * 8192.0 + x) as i64;
                if ex * ex + ey * ey > reach || !seen.insert(key) {
                    continue;
                }
                let under = canvas.get(x, y);
                canvas.set(x, y, paint(x, y, under));
            }
        }
    }
}

/// Adds light around a point, fading to nothing at `radius`. Runs after grading, so it brightens the night.
pub fn glow(canvas: &mut Canvas, cx: f64, cy: f64, radius: f64, color: u32, strength: f64) {
    if strength <= 0.0 {
        return;
    }
    for y in through((cy - radius).floor(), (cy + radius).ceil()) {
        for x in through((cx - radius).floor(), (cx + radius).ceil()) {
            let distance = hypot(x + 0.5 - cx, y + 0.5 - cy);
            if distance > radius {
                continue;
            }
            let share = strength * pow(1.0 - distance / radius, 2.0);
            let below = canvas.get(x, y);
            let add = |shift: u32| {
                let sum =
                    f64::from((below >> shift) & 255) + f64::from((color >> shift) & 255) * share;
                (to_int32(js_min(255.0, js_round(sum))) << shift) as u32
            };
            canvas.set(x, y, add(16) | add(8) | add(0));
        }
    }
}

/// Seconds since the last frame, kept small so a sleeping laptop does not fling the fish across the pond.
#[derive(Clone, Debug, Default)]
pub struct Stepper {
    last: Option<f64>,
}

impl Stepper {
    pub fn delta(&mut self, seconds: f64) -> f64 {
        let delta = self
            .last
            .map_or(0.0, |last| js_max(0.0, js_min(0.25, seconds - last)));
        self.last = Some(seconds);
        delta
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub x: f64,
    pub y: f64,
    pub normal_x: f64,
    pub normal_y: f64,
}

const TRACE_STEP: f64 = 0.01;
const TRACE_LIMIT: u32 = 20_000;

/// Points one pixel apart along where a swimmer has just been, so its body bends through turns and never
/// comes apart.
pub fn spine(at: impl Fn(f64) -> (f64, f64), phase: f64, joints: usize) -> Vec<Joint> {
    let head = at(phase);
    let mut points = vec![head];
    let (mut last_x, mut last_y) = head;
    let mut travelled = 0.0;
    let mut step = 1;
    while step <= TRACE_LIMIT && points.len() < joints + 1 {
        let (x, y) = at(phase - f64::from(step) * TRACE_STEP);
        let length = hypot(x - last_x, y - last_y);
        while length > 0.0 && travelled + length >= points.len() as f64 && points.len() < joints + 1
        {
            let share = (points.len() as f64 - travelled) / length;
            points.push((last_x + (x - last_x) * share, last_y + (y - last_y) * share));
        }
        travelled += length;
        last_x = x;
        last_y = y;
        step += 1;
    }
    while points.len() < joints + 1 {
        let (x, y) = points[points.len() - 1];
        let (before_x, before_y) = match points.len() {
            1 => (x + 1.0, y),
            count => points[count - 2],
        };
        let along = x - before_x;
        points.push((
            x + if truthy(along) { along } else { -1.0 },
            y + (y - before_y),
        ));
    }
    points[..joints]
        .iter()
        .enumerate()
        .map(|(index, &(x, y))| {
            let (next_x, next_y) = points[index + 1];
            let gap = hypot(x - next_x, y - next_y);
            let length = if truthy(gap) { gap } else { 1.0 };
            Joint {
                x,
                y,
                normal_x: -(y - next_y) / length,
                normal_y: (x - next_x) / length,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::jsmath::{hypot, sin};
    use crate::core::num::js_round;
    use crate::wallpaper::canvas::tests::{checksum, noisy};

    fn bits(values: &[f64]) -> Vec<u64> {
        values.iter().map(|value| value.to_bits()).collect()
    }

    #[test]
    fn a_swimmers_joints_stay_a_pixel_apart_even_where_its_path_slows_to_turn() {
        let full_screen_koi = |phase: f64| {
            (
                200.0 + 180.0 * sin(phase * 0.21 + 1.7),
                40.0 + 30.0 * sin(phase * 0.27 + 2.9),
            )
        };
        let mut phase = 0.0;
        while phase < 200.0 {
            let joints = spine(full_screen_koi, phase, 10);
            for pair in joints.windows(2) {
                let gap = hypot(pair[0].x - pair[1].x, pair[0].y - pair[1].y);
                assert!(gap > 0.5 && gap < 1.5, "phase {phase}: {gap} px apart");
            }
            phase += 0.37;
        }
    }

    #[test]
    fn a_swimmer_that_has_stopped_still_keeps_its_body_in_one_piece() {
        let joints = spine(|_| (10.0, 10.0), 5.0, 6);
        assert_eq!(joints.len(), 6);
        for joint in joints {
            assert!(joint.x.is_finite() && joint.normal_x.is_finite());
        }
    }

    #[test]
    fn fbm_noise_stays_between_0_and_1_and_drifts_smoothly() {
        let mut x = 0.0;
        while x < 40.0 {
            let value = fbm(x, x * 0.5, 3.0);
            assert!((0.0..=1.0).contains(&value), "fbm({x}) = {value}");
            assert!((fbm(x + 0.01, x * 0.5, 3.0) - value).abs() < 0.05);
            x += 0.37;
        }
    }

    #[test]
    fn band_dithers_between_neighbouring_tones_and_never_leaves_the_list() {
        let tones = [1, 2, 3, 4];
        assert_eq!(band(&tones, 0.0, 0.0, 0.0, 0.0), 1);
        assert_eq!(band(&tones, 1.0, 0.0, 0.0, 0.0), 4);
        let mut halfway: Vec<i32> = (0..16)
            .map(|at| band(&tones, 0.5, f64::from(at % 4), f64::from(at / 4), 1.0))
            .collect();
        halfway.sort_unstable();
        halfway.dedup();
        assert_eq!(halfway, [2, 3]);
        assert_eq!(band(&tones, 9.0, 3.0, 3.0, 1.0), 4);
    }

    #[test]
    fn band_with_a_nan_value_takes_the_first_tone() {
        assert_eq!(band(&[7, 8, 9], f64::NAN, 1.0, 2.0, 1.0), 7);
        assert_eq!(band(&[7, 8, 9], 0.5, f64::NAN, f64::NAN, 0.0), 8);
    }

    #[test]
    fn pick_wraps_any_index_into_the_list() {
        assert_eq!(*pick(&["a", "b", "c"], 4.0), "b");
        assert_eq!(*pick(&["a", "b", "c"], -1.0), "c");
        assert_eq!(*pick(&["a", "b", "c"], f64::NAN), "a");
        assert_eq!(*pick(&["a", "b", "c"], f64::INFINITY), "a");
    }

    #[test]
    fn noise_matches_0_1_0() {
        assert_eq!(
            bits(&[0.0, 1.0, 0.7, -3.25, 1234.5678].map(hash)),
            [
                0x3fc769cd92fb0000,
                0x3fe7aec65e866000,
                0x3fa52c7682400000,
                0x3fdb9f7d9a100000,
                0x3fc29679bae80000
            ]
        );
        let points = [(0.3, 0.7, 1.0), (12.5, 3.25, 74.0), (-4.2, 9.9, 3.0)];
        assert_eq!(
            bits(&points.map(|(x, y, seed)| noise(x, y, seed))),
            [0x3fd2de19c91bff72, 0x3fc3784b54f60c00, 0x3feb166d82e68734]
        );
        assert_eq!(
            bits(&points.map(|(x, y, seed)| fbm(x, y, seed))),
            [0x3fce23d0c80f68a8, 0x3fd08c6bacfd74a6, 0x3fe7caa15761001a]
        );
        let tones = [10, 20, 30, 40, 50];
        assert_eq!(band(&tones, 0.37, 5.0, 7.0, 1.2), 20);
        assert_eq!(band(&tones, 0.5, -1.0, -2.0, 1.0), 30);
        assert_eq!(band(&tones, 0.9, 2.5, 3.5, 0.6), 50);
    }

    fn wrapped(value: f64) -> u32 {
        value as i64 as u32
    }

    #[test]
    fn shapes_match_0_1_0() {
        let mut canvas = noisy(30, 20);
        disc(&mut canvas, 10.3, 8.6, 4.2, |x, y, color, dx, dy| {
            let pattern = (x * 31.0 + y * 17.0) as u32 & 0xff;
            wrapped(f64::from(color ^ pattern) + js_round((dx + dy) * 10.0))
        });
        ellipse(
            &mut canvas,
            20.5,
            10.2,
            6.3,
            3.1,
            |_, _, color, along, down| {
                wrapped(f64::from(color) + js_round(along * 50.0) * 256.0 + js_round(down * 30.0))
            },
        );
        blob(
            &mut canvas,
            15.0,
            12.0,
            5.0,
            2.5,
            0.7,
            |_, _, color, along, across| {
                color
                    ^ ((js_round((along + 1.0) * 60.0) as u32) << 8)
                    ^ js_round((across + 1.0) * 70.0) as u32
            },
        );
        line(&mut canvas, 1.2, 18.7, 27.9, 2.3, 0x00ff00);
        let rounds = [
            Round {
                x: 5.0,
                y: 5.0,
                radius: 3.0,
            },
            Round {
                x: 7.0,
                y: 6.0,
                radius: 3.5,
            },
        ];
        shadow_of(&mut canvas, rounds, 1.5, 0.5, |_, _, color| {
            (color >> 1) & 0x7f7f7f
        });
        glow(&mut canvas, 14.2, 9.7, 6.5, 0xffd080, 0.8);
        assert_eq!(checksum(&canvas.pixels), 1_677_039_005);
    }

    #[test]
    fn shapes_with_nan_bounds_paint_nothing() {
        let mut canvas = noisy(8, 8);
        let before = canvas.clone();
        disc(&mut canvas, f64::NAN, 2.0, 3.0, |_, _, _, _, _| 0);
        ellipse(&mut canvas, 2.0, 2.0, 3.0, f64::NAN, |_, _, _, _, _| 0);
        line(&mut canvas, 0.0, 0.0, f64::NAN, 3.0, 0);
        assert_eq!(canvas, before);
    }

    #[test]
    fn the_stepper_clamps_each_frame_to_a_quarter_second() {
        let mut stepper = Stepper::default();
        let steps = [1.0, 1.1, 5.0, 4.0, 4.2].map(|seconds| stepper.delta(seconds));
        assert_eq!(
            bits(&steps),
            [
                0,
                0x3fb99999999999a0,
                0x3fd0000000000000,
                0,
                0x3fc99999999999a0
            ]
        );
    }

    #[test]
    fn spine_matches_0_1_0() {
        let koi = |phase: f64| {
            (
                200.0 + 180.0 * sin(phase * 0.21 + 1.7),
                40.0 + 30.0 * sin(phase * 0.27 + 2.9),
            )
        };
        let flat = |joints: Vec<Joint>| -> Vec<f64> {
            joints
                .into_iter()
                .flat_map(|joint| [joint.x, joint.y, joint.normal_x, joint.normal_y])
                .collect()
        };
        assert_eq!(
            bits(&flat(spine(koi, 12.34, 5))),
            [
                0x4041dbbb7cf8d8f0,
                0x40433ac46a2096bb,
                0xbfdd5efd977c039c,
                0xbfec6e6590ce490c,
                0x40424d74ed0443e0,
                0x4043000682af3a96,
                0xbfdcc2ce1cf2db7e,
                0xbfec9634bcdbcb5d,
                0x4042bfcd9c3976f3,
                0x4042c680f87054b7,
                0xbfdc2d80bf245680,
                0xbfecbb48cb60edc7,
                0x404332ba9f6eafcc,
                0x40428e26069f5000,
                0xbfdb9fdb7b600127,
                0xbfecdd9798489c3f,
                0x4043a630e1599a19,
                0x404256e65d4706f0,
                0xbfdb176bd7e3eb94,
                0xbfecfdd96b7aa8f7
            ]
        );
        assert_eq!(
            flat(spine(|_| (10.0, 10.0), 5.0, 3)),
            [
                10.0, 10.0, 0.0, 1.0, 9.0, 10.0, 0.0, 1.0, 8.0, 10.0, 0.0, 1.0
            ]
        );
    }
}
