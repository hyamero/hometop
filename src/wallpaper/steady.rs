//! Shimmer damping for the wallpaper's pixels.

/// Holds each pixel's shown colour until the picture moves it visibly, so faint shimmer does not rewrite
/// terminal cells.
#[derive(Clone, Debug, Default)]
pub struct Steady {
    shown: Vec<u32>,
}

impl Steady {
    pub fn settle(&mut self, pixels: &[u32]) -> &[u32] {
        if self.shown.len() != pixels.len() {
            self.shown = pixels.to_vec();
            return &self.shown;
        }
        for (shown, &next) in self.shown.iter_mut().zip(pixels) {
            if !channels_within(next, *shown) {
                *shown = next;
            }
        }
        &self.shown
    }

    /// What the last `settle` returned.
    pub fn shown(&self) -> &[u32] {
        &self.shown
    }
}

const VISIBLE_STEP: u32 = 4;

fn channels_within(a: u32, b: u32) -> bool {
    [16, 8, 0]
        .into_iter()
        .all(|shift| ((a >> shift) & 255).abs_diff((b >> shift) & 255) <= VISIBLE_STEP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_shows_only_once_it_has_moved_visibly_or_drifted_far_enough() {
        for (case, next, shown) in [
            ("a few steps keeps the old one", 0x445262, 0x405060),
            ("a visible move shows at once", 0x405068, 0x405068),
        ] {
            let mut steady = Steady::default();
            steady.settle(&[0x405060]);
            assert_eq!(steady.settle(&[next]), [shown], "{case}");
        }

        let mut steady = Steady::default();
        steady.settle(&[0x000000]);
        let shown = [1, 2, 3, 4, 5, 6].map(|step| steady.settle(&[step])[0]);
        assert_eq!(shown, [0, 0, 0, 0, 5, 5]);
    }

    #[test]
    fn a_canvas_of_a_new_size_starts_fresh() {
        let mut steady = Steady::default();
        steady.settle(&[0x405060]);
        assert_eq!(steady.settle(&[0x415060, 0x101010]), [0x415060, 0x101010]);
    }
}
