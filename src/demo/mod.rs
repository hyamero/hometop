//! `hometop --demo`: the real dashboard on made-up data, for screenshots and for trying it out.
//! A feed thread stands in for the collectors and sends the same events they do, every figure a
//! function of the seconds since the demo started, so two runs look the same. Nothing is read
//! from the machine, and every action is inert.

mod agents;
mod machine;
mod noise;
mod usage;

use std::io;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::actions::run::{Runner, TerminalCopy};
use crate::actions::{Job, Request};
use crate::app::now_ms;
use crate::collectors::agents::servers::Own;
use crate::collectors::agents::stop::Stopper;
use crate::config::default_config;
use crate::core::greeting::Owner;
use crate::core::procinfo::FakeProcesses;
use crate::core::signal::{Signal, Signaller, Target};
use crate::core::types::ToolId;
use crate::event::Event;
use crate::state::{
    Github, HISTORY_LENGTH, LimitsState, State, initial_state, record_agents, record_processes,
    record_system, record_temps, record_worktrees,
};

/// The made-up account the dashboard greets.
pub const ACCOUNT: &str = "octo";
pub const HOME: &str = "/Users/octo";

/// The demo's wallpaper, whatever the owner's config picks.
pub const SCENE: &str = "lava-forge";

const TICK: Duration = Duration::from_secs(1);
const AGENTS_EVERY: i64 = 2;
const LIMITS_EVERY: i64 = 10;
const WORKTREES_EVERY: i64 = 60;

/// The dashboard as it opens in the demo: default settings but the lava forge, every tool
/// found, and two minutes of history already drawn. `name` is `HOMETOP_NAME`, which still names the owner.
pub fn state(origin: f64, name: Option<String>) -> State {
    let owner = Owner {
        override_name: name,
        account: ACCOUNT.to_string(),
    };
    let mut config = default_config();
    config.wallpaper.scene = SCENE.to_string();
    let mut state = initial_state(origin, owner, config);
    state.detected = ToolId::ALL.to_vec();
    state.temps_readable = true;
    state.os_name = "mac";
    state.jumps_to_terminals = true;
    state.agents.home = HOME.to_string();
    for k in 1 - HISTORY_LENGTH as i64..=0 {
        record_system(&mut state, machine::system(origin, k));
        record_temps(&mut state, Some(machine::temps(k)));
        record_processes(&mut state, machine::processes(k));
    }
    for (tool, limits) in usage::limits(origin, 0.0) {
        let entry = LimitsState {
            value: Some(limits),
            error: None,
            at: origin,
        };
        state.limits.insert(tool, entry);
    }
    state.usage = Some(usage::usage(origin, 0.0));
    state.github = Github {
        calendar: Some(usage::calendar(origin)),
        at: origin,
        error: None,
    };
    record_agents(&mut state, agents::snapshot(origin, 0.0));
    record_worktrees(&mut state, agents::worktrees(origin));
    state
}

/// What the feed sends at second `k`.
pub fn events(origin: f64, k: i64) -> Vec<Event> {
    let t = k as f64;
    let mut events = vec![
        Event::System(Box::new(machine::system(origin, k))),
        Event::Temps(Some(machine::temps(k))),
        Event::Processes(machine::processes(k)),
    ];
    if k % AGENTS_EVERY == 0 {
        events.push(Event::Agents(agents::snapshot(origin, t)));
    }
    if k % LIMITS_EVERY == 0 {
        for (tool, limits) in usage::limits(origin, t) {
            events.push(Event::Limits(tool, Ok(limits)));
        }
        events.push(Event::Usage(usage::usage(origin, t)));
    }
    if k % WORKTREES_EVERY == 0 {
        events.push(Event::Worktrees(agents::worktrees(origin)));
    }
    events
}

/// Starts the feed: each second's events until the app stops listening. The second is read off
/// the wall clock, which goes on while the machine sleeps, unlike `Instant` on macOS.
pub fn spawn(origin: f64, tx: Sender<Event>) -> io::Result<()> {
    std::thread::Builder::new()
        .name("demo".to_string())
        .spawn(move || {
            let mut last = 0;
            loop {
                std::thread::sleep(TICK - Duration::from_millis(now_ms() as u64 % 1000));
                let k = ((now_ms() - origin) / 1000.0).floor() as i64;
                if k <= last {
                    continue;
                }
                last = k;
                for event in events(origin, k) {
                    if tx.send(event).is_err() {
                        return;
                    }
                }
            }
        })?;
    Ok(())
}

const INERT: &str = "nothing happens in the demo";

/// Takes every signal and sends none.
pub struct InertSignaller;

impl Signaller for InertSignaller {
    fn send(&self, _target: &Target, _signal: Signal) -> Result<(), String> {
        Err(INERT.to_string())
    }
}

/// A stopper that finds the demo's servers where it looks and signals nothing.
pub fn stopper(origin: f64) -> Stopper {
    let own = Own::current();
    let procs = FakeProcesses {
        procs: agents::server_processes(origin, own.uid),
        ..FakeProcesses::default()
    };
    Stopper::new(Box::new(procs), Box::new(InertSignaller), HOME.into(), own)
}

/// Answers every job with what it would have done, and does none of it.
pub struct InertRunner;

impl Runner for InertRunner {
    fn terminal_copy(&self, _job: &Job) -> Option<TerminalCopy> {
        None
    }

    fn run(&self, job: &Job) -> Result<String, String> {
        let would = match job.request {
            Request::Jump { .. } => "jump to its terminal",
            Request::Open { .. } => "open its folder",
            Request::Copy { .. } => "copy its path",
            Request::Remove { .. } => "remove it",
        };
        Err(format!("demo · would {would}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::local_day;

    const ORIGIN: f64 = 1_796_841_720_000.0;

    #[test]
    fn two_runs_look_the_same() {
        let (a, b) = (state(ORIGIN, None), state(ORIGIN, None));
        assert_eq!(a.system, b.system);
        assert_eq!(a.processes, b.processes);
        assert_eq!(a.agents.snapshot, b.agents.snapshot);
        assert_eq!(a.worktrees, b.worktrees);
        assert_eq!(a.github, b.github);
        let describe = |events: Vec<Event>| {
            events
                .into_iter()
                .map(|event| match event {
                    Event::Usage(usage) => format!("{:?}", usage.entries),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(describe(events(ORIGIN, 30)), describe(events(ORIGIN, 30)));
    }

    #[test]
    fn every_panel_has_data() {
        let state = state(ORIGIN, None);
        assert_eq!(state.cpu_history.len(), HISTORY_LENGTH);
        assert!(state.temps.is_some() && !state.processes.is_empty());
        assert_eq!(state.limits.len(), 3);
        let usage = state.usage.as_ref().expect("usage");
        assert!(
            usage
                .entries
                .iter()
                .any(|entry| entry.day == local_day(ORIGIN))
        );
        assert!(state.github.calendar.is_some());
        let snapshot = state.agents.snapshot.as_ref().expect("agents");
        assert!(snapshot.sessions.len() >= 6 && !snapshot.finished_today.is_empty());
        assert!(!snapshot.servers.is_empty() && !state.worktrees.is_empty());
    }

    #[test]
    fn the_demo_plays_a_built_in_reel_other_than_the_default() {
        let scene = state(ORIGIN, None).config.wallpaper.scene;
        assert_eq!(scene, SCENE);
        assert_ne!(scene, default_config().wallpaper.scene);
        assert!(
            crate::wallpaper::reels::REELS
                .iter()
                .any(|reel| reel.id == scene)
        );
    }

    #[test]
    fn hometop_name_still_names_the_owner() {
        let named = state(ORIGIN, Some("Robin".to_string()));
        assert_eq!(named.owner.override_name.as_deref(), Some("Robin"));
        assert_eq!(named.owner.account, ACCOUNT);
    }

    #[test]
    fn the_feed_sends_agents_limits_and_worktrees_on_their_beat() {
        let kinds = |k| {
            events(ORIGIN, k)
                .iter()
                .map(|event| {
                    format!("{event:?}")
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(1), ["System", "Temps", "Processes"]);
        assert!(kinds(2).contains(&"Agents".to_string()));
        assert!(kinds(10).contains(&"Limits".to_string()));
        assert!(kinds(60).contains(&"Worktrees".to_string()));
    }

    #[test]
    fn no_name_from_the_owners_world() {
        let state = state(ORIGIN, None);
        let text = format!(
            "{:?}{:?}{:?}{:?}",
            state.agents.snapshot, state.worktrees, state.processes, state.github
        )
        .to_lowercase();
        assert!(!text.contains("referenta"));
        assert!(!text.contains("hometop"));
    }

    #[test]
    fn the_signaller_and_runner_refuse_everything() {
        let sent = InertSignaller.send(&Target::Pid(std::process::id()), Signal::Kill);
        assert_eq!(sent, Err(INERT.to_string()));
        let about = crate::state::Selected::Session("claude:7f3a".to_string());
        for request in [
            Request::Jump { pid: 39001 },
            Request::Open {
                path: HOME.to_string(),
            },
            Request::Copy {
                path: HOME.to_string(),
            },
            Request::Remove {
                repo_root: HOME.to_string(),
                path: HOME.to_string(),
            },
        ] {
            let job = Job {
                about: about.clone(),
                request,
            };
            assert!(InertRunner.terminal_copy(&job).is_none());
            let said = InertRunner.run(&job).expect_err("an inert job");
            assert!(said.starts_with("demo · would "), "{said}");
        }
    }
}
