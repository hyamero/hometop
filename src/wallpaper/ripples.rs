//! Waves on a height field.

use crate::core::color::mix;
use crate::core::jsmath::{exp, pow};
use crate::core::num::{js_max, js_min, js_round};
use crate::wallpaper::canvas::{Canvas, LIT};
use crate::wallpaper::paint::{through, upward};

const STEPS_PER_SECOND: f64 = 30.0;
const STEP_MS: f64 = 1000.0 / STEPS_PER_SECOND;
const MAX_STEPS_PER_ADVANCE: f64 = 4.0;
const DAMPING: f64 = 0.9;
const RESTING_HEIGHT: f64 = 0.02;
const DROP_RADIUS: f64 = 1.8;
const BEND: f64 = 1.1;
const MAX_BEND: f64 = 2.0;
const HIGHLIGHT: u32 = 0xe8f6ff;
const SHINE: f64 = 0.12;

/// Waves on a height field: each pixel is pulled toward its neighbours' average and overshoots, so a drop
/// rings outward. Heights are computed in `f64` and stored as `f32`, the rounding the golden frames were
/// drawn with.
#[derive(Clone, Debug)]
pub struct Ripples {
    width: usize,
    height: usize,
    current: Vec<f32>,
    previous: Vec<f32>,
    source: Vec<u32>,
    dry: Option<Vec<bool>>,
    moving: bool,
    owed: f64,
}

impl Ripples {
    pub fn new(width: usize, height: usize) -> Ripples {
        Ripples {
            width,
            height,
            current: vec![0.0; width * height],
            previous: vec![0.0; width * height],
            source: Vec::new(),
            dry: None,
            moving: false,
            owed: 0.0,
        }
    }

    pub fn moving(&self) -> bool {
        self.moving
    }

    fn is_dry(&self, at: usize) -> bool {
        self.dry.as_ref().is_some_and(|dry| dry[at])
    }

    /// Keeps the waves to the water: none start on the bank and they reflect off the shore. `None` makes it
    /// all water.
    pub fn shore(&mut self, wet: Option<&dyn Fn(i32, i32) -> bool>) {
        let width = self.width;
        self.dry = wet.map(|wet| {
            (0..self.current.len())
                .map(|at| !wet((at % width) as i32, (at / width) as i32))
                .collect()
        });
        if let Some(dry) = &self.dry {
            for (at, _) in dry.iter().enumerate().filter(|(_, bank)| **bank) {
                self.current[at] = 0.0;
                self.previous[at] = 0.0;
            }
        }
    }

    /// `x` and `y` pick the pixel through its linear index, so a column left of the edge reads the row
    /// above's last pixel, which the golden frames depend on.
    pub fn drop(&mut self, x: f64, y: f64, strength: f64) {
        let width = self.width as f64;
        let height = self.height as f64;
        let under = y.floor() * width + x.floor();
        if let Some(dry) = &self.dry
            && under >= 0.0
            && under < dry.len() as f64
            && dry[under as usize]
        {
            return;
        }
        let reach = (DROP_RADIUS * 3.0).ceil();
        let rows = through(
            js_max(1.0, (y - reach).floor()),
            js_min(height - 2.0, (y + reach).ceil()),
        );
        for row in rows {
            let columns = through(
                js_max(1.0, (x - reach).floor()),
                js_min(width - 2.0, (x + reach).ceil()),
            );
            for column in columns {
                let at = row as usize * self.width + column as usize;
                if self.is_dry(at) {
                    continue;
                }
                let distance = pow(column - x, 2.0) + pow(row - y, 2.0);
                let rise = strength * exp(-distance / pow(DROP_RADIUS, 2.0));
                self.current[at] = (f64::from(self.current[at]) + rise) as f32;
            }
        }
        self.moving = true;
    }

    /// Runs the steps `ms` owes at 30 a second, at most four at a time.
    pub fn advance(&mut self, ms: f64) {
        if !self.moving {
            return;
        }
        self.owed += ms;
        let steps = js_min(MAX_STEPS_PER_ADVANCE, (self.owed / STEP_MS).floor());
        self.owed = if steps == MAX_STEPS_PER_ADVANCE {
            0.0
        } else {
            self.owed - steps * STEP_MS
        };
        for _ in upward(0.0).take_while(|&index| index < steps) {
            if !self.moving {
                break;
            }
            self.step();
        }
    }

    fn step(&mut self) {
        let width = self.width;
        let mut peak = 0.0;
        for y in 1..self.height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let at = y * width + x;
                if self.is_dry(at) {
                    continue;
                }
                let around = f64::from(self.current[at - 1])
                    + f64::from(self.current[at + 1])
                    + f64::from(self.current[at - width])
                    + f64::from(self.current[at + width]);
                let next = (around / 2.0 - f64::from(self.previous[at])) * DAMPING;
                self.previous[at] = next as f32;
                peak = js_max(peak, next.abs());
            }
        }
        std::mem::swap(&mut self.current, &mut self.previous);
        if peak < RESTING_HEIGHT {
            self.current.fill(0.0);
            self.previous.fill(0.0);
            self.moving = false;
        }
    }

    fn slope(&self, at: usize, across: usize) -> f64 {
        f64::from(self.current[at + across]) - f64::from(self.current[at - across])
    }

    /// Bends the pond under the waves and lights their slopes.
    pub fn refract(&mut self, canvas: &mut Canvas) {
        if !self.moving || canvas.width != self.width || canvas.height != self.height {
            return;
        }
        self.source.clear();
        self.source.extend_from_slice(&canvas.pixels);
        let (width, height) = (self.width, self.height);
        let bent = |offset: f64| js_max(-MAX_BEND, js_min(MAX_BEND, js_round(offset * BEND)));
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let at = y * width + x;
                if self.is_dry(at) {
                    continue;
                }
                let across = self.slope(at, 1);
                let down = self.slope(at, width);
                if across.abs() + down.abs() < RESTING_HEIGHT {
                    continue;
                }
                let from_x = x as f64 + bent(across);
                let from_y = y as f64 + bent(down);
                let seen = if from_x.is_nan() || from_y.is_nan() {
                    0
                } else {
                    let row = from_y.clamp(0.0, (height - 1) as f64) as usize;
                    let column = from_x.clamp(0.0, (width - 1) as f64) as usize;
                    self.source[row * width + column]
                };
                if seen & LIT != 0 {
                    canvas.pixels[at] = seen;
                    continue;
                }
                let light = -(across + down) * SHINE;
                canvas.pixels[at] = if light > 0.0 {
                    mix(seen, HIGHLIGHT, js_min(0.2, light))
                } else {
                    mix(seen, 0x000000, js_min(0.2, -light))
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::jsmath::hypot;
    use crate::wallpaper::canvas::tests::{checksum, noisy};

    const STEP_MS: f64 = 1000.0 / 30.0;

    fn frames(ripples: &mut Ripples, count: usize) {
        for _ in 0..count {
            ripples.advance(STEP_MS);
        }
    }

    fn striped(width: usize, height: usize) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let color = if (x + y) % 4 < 2 { 0x204060 } else { 0x406080 };
                canvas.set(x as f64, y as f64, color);
            }
        }
        canvas
    }

    fn changed(ripples: &mut Ripples, width: usize, height: usize) -> Vec<(usize, usize)> {
        let before = striped(width, height);
        let mut after = striped(width, height);
        ripples.refract(&mut after);
        let mut spots = Vec::new();
        for y in 0..height {
            for x in 0..width {
                if before.pixels[y * width + x] != after.pixels[y * width + x] {
                    spots.push((x, y));
                }
            }
        }
        spots
    }

    fn reach(spots: &[(usize, usize)]) -> f64 {
        spots
            .iter()
            .map(|&(x, y)| hypot(x as f64 - 30.0, y as f64 - 20.0))
            .fold(f64::NEG_INFINITY, f64::max)
    }

    #[test]
    fn still_water_bends_nothing_and_asks_for_no_frames() {
        let mut ripples = Ripples::new(40, 30);
        assert!(!ripples.moving());
        assert_eq!(changed(&mut ripples, 40, 30), []);
    }

    #[test]
    fn a_drop_spreads_out_in_a_ring_and_bends_the_pond_under_it() {
        let mut ripples = Ripples::new(60, 40);
        ripples.drop(30.0, 20.0, 3.0);
        assert!(ripples.moving());
        frames(&mut ripples, 4);
        let early = changed(&mut ripples, 60, 40);
        frames(&mut ripples, 8);
        let later = changed(&mut ripples, 60, 40);
        assert!(!early.is_empty(), "the pond bends near the drop");
        assert!(
            reach(&later) > reach(&early) + 3.0,
            "the ring grows: {} → {}",
            reach(&early),
            reach(&later)
        );
    }

    #[test]
    fn ripples_settle_back_to_still_water() {
        let mut ripples = Ripples::new(60, 40);
        ripples.drop(30.0, 20.0, 3.0);
        frames(&mut ripples, 30 * 15);
        assert!(!ripples.moving());
        assert_eq!(changed(&mut ripples, 60, 40), []);
    }

    #[test]
    fn a_long_pause_does_not_run_the_water_ahead_in_one_burst() {
        let mut ripples = Ripples::new(60, 40);
        ripples.drop(30.0, 20.0, 3.0);
        ripples.advance(60_000.0);
        assert!(
            ripples.moving(),
            "a stall of a minute still shows the ripple"
        );
    }

    fn left_half_wet(x: i32, _: i32) -> bool {
        x < 30
    }

    #[test]
    fn a_drop_on_the_bank_makes_no_ripple() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&left_half_wet));
        ripples.drop(45.0, 20.0, 3.0);
        assert!(!ripples.moving());
    }

    #[test]
    fn ripples_stop_at_the_shore_and_leave_the_bank_still() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&left_half_wet));
        ripples.drop(25.0, 20.0, 3.0);
        frames(&mut ripples, 12);
        let spots = changed(&mut ripples, 60, 40);
        assert!(!spots.is_empty(), "the water bends");
        assert!(spots.iter().all(|&(x, _)| x < 30), "the bank does not");
    }

    #[test]
    fn a_pond_whose_shore_changes_takes_the_new_shore() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&left_half_wet));
        ripples.shore(None);
        ripples.drop(45.0, 20.0, 3.0);
        assert!(ripples.moving());
    }

    #[test]
    fn a_click_lands_on_the_pixel_under_it_right_up_against_the_shore() {
        let mut bank_on_the_left = Ripples::new(60, 40);
        bank_on_the_left.shore(Some(&|x, _| x >= 30));
        bank_on_the_left.drop(29.5, 21.0, 4.0);
        assert!(!bank_on_the_left.moving(), "the last bank pixel");
        let mut bank_on_the_right = Ripples::new(60, 40);
        bank_on_the_right.shore(Some(&left_half_wet));
        bank_on_the_right.drop(29.5, 21.0, 4.0);
        assert!(bank_on_the_right.moving(), "the last water pixel");
    }

    #[test]
    fn drop_left_of_edge_reads_previous_row() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&|x, y| !(x == 59 && y == 19)));
        ripples.drop(-0.5, 20.0, 3.0);
        assert!(
            !ripples.moving(),
            "x -1 on row 20 is the last pixel of row 19"
        );
        ripples.drop(30.0, 40.0, 3.0);
        assert!(ripples.moving(), "past the last row reads as water");
    }

    #[test]
    fn a_drop_at_nan_reads_as_water_and_rings_nothing() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&|_, _| false));
        ripples.drop(f64::NAN, 20.0, 3.0);
        assert!(ripples.moving());
        assert_eq!(changed(&mut ripples, 60, 40), []);
    }

    fn channel_change(a: u32, b: u32) -> u32 {
        [16, 8, 0]
            .map(|shift| ((a >> shift) & 255).abs_diff((b >> shift) & 255))
            .into_iter()
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn a_drop_dies_away_within_three_seconds() {
        let mut ripples = Ripples::new(60, 40);
        ripples.drop(30.0, 20.0, 3.0);
        frames(&mut ripples, 30 * 3);
        assert!(!ripples.moving());
    }

    #[test]
    fn the_waves_catch_the_light_softly_and_stay_near_the_drop() {
        let mut ripples = Ripples::new(60, 40);
        ripples.drop(30.0, 20.0, 3.0);
        let mut brightest = 0;
        let mut widest = 0;
        for _ in 0..30 * 3 {
            ripples.advance(STEP_MS);
            let before = striped(60, 40);
            let mut after = striped(60, 40);
            ripples.refract(&mut after);
            let mut bent = 0;
            for (&a, &b) in before.pixels.iter().zip(&after.pixels) {
                let change = channel_change(a, b);
                if change > 0 {
                    bent += 1;
                }
                brightest = brightest.max(change);
            }
            widest = widest.max(bent);
        }
        assert!(
            brightest <= 70,
            "the brightest glint changes a channel by {brightest}"
        );
        assert!(
            widest <= 960,
            "at most {widest} of 2400 pixels bend at once"
        );
    }

    #[test]
    fn ripples_match_0_1_0() {
        let mut ripples = Ripples::new(60, 40);
        ripples.shore(Some(&|x, y| x < 50 || y < 10));
        ripples.drop(30.0, 20.0, 3.0);
        ripples.drop(45.5, 30.25, 2.0);
        for ms in [34.0, 35.0, 33.0, 34.0, 50.0, 34.0, 34.0, 200.0, 34.0] {
            ripples.advance(ms);
        }
        let mut canvas = noisy(60, 40);
        canvas.light(29.0, 19.0, 0x123456);
        ripples.refract(&mut canvas);
        assert!(ripples.moving());
        assert_eq!(checksum(&canvas.pixels), 369_928_261);
    }
}
