//! The whole screen at any size, after any keys, clicks and data: it never panics, keeps wide
//! characters whole, sends the terminal no control or bidi character, and keeps the state's
//! cursors in bounds.

use proptest::prelude::*;

use crate::collectors::agents::model::{LaunchedBy, StopTarget};
use crate::demo;
use crate::event::Event;
use crate::menu::option_rows;
use crate::state::{
    LimitsState, MenuPage, State, agent_rows, record_agents, record_processes, record_system,
    record_temps, record_worktrees,
};
use crate::tabs::TABS;
use crate::ui::arb::{self, foreign_text, is_hostile};
use crate::ui::draw::tests::assert_well_formed;
use crate::view::testing::App;

const ORIGIN: f64 = 1_796_841_720_000.0;

fn feed(state: &mut State, event: Event) {
    match event {
        Event::System(sample) => record_system(state, *sample),
        Event::Processes(list) => record_processes(state, list),
        Event::Temps(reading) => record_temps(state, reading),
        Event::Agents(snapshot) => record_agents(state, snapshot),
        Event::Worktrees(list) => record_worktrees(state, list),
        Event::Limits(tool, read) => {
            let entry = LimitsState {
                value: read.ok(),
                error: None,
                at: state.now,
            };
            state.limits.insert(tool, entry);
        }
        Event::Usage(usage) => state.usage = Some(usage),
        other => panic!("the demo feed sent {other:?}"),
    }
}

/// Values a reading can take that no healthy machine reports.
const ODD_NUMBERS: &[f64] = &[
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    -1.0,
    0.0,
    1e-9,
    100.0,
    150.0,
    1e15,
];

/// Text another program wrote, and odd readings, spread over every field a view draws.
#[derive(Clone, Debug)]
struct Poison {
    texts: Vec<String>,
    numbers: Vec<f64>,
    /// Readings that failed, so their errors show in place of their data.
    failed: Vec<bool>,
}

fn poison() -> impl Strategy<Value = Poison> {
    (
        prop::collection::vec(foreign_text(), 1..6),
        prop::collection::vec(prop::sample::select(ODD_NUMBERS), 0..6),
        prop::collection::vec(any::<bool>(), 4),
    )
        .prop_map(|(texts, numbers, failed)| Poison {
            texts,
            numbers,
            failed,
        })
}

struct Spread<'a, T> {
    values: &'a [T],
    next: usize,
}

impl<T: Clone> Spread<'_, T> {
    fn take(&mut self) -> Option<T> {
        let value = self
            .values
            .get(self.next % self.values.len().max(1))
            .cloned();
        self.next += 1;
        value
    }

    fn text(&mut self, field: &mut String)
    where
        T: Into<String>,
    {
        if let Some(value) = self.take() {
            *field = value.into();
        }
    }

    fn maybe(&mut self, field: &mut Option<String>)
    where
        T: Into<String>,
    {
        if let Some(value) = self.take() {
            *field = Some(value.into());
        }
    }
}

fn spread_texts(state: &mut State, texts: &[String]) {
    let mut out = Spread {
        values: texts,
        next: 0,
    };
    if let Some(snapshot) = &mut state.agents.snapshot {
        for session in &mut snapshot.sessions {
            out.text(&mut session.project);
            out.maybe(&mut session.title);
            out.maybe(&mut session.model);
            out.maybe(&mut session.branch);
            for call in session.timeline.iter_mut().chain(&mut session.doing) {
                out.text(&mut call.name);
                out.maybe(&mut call.arg);
            }
        }
        for finished in &mut snapshot.finished_today {
            out.text(&mut finished.project);
        }
        for server in &mut snapshot.servers {
            out.text(&mut server.name);
            out.text(&mut server.project);
            out.maybe(&mut server.branch);
            for arg in &mut server.args {
                out.text(arg);
            }
            match &mut server.launched_by {
                LaunchedBy::AgentEnded { name } => out.text(name),
                LaunchedBy::Agent { session, .. } => out.text(session),
                _ => {}
            }
            match &mut server.stop {
                StopTarget::Job { names, .. } => names.iter_mut().for_each(|name| out.text(name)),
                StopTarget::Process { reason } => out.text(reason),
                StopTarget::Never => {}
            }
        }
    }
    for worktree in &mut state.worktrees {
        out.text(&mut worktree.repo);
        out.maybe(&mut worktree.branch);
        if let Some(commit) = &mut worktree.last_commit {
            out.text(&mut commit.subject);
        }
    }
    for proc in &mut state.processes {
        out.text(&mut proc.name);
        out.text(&mut proc.command);
        out.text(&mut proc.user);
    }
    if let Some(system) = &mut state.system {
        out.maybe(&mut system.cpu_name);
        for volume in &mut system.volumes {
            out.text(&mut volume.mount);
        }
    }
    for limits in state.limits.values_mut() {
        out.maybe(&mut limits.error);
        if let Some(value) = &mut limits.value {
            out.maybe(&mut value.plan);
            value.notes.iter_mut().for_each(|note| out.text(note));
            for window in &mut value.windows {
                out.text(&mut window.label);
            }
        }
    }
    if let Some(usage) = &mut state.usage {
        for entry in &mut usage.entries {
            out.text(&mut entry.model);
        }
    }
    if let Some(calendar) = &mut state.github.calendar {
        out.text(&mut calendar.login);
    }
    out.maybe(&mut state.github.error);
    out.maybe(&mut state.usage_error);
    out.maybe(&mut state.owner.override_name);
}

fn spread_numbers(state: &mut State, numbers: &[f64]) {
    let mut out = Spread {
        values: numbers,
        next: 0,
    };
    let mut set = |field: &mut f64| {
        if let Some(value) = out.take() {
            *field = value;
        }
    };
    if let Some(system) = &mut state.system {
        set(&mut system.cpu_total);
        system.cpu_cores.iter_mut().for_each(&mut set);
        set(&mut system.memory.used);
        set(&mut system.memory.total);
        set(&mut system.net_in);
        set(&mut system.disk.used);
        if let Some(battery) = &mut system.battery {
            set(&mut battery.percent);
        }
    }
    state.cpu_history.iter_mut().for_each(&mut set);
    for proc in &mut state.processes {
        set(&mut proc.cpu);
        set(&mut proc.rss);
    }
    for limits in state.limits.values_mut() {
        if let Some(value) = &mut limits.value {
            for window in &mut value.windows {
                set(&mut window.used_percent);
            }
        }
    }
    if let Some(snapshot) = &mut state.agents.snapshot {
        for session in &mut snapshot.sessions {
            if let Some(context) = &mut session.context {
                set(&mut context.0);
                set(&mut context.1);
            }
            set(&mut session.tokens.input);
            if let Some(cost) = &mut session.cost {
                set(cost);
            }
        }
    }
    if let Some(usage) = &mut state.usage {
        for entry in &mut usage.entries {
            set(&mut entry.counts.output);
        }
    }
}

fn fail_readings(state: &mut State, failed: &[bool]) {
    if failed[0] {
        state.github.calendar = None;
    }
    if failed[1] {
        state.usage = None;
    }
    if failed[2] {
        for limits in state.limits.values_mut() {
            limits.value = None;
        }
    }
    if failed[3] {
        state.system = None;
        state.agents.snapshot = None;
    }
}

#[derive(Clone, Debug)]
enum Input {
    Key(&'static str),
    Click(u16, u16),
    Hover(u16, u16),
    Wait(f64),
    Tick,
}

const KEYS: &[&str] = &[
    "tab",
    "shift+tab",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "up",
    "down",
    "left",
    "right",
    "j",
    "k",
    "home",
    "end",
    "x",
    "x",
    "escape",
    "enter",
    "space",
    "m",
    "?",
    "h",
    "c",
    "r",
    "o",
    "s",
    "a",
    "w",
    "d",
    "g",
    "pageup",
    "pagedown",
    "ctrl+d",
    "shift+up",
    "é",
    "日",
];

fn input(columns: u16, rows: u16) -> impl Strategy<Value = Input> {
    let column = 0..columns.max(1);
    let row = 0..rows.max(1);
    prop_oneof![
        8 => prop::sample::select(KEYS).prop_map(Input::Key),
        2 => (column.clone(), row.clone()).prop_map(|(x, y)| Input::Click(x, y)),
        1 => (column, row).prop_map(|(x, y)| Input::Hover(x, y)),
        2 => prop::sample::select(vec![1.0, 300.0, 700.0, 3_500.0, 11_000.0]).prop_map(Input::Wait),
        1 => Just(Input::Tick),
    ]
}

/// A size and the inputs given at it: mostly the sizes people use, sometimes any.
fn session() -> impl Strategy<Value = (u16, u16, Vec<Input>)> {
    prop_oneof![
        3 => (60..240_u16, 16..70_u16),
        1 => (0..300_u16, 0..100_u16),
    ]
    .prop_flat_map(|(columns, rows)| {
        (
            Just(columns),
            Just(rows),
            prop::collection::vec(input(columns, rows), 0..24),
        )
    })
}

fn assert_screen_is_safe(app: &App) {
    assert_well_formed(&app.buf);
    for (at, cell) in app.buf.content.iter().enumerate() {
        let symbol = cell.symbol();
        assert!(
            !symbol.chars().any(is_hostile),
            "{symbol:?} reaches the terminal at cell {at}:\n{}",
            app.text()
        );
    }
}

fn assert_cursors_in_bounds(state: &State) {
    assert!(state.tab < TABS.len());
    assert!(state.proc_selected < state.processes.len().max(1));
    if let Some(menu) = &state.menu {
        let rows = match menu.page {
            MenuPage::Main => crate::menu::MAIN_ITEMS.len(),
            MenuPage::Options => option_rows(state).len(),
            MenuPage::Help => usize::MAX,
        };
        assert!(
            menu.index < rows.max(1),
            "menu row {} of {rows}",
            menu.index
        );
    }
    if state.agents.selected.is_some() {
        assert!(agent_rows(state) > 0, "a selection with no rows");
    }
}

proptest! {
    #![proptest_config(arb::config(96))]

    #[test]
    fn any_screen_after_any_input_is_whole_and_safe(
        steps in 0..6_i64,
        poison in prop::option::of(poison()),
        (columns, rows, inputs) in session(),
    ) {
        let mut state = demo::state(ORIGIN, None);
        for k in 1..=steps {
            state.now = ORIGIN + k as f64 * 1000.0;
            for event in demo::events(ORIGIN, k) {
                feed(&mut state, event);
            }
        }
        if let Some(poison) = &poison {
            spread_texts(&mut state, &poison.texts);
            spread_numbers(&mut state, &poison.numbers);
            fail_readings(&mut state, &poison.failed);
        }
        let mut app = App::open(state, columns, rows);
        assert_screen_is_safe(&app);
        for input in inputs {
            match input {
                Input::Key(key) => app.press(key),
                Input::Click(x, y) => app.click(x, y),
                Input::Hover(x, y) => app.hover(x, y),
                Input::Wait(ms) => {
                    app.state.now += ms;
                    app.ui.invalidate_still();
                    app.draw();
                }
                Input::Tick => app.tick(),
            }
            assert_screen_is_safe(&app);
            assert_cursors_in_bounds(&app.state);
        }
    }
}

proptest! {
    #![proptest_config(arb::config(64))]

    #[test]
    fn quit_and_the_chosen_option_stay_on_screen_at_every_size(
        columns in 60..240_u16,
        rows in 16..70_u16,
        tab in 0..TABS.len(),
        hidden in prop::collection::vec(prop::sample::select(vec!["1", "2", "3", "4", "5", "6", "7"]), 0..4),
        downs in 0..12_usize,
    ) {
        let mut state = demo::state(ORIGIN, None);
        state.tab = tab;
        let mut app = App::open(state, columns, rows);
        for key in hidden {
            app.press(key);
        }
        let screen = app.screen();
        let hints = screen.last().expect("a hint bar").trim_end();
        let any_hint = ["m menu", "? help", "tab next", "enter jump"].iter().any(|hint| hints.contains(hint));
        prop_assert!(!any_hint || hints.contains("q quit"), "{:?}", hints);
        app.press("m");
        app.press("o");
        for _ in 0..downs {
            app.press("down");
        }
        let index = app.state.menu.expect("the options").index;
        let label = option_rows(&app.state)[index].label.clone();
        prop_assert!(app.text().contains(&label), "{} not shown:\n{}", label, app.text());
    }
}
