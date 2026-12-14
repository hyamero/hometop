//! Compares the Rust screens with the ones 0.1.0 drew, cell for cell. See `tests/golden/README.md`.

mod support;

use hometop::state::{State, handle_key};
use hometop::ui::screen::Screen;
use hometop::view::{Drawn, Ui};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use support::{Scenario, apply_patch, key, load_fixture_state, scenarios};

/// A wallpaper frame at 8 fps.
const FRAME_MS: f64 = 125.0;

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
    "agents-80x24",
    "agents-120x40",
    "agents-200x50",
    "agents-empty-120x40",
    "agents-each-tool-120x40",
    "agents-opencode-selected-120x40",
    "agents-overflow-80x24",
    "agents-server-selected-120x40",
    "agents-server-armed-120x40",
    "agents-server-armed-80x24",
    "agents-worktrees-200x50",
    "agents-worktree-selected-120x40",
    "overview-badge-120x40",
    "overview-window-120x40",
    "wallpaper-harbor-day-200x50",
    "wallpaper-koi-night-110x30",
    "system-154x59",
    "system-sensors-120x40",
];

/// What a scenario leaves on screen, run as the generator runs it.
struct Run {
    state: State,
    ui: Ui,
    buf: Buffer,
    pointer: Option<(u16, u16)>,
    drawn: Drawn,
}

impl Run {
    /// A fresh app showing `state`, its first frame drawn.
    fn open(state: State, columns: u16, rows: u16) -> Run {
        let mut run = Run {
            state,
            ui: Ui::default(),
            buf: Buffer::empty(Rect::new(0, 0, columns, rows)),
            pointer: None,
            drawn: Drawn::default(),
        };
        run.redraw();
        run
    }

    fn redraw(&mut self) {
        self.drawn = self.ui.draw(&mut self.buf, &mut self.state, self.pointer);
    }
}

/// Keys, the pointer move and the click redraw only when they are handled, as in tui. A click's
/// release is never handled. Every key and mouse report drops the kept frame first, as `onKey` does;
/// each frame is the wallpaper timer's tick.
fn run(scenario: &Scenario) -> Run {
    let mut state = load_fixture_state();
    if let Some(patch) = &scenario.patch {
        apply_patch(&mut state, patch);
    }
    let mut run = Run::open(state, scenario.columns, scenario.rows);
    for name in &scenario.keys {
        run.ui.invalidate_still();
        if handle_key(&mut run.state, &key(name)) {
            run.redraw();
        }
    }
    if let Some(at) = scenario.hover {
        run.ui.invalidate_still();
        run.pointer = Some(at);
        run.redraw();
    }
    if let Some((x, y)) = scenario.click {
        run.ui.invalidate_still();
        run.pointer = Some((x, y));
        if run.ui.click(x, y, &mut run.state) {
            run.redraw();
        }
        run.ui.invalidate_still();
    }
    for _ in 0..scenario.frames.unwrap_or(0) {
        assert!(
            run.drawn.animating,
            "{}: frames need a wallpaper on screen",
            scenario.name
        );
        run.state.now += FRAME_MS;
        run.ui.request_wallpaper_frame();
        run.redraw();
    }
    run
}

fn golden_path(name: &str) -> String {
    format!(
        "{}/tests/golden/screens/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn blessing() -> bool {
    std::env::var_os("HOMETOP_BLESS").is_some_and(|value| value == "1")
}

fn golden(name: &str) -> Screen {
    let path = golden_path(name);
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
        if blessing() {
            let path = golden_path(&scenario.name);
            std::fs::write(&path, ours.to_golden())
                .unwrap_or_else(|error| panic!("{path}: {error}"));
            continue;
        }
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
/// `HOMETOP_SHOW=<golden> cargo test --test golden show -- --nocapture` prints a recorded screen in colour.
#[test]
fn show() {
    let Ok(name) = std::env::var("HOMETOP_SHOW") else {
        return;
    };
    print!("{}", ansi(&golden(&name)));
}

fn ansi(screen: &Screen) -> String {
    let mut out = String::new();
    for y in 0..usize::from(screen.rows) {
        let mut cells = screen.text[y].chars();
        let mut x = 0;
        while x < usize::from(screen.columns) {
            let symbol = cells.next().unwrap_or(' ');
            let width = Span::raw(symbol.to_string()).width().max(1);
            out.push_str(&style_escape(screen, x, y));
            out.push(symbol);
            x += width;
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

fn style_escape(screen: &Screen, x: usize, y: usize) -> String {
    let mut codes = vec!["0".to_string()];
    let flags = screen.attrs[y][x];
    for (flag, code) in [
        (Modifier::BOLD, "1"),
        (Modifier::DIM, "2"),
        (Modifier::ITALIC, "3"),
        (Modifier::UNDERLINED, "4"),
        (Modifier::REVERSED, "7"),
        (Modifier::CROSSED_OUT, "9"),
    ] {
        if flags.contains(flag) {
            codes.push(code.to_string());
        }
    }
    for (layer, color) in [(38, screen.fg[y][x]), (48, screen.bg[y][x])] {
        if let Some(rgb) = color {
            let [_, r, g, b] = rgb.to_be_bytes();
            codes.push(format!("{layer};2;{r};{g};{b}"));
        }
    }
    format!("\x1b[{}m", codes.join(";"))
}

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
    let column = column_of(&run.buf, 23, "²agents");
    assert!(run.ui.click(column + 1, 23, &mut run.state));
    assert_eq!(run.state.config.hidden.overview, ["agents"]);
}

#[test]
fn a_screen_too_small_keeps_no_targets_from_the_last_frame() {
    let mut run = open(80, 24);
    let column = column_of(&run.buf, 23, "²agents");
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
