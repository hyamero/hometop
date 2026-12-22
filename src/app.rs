//! The running dashboard: one main thread that owns the state and draws, fed by the input, signal
//! and collector threads over one channel. It sleeps in `recv_timeout` until an event or the next
//! due tick (the clock's minute, a moving wallpaper's frame), so an idle dashboard without a
//! wallpaper wakes only for the system sample, every 1, 2 or 5 seconds as the interval setting
//! says, and for the clock's minute.

mod collectors;
mod terminal;

use std::io::{self, BufWriter, Stdout, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::event::{Event as Input, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::actions::run::{LiveRunner, Runner};
use crate::actions::{Job, Request, disarm_remove, record_action};
use crate::collectors::agents::servers::Own;
use crate::collectors::agents::stop::{StopRequest, Stopper};
use crate::collectors::github::load_calendar_cache;
use crate::collectors::system;
use crate::collectors::temps::TempsReader;
use crate::config::{Config, config_path, load_config, save_config, wallpapers_dir};
use crate::core::greeting::Owner;
use crate::core::paths::{Env, cache_dir, current_env};
use crate::core::procinfo::LiveProcesses;
use crate::core::signal::LiveSignaller;
use crate::event::Event;
use crate::keys::{Key, from_crossterm, is_quit, matches_shortcut, pasted};
use crate::providers::detect_tools;
use crate::state::{
    AgentStep, Github, Indexing, LimitsState, MenuPage, State, disarm_stop, handle_key,
    initial_state, record_agents, record_processes, record_stop, record_system, record_temps,
    record_worktrees, select_agent, worktree_seeds,
};
use crate::ui::render::{ColorDepth, Renderer, color_depth};
use crate::view::wallpaper::{delay_ms, is_idle};
use crate::view::{Drawn, Ui};
use crate::wallpaper::custom::Library;

use collectors::{
    Collectors, agents_visible, clock_delay, servers_visible, temps_wanted, wants_processes,
};
#[cfg(unix)]
use terminal::{SignalAction, Stop};

/// `Date.now()`: whole epoch milliseconds, which scene time and the clock are measured in.
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_millis() as f64)
}

/// When the next wallpaper tick is due, measured from this one; `None` when no wallpaper moves or
/// the menu is open. A wallpaper that changes in steps is due at its next, `step_ms` away.
/// `setTimeout` waits whole milliseconds, so a delay rounds up.
pub fn next_deadline(
    now: Instant,
    wallpaper_shown: bool,
    menu_open: bool,
    idle_ms: u64,
    step_ms: Option<f64>,
) -> Option<Instant> {
    if !wallpaper_shown || menu_open {
        return None;
    }
    let delay = delay_ms(idle_ms, step_ms).ceil();
    Some(now + Duration::from_millis(delay as u64))
}

fn is_move(event: &Event) -> bool {
    matches!(
        event,
        Event::Input(Input::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            ..
        }))
    )
}

/// Keeps only the last pointer move of a batch of events read together, in its place: the moves
/// before it would each draw a frame nobody sees.
pub fn coalesce_moves(batch: &mut Vec<Event>) {
    let Some(last) = batch.iter().rposition(is_move) else {
        return;
    };
    let mut index = 0;
    batch.retain(|event| {
        let keep = index == last || !is_move(event);
        index += 1;
        keep
    });
}

/// What an input asks of the loop beyond the dashboard itself.
#[derive(Debug, Default)]
pub struct Reaction {
    pub redraw: bool,
    pub quit: bool,
    pub suspend: bool,
    pub tab_changed: bool,
    pub options_opened: bool,
    /// The config before the input, when the input changed it.
    pub config_before: Option<Config>,
    pub stop: Option<StopRequest>,
    pub job: Option<Job>,
}

/// The state, the views and the frame, as the main thread keeps them, with the wallpaper's timer.
pub struct Dashboard {
    pub state: State,
    pub ui: Ui,
    pub buf: Buffer,
    pub pointer: Option<(u16, u16)>,
    pub drawn: Drawn,
    dirty: bool,
    input_at: Instant,
    wallpaper_due: Option<Instant>,
}

impl Dashboard {
    pub fn new(state: State, columns: u16, rows: u16, now: Instant) -> Dashboard {
        Dashboard {
            state,
            ui: Ui::default(),
            buf: Buffer::empty(Rect::new(0, 0, columns, rows)),
            pointer: None,
            drawn: Drawn::default(),
            dirty: true,
            input_at: now,
            wallpaper_due: None,
        }
    }

    pub fn wallpaper_due(&self) -> Option<Instant> {
        self.wallpaper_due
    }

    fn idle_ms(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.input_at).as_millis() as u64
    }

    /// For a state change a wallpaper tick doesn't make (data, the clock): the kept frame goes, so
    /// the next draw is a full one at the current time.
    pub fn changed(&mut self) {
        self.ui.invalidate_still();
        self.state.now = now_ms();
        self.dirty = true;
    }

    pub fn resize(&mut self, columns: u16, rows: u16) {
        self.buf = Buffer::empty(Rect::new(0, 0, columns, rows));
        self.dirty = true;
    }

    pub fn input(&mut self, input: &Input, now: Instant) -> Reaction {
        let reaction = match input {
            Input::Key(event) => match from_crossterm(event) {
                Some(key) => self.key(&key, now),
                None => Reaction::default(),
            },
            Input::Paste(text) => self.key(&pasted(text), now),
            Input::Mouse(mouse) => self.mouse(mouse, now),
            Input::Resize(columns, rows) => {
                self.resize(*columns, *rows);
                Reaction::default()
            }
            Input::FocusGained | Input::FocusLost => Reaction::default(),
        };
        self.dirty |= reaction.redraw;
        reaction
    }

    /// Before anything else, for every key, paste and mouse report: the kept frame is stale, and
    /// input after an idle spell brings the wallpaper back to speed at once.
    fn touched(&mut self, now: Instant) {
        self.ui.invalidate_still();
        let was_idle = is_idle(self.idle_ms(now));
        self.input_at = now;
        if was_idle {
            self.wallpaper_due = Some(now);
        }
    }

    fn key(&mut self, key: &Key, now: Instant) -> Reaction {
        self.touched(now);
        if is_quit(key) {
            return Reaction {
                quit: true,
                ..Reaction::default()
            };
        }
        let mut reaction = self.handled(|state, _| handle_key(state, key));
        reaction.stop = self.state.agents.stop_request.take();
        reaction.job = self.state.agents.job.take();
        reaction.suspend =
            terminal::SUSPENDS && !reaction.redraw && matches_shortcut(key, "ctrl+z");
        reaction
    }

    /// tui's `point`: every report moves the pointer; a press of any button clicks, a move draws
    /// where the pointer matters, and the rest only move the pointer.
    fn mouse(&mut self, mouse: &MouseEvent, now: Instant) -> Reaction {
        let (x, y) = (mouse.column, mouse.row);
        let from = self.pointer.replace((x, y));
        self.touched(now);
        match mouse.kind {
            MouseEventKind::Down(_) => self.handled(|state, ui| {
                disarm_stop(state) | disarm_remove(state) | ui.click(x, y, state)
            }),
            MouseEventKind::ScrollUp => self.wheel(AgentStep::Up),
            MouseEventKind::ScrollDown => self.wheel(AgentStep::Down),
            MouseEventKind::Moved => Reaction {
                redraw: self.ui.pointer_matters(from) || self.ui.pointer_matters(Some((x, y))),
                ..Reaction::default()
            },
            _ => Reaction::default(),
        }
    }

    fn wheel(&mut self, step: AgentStep) -> Reaction {
        let on_agents = agents_visible(&self.state) && self.state.menu.is_none();
        self.handled(|state, _| {
            disarm_stop(state) | disarm_remove(state) | (on_agents && select_agent(state, step))
        })
    }

    /// Runs `change` and reports what it changed that the loop acts on.
    fn handled(&mut self, change: impl FnOnce(&mut State, &mut Ui) -> bool) -> Reaction {
        let tab = self.state.tab;
        let page = self.state.menu.as_ref().map(|menu| menu.page);
        let config = self.state.config.clone();
        let redraw = change(&mut self.state, &mut self.ui);
        let options = self.state.menu.as_ref().map(|menu| menu.page) == Some(MenuPage::Options);
        Reaction {
            redraw,
            quit: self.state.quitting,
            suspend: false,
            tab_changed: self.state.tab != tab,
            options_opened: options && page != Some(MenuPage::Options),
            config_before: (self.state.config != config).then_some(config),
            stop: None,
            job: None,
        }
    }

    /// A frame where only the wallpaper moves, and the next tick armed from now with busy read
    /// before this one draws.
    fn tick(&mut self, now: Instant) {
        if self.wallpaper_due.is_none_or(|due| due > now) {
            return;
        }
        let shown = self.drawn.animating;
        if shown {
            self.state.now = now_ms();
            self.ui.request_wallpaper_frame();
            self.dirty = true;
        }
        let menu = self.state.menu.is_some();
        let step = self.drawn.step_ms;
        self.wallpaper_due = next_deadline(now, shown, menu, self.idle_ms(now), step);
    }

    /// Draws the frame. A wallpaper that stopped moving stops the timer; one that starts arms it,
    /// and one that changes in steps arms it for the step this frame says is next.
    pub fn draw(&mut self) {
        self.drawn = self.ui.draw(&mut self.buf, &mut self.state, self.pointer);
        self.dirty = false;
        if !self.drawn.animating {
            self.wallpaper_due = None;
        } else if self.wallpaper_due.is_none() || self.drawn.step_ms.is_some() {
            let now = Instant::now();
            let menu = self.state.menu.is_some();
            let step = self.drawn.step_ms;
            self.wallpaper_due = next_deadline(now, true, menu, self.idle_ms(now), step);
        }
    }
}

fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// What a turn of the loop ends with.
#[derive(Debug)]
enum Turn {
    Continue,
    /// Leave the loop and exit with this status.
    Quit(u8),
}

struct App {
    /// Where settings are saved; `None` keeps them for this run only.
    settings: Option<PathBuf>,
    /// Where wallpaper scripts are looked for; `None` looks nowhere.
    wallpapers: Option<PathBuf>,
    dashboard: Dashboard,
    renderer: Renderer,
    out: BufWriter<Stdout>,
    library: Library,
    collectors: Option<Collectors>,
    clock_due: Instant,
    stopper: Stopper,
    runner: Arc<dyn Runner>,
    /// For the action jobs' threads to report back on.
    events: Sender<Event>,
}

impl App {
    fn paint(&mut self) -> io::Result<()> {
        self.dashboard.draw();
        self.out
            .write_all(self.renderer.render(&self.dashboard.buf))?;
        self.out.flush()?;
        if let Some(collectors) = &self.collectors {
            let state = &self.dashboard.state;
            collectors.set_wants_processes(wants_processes(state));
            collectors.set_agents_visible(servers_visible(state));
        }
        Ok(())
    }

    /// The scripts in the wallpapers folder, run on this thread since a Luau VM can't leave it.
    fn scan_wallpapers(&mut self) {
        let Some(dir) = &self.wallpapers else {
            return;
        };
        let scenes = self.library.scan(dir);
        let dashboard = &mut self.dashboard;
        dashboard.ui.set_custom_scenes(&mut dashboard.state, scenes);
        dashboard.changed();
    }

    fn handle(&mut self, event: Event) -> io::Result<Turn> {
        let state = &mut self.dashboard.state;
        match event {
            Event::Input(input) => return self.react(&input),
            Event::InputLost(why) => {
                return Err(io::Error::other(format!("can't read the terminal: {why}")));
            }
            #[cfg(unix)]
            Event::Signal(signal) => match terminal::action_for(signal) {
                SignalAction::Exit(status) => return Ok(Turn::Quit(status)),
                SignalAction::Stop(whom) => self.suspend(whom)?,
                SignalAction::Resume => {
                    terminal::retake(&mut self.out)?;
                    self.redraw_all()?;
                }
            },
            Event::System(sample) => record_system(state, *sample),
            Event::Processes(processes) => record_processes(state, processes),
            Event::Temps(reading) => {
                if !temps_wanted(state) {
                    return Ok(Turn::Continue);
                }
                record_temps(state, reading);
            }
            Event::Limits(tool, read) => {
                let at = now_ms();
                let entry = match read {
                    Ok(limits) => LimitsState {
                        value: Some(limits),
                        error: None,
                        at,
                    },
                    Err(error) => LimitsState {
                        value: state
                            .limits
                            .get(&tool)
                            .and_then(|entry| entry.value.clone()),
                        error: Some(error),
                        at,
                    },
                };
                state.limits.insert(tool, entry);
            }
            Event::UsageProgress { done, total } => state.indexing = Some(Indexing { done, total }),
            Event::Usage(usage) => {
                if !usage.entries.is_empty() {
                    state.usage_error = None;
                }
                state.indexing = None;
                if let Some(collectors) = &self.collectors {
                    collectors.usage_arrived(&usage, now_ms());
                }
                state.usage = Some(usage);
            }
            Event::UsageError(message) => {
                state.usage_error = Some(message);
                state.indexing = None;
            }
            Event::Github(Ok(calendar)) => {
                state.github = Github {
                    calendar: Some(calendar),
                    at: now_ms(),
                    error: None,
                };
            }
            Event::Github(Err(error)) => state.github.error = Some(error),
            Event::Agents(snapshot) => {
                if let Some(collectors) = &self.collectors {
                    collectors.set_worktree_seeds(worktree_seeds(&snapshot));
                }
                record_agents(state, snapshot);
            }
            Event::Worktrees(list) => record_worktrees(state, list),
            Event::Acted { job, result } => {
                let removed = matches!(job.request, Request::Remove { .. }) && result.is_ok();
                record_action(state, job, result);
                if removed && let Some(collectors) = &self.collectors {
                    collectors.worktrees_now();
                }
            }
        }
        self.dashboard.changed();
        Ok(Turn::Continue)
    }

    fn react(&mut self, input: &Input) -> io::Result<Turn> {
        // A terminal may cut or reflow lines while it is another size, even if it ends up back at
        // the size last drawn.
        if let Input::Resize(..) = input {
            self.renderer.invalidate();
        }
        self.dashboard.state.now = now_ms();
        let reaction = self.dashboard.input(input, Instant::now());
        if reaction.quit {
            return Ok(Turn::Quit(0));
        }
        #[cfg(unix)]
        if reaction.suspend {
            self.suspend(Stop::Group)?;
        }
        let state = &mut self.dashboard.state;
        if let Some(collectors) = &self.collectors {
            if reaction.tab_changed {
                collectors.set_wants_processes(wants_processes(state));
                collectors.tab_changed();
            }
            if let Some(before) = &reaction.config_before {
                collectors.config_changed(before, state);
            }
        }
        if reaction.config_before.is_some()
            && let Some(settings) = &self.settings
        {
            // An unwritable config directory only costs the settings their persistence.
            let _ = save_config(settings, &state.config);
        }
        if reaction.options_opened {
            self.scan_wallpapers();
        }
        if let Some(request) = reaction.stop {
            self.stop_server(&request);
        }
        if let Some(job) = reaction.job {
            self.start_job(job);
        }
        Ok(Turn::Continue)
    }

    /// Runs `job` on its own thread, as opening, jumping and removing all wait on other programs.
    fn start_job(&mut self, job: Job) {
        if let Some(copy) = self.runner.terminal_copy(&job) {
            let written = self
                .out
                .write_all(copy.escape.as_bytes())
                .and_then(|()| self.out.flush());
            if let Some(said) = copy.done {
                let result = written
                    .map(|()| said)
                    .map_err(|_| "couldn't copy it".to_string());
                record_action(&mut self.dashboard.state, job, result);
                self.dashboard.changed();
                return;
            }
        }
        let events = self.events.clone();
        let runner = Arc::clone(&self.runner);
        let filed = job.clone();
        let spawned = std::thread::Builder::new()
            .name("action".to_string())
            .spawn(move || {
                let result = runner.run(&job);
                let _ = events.send(Event::Acted { job, result });
            });
        if spawned.is_err() {
            record_action(
                &mut self.dashboard.state,
                filed,
                Err("couldn't start it".into()),
            );
        }
    }

    fn stop_server(&mut self, request: &StopRequest) {
        let agent_pids = self
            .dashboard
            .state
            .agents
            .snapshot
            .iter()
            .flat_map(|snapshot| &snapshot.sessions)
            .map(|session| session.pid)
            .filter(|pid| *pid != 0)
            .collect();
        let outcome = self.stopper.stop(request, &agent_pids, now_ms());
        record_stop(&mut self.dashboard.state, outcome);
        self.dashboard.changed();
        if let Some(collectors) = &self.collectors {
            collectors.agents_now();
        }
    }

    /// The terminal back to the shell until the process is continued.
    #[cfg(unix)]
    fn suspend(&mut self, whom: Stop) -> io::Result<()> {
        terminal::suspend(&mut self.out, whom)?;
        self.redraw_all()
    }

    /// The whole screen drawn again at whatever size the terminal has now, as something else may
    /// have drawn on it.
    #[cfg(unix)]
    fn redraw_all(&mut self) -> io::Result<()> {
        let (columns, rows) = crossterm::terminal::size()?;
        if self.dashboard.buf.area != Rect::new(0, 0, columns, rows) {
            self.dashboard.resize(columns, rows);
        }
        self.renderer.invalidate();
        self.dashboard.ui.invalidate_still();
        self.dashboard.dirty = true;
        Ok(())
    }

    /// Returns the status to exit with.
    fn run(&mut self, events: &Receiver<Event>) -> io::Result<u8> {
        loop {
            let due = earliest(self.dashboard.wallpaper_due(), Some(self.clock_due));
            let wait = due.map_or(Duration::MAX, |due| {
                due.saturating_duration_since(Instant::now())
            });
            let mut batch = Vec::new();
            match events.recv_timeout(wait) {
                Ok(event) => batch.push(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
            batch.extend(events.try_iter());
            coalesce_moves(&mut batch);
            for event in batch {
                if let Turn::Quit(status) = self.handle(event)? {
                    return Ok(status);
                }
            }
            let now = Instant::now();
            if self.clock_due <= now {
                self.dashboard.changed();
                self.clock_due = now + clock_delay(now_ms());
            }
            self.dashboard.tick(now);
            if self.dashboard.dirty {
                self.paint()?;
            }
        }
    }
}

fn env_var<'a>(env: &'a Env, name: &str) -> Option<&'a str> {
    env.vars.get(name).map(String::as_str)
}

/// Where the dashboard's data comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// This machine, through the collectors.
    Live,
    /// Made-up data, with every action inert: `--demo`.
    Demo,
}

/// What starts feeding the dashboard once its first frame is on screen.
enum Feed {
    Live {
        env: Env,
        temps: Option<TempsReader>,
    },
    Demo {
        origin: f64,
    },
}

/// The app's parts for `source`, with what will feed it.
struct Parts {
    state: State,
    settings: Option<PathBuf>,
    wallpapers: Option<PathBuf>,
    stopper: Stopper,
    runner: Arc<dyn Runner>,
    feed: Feed,
}

fn live_parts(env: Env) -> Parts {
    let settings = config_path(&env);
    let owner = Owner {
        override_name: env.vars.get("HOMETOP_NAME").cloned(),
        account: env.vars.get("USER").cloned().unwrap_or_default(),
    };
    let temps = TempsReader::new();
    let mut state = initial_state(now_ms(), owner, load_config(&settings));
    state.temps_readable = temps.is_some();
    state.os_name = system::OS_NAME;
    state.jumps_to_terminals = crate::actions::run::JUMPS_TO_TERMINALS;
    state.agents.home = env.home.to_string_lossy().into_owned();
    state.detected = detect_tools(&env);
    Parts {
        settings: Some(settings),
        wallpapers: Some(wallpapers_dir(&env)),
        stopper: Stopper::new(
            Box::new(LiveProcesses),
            Box::new(LiveSignaller),
            env.home.clone(),
            Own::current(),
        ),
        runner: Arc::new(LiveRunner {
            vars: env.vars.clone(),
            home: state.agents.home.clone(),
        }),
        state,
        feed: Feed::Live { env, temps },
    }
}

/// The demo reads nothing but `HOMETOP_NAME` and saves nothing.
fn demo_parts(env: &Env) -> Parts {
    let origin = now_ms();
    Parts {
        state: crate::demo::state(origin, env.vars.get("HOMETOP_NAME").cloned()),
        settings: None,
        wallpapers: None,
        stopper: crate::demo::stopper(origin),
        runner: Arc::new(crate::demo::InertRunner),
        feed: Feed::Demo { origin },
    }
}

/// Windows consoles (Windows Terminal, and conhost since Windows 10 1703) show 24-bit colour but
/// set neither `COLORTERM` nor `TERM`.
const UNNAMED_DEPTH: ColorDepth = if cfg!(windows) {
    ColorDepth::True
} else {
    ColorDepth::Ansi16
};

/// Runs the dashboard until it quits, with the terminal taken over and given back; returns the
/// status to exit with.
pub fn run(source: Source) -> io::Result<u8> {
    let env = current_env();
    let no_color = env_var(&env, "NO_COLOR").is_some_and(|value| !value.is_empty());
    let depth = color_depth(
        env_var(&env, "COLORTERM"),
        env_var(&env, "TERM"),
        no_color,
        UNNAMED_DEPTH,
    );
    let parts = match source {
        Source::Live => live_parts(env),
        Source::Demo => demo_parts(&env),
    };
    let (columns, rows) = crossterm::terminal::size()?;
    let mut out = BufWriter::with_capacity(64 * 1024, io::stdout());
    terminal::restore_on_panic();
    terminal::enter(&mut out)?;
    let (tx, events) = mpsc::channel();
    let now = Instant::now();
    let mut app = App {
        dashboard: Dashboard::new(parts.state, columns, rows, now),
        renderer: Renderer::new(depth),
        out,
        library: Library::default(),
        collectors: None,
        clock_due: now,
        stopper: parts.stopper,
        runner: parts.runner,
        settings: parts.settings,
        wallpapers: parts.wallpapers,
        events: tx.clone(),
    };
    let ran = start(&mut app, parts.feed, tx).and_then(|()| app.run(&events));
    if let Some(collectors) = app.collectors.take() {
        collectors.stop();
    }
    terminal::leave(&mut app.out);
    ran
}

/// The first frame, then what can wait until it is on screen: the cached calendar, the threads,
/// the clock and the wallpaper scripts; in the demo, its feed.
fn start(app: &mut App, feed: Feed, tx: mpsc::Sender<Event>) -> io::Result<()> {
    terminal::spawn_input(tx.clone())?;
    terminal::spawn_signals(tx.clone())?;
    app.paint()?;
    match feed {
        Feed::Live { env, temps } => {
            let state = &mut app.dashboard.state;
            if let Some(cached) = load_calendar_cache(&cache_dir(&env)) {
                state.github = Github {
                    calendar: Some(cached.calendar),
                    at: cached.at,
                    error: None,
                };
            }
            app.collectors = Some(Collectors::start(&env, state, temps, &tx)?);
        }
        Feed::Demo { origin } => crate::demo::spawn(origin, tx)?,
    }
    app.scan_wallpapers();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::{AgentsSnapshot, DevServer, LaunchedBy, StopTarget};
    use crate::core::procinfo::{Bind, FakeProcesses};
    use crate::core::signal::{RecordingSignaller, Signal, Target};
    use crate::state::{Selected, fixture_state};
    use crate::ui::screen::Screen;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    const MINUTE: u64 = 60_000;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_deadline_is_8fps_active_1fps_idle_and_none_without_a_wallpaper_or_behind_the_menu() {
        let now = Instant::now();
        let idle = 5 * MINUTE;
        for (case, wallpaper, menu_open, idle_for, step, expected) in [
            ("without a wallpaper", false, false, 0, None, None),
            ("active", true, false, 0, None, Some(now + ms(125))),
            (
                "just under idle",
                true,
                false,
                idle - 1,
                None,
                Some(now + ms(125)),
            ),
            ("idle", true, false, idle, None, Some(now + ms(1000))),
            ("while the menu is open", true, true, 0, None, None),
            (
                "at a reel's next step",
                true,
                false,
                0,
                Some(349.2),
                Some(now + ms(350)),
            ),
            (
                "a reel idle",
                true,
                false,
                idle,
                Some(450.0),
                Some(now + ms(1000)),
            ),
            (
                "a reel idle on a long hold",
                true,
                false,
                idle,
                Some(1600.0),
                Some(now + ms(1600)),
            ),
        ] {
            assert_eq!(
                next_deadline(now, wallpaper, menu_open, idle_for, step),
                expected,
                "{case}"
            );
        }
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Input {
        Input::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn moved(column: u16, row: u16) -> Event {
        Event::Input(mouse(MouseEventKind::Moved, column, row))
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Input {
        Input::Key(KeyEvent::new(code, modifiers))
    }

    fn describe(event: &Event) -> String {
        match event {
            Event::Input(Input::Mouse(mouse)) => {
                format!("{:?} {},{}", mouse.kind, mouse.column, mouse.row)
            }
            Event::Input(Input::Key(key)) => format!("{:?}", key.code),
            Event::UsageError(text) => text.clone(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn pointer_moves_coalesce() {
        let mut batch = vec![
            moved(1, 1),
            Event::Input(key(KeyCode::Char('a'), KeyModifiers::NONE)),
            moved(2, 2),
            Event::UsageError("data".to_string()),
            Event::Input(mouse(MouseEventKind::Drag(MouseButton::Left), 3, 3)),
            moved(4, 4),
            Event::Input(mouse(MouseEventKind::Down(MouseButton::Left), 5, 5)),
        ];
        coalesce_moves(&mut batch);
        let kept: Vec<String> = batch.iter().map(describe).collect();
        assert_eq!(
            kept,
            [
                "Char('a')",
                "data",
                "Drag(Left) 3,3",
                "Moved 4,4",
                "Down(Left) 5,5"
            ]
        );
        let mut alone = vec![moved(9, 9)];
        coalesce_moves(&mut alone);
        assert_eq!(alone.len(), 1);
    }

    fn open(state: State) -> Dashboard {
        sized(state, 80, 24)
    }

    /// Big enough for the Overview's wallpaper.
    fn sized(state: State, columns: u16, rows: u16) -> Dashboard {
        let mut dashboard = Dashboard::new(state, columns, rows, Instant::now());
        dashboard.draw();
        dashboard
    }

    /// An app with no threads behind it, writing to stdout only if a test makes it draw.
    fn app() -> App {
        let dir = crate::core::test_dir("app");
        App {
            settings: Some(dir.join("config.json")),
            wallpapers: None,
            dashboard: open(fixture_state()),
            renderer: Renderer::new(ColorDepth::None),
            out: BufWriter::new(io::stdout()),
            library: Library::default(),
            collectors: None,
            clock_due: Instant::now(),
            stopper: Stopper::new(
                Box::new(FakeProcesses::default()),
                Box::new(RecordingSignaller::default()),
                dir.clone(),
                Own::current(),
            ),
            runner: Arc::new(LiveRunner {
                vars: Default::default(),
                home: dir.to_string_lossy().into_owned(),
            }),
            events: mpsc::channel().0,
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_signal_ends_the_loop_with_128_plus_the_signal() {
        let turn = app().handle(Event::Signal(signal_hook::consts::SIGTERM));
        assert!(matches!(turn, Ok(Turn::Quit(143))), "{turn:?}");
    }

    #[test]
    fn a_usage_error_replaces_the_indexing_note_until_a_scan_finds_usage() {
        let mut app = app();
        let found = app.dashboard.state.usage.clone().expect("fixture usage");
        assert!(!found.entries.is_empty());
        app.handle(Event::UsageProgress { done: 1, total: 4 })
            .unwrap();
        app.handle(Event::UsageError("cache not saved: denied".to_string()))
            .unwrap();
        assert!(app.dashboard.state.indexing.is_none());
        let empty = crate::state::UsageSnapshot::new(Vec::new(), Default::default(), None);
        app.handle(Event::Usage(empty)).unwrap();
        assert_eq!(
            app.dashboard.state.usage_error.as_deref(),
            Some("cache not saved: denied"),
            "a scan that found nothing keeps the error"
        );
        app.handle(Event::Usage(found)).unwrap();
        assert_eq!(app.dashboard.state.usage_error, None);
    }

    #[test]
    fn losing_the_terminal_input_ends_the_loop_with_an_error() {
        let turn = app().handle(Event::InputLost("Bad file descriptor".to_string()));
        let error = turn.expect_err("no keyboard left to quit with");
        assert_eq!(
            error.to_string(),
            "can't read the terminal: Bad file descriptor"
        );
    }

    fn find(dashboard: &Dashboard, needle: &str) -> (u16, u16) {
        let screen = Screen::from_buffer(&dashboard.buf).text;
        screen
            .iter()
            .enumerate()
            .find_map(|(y, line)| {
                let at = line.find(needle)?;
                Some((crate::ui::text::width_of(&line[..at]), y as u16))
            })
            .unwrap_or_else(|| panic!("{needle} on screen"))
    }

    #[test]
    fn paste_does_not_quit() {
        let mut dashboard = open(fixture_state());
        let reaction = dashboard.input(&Input::Paste("q".to_string()), Instant::now());
        assert!(!reaction.quit && !reaction.redraw);
        assert!(dashboard.state.menu.is_none());
        let typed = dashboard.input(&key(KeyCode::Char('q'), KeyModifiers::NONE), Instant::now());
        assert!(typed.quit);
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_quits_and_an_unhandled_ctrl_z_suspends() {
        let mut dashboard = open(fixture_state());
        let ctrl = KeyModifiers::CONTROL;
        assert!(
            dashboard
                .input(&key(KeyCode::Char('c'), ctrl), Instant::now())
                .quit
        );
        let suspend = dashboard.input(&key(KeyCode::Char('z'), ctrl), Instant::now());
        assert!(suspend.suspend && !suspend.quit);
    }

    #[cfg(windows)]
    #[test]
    fn ctrl_c_quits_and_ctrl_z_does_nothing() {
        let mut dashboard = open(fixture_state());
        let ctrl = KeyModifiers::CONTROL;
        assert!(
            dashboard
                .input(&key(KeyCode::Char('c'), ctrl), Instant::now())
                .quit
        );
        let suspend = dashboard.input(&key(KeyCode::Char('z'), ctrl), Instant::now());
        assert!(!suspend.suspend && !suspend.quit);
    }

    #[test]
    fn mouse_release_updates_pointer_without_redraw() {
        let mut dashboard = open(fixture_state());
        let now = Instant::now();
        for kind in [
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::ScrollDown,
        ] {
            let reaction = dashboard.input(&mouse(kind, 7, 3), now);
            assert!(!reaction.redraw, "{kind:?}");
            assert_eq!(dashboard.pointer, Some((7, 3)), "{kind:?}");
        }
    }

    #[test]
    fn the_wheel_moves_the_agents_selection() {
        let mut state = fixture_state();
        state.tab = 2;
        let snapshot = include_str!("../tests/fixtures/agents/snapshots/six.json");
        state.agents.snapshot = Some(serde_json::from_str(snapshot).expect("a snapshot"));
        let mut dashboard = open(state);
        let now = Instant::now();
        let down = dashboard.input(&mouse(MouseEventKind::ScrollDown, 7, 5), now);
        assert!(down.redraw);
        assert_eq!(
            dashboard.state.agents.selected,
            Some(Selected::Session("claude:b2".to_string()))
        );
        let up = dashboard.input(&mouse(MouseEventKind::ScrollUp, 7, 5), now);
        assert!(up.redraw);
        assert_eq!(
            dashboard.state.agents.selected,
            Some(Selected::Session("claude:a1".to_string()))
        );
    }

    #[test]
    fn a_click_or_the_wheel_disarms_a_stop() {
        let kinds = [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::ScrollUp,
            MouseEventKind::ScrollDown,
        ];
        for kind in kinds {
            let mut dashboard = open(one_server());
            let now = Instant::now();
            dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), now);
            assert!(dashboard.state.agents.stop.is_some(), "{kind:?}");
            let reaction = dashboard.input(&mouse(kind, 0, 0), now);
            assert!(reaction.redraw, "{kind:?}");
            assert_eq!(dashboard.state.agents.stop, None, "{kind:?}");
        }
    }

    #[test]
    fn a_confirmed_stop_reaches_the_reaction() {
        let mut dashboard = open(one_server());
        let now = Instant::now();
        let arm = dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), now);
        assert!(arm.redraw && arm.stop.is_none());
        dashboard.state.now += crate::state::CONFIRM_AFTER_MS;
        let confirm = dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), now);
        assert_eq!(
            confirm.stop,
            Some(StopRequest {
                pid: 4242,
                start_ms: 1000.0,
                signal: Signal::Term,
                target: Target::Pid(4242)
            })
        );
    }

    /// An app as `--demo` opens it, with the channel its jobs report on and the folder its
    /// environment points at.
    fn demo_app() -> (App, Receiver<Event>, PathBuf) {
        let dir = crate::core::test_dir("demo");
        let env = Env {
            home: dir.clone(),
            path: String::new(),
            cache_home: dir.join("cache"),
            data_home: dir.join("data"),
            vars: Default::default(),
        };
        let parts = demo_parts(&env);
        let (tx, rx) = mpsc::channel();
        let app = App {
            dashboard: open(parts.state),
            renderer: Renderer::new(ColorDepth::None),
            out: BufWriter::new(io::stdout()),
            library: Library::default(),
            collectors: None,
            clock_due: Instant::now(),
            stopper: parts.stopper,
            runner: parts.runner,
            settings: parts.settings,
            wallpapers: parts.wallpapers,
            events: tx,
        };
        (app, rx, dir)
    }

    #[test]
    fn a_resize_back_to_the_drawn_size_draws_the_whole_screen_again() {
        let (mut app, _rx, _dir) = demo_app();
        app.dashboard.resize(40, 12);
        app.renderer.render(&app.dashboard.buf);
        for (columns, rows) in [(30, 10), (40, 12)] {
            app.react(&Input::Resize(columns, rows)).unwrap();
        }
        let bytes = app.renderer.render(&app.dashboard.buf);
        assert!(bytes.windows(4).any(|window| window == b"\x1b[2J"));
    }

    #[test]
    fn a_demo_stop_signals_nothing() {
        let (mut app, _rx, _dir) = demo_app();
        let state = &mut app.dashboard.state;
        state.tab = 2;
        state.agents.selected = Some(Selected::Server {
            pid: 30520,
            port: 5173,
        });
        let now = Instant::now();
        let x = key(KeyCode::Char('x'), KeyModifiers::NONE);
        app.dashboard.input(&x, now);
        app.dashboard.state.now += crate::state::CONFIRM_AFTER_MS;
        let request = app.dashboard.input(&x, now).stop.expect("a confirmed stop");
        assert_eq!(request.pid, 30520);
        app.stop_server(&request);
        assert_eq!(
            app.dashboard.state.agents.stop,
            Some(crate::state::StopFlow::Note {
                pid: 30520,
                start_ms: request.start_ms,
                text: "couldn't stop it: nothing happens in the demo".to_string(),
            })
        );
    }

    #[test]
    fn a_demo_job_touches_nothing() {
        let (mut app, rx, dir) = demo_app();
        let kept = dir.join("kept");
        std::fs::create_dir_all(&kept).expect("a folder to keep");
        let path = kept.to_string_lossy().into_owned();
        let about = Selected::Worktree { path: path.clone() };
        let requests = [
            Request::Jump {
                pid: std::process::id(),
            },
            Request::Open { path: path.clone() },
            Request::Copy { path: path.clone() },
            Request::Remove {
                repo_root: dir.to_string_lossy().into_owned(),
                path: path.clone(),
            },
        ];
        for request in requests {
            app.start_job(Job {
                about: about.clone(),
                request: request.clone(),
            });
            let Ok(Event::Acted { job, result }) = rx.recv_timeout(Duration::from_secs(5)) else {
                panic!("{request:?} reported back");
            };
            assert_eq!(job.request, request);
            let said = result.expect_err("an inert job");
            assert!(said.starts_with("demo · would "), "{said}");
        }
        assert!(kept.is_dir(), "the folder is still there");
    }

    #[test]
    fn the_demo_saves_no_settings_and_reads_no_wallpapers() {
        let (mut app, _rx, dir) = demo_app();
        let turn = app.react(&key(KeyCode::Char('1'), KeyModifiers::NONE));
        assert!(matches!(turn, Ok(Turn::Continue)));
        app.react(&key(KeyCode::Char('m'), KeyModifiers::NONE))
            .expect("the menu");
        app.react(&key(KeyCode::Char('o'), KeyModifiers::NONE))
            .expect("the options");
        let left: Vec<_> = std::fs::read_dir(&dir).expect("the folder").collect();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(app.dashboard.state.config.hidden.overview.len(), 1);
    }

    fn one_server() -> State {
        let mut state = fixture_state();
        state.tab = 2;
        let mut snapshot: AgentsSnapshot =
            serde_json::from_str(include_str!("../tests/fixtures/agents/snapshots/six.json"))
                .expect("a snapshot");
        snapshot.sessions.clear();
        snapshot.servers = vec![DevServer {
            pid: 4242,
            start_ms: 1000.0,
            pgid: 4242,
            name: "vite".to_string(),
            args: Vec::new(),
            ports: vec![5173],
            bind: Bind::Loopback,
            cwd: "/p".to_string(),
            project: "p".to_string(),
            branch: None,
            launched_by: LaunchedBy::Terminal,
            stale: false,
            stop: StopTarget::Process {
                reason: "alone".to_string(),
            },
        }];
        state.agents.snapshot = Some(snapshot);
        state
    }

    #[test]
    fn any_button_press_clicks() {
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            let mut dashboard = open(fixture_state());
            let (x, y) = find(&dashboard, "System");
            let press = mouse(MouseEventKind::Down(button), x, y);
            let reaction = dashboard.input(&press, Instant::now());
            assert!(reaction.redraw && reaction.tab_changed, "{button:?}");
            assert_eq!(dashboard.state.tab, 1);
        }
    }

    #[test]
    fn keys_report_what_the_loop_must_do() {
        let mut dashboard = open(fixture_state());
        let now = Instant::now();
        let unhandled = dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), now);
        assert!(!unhandled.redraw);
        let tab = dashboard.input(&key(KeyCode::Tab, KeyModifiers::NONE), now);
        assert!(tab.redraw && tab.tab_changed);
        let menu = dashboard.input(&key(KeyCode::Char('m'), KeyModifiers::NONE), now);
        assert!(menu.redraw && !menu.options_opened);
    }

    #[test]
    fn a_config_change_hands_back_the_config_before_it() {
        let mut dashboard = open(fixture_state());
        let before = dashboard.state.config.clone();
        let reaction =
            dashboard.input(&key(KeyCode::Char('1'), KeyModifiers::NONE), Instant::now());
        assert!(reaction.redraw);
        assert_eq!(reaction.config_before, Some(before));
        let again = dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), Instant::now());
        assert_eq!(again.config_before, None);
    }

    #[test]
    fn moves_redraw_only_where_the_pointer_matters() {
        let mut dashboard = sized(fixture_state(), 200, 50);
        let now = Instant::now();
        let (x, y) = find(&dashboard, "Overview");
        let header = dashboard.input(&mouse(MouseEventKind::Moved, x, y), now);
        assert!(
            !header.redraw,
            "nothing under the header follows the pointer"
        );
        assert_eq!(dashboard.pointer, Some((x, y)));
        let is_window = |at| at == Some(crate::view::clicks::Action::NextScene);
        let area = dashboard.buf.area;
        let (wx, wy) = area
            .positions()
            .map(|at| (at.x, at.y))
            .find(|&(x, y)| is_window(dashboard.ui.clicks.at(x, y)))
            .expect("a wallpaper window on screen");
        let over = dashboard.input(&mouse(MouseEventKind::Moved, wx, wy), now);
        assert!(!over.redraw, "the wallpaper ignores the pointer");
        let (_, tokens) = find(&dashboard, "³tokens");
        let chart = dashboard.input(&mouse(MouseEventKind::Moved, 196, tokens + 3), now);
        assert!(chart.redraw, "the token chart follows the pointer");
    }

    #[test]
    fn input_after_an_idle_spell_ticks_the_wallpaper_at_once() {
        let start = Instant::now();
        let mut dashboard = Dashboard::new(fixture_state(), 200, 50, start);
        dashboard.draw();
        assert!(dashboard.drawn.animating);
        let later = start + ms(5 * MINUTE);
        dashboard.input(&key(KeyCode::Char('x'), KeyModifiers::NONE), later);
        assert_eq!(dashboard.wallpaper_due(), Some(later));
    }

    #[test]
    fn a_tick_asks_for_a_still_frame_and_arms_the_next_from_itself() {
        let mut dashboard = sized(fixture_state(), 200, 50);
        let due = dashboard
            .wallpaper_due()
            .expect("a moving wallpaper arms the timer");
        let step = dashboard.drawn.step_ms.expect("the sandcastle steps");
        dashboard.tick(due - ms(1));
        assert_eq!(dashboard.wallpaper_due(), Some(due), "not due yet");
        dashboard.tick(due);
        assert!(dashboard.dirty);
        assert_eq!(
            dashboard.wallpaper_due(),
            Some(due + ms(step.ceil() as u64))
        );
        let before = Instant::now();
        dashboard.draw();
        let fresh = dashboard.drawn.step_ms.expect("still stepping");
        let rearmed = dashboard.wallpaper_due().expect("armed");
        assert!(
            rearmed >= before + ms(fresh.ceil() as u64),
            "the frame it drew says when the next step is"
        );
        dashboard.input(&key(KeyCode::Char('m'), KeyModifiers::NONE), due);
        dashboard.draw();
        assert!(!dashboard.drawn.animating, "the menu freezes the wallpaper");
        assert_eq!(dashboard.wallpaper_due(), None);
        dashboard.input(&key(KeyCode::Esc, KeyModifiers::NONE), due);
        dashboard.draw();
        assert!(
            dashboard.wallpaper_due().is_some(),
            "closing the menu starts it again"
        );
    }

    #[derive(Clone, Debug)]
    enum Beat {
        Key(char),
        Arrow(KeyCode),
        Move(u16, u16),
        Click(u16, u16),
        Resize(u16, u16),
        Data,
        Tick,
        Draw,
    }

    fn beat() -> impl proptest::strategy::Strategy<Value = Beat> {
        use proptest::prelude::*;
        prop_oneof![
            prop::sample::select("12345m?ocsartxq".chars().collect::<Vec<char>>())
                .prop_map(Beat::Key),
            prop::sample::select(vec![KeyCode::Esc, KeyCode::Up, KeyCode::Down, KeyCode::Tab])
                .prop_map(Beat::Arrow),
            (0..200_u16, 0..60_u16).prop_map(|(x, y)| Beat::Move(x, y)),
            (0..200_u16, 0..60_u16).prop_map(|(x, y)| Beat::Click(x, y)),
            (60..200_u16, 16..60_u16).prop_map(|(x, y)| Beat::Resize(x, y)),
            Just(Beat::Data),
            Just(Beat::Tick),
            Just(Beat::Tick),
            Just(Beat::Draw),
            Just(Beat::Draw),
        ]
    }

    /// The frame a full draw of the same state gives, and the wallpaper it keeps, if any.
    fn full_frame(dashboard: &mut Dashboard) -> (Buffer, Option<Rect>) {
        let mut buf = Buffer::empty(dashboard.buf.area);
        let mut state = dashboard.state.clone();
        dashboard.ui.invalidate_still();
        dashboard.ui.draw(&mut buf, &mut state, dashboard.pointer);
        (buf, dashboard.ui.kept_wallpaper())
    }

    proptest::proptest! {
        #![proptest_config(crate::ui::arb::config(64))]

        #[test]
        fn a_tick_frame_matches_a_full_draw_outside_the_wallpaper(
            beats in proptest::collection::vec(beat(), 1..30),
        ) {
            let now = Instant::now();
            let mut dashboard = Dashboard::new(crate::demo::state(fixture_state().now, None), 200, 50, now);
            dashboard.draw();
            for beat in beats {
                match beat {
                    Beat::Key('q') | Beat::Key('x') => {}
                    Beat::Key(letter) => {
                        dashboard.input(&key(KeyCode::Char(letter), KeyModifiers::NONE), now);
                    }
                    Beat::Arrow(code) => {
                        dashboard.input(&key(code, KeyModifiers::NONE), now);
                    }
                    Beat::Move(x, y) => {
                        dashboard.input(&mouse(MouseEventKind::Moved, x, y), now);
                    }
                    Beat::Click(x, y) => {
                        let down = MouseEventKind::Down(MouseButton::Left);
                        dashboard.input(&mouse(down, x, y), now);
                    }
                    Beat::Resize(columns, rows) => {
                        dashboard.input(&Input::Resize(columns, rows), now);
                    }
                    Beat::Data => {
                        dashboard.state.proc_reverse = !dashboard.state.proc_reverse;
                        dashboard.changed();
                    }
                    Beat::Tick => {
                        dashboard.ui.request_wallpaper_frame();
                        dashboard.dirty = true;
                    }
                    Beat::Draw => {
                        let kept = dashboard.ui.kept_wallpaper();
                        dashboard.draw();
                        let (full, wallpaper) = full_frame(&mut dashboard);
                        let (Some(kept), Some(wallpaper)) = (kept, wallpaper) else {
                            continue;
                        };
                        let area = dashboard.buf.area;
                        for y in area.top()..area.bottom() {
                            for x in area.left()..area.right() {
                                let moving = [kept, wallpaper].iter().any(|rect| rect.contains((x, y).into()));
                                proptest::prop_assert!(
                                    moving || dashboard.buf[(x, y)] == full[(x, y)],
                                    "stale cell at {},{}:\n{}\n{}",
                                    x,
                                    y,
                                    Screen::from_buffer(&dashboard.buf).text[usize::from(y)],
                                    Screen::from_buffer(&full).text[usize::from(y)]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
