//! Clicks on a scene, played out on the scene's own clock (`touches.ts`).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub x: f64,
    pub y: f64,
    pub age: f64,
}

#[derive(Clone, Copy, Debug)]
struct Started {
    x: f64,
    y: f64,
    at: f64,
}

/// Clicks on a scene, kept for `lifetime` seconds of the scene's own clock so they play out on its time.
#[derive(Clone, Debug)]
pub struct Touches {
    lifetime: f64,
    limit: usize,
    pending: Vec<(f64, f64)>,
    started: Vec<Started>,
    now: f64,
}

impl Touches {
    /// Keeps the latest six touches.
    pub fn new(lifetime: f64) -> Touches {
        Touches::with_limit(lifetime, 6)
    }

    pub fn with_limit(lifetime: f64, limit: usize) -> Touches {
        Touches {
            lifetime,
            limit,
            pending: Vec::new(),
            started: Vec::new(),
            now: 0.0,
        }
    }

    pub fn add(&mut self, x: f64, y: f64) {
        self.pending.push((x, y));
        keep_last(&mut self.pending, self.limit);
    }

    /// The touches still playing out at `seconds`, each with its age in seconds. A new touch starts at the
    /// first call after it.
    pub fn at(&mut self, seconds: f64) -> Vec<Touch> {
        self.now = seconds;
        let lifetime = self.lifetime;
        self.started
            .retain(|touch| seconds - touch.at < lifetime && seconds >= touch.at);
        self.started.extend(
            self.pending
                .drain(..)
                .map(|(x, y)| Started { x, y, at: seconds }),
        );
        keep_last(&mut self.started, self.limit);
        self.started
            .iter()
            .map(|touch| Touch {
                x: touch.x,
                y: touch.y,
                age: seconds - touch.at,
            })
            .collect()
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || self
                .started
                .iter()
                .any(|touch| self.now - touch.at < self.lifetime)
    }
}

/// `list.slice(-limit)`, where a limit of 0 is `slice(-0)` and keeps everything.
fn keep_last<T>(list: &mut Vec<T>, limit: usize) {
    if limit > 0 && list.len() > limit {
        list.drain(..list.len() - limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(x: f64, y: f64, age: f64) -> Touch {
        Touch { x, y, age }
    }

    #[test]
    fn a_touch_starts_at_the_next_frame_and_plays_out_for_its_lifetime() {
        let mut touches = Touches::new(2.0);
        assert!(!touches.busy());
        touches.add(4.0, 5.0);
        assert!(touches.busy());
        assert_eq!(touches.at(10.0), [touch(4.0, 5.0, 0.0)]);
        assert_eq!(touches.at(11.5), [touch(4.0, 5.0, 1.5)]);
        assert!(touches.busy());
        assert_eq!(touches.at(12.0), []);
        assert!(!touches.busy());
    }

    #[test]
    fn a_burst_of_clicks_keeps_only_the_latest_few() {
        let mut touches = Touches::with_limit(2.0, 3);
        for x in 0..10 {
            touches.add(f64::from(x), 0.0);
        }
        let xs: Vec<f64> = touches.at(0.0).into_iter().map(|touch| touch.x).collect();
        assert_eq!(xs, [7.0, 8.0, 9.0]);
    }

    #[test]
    fn a_clock_that_jumps_back_as_on_a_new_canvas_drops_the_old_touches() {
        let mut touches = Touches::new(2.0);
        touches.add(1.0, 1.0);
        touches.at(50.0);
        assert_eq!(touches.at(3.0), []);
    }

    #[test]
    fn a_limit_of_zero_keeps_every_touch_as_slice_minus_zero_does() {
        let mut touches = Touches::with_limit(2.0, 0);
        for x in 0..10 {
            touches.add(f64::from(x), 0.0);
        }
        assert_eq!(touches.at(0.0).len(), 10);
    }
}
