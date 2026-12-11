//! The usage scanner's thread (`worker.ts`): loads the index, scans, reports, saves, and rescans every 30 s.

use super::cache::{IndexCache, load_cache, save_cache};
use super::scan::scan_all;
use crate::core::paths::{Env, cache_dir};
use crate::event::Event;
use crate::state::UsageSnapshot;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const RESCAN: Duration = Duration::from_secs(30);
/// The first scan's progress is sent at most this often, and once more when it is done.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(250);

pub struct UsageWorker {
    stop: Arc<AtomicBool>,
    /// Dropping it wakes the thread from its wait between scans.
    wake: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

/// Starts the thread. It sends `Usage` from the saved index at once, `UsageProgress` while the first scan runs,
/// then `Usage` after the first scan and after every rescan that found something; `UsageError` when the index can't
/// be saved.
pub fn spawn(env: Env, tx: Sender<Event>) -> UsageWorker {
    let stop = Arc::new(AtomicBool::new(false));
    let (wake, woken) = mpsc::channel();
    let errors = tx.clone();
    let flag = Arc::clone(&stop);
    let thread = thread::Builder::new()
        .name("usage".to_string())
        .spawn(move || run(&env, &tx, &flag, &woken));
    let thread = match thread {
        Ok(thread) => Some(thread),
        Err(error) => {
            let _ = errors.send(Event::UsageError(error.to_string()));
            None
        }
    };
    UsageWorker {
        stop,
        wake: Some(wake),
        thread,
    }
}

impl UsageWorker {
    /// Stops the thread, mid-scan or mid-wait, and waits for it; an unfinished scan is not saved.
    pub fn stop(mut self) {
        self.signal();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn signal(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wake = None;
    }
}

impl Drop for UsageWorker {
    fn drop(&mut self) {
        self.signal();
    }
}

fn snapshot(cache: &IndexCache) -> UsageSnapshot {
    UsageSnapshot::new(
        cache.rollup.entries(),
        cache.rollup.last_activity(),
        cache.codex_limits.clone(),
    )
}

/// Ends when stopped or when nobody is listening any more.
fn run(env: &Env, tx: &Sender<Event>, stop: &AtomicBool, woken: &Receiver<()>) {
    let dir = cache_dir(env);
    let mut cache = load_cache(&dir);
    if tx.send(Event::Usage(snapshot(&cache))).is_err() {
        return;
    }
    let mut first_scan = true;
    loop {
        let mut last_progress: Option<Instant> = None;
        let mut report = |done: u64, total: u64| {
            if last_progress.is_some_and(|at| at.elapsed() < PROGRESS_EVERY) && done < total {
                return;
            }
            last_progress = Some(Instant::now());
            let _ = tx.send(Event::UsageProgress { done, total });
        };
        let changed = if first_scan {
            scan_all(env, &mut cache, stop, &mut report)
        } else {
            scan_all(env, &mut cache, stop, &mut |_, _| {})
        };
        let Some(changed) = changed else {
            return;
        };
        if changed || first_scan {
            if let Err(error) = save_cache(&dir, &cache) {
                let _ = tx.send(Event::UsageError(format!("cache not saved: {error}")));
            }
            if tx.send(Event::Usage(snapshot(&cache))).is_err() {
                return;
            }
        }
        first_scan = false;
        if !matches!(woken.recv_timeout(RESCAN), Err(RecvTimeoutError::Timeout)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::ToolId;
    use crate::logs::testing::{fixture_home, fixture_totals, totals_by_tool};
    use crate::state::UsageSnapshot;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    /// Events until `done` says so, failing after 5 s.
    fn collect(events: &Receiver<Event>, mut done: impl FnMut(&[Event]) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while !done(&seen) {
            let left = deadline.saturating_duration_since(Instant::now());
            seen.push(events.recv_timeout(left).expect("event within 5 s"));
        }
        seen
    }

    fn usage_with_entries(event: &Event) -> Option<&UsageSnapshot> {
        match event {
            Event::Usage(usage) if !usage.entries.is_empty() => Some(usage),
            _ => None,
        }
    }

    #[test]
    fn the_worker_posts_usage_for_the_fixture_home() {
        let (tx, events) = channel();
        let worker = spawn(fixture_home(), tx);
        let seen = collect(&events, |seen| {
            seen.iter().any(|event| usage_with_entries(event).is_some())
        });
        let usage = seen.iter().find_map(usage_with_entries).expect("usage");
        assert_eq!(totals_by_tool(&usage.entries), fixture_totals());
        let logged = usage.codex_limits.as_ref().expect("codex limits");
        assert_eq!(logged.limits.plan.as_deref(), Some("team"));
        assert!(usage.last_activity.contains_key(&ToolId::Claude));
        assert!(
            matches!(seen[0], Event::Usage(_)),
            "the saved index comes first"
        );
        let progress: Vec<(u64, u64)> = seen
            .iter()
            .filter_map(|event| match event {
                Event::UsageProgress { done, total } => Some((*done, *total)),
                _ => None,
            })
            .collect();
        let last = *progress.last().expect("progress");
        assert!(last.0 == last.1 && last.1 > 0, "{progress:?}");
        worker.stop();
    }

    #[test]
    fn an_unwritable_cache_still_posts_usage_and_reports_the_error() {
        let mut env = fixture_home();
        std::fs::write(env.home.join("not-a-dir"), "").expect("write");
        env.cache_home = env.home.join("not-a-dir");
        let (tx, events) = channel();
        let worker = spawn(env, tx);
        let seen = collect(&events, |seen| {
            seen.iter().any(|event| usage_with_entries(event).is_some())
                && seen
                    .iter()
                    .any(|event| matches!(event, Event::UsageError(_)))
        });
        let error = seen
            .iter()
            .find_map(|event| match event {
                Event::UsageError(message) => Some(message.as_str()),
                _ => None,
            })
            .expect("error");
        assert!(error.starts_with("cache not saved: ENOTDIR"), "{error}");
        worker.stop();
    }

    #[test]
    fn a_second_start_reads_the_saved_index() {
        let env = fixture_home();
        let (tx, events) = channel();
        let worker = spawn(env.clone(), tx);
        collect(&events, |seen| {
            seen.iter().any(|event| usage_with_entries(event).is_some())
        });
        worker.stop();
        let (tx, events) = channel();
        let worker = spawn(env, tx);
        let first = events
            .recv_timeout(Duration::from_secs(5))
            .expect("first event");
        let usage = usage_with_entries(&first).expect("usage from the saved index");
        assert_eq!(totals_by_tool(&usage.entries), fixture_totals());
        worker.stop();
    }

    #[test]
    fn stop_returns_without_waiting_for_the_next_scan() {
        let (tx, events) = channel();
        let worker = spawn(fixture_home(), tx);
        collect(&events, |seen| {
            seen.iter().any(|event| usage_with_entries(event).is_some())
        });
        let started = Instant::now();
        worker.stop();
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_worker_ends_when_the_receiver_is_gone() {
        let (tx, events) = channel();
        let worker = spawn(fixture_home(), tx);
        drop(events);
        let started = Instant::now();
        worker.stop();
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
