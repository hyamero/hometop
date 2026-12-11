//! Compares the Rust screens with the ones 0.1.0 drew, cell for cell. See `tests/golden/README.md`.

mod support;

use hometop::state::{State, handle_key};
use hometop::ui::screen::Screen;
use hometop::view::Ui;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use support::{Scenario, apply_patch, key, load_fixture_state, scenarios};

/// The scenarios the port draws so far; each view task adds the ones it makes pass.
const PORTED: &[&str] = &[
    "too-small-59x16",
    "all-hidden-overview",
    "overview-80x24",
    "overview-120x40",
    "overview-200x50",
    "hidden-tokens",
    "hover-tokens-chart",
    "hover-github-day",
    "limit-red-95",
    "system-80x24",
    "system-120x40",
    "system-200x50",
    "proc-sort-mem",
    "proc-select-reverse",
    "ai-80x24",
    "ai-120x40",
    "ai-200x50",
    "menu-main",
    "menu-options",
    "menu-help",
    "options-scroll-down",
];

/// What a scenario leaves on screen, run as the generator runs it.
struct Run {
    state: State,
    ui: Ui,
    buf: Buffer,
    pointer: Option<(u16, u16)>,
}

impl Run {
    /// A fresh app showing `state`, its first frame drawn.
    fn open(state: State, columns: u16, rows: u16) -> Run {
        let mut run = Run {
            state,
            ui: Ui::default(),
            buf: Buffer::empty(Rect::new(0, 0, columns, rows)),
            pointer: None,
        };
        run.redraw();
        run
    }

    fn redraw(&mut self) {
        self.ui.draw(&mut self.buf, &mut self.state, self.pointer);
    }
}

/// Keys, the pointer move and the click redraw only when they are handled, as in tui. A click's
/// release is never handled.
fn run(scenario: &Scenario) -> Run {
    assert!(
        scenario.frames.is_none(),
        "{}: frames need the wallpaper",
        scenario.name
    );
    let mut state = load_fixture_state();
    if let Some(patch) = &scenario.patch {
        apply_patch(&mut state, patch);
    }
    let mut run = Run::open(state, scenario.columns, scenario.rows);
    for name in &scenario.keys {
        if handle_key(&mut run.state, &key(name)) {
            run.redraw();
        }
    }
    if let Some(at) = scenario.hover {
        run.pointer = Some(at);
        run.redraw();
    }
    if let Some((x, y)) = scenario.click {
        run.pointer = Some((x, y));
        if run.ui.click(x, y, &mut run.state) {
            run.redraw();
        }
    }
    run
}

fn golden(name: &str) -> Screen {
    let path = format!(
        "{}/tests/golden/screens/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    Screen::parse_golden(&source).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The rows where two screens of one size differ in any way.
fn rows_apart(ours: &Screen, theirs: &Screen) -> Vec<usize> {
    (0..usize::from(ours.rows))
        .filter(|&y| {
            ours.text[y] != theirs.text[y]
                || ours.fg[y] != theirs.fg[y]
                || ours.bg[y] != theirs.bg[y]
                || ours.attrs[y] != theirs.attrs[y]
        })
        .collect()
}

/// A failure report: the first differing cells, then each differing row as both sides wrote it.
fn report(name: &str, ours: &Screen, theirs: &Screen, differences: &[String]) -> String {
    let mut out = format!("{name}:\n  {}\n", differences.join("\n  "));
    if (ours.columns, ours.rows) == (theirs.columns, theirs.rows) {
        for y in rows_apart(ours, theirs).into_iter().take(4) {
            out.push_str(&format!(
                "  row {y}\n    rust  {:?}\n    0.1.0 {:?}\n",
                ours.text[y], theirs.text[y]
            ));
        }
    }
    out
}

#[test]
fn ported_names_are_scenarios() {
    let all = scenarios();
    for name in PORTED {
        assert!(
            all.iter().any(|scenario| scenario.name == *name),
            "no scenario {name}"
        );
    }
}

#[test]
fn screens() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        if !PORTED.contains(&scenario.name.as_str()) {
            continue;
        }
        let ours = Screen::from_buffer(&run(&scenario).buf);
        let theirs = golden(&scenario.name);
        let differences = ours.diff(&theirs);
        if !differences.is_empty() {
            failures.push(report(&scenario.name, &ours, &theirs, &differences));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

fn open(columns: u16, rows: u16) -> Run {
    Run::open(load_fixture_state(), columns, rows)
}

/// The column `needle` starts at on row `y`; every cell before it holds one character.
fn column_of(buf: &Buffer, y: u16, needle: &str) -> u16 {
    let line = &Screen::from_buffer(buf).text[usize::from(y)];
    let at = line
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} not in {line:?}"));
    line[..at].chars().count() as u16
}

#[test]
fn clicking_a_hint_toggles_its_box() {
    let mut run = open(80, 24);
    let column = column_of(&run.buf, 23, "²ai");
    assert!(run.ui.click(column + 1, 23, &mut run.state));
    assert_eq!(run.state.config.hidden.overview, ["ai"]);
}

#[test]
fn a_screen_too_small_keeps_no_targets_from_the_last_frame() {
    let mut run = open(80, 24);
    let column = column_of(&run.buf, 23, "²ai");
    run.buf = Buffer::empty(Rect::new(0, 0, 50, 24));
    run.redraw();
    assert!(!run.ui.click(column, 23, &mut run.state));
    assert!(run.state.config.hidden.overview.is_empty());
}

#[test]
fn clicking_a_tab_label_opens_it() {
    let mut run = open(80, 24);
    let column = column_of(&run.buf, 0, "System");
    assert!(run.ui.click(column + 2, 0, &mut run.state));
    assert_eq!(run.state.tab, 1);
}
