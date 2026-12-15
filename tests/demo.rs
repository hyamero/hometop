//! `--demo` draws every tab, at the sizes the README shows and the smallest common one, as its
//! feed moves on.

use hometop::demo;
use hometop::event::Event;
use hometop::keys::Key;
use hometop::state::{
    LimitsState, State, handle_key, record_agents, record_processes, record_system, record_temps,
    record_worktrees,
};
use hometop::tabs::TABS;
use hometop::ui::screen::Screen;
use hometop::view::Ui;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

const ORIGIN: f64 = 1_796_841_720_000.0;
const SIZES: [(u16, u16); 2] = [(120, 40), (80, 24)];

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

fn screen(ui: &mut Ui, state: &mut State, columns: u16, rows: u16) -> String {
    let mut buf = Buffer::empty(Rect::new(0, 0, columns, rows));
    ui.draw(&mut buf, state, None);
    Screen::from_buffer(&buf).text.join("\n")
}

#[test]
fn every_tab_draws_at_every_size_as_the_feed_moves_on() {
    for (columns, rows) in SIZES {
        let mut state = demo::state(ORIGIN, None);
        let mut ui = Ui::default();
        for k in 0..=60 {
            if k > 0 {
                state.now = ORIGIN + k as f64 * 1000.0;
                for event in demo::events(ORIGIN, k) {
                    feed(&mut state, event);
                }
            }
            if k % 20 != 0 {
                continue;
            }
            for tab in 0..TABS.len() {
                state.tab = tab;
                let text = screen(&mut ui, &mut state, columns, rows);
                assert!(!text.trim().is_empty(), "tab {tab} at {columns}x{rows}");
            }
        }
    }
}

#[test]
fn the_tabs_show_the_made_up_world() {
    let mut state = demo::state(ORIGIN, None);
    let mut ui = Ui::default();
    let overview = screen(&mut ui, &mut state, 120, 40);
    assert!(overview.contains("octo"), "{overview}");
    state.tab = 2;
    let agents = screen(&mut ui, &mut state, 120, 40);
    for name in ["tidepool", "lumen-api", "atlas-cli"] {
        assert!(agents.contains(name), "{name} in\n{agents}");
    }
    for _ in 0..3 {
        handle_key(&mut state, &Key::press("down"));
    }
    assert!(state.agents.selected.is_some());
    screen(&mut ui, &mut state, 120, 40);
    state.tab = 1;
    let system = screen(&mut ui, &mut state, 120, 40);
    assert!(system.contains("rustc"), "{system}");
}
