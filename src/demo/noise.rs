//! Seeded noise, so every run of the demo shows the same numbers at the same moment.

const SEED: u64 = 0x6f63_746f_2026_0915;

/// A channel of noise: each figure draws from its own, so they don't move in lockstep.
#[derive(Clone, Copy)]
pub struct Channel(pub u64);

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl Channel {
    /// A uniform draw in [0, 1) for the integer `at`.
    pub fn unit(self, at: i64) -> f64 {
        let bits =
            splitmix(SEED ^ splitmix(self.0) ^ (at as u64).wrapping_mul(0xd6e8_feb8_6659_fd93));
        (bits >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Noise in [0, 1] that drifts smoothly as `x` moves, one new target per whole step.
    pub fn smooth(self, x: f64) -> f64 {
        let floor = x.floor();
        let fraction = x - floor;
        let eased = fraction * fraction * (3.0 - 2.0 * fraction);
        let at = floor as i64;
        let (from, to) = (self.unit(at), self.unit(at + 1));
        from + (to - from) * eased
    }

    /// A slow swell over `period` seconds with a quicker ripple on top, in [0, 1].
    pub fn wave(self, t: f64, period: f64) -> f64 {
        let ripple = Channel(self.0 ^ 0x5bd1_e995);
        0.65 * self.smooth(t / period) + 0.35 * ripple.smooth(t * 3.0 / period)
    }

    /// The same channel offset by `index`, for one of several alike figures.
    pub fn nth(self, index: usize) -> Channel {
        Channel(splitmix(self.0 ^ (index as u64 + 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_repeat_and_stay_in_range() {
        let channel = Channel(7);
        for at in -50..50 {
            let draw = channel.unit(at);
            assert_eq!(draw, Channel(7).unit(at));
            assert!((0.0..1.0).contains(&draw));
            let wave = channel.wave(at as f64 * 0.37, 11.0);
            assert!((0.0..=1.0).contains(&wave));
        }
    }

    #[test]
    fn smooth_noise_meets_its_lattice_points() {
        let channel = Channel(3);
        assert_eq!(channel.smooth(4.0), channel.unit(4));
        let near = channel.smooth(4.999);
        assert!((near - channel.unit(5)).abs() < 1e-3);
    }
}
