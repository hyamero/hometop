//! The collector threads and their pacing: the pollers, the temperature reader and the usage worker.
//! `State` stays on the main thread; what a thread's schedule needs from it is shared through
//! atomics the main thread keeps current.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::collectors::agents::AgentsCollector;
use crate::collectors::github::{CachedCalendar, fetch_calendar, save_calendar_cache};
use crate::collectors::procs;
use crate::collectors::system::SystemSampler;
use crate::collectors::temps::TempsReader;
use crate::collectors::worktrees::WorktreesCollector;
use crate::config::Config;
use crate::core::num::{js_max, js_min};
use crate::core::paths::{Env, cache_dir};
use crate::core::procinfo::LiveProcesses;
use crate::core::types::{Limits, ToolId};
use crate::event::Event;
use crate::logs::worker::{self, UsageWorker};
use crate::poller::{Poller, duration_ms};
use crate::providers::{Pace, provider_for};
use crate::state::{State, UsageSnapshot, shows_box, shows_temps};
use crate::tabs::{SERVERS_BOX, TABS, TabId};

use super::now_ms;

pub const GITHUB_EVERY: Duration = Duration::from_millis(600_000);
const ACTIVE_PROBE_MS: f64 = 60_000.0;
const IDLE_PROBE_MS: f64 = 600_000.0;
const AFTER_RESET_MS: f64 = 5_000.0;

/// A poller delay that waits for a wake.
const UNTIL_WOKEN: Duration = Duration::MAX;

/// The soonest reset still to come.
pub fn earliest_reset(limits: Option<&Limits>, now: f64) -> Option<f64> {
    limits?
        .windows
        .iter()
        .filter_map(|window| window.resets_at)
        .filter(|at| *at > now)
        .reduce(f64::min)
}

/// The limits probe's delay: the pace, cut short to just after the next reset, never under 5 s.
pub fn probe_delay(
    pace: Pace,
    last_activity: f64,
    last_probe_at: f64,
    limits: Option<&Limits>,
    now: f64,
) -> Duration {
    let base = match pace {
        Pace::Activity if last_activity > last_probe_at => ACTIVE_PROBE_MS,
        Pace::Activity => IDLE_PROBE_MS,
        Pace::Every(every) => every.as_secs_f64() * 1000.0,
    };
    let ms = match earliest_reset(limits, now) {
        None => base,
        Some(reset) => js_max(AFTER_RESET_MS, js_min(base, reset - now + AFTER_RESET_MS)),
    };
    duration_ms(ms)
}

pub fn agents_delay(visible: bool) -> Duration {
    Duration::from_secs(if visible { 2 } else { 10 })
}

/// Each minute on the Agents tab; elsewhere it waits for the tab to show.
pub fn worktrees_delay(visible: bool) -> Duration {
    if visible {
        Duration::from_secs(60)
    } else {
        Duration::MAX
    }
}

/// Until 50 ms past the next minute boundary, when the header clock changes.
pub fn clock_delay(now: f64) -> Duration {
    duration_ms(60_000.0 - now.rem_euclid(60_000.0) + 50.0)
}

/// Whether the system poller should list processes: a tab with its proc box shown.
pub fn wants_processes(state: &State) -> bool {
    shows_box(state, "proc")
}

pub fn agents_visible(state: &State) -> bool {
    TABS.get(state.tab).is_some_and(|tab| tab.id == TabId::Ai)
}

/// Whether servers and worktrees are on screen, so agents and worktrees poll at the Agents tab's
/// pace: that tab, or the Overview's servers box.
pub fn servers_visible(state: &State) -> bool {
    agents_visible(state) || shows_box(state, SERVERS_BOX)
}

/// An `f64` several threads read and one writes.
#[derive(Default)]
struct SharedF64(AtomicU64);

impl SharedF64 {
    fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, value: f64) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

#[derive(Default)]
struct ProbeShared {
    unticked: AtomicBool,
    last_activity: SharedF64,
    last_probe_at: SharedF64,
    /// The last limits the probe read, which `state.limits` keeps through later failures.
    limits: Mutex<Option<Limits>>,
}

struct Probe {
    tool: ToolId,
    poller: Poller,
    shared: Arc<ProbeShared>,
}

#[derive(Default)]
struct TempsShared {
    enabled: AtomicBool,
    /// Moves on at every restart, so a reading begun before it is dropped.
    generation: AtomicU64,
}

#[derive(Default)]
struct WorktreesShared {
    seeds: Mutex<Vec<PathBuf>>,
    /// Set when the tab hides, so a walk under way gives up.
    cancel: AtomicBool,
}

struct TempsPoller {
    poller: Poller,
    shared: Arc<TempsShared>,
}

pub struct Collectors {
    system: Poller,
    github: Poller,
    probes: Vec<Probe>,
    temps: Option<TempsPoller>,
    usage: UsageWorker,
    agents: Poller,
    agents_visible: Arc<AtomicBool>,
    worktrees: Poller,
    worktrees_shared: Arc<WorktreesShared>,
    interval_ms: Arc<AtomicU64>,
    wants_processes: Arc<AtomicBool>,
}

impl Collectors {
    /// Starts every thread; each runs at once. `temps` is the one reader for the app's life.
    pub fn start(
        env: &Env,
        state: &State,
        temps: Option<TempsReader>,
        tx: &Sender<Event>,
    ) -> io::Result<Collectors> {
        let interval_ms = Arc::new(AtomicU64::new(state.config.interval_ms.ms()));
        let wants = Arc::new(AtomicBool::new(wants_processes(state)));
        let system = system_poller(Arc::clone(&interval_ms), Arc::clone(&wants), tx.clone())?;
        let github = github_poller(env, tx.clone())?;
        let mut probes = Vec::new();
        for &tool in &state.detected {
            if let Some(probe) = limit_probe(tool, env, state, tx.clone())? {
                probes.push(probe);
            }
        }
        let usage = worker::spawn(env.clone(), tx.clone());
        let agents_visible = Arc::new(AtomicBool::new(servers_visible(state)));
        let agents = agents_poller(env, Arc::clone(&agents_visible), tx.clone())?;
        let worktrees_shared = Arc::new(WorktreesShared::default());
        let worktrees = worktrees_poller(
            env,
            Arc::clone(&agents_visible),
            Arc::clone(&worktrees_shared),
            tx.clone(),
        )?;
        let temps = match temps {
            Some(reader) => Some(temps_poller(
                reader,
                temps_wanted(state),
                Arc::clone(&interval_ms),
                tx.clone(),
            )?),
            None => None,
        };
        Ok(Collectors {
            system,
            github,
            probes,
            temps,
            usage,
            agents,
            agents_visible,
            worktrees,
            worktrees_shared,
            interval_ms,
            wants_processes: wants,
        })
    }

    pub fn set_wants_processes(&self, wants: bool) {
        self.wants_processes.store(wants, Ordering::Relaxed);
    }

    /// Polls at once when servers and worktrees come on screen.
    pub fn set_agents_visible(&self, visible: bool) {
        let was = self.agents_visible.swap(visible, Ordering::Relaxed);
        if !visible {
            self.worktrees_shared.cancel.store(true, Ordering::Relaxed);
        }
        if visible && !was {
            self.agents.wake();
            self.worktrees.wake();
        }
    }

    /// Where the worktrees poller starts looking on its next run.
    pub fn set_worktree_seeds(&self, seeds: Vec<PathBuf>) {
        *self
            .worktrees_shared
            .seeds
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = seeds;
    }

    /// Polls at once, so a stopped server leaves the list without waiting out the interval.
    pub fn agents_now(&self) {
        self.agents.wake();
    }

    /// Lists the worktrees again at once, so a removed one leaves the box.
    pub fn worktrees_now(&self) {
        self.worktrees.wake();
    }

    /// A new tab samples at once, so the process list shows up without waiting a whole interval.
    pub fn tab_changed(&self) {
        self.system.wake();
    }

    /// Probes a tool its logs show active since its last probe, if that was a minute ago or more.
    pub fn usage_arrived(&self, usage: &UsageSnapshot, now: f64) {
        for probe in &self.probes {
            let last_activity = usage.last_activity.get(&probe.tool).copied().unwrap_or(0.0);
            probe.shared.last_activity.set(last_activity);
            let last_probe_at = probe.shared.last_probe_at.get();
            if last_activity > last_probe_at && now - last_probe_at >= ACTIVE_PROBE_MS {
                probe.poller.wake();
            }
        }
    }

    /// After the config changed: probes a tool ticked again at once, and restarts the temperature
    /// reads when their switch or the interval changed.
    pub fn config_changed(&self, before: &Config, state: &mut State) {
        let now = &state.config;
        for probe in &self.probes {
            let unticked = now.unticked_tools.contains(&probe.tool);
            probe.shared.unticked.store(unticked, Ordering::Relaxed);
            if before.unticked_tools.contains(&probe.tool) && !unticked {
                probe.poller.wake();
            }
        }
        self.interval_ms
            .store(now.interval_ms.ms(), Ordering::Relaxed);
        if now.temps != before.temps || now.interval_ms != before.interval_ms {
            self.sync_temps(state);
        }
    }

    /// Drops the reading shown and starts afresh when temperatures are shown.
    fn sync_temps(&self, state: &mut State) {
        state.temps = None;
        let Some(temps) = &self.temps else {
            return;
        };
        temps.shared.generation.fetch_add(1, Ordering::Relaxed);
        let wanted = temps_wanted(state);
        temps.shared.enabled.store(wanted, Ordering::Relaxed);
        if wanted {
            temps.poller.wake();
        }
    }

    /// Stops every thread. A probe or fetch under way is left to end on its own.
    pub fn stop(self) {
        self.system.stop();
        self.github.stop();
        for probe in self.probes {
            probe.poller.stop();
        }
        if let Some(temps) = self.temps {
            temps.poller.stop();
        }
        self.usage.stop();
        self.agents.stop();
        self.worktrees.stop();
    }
}

pub fn temps_wanted(state: &State) -> bool {
    shows_temps(state) && state.temps_readable
}

fn system_poller(
    interval_ms: Arc<AtomicU64>,
    wants: Arc<AtomicBool>,
    tx: Sender<Event>,
) -> io::Result<Poller> {
    let mut sampler = SystemSampler::default();
    let mut lister = procs::ProcessLister::new();
    Poller::spawn(
        "system",
        move || Duration::from_millis(interval_ms.load(Ordering::Relaxed)),
        move || {
            let sample = sampler.sample();
            let processes = wants
                .load(Ordering::Relaxed)
                .then(|| lister.list().unwrap_or_default());
            let _ = tx.send(Event::System(Box::new(sample)));
            if let Some(processes) = processes {
                let _ = tx.send(Event::Processes(processes));
            }
            Ok(())
        },
    )
}

fn agents_poller(env: &Env, visible: Arc<AtomicBool>, tx: Sender<Event>) -> io::Result<Poller> {
    let mut collector = AgentsCollector::new(env.clone(), Box::new(LiveProcesses));
    let paced = Arc::clone(&visible);
    Poller::spawn(
        "agents",
        move || agents_delay(paced.load(Ordering::Relaxed)),
        move || {
            let _ = tx.send(Event::Agents(collector.run(now_ms())));
            Ok(())
        },
    )
}

/// Hidden, a run only reads what the cache remembers, so sizes show before the tab is first
/// opened; shown, it asks git and may walk one worktree.
fn worktrees_poller(
    env: &Env,
    visible: Arc<AtomicBool>,
    shared: Arc<WorktreesShared>,
    tx: Sender<Event>,
) -> io::Result<Poller> {
    let mut collector = WorktreesCollector::new(env.clone());
    let paced = Arc::clone(&visible);
    let mut lowered = false;
    Poller::spawn(
        "worktrees",
        move || worktrees_delay(paced.load(Ordering::Relaxed)),
        move || {
            if !lowered {
                lower_thread_priority();
                lowered = true;
            }
            let shown = visible.load(Ordering::Relaxed);
            shared.cancel.store(!shown, Ordering::Relaxed);
            let list = if shown {
                let seeds = shared
                    .seeds
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                collector.run(&seeds, now_ms(), &shared.cancel)
            } else {
                collector.cached()
            };
            let _ = tx.send(Event::Worktrees(list));
            Ok(())
        },
    )
}

/// Background QoS also lowers the thread's disk priority, so a walk never competes with the
/// user's own work.
#[cfg(target_os = "macos")]
fn lower_thread_priority() {
    // SAFETY: sets the calling thread's own QoS class; no pointers are passed.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0);
    }
}

#[cfg(not(target_os = "macos"))]
fn lower_thread_priority() {}

/// A fetched calendar is shown even when saving it fails; the failure is shown too and counts
/// against the poller.
fn github_poller(env: &Env, tx: Sender<Event>) -> io::Result<Poller> {
    let dir = cache_dir(env);
    Poller::spawn(
        "github",
        || GITHUB_EVERY,
        move || {
            let calendar = fetch_calendar().inspect_err(|error| {
                let _ = tx.send(Event::Github(Err(error.clone())));
            })?;
            let cached = CachedCalendar {
                at: now_ms(),
                calendar,
            };
            let saved = save_calendar_cache(&dir, &cached);
            let _ = tx.send(Event::Github(Ok(cached.calendar)));
            saved.inspect_err(|error| {
                let _ = tx.send(Event::Github(Err(error.clone())));
            })
        },
    )
}

fn limit_probe(
    tool: ToolId,
    env: &Env,
    state: &State,
    tx: Sender<Event>,
) -> io::Result<Option<Probe>> {
    let Some(spec) = provider_for(tool).limits else {
        return Ok(None);
    };
    let shared = Arc::new(ProbeShared::default());
    let unticked = state.config.unticked_tools.contains(&tool);
    shared.unticked.store(unticked, Ordering::Relaxed);
    let paced = Arc::clone(&shared);
    let delay = move || {
        let limits = paced.limits.lock().unwrap_or_else(PoisonError::into_inner);
        probe_delay(
            spec.pace,
            paced.last_activity.get(),
            paced.last_probe_at.get(),
            limits.as_ref(),
            now_ms(),
        )
    };
    let running = Arc::clone(&shared);
    let env = env.clone();
    let run = move || {
        if running.unticked.load(Ordering::Relaxed) {
            return Ok(());
        }
        running.last_probe_at.set(now_ms());
        let read = (spec.probe)(&env);
        if let Ok(limits) = &read {
            *running
                .limits
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(limits.clone());
        }
        let failed = read.as_ref().err().cloned();
        let _ = tx.send(Event::Limits(tool, read));
        failed.map_or(Ok(()), Err)
    };
    let poller = Poller::spawn(&format!("limits-{}", tool.as_str()), delay, run)?;
    Ok(Some(Probe {
        tool,
        poller,
        shared,
    }))
}

fn temps_poller(
    mut reader: TempsReader,
    enabled: bool,
    interval_ms: Arc<AtomicU64>,
    tx: Sender<Event>,
) -> io::Result<TempsPoller> {
    let shared = Arc::new(TempsShared::default());
    shared.enabled.store(enabled, Ordering::Relaxed);
    let paced = Arc::clone(&shared);
    let delay = move || {
        if paced.enabled.load(Ordering::Relaxed) {
            Duration::from_millis(interval_ms.load(Ordering::Relaxed))
        } else {
            UNTIL_WOKEN
        }
    };
    let reading = Arc::clone(&shared);
    let run = move || {
        if !reading.enabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        let generation = reading.generation.load(Ordering::Relaxed);
        let temps = reader.read();
        let current = reading.generation.load(Ordering::Relaxed) == generation;
        if current && reading.enabled.load(Ordering::Relaxed) {
            let _ = tx.send(Event::Temps(temps));
        }
        Ok(())
    };
    let poller = Poller::spawn("temps", delay, run)?;
    Ok(TempsPoller { poller, shared })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::LimitWindow;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn resetting(at: &[Option<f64>]) -> Limits {
        Limits {
            windows: at
                .iter()
                .map(|resets_at| LimitWindow {
                    id: "w".to_string(),
                    label: "w".to_string(),
                    used_percent: 10.0,
                    resets_at: *resets_at,
                })
                .collect(),
            ..Limits::default()
        }
    }

    #[test]
    fn probes_pace_as_app_ts_does() {
        let now = 1_000_000.0;
        let activity = Pace::Activity;
        assert_eq!(probe_delay(activity, 0.0, 0.0, None, now), ms(600_000));
        assert_eq!(probe_delay(activity, 5.0, 4.0, None, now), ms(60_000));
        assert_eq!(probe_delay(activity, f64::NAN, 4.0, None, now), ms(600_000));
        let codex = Pace::Every(ms(60_000));
        assert_eq!(probe_delay(codex, 0.0, 0.0, None, now), ms(60_000));
        let soon = resetting(&[Some(now + 20_000.0), None, Some(now + 90_000.0)]);
        assert_eq!(probe_delay(codex, 0.0, 0.0, Some(&soon), now), ms(25_000));
        let past = resetting(&[Some(now - 1.0), Some(f64::NAN)]);
        assert_eq!(probe_delay(codex, 0.0, 0.0, Some(&past), now), ms(60_000));
        let now_resetting = resetting(&[Some(now + 0.5)]);
        let floor = probe_delay(codex, 0.0, 0.0, Some(&now_resetting), now);
        assert_eq!(floor, duration_ms(5_000.5));
        let copilot = Pace::Every(ms(600_000));
        let late = resetting(&[Some(now + 3_600_000.0)]);
        assert_eq!(
            probe_delay(copilot, 0.0, 0.0, Some(&late), now),
            ms(600_000)
        );
    }

    #[test]
    fn processes_servers_and_worktrees_poll_while_a_box_shows_them() {
        let mut state = crate::state::fixture_state();
        assert!(wants_processes(&state) && servers_visible(&state));
        crate::state::toggle_box(&mut state, "proc");
        crate::state::toggle_box(&mut state, SERVERS_BOX);
        assert!(!wants_processes(&state) && !servers_visible(&state));
        state.tab = 1;
        assert!(wants_processes(&state) && !servers_visible(&state));
        state.tab = 2;
        assert!(!wants_processes(&state) && servers_visible(&state));
    }

    #[test]
    fn worktrees_poll_each_minute_on_the_tab_and_wait_elsewhere() {
        assert_eq!(worktrees_delay(true), ms(60_000));
        assert_eq!(worktrees_delay(false), Duration::MAX);
    }

    #[test]
    fn the_clock_ticks_50_ms_past_each_minute() {
        assert_eq!(clock_delay(1_796_841_720_000.0), ms(60_050));
        assert_eq!(clock_delay(1_796_841_779_990.0), ms(60));
        assert_eq!(clock_delay(1_796_841_780_049.0), ms(60_001));
    }
}
