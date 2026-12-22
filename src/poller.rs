//! A collector thread on its own schedule: it runs at once, then again after
//! `delay`, read when each run ends, stretched by failures.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::core::jsmath::pow;
use crate::core::num::js_min;

pub const MAX_BACKOFF: Duration = Duration::from_secs(600);

/// `min(base * 2 ** (failures - 1), 600 s)` after failures, `base` after a success. Computed in
/// f64 milliseconds, so a huge power is Infinity and still capped.
pub fn backoff(base: Duration, failures: u32) -> Duration {
    if failures == 0 {
        return base;
    }
    let base_ms = base.as_secs_f64() * 1000.0;
    let max_ms = MAX_BACKOFF.as_secs_f64() * 1000.0;
    duration_ms(js_min(base_ms * pow(2.0, f64::from(failures - 1)), max_ms))
}

/// A `setTimeout` delay: NaN waits no time at all.
pub fn duration_ms(ms: f64) -> Duration {
    Duration::try_from_secs_f64(ms / 1000.0).unwrap_or(Duration::ZERO)
}

#[derive(Default)]
struct Control {
    running: bool,
    woken: bool,
    stopped: bool,
}

#[derive(Default)]
struct Shared {
    control: Mutex<Control>,
    signal: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Marks a run as started; false once stopped.
    fn begin(&self) -> bool {
        let mut control = self.lock();
        if control.stopped {
            return false;
        }
        control.running = true;
        control.woken = false;
        true
    }

    /// Waits `wait` after a run, or less when woken; false once stopped.
    fn rest(&self, wait: Duration) -> bool {
        let mut control = self.lock();
        control.running = false;
        let deadline = Instant::now().checked_add(wait);
        loop {
            if control.stopped {
                return false;
            }
            if control.woken {
                return true;
            }
            control = match deadline {
                None => self
                    .signal
                    .wait(control)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return true;
                    }
                    let (control, _) = self
                        .signal
                        .wait_timeout(control, left)
                        .unwrap_or_else(PoisonError::into_inner);
                    control
                }
            };
        }
    }
}

/// A thread that runs `run` at once and then after each `delay`. Waits sleep on a condvar, so an
/// idle poller costs nothing; `wake` runs it now unless a run is under way, and `stop` ends it.
pub struct Poller {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Poller {
    /// `delay` is read after each run ends; a `Duration::MAX` delay waits for a wake.
    pub fn spawn(
        name: &str,
        delay: impl Fn() -> Duration + Send + 'static,
        mut run: impl FnMut() -> Result<(), String> + Send + 'static,
    ) -> io::Result<Poller> {
        let shared = Arc::new(Shared::default());
        let control = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let mut failures = 0_u32;
                while control.begin() {
                    failures = match run() {
                        Ok(()) => 0,
                        Err(_) => failures.saturating_add(1),
                    };
                    if !control.rest(backoff(delay(), failures)) {
                        return;
                    }
                }
            })?;
        Ok(Poller {
            shared,
            thread: Some(thread),
        })
    }

    /// Runs now; dropped, not queued, while a run is under way.
    pub fn wake(&self) {
        let mut control = self.shared.lock();
        if !control.running {
            control.woken = true;
            self.shared.signal.notify_one();
        }
    }

    /// Ends the thread. A run under way can block for seconds (a probe's CLI), so the thread is
    /// left to finish it and end on its own rather than waited for.
    pub fn stop(mut self) {
        let running = {
            let mut control = self.shared.lock();
            control.stopped = true;
            self.shared.signal.notify_one();
            control.running
        };
        if let Some(thread) = self.thread.take().filter(|_| !running) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};

    const HOUR: Duration = Duration::from_secs(3600);
    const PATIENCE: Duration = Duration::from_secs(5);

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn backoff_doubles_to_cap() {
        let base = ms(60_000);
        assert_eq!(backoff(base, 0), base);
        assert_eq!(backoff(base, 1), base);
        assert_eq!(backoff(base, 2), ms(120_000));
        assert_eq!(backoff(base, 3), ms(240_000));
        assert_eq!(backoff(base, 4), ms(480_000));
        assert_eq!(backoff(base, 5), MAX_BACKOFF);
        assert_eq!(backoff(base, 400), MAX_BACKOFF, "2 ** 399 is finite in f64");
        assert_eq!(
            backoff(base, 2000),
            MAX_BACKOFF,
            "and Infinity is capped too"
        );
        assert_eq!(
            backoff(ms(900_000), 0),
            ms(900_000),
            "a success is never capped"
        );
        assert_eq!(backoff(ms(900_000), 1), MAX_BACKOFF);
    }

    /// A poller whose runs report on `runs`, wait for `release` when given, and fail when `fail`.
    fn counting(
        delay: Duration,
        release: Option<Receiver<()>>,
        fail: bool,
    ) -> (Poller, Receiver<Instant>) {
        let (sent, runs) = mpsc::channel();
        let poller = Poller::spawn(
            "test",
            move || delay,
            move || {
                let _ = sent.send(Instant::now());
                if let Some(release) = &release {
                    let _ = release.recv();
                }
                if fail { Err("no".to_string()) } else { Ok(()) }
            },
        )
        .expect("spawn");
        (poller, runs)
    }

    /// Waits for the run under way to end, since a wake during a run is dropped.
    fn wait_until_resting(poller: &Poller) {
        let deadline = Instant::now() + PATIENCE;
        while poller.shared.lock().running {
            assert!(Instant::now() < deadline, "the run never ended");
            thread::sleep(ms(1));
        }
    }

    #[test]
    fn runs_at_once_then_after_the_delay() {
        let (poller, runs) = counting(ms(30), None, false);
        let first = runs.recv_timeout(PATIENCE).expect("first run");
        let second = runs.recv_timeout(PATIENCE).expect("second run");
        assert!(second - first >= ms(30));
        poller.stop();
    }

    #[test]
    fn wake_runs_now() {
        let (poller, runs) = counting(HOUR, None, false);
        runs.recv_timeout(PATIENCE).expect("first run");
        wait_until_resting(&poller);
        let asked = Instant::now();
        poller.wake();
        let ran = runs.recv_timeout(PATIENCE).expect("woken run");
        assert!(ran - asked < Duration::from_secs(1));
        poller.stop();
    }

    #[test]
    fn wake_during_run_is_dropped() {
        let (release, released) = mpsc::channel();
        let (poller, runs) = counting(HOUR, Some(released), false);
        runs.recv_timeout(PATIENCE).expect("first run");
        poller.wake();
        release.send(()).expect("release");
        assert!(runs.recv_timeout(ms(200)).is_err(), "the wake was dropped");
        wait_until_resting(&poller);
        poller.wake();
        runs.recv_timeout(PATIENCE)
            .expect("a wake after the run runs");
        release.send(()).expect("release");
        poller.stop();
    }

    #[test]
    fn failures_stretch_the_delay_read_after_the_run() {
        let (poller, runs) = counting(ms(40), None, true);
        let first = runs.recv_timeout(PATIENCE).expect("first run");
        let second = runs.recv_timeout(PATIENCE).expect("second run");
        let third = runs.recv_timeout(PATIENCE).expect("third run");
        assert!(second - first >= ms(40));
        assert!(third - second >= ms(80), "{:?}", third - second);
        poller.stop();
    }

    #[test]
    fn stop_ends_a_waiting_thread_promptly() {
        let (poller, runs) = counting(HOUR, None, false);
        runs.recv_timeout(PATIENCE).expect("first run");
        let asked = Instant::now();
        poller.stop();
        assert!(asked.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn stop_does_not_wait_for_a_run_in_flight() {
        let (release, released) = mpsc::channel();
        let (poller, runs) = counting(HOUR, Some(released), false);
        runs.recv_timeout(PATIENCE).expect("first run");
        let asked = Instant::now();
        poller.stop();
        assert!(asked.elapsed() < Duration::from_secs(1));
        release.send(()).expect("release");
        assert!(
            runs.recv_timeout(ms(200)).is_err(),
            "a stopped poller runs no more"
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn backoff_doubles_the_base_per_failure_up_to_its_cap(base_ms in 0u64..10_000_000, failures in 1u32..80) {
                let doubled = u128::from(base_ms) << (failures - 1);
                let want = ms(doubled.min(MAX_BACKOFF.as_millis()) as u64);
                let got = backoff(ms(base_ms), failures);
                prop_assert!(got.abs_diff(want) <= Duration::from_micros(1), "{got:?} vs {want:?}");
            }

            #[test]
            fn more_failures_never_wait_less_and_never_past_the_cap(base_ms in any::<u32>(), failures in 1u32..u32::MAX) {
                let (fewer, more) = (backoff(ms(u64::from(base_ms)), failures), backoff(ms(u64::from(base_ms)), failures + 1));
                prop_assert!(fewer <= more && more <= MAX_BACKOFF);
            }
        }
    }
}
