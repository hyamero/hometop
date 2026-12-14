//! Compares the Rust screens with the ones 0.1.0 drew, cell for cell. See `tests/golden/README.md`.

mod support;

use hometop::core::num::js_round;
use hometop::core::time::local_time;
use hometop::state::{State, handle_key};
use hometop::ui::screen::Screen;
use hometop::view::{Drawn, Ui};
use hometop::wallpaper::canvas::{Canvas, grade, rain, snow};
use hometop::wallpaper::catalog::builtin_scenes;
use hometop::wallpaper::fish::FishSetting;
use hometop::wallpaper::mood::{Mood, MoodSetting, target_mood};
use hometop::wallpaper::scenes::{Scene, Scenes};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use std::cell::Cell;
use std::path::PathBuf;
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
    "wallpaper-nebula-200x50",
    "wallpaper-lily-click-120x40",
    "wallpaper-night-rain-120x40",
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

/// The scenes whose pixels the port draws so far; each scene task adds the ones it makes pass.
const PORTED_SCENES: &[&str] = &[
    "nebula",
    "ridgeline",
    "meadow",
    "orbit",
    "lily",
    "shallows",
    "maple",
];

const FRAME_MS: f64 = 125.0;

/// What a pixel fixture's name says: `<scene>[-<fish>]-<mood>-<seconds>s-<w>x<h>`.
#[derive(Debug, PartialEq)]
struct PixelName {
    scene: String,
    fish: Option<String>,
    mood: MoodSetting,
    seconds: f64,
    width: usize,
    height: usize,
}

/// Read from the right, since scene ids hold no `-`.
fn parse_pixel_name(name: &str) -> Option<PixelName> {
    let mut parts = name.strip_suffix(".txt")?.rsplitn(4, '-');
    let (width, height) = parts.next()?.split_once('x')?;
    let seconds = parts.next()?.strip_suffix('s')?.parse().ok()?;
    let mood = MoodSetting::from_name(parts.next()?)?;
    let place = parts.next()?;
    let (scene, fish) = match place.split_once('-') {
        Some((scene, fish)) => (scene, Some(fish.to_string())),
        None => (place, None),
    };
    Some(PixelName {
        scene: scene.to_string(),
        fish,
        mood,
        seconds,
        width: width.parse().ok()?,
        height: height.parse().ok()?,
    })
}

/// A `w h` line, then one line of `rrggbb*count` runs per row.
fn parse_pixels(source: &str) -> Result<(usize, usize, Vec<u32>), String> {
    let mut lines = source.lines();
    let size = lines.next().ok_or("empty")?;
    let (width, height) = size.split_once(' ').ok_or("no size")?;
    let width: usize = width.parse().map_err(|_| "bad width")?;
    let height: usize = height.parse().map_err(|_| "bad height")?;
    let mut pixels = Vec::with_capacity(width * height);
    for (y, line) in lines.enumerate() {
        let before = pixels.len();
        for run in line.split(' ') {
            let (color, count) = run.split_once('*').ok_or(format!("bad run {run:?}"))?;
            let color =
                u32::from_str_radix(color, 16).map_err(|_| format!("bad colour {color:?}"))?;
            let count: usize = count.parse().map_err(|_| format!("bad count {count:?}"))?;
            pixels.extend(std::iter::repeat_n(color, count));
        }
        if pixels.len() - before != width {
            return Err(format!("row {y} holds {} pixels", pixels.len() - before));
        }
    }
    if pixels.len() != width * height {
        return Err(format!("{} rows for {height}", pixels.len() / width.max(1)));
    }
    Ok((width, height, pixels))
}

fn encode_pixels(width: usize, height: usize, pixels: &[u32]) -> String {
    let mut out = format!("{width} {height}\n");
    for row in pixels.chunks(width) {
        let mut runs: Vec<(u32, usize)> = Vec::new();
        for &pixel in row {
            match runs.last_mut() {
                Some((color, count)) if *color == pixel => *count += 1,
                _ => runs.push((pixel, 1)),
            }
        }
        let line: Vec<String> = runs
            .iter()
            .map(|(color, count)| format!("{color:06x}*{count}"))
            .collect();
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    out
}

fn pixel_fixture_paths() -> Vec<PathBuf> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/pixels");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{dir}: {error}"))
        .map(|entry| entry.expect("pixel fixture").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    paths.sort();
    paths
}

fn file_name(path: &std::path::Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .expect("utf-8 name")
}

/// The time the golden screens were recorded at: 9 Dec 2026, 18:42 local.
fn fixture_now() -> f64 {
    local_time(2026.0, 11.0, 9.0, 18.0, 42.0, 0.0, 0.0)
}

/// The last of a scene's frames drawn every 125 ms from 0 up to `seconds`, each in `drawWallpaper`'s pass
/// order, masked to colour as the generator writes it.
fn render_pixels(
    scene: &mut dyn Scene,
    look: Mood,
    seconds: f64,
    width: usize,
    height: usize,
) -> Vec<u32> {
    let frames = js_round(seconds * 1000.0 / FRAME_MS);
    assert_eq!(
        frames * FRAME_MS,
        seconds * 1000.0,
        "{seconds}s is not a whole number of frames"
    );
    let mut canvas = Canvas::new(width, height);
    for frame in 0..=frames as u32 {
        let at = f64::from(frame) * FRAME_MS / 1000.0;
        scene.draw(&mut canvas, at, look);
        grade(&mut canvas, look);
        scene.lights(&mut canvas, at, look);
        if scene.snows() {
            snow(&mut canvas, at, look);
        } else {
            let wet = |x: i32, y: i32| scene.wet(x, y);
            let wet: &dyn Fn(i32, i32) -> bool = &wet;
            rain(&mut canvas, at, look, scene.water().then_some(wet));
        }
    }
    canvas.pixels.iter().map(|pixel| pixel & 0xffffff).collect()
}

const SHOWN_DIFFERENCES: usize = 5;

/// `None` when the pixels match exactly; otherwise how many differ, the largest channel difference and
/// the first few differing pixels.
fn pixel_differences(width: usize, ours: &[u32], theirs: &[u32]) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} pixels, 0.1.0 has {}", ours.len(), theirs.len()));
    }
    let apart = |a: u32, b: u32| {
        [16, 8, 0]
            .map(|shift| ((a >> shift) & 255).abs_diff((b >> shift) & 255))
            .into_iter()
            .max()
            .unwrap_or(0)
    };
    let off: Vec<usize> = (0..ours.len())
        .filter(|&at| ours[at] != theirs[at])
        .collect();
    if off.is_empty() {
        return None;
    }
    let largest = off
        .iter()
        .map(|&at| apart(ours[at], theirs[at]))
        .max()
        .unwrap_or(0);
    let shown: Vec<String> = off
        .iter()
        .take(SHOWN_DIFFERENCES)
        .map(|&at| {
            format!(
                "({}, {}) rust {:06x} 0.1.0 {:06x}",
                at % width,
                at / width,
                ours[at],
                theirs[at]
            )
        })
        .collect();
    Some(format!(
        "{} pixels differ (max channel difference {largest}): {}",
        off.len(),
        shown.join(", ")
    ))
}

#[test]
fn pixels() {
    let mut failures = Vec::new();
    for path in pixel_fixture_paths() {
        let name = file_name(&path);
        let fixture = parse_pixel_name(name).unwrap_or_else(|| panic!("{name}: unparseable name"));
        if !PORTED_SCENES.contains(&fixture.scene.as_str()) {
            continue;
        }
        let source =
            std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let (width, height, theirs) =
            parse_pixels(&source).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mut scenes = Scenes::new();
        let scene = scenes
            .find(&fixture.scene)
            .filter(|scene| scene.id() == fixture.scene)
            .unwrap_or_else(|| panic!("{name}: no scene {}", fixture.scene));
        if let Some(fish) = &fixture.fish {
            let kind = FishSetting::from_name(fish)
                .and_then(FishSetting::kind)
                .unwrap_or_else(|| panic!("{name}: no fish {fish}"));
            scene
                .as_pond()
                .unwrap_or_else(|| panic!("{name}: {} holds no fish", fixture.scene))
                .stock(kind);
        }
        let look = target_mood(fixture.mood, fixture_now());
        let ours = render_pixels(scene, look, fixture.seconds, width, height);
        if let Some(difference) = pixel_differences(width, &ours, &theirs) {
            failures.push(format!("{name}: {difference}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn pixel_names_parse_from_the_right() {
    assert_eq!(
        parse_pixel_name("nebula-rain-7.5s-160x80.txt"),
        Some(PixelName {
            scene: "nebula".to_string(),
            fish: None,
            mood: MoodSetting::Rain,
            seconds: 7.5,
            width: 160,
            height: 80,
        })
    );
    assert_eq!(
        parse_pixel_name("lily-koi-day-3s-120x60.txt"),
        Some(PixelName {
            scene: "lily".to_string(),
            fish: Some("koi".to_string()),
            mood: MoodSetting::Day,
            seconds: 3.0,
            width: 120,
            height: 60,
        })
    );
    assert_eq!(parse_pixel_name("lily-dusk-3s-120x60.txt"), None);
}

#[test]
fn every_pixel_fixture_parses_and_round_trips() {
    let paths = pixel_fixture_paths();
    let scenes: Vec<String> = builtin_scenes().into_iter().map(|info| info.id).collect();
    assert_eq!(paths.len(), 69);
    for path in paths {
        let name = file_name(&path);
        let fixture = parse_pixel_name(name).unwrap_or_else(|| panic!("{name}: unparseable name"));
        assert!(scenes.contains(&fixture.scene), "{name}: unknown scene");
        let source =
            std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let (width, height, pixels) =
            parse_pixels(&source).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((width, height), (fixture.width, fixture.height), "{name}");
        assert_eq!(encode_pixels(width, height, &pixels), source, "{name}");
    }
}

#[test]
fn pixel_differences_need_an_exact_match() {
    assert_eq!(pixel_differences(2, &[0x102030, 1], &[0x102030, 1]), None);
    let one_step = pixel_differences(2, &[0x102030, 0], &[0x102031, 0]).unwrap();
    assert_eq!(
        one_step,
        "1 pixels differ (max channel difference 1): (0, 0) rust 102030 0.1.0 102031"
    );
    let ours = [0u32; 8];
    let theirs = [0x000300, 0, 1, 1, 1, 1, 1, 0x010000];
    let report = pixel_differences(4, &ours, &theirs).unwrap();
    assert!(
        report.starts_with(
            "7 pixels differ (max channel difference 3): (0, 0) rust 000000 0.1.0 000300, (2, 0)"
        ),
        "{report}"
    );
    assert_eq!(
        report.matches("rust").count(),
        SHOWN_DIFFERENCES,
        "{report}"
    );
    assert!(pixel_differences(1, &[0], &[0, 0]).is_some());
}

/// Fills grey and lights one pixel, keeping a log of its passes.
struct Lamp {
    water: bool,
    passes: Vec<(&'static str, f64)>,
    wet_asked: Cell<usize>,
}

impl Scene for Lamp {
    fn id(&self) -> &str {
        "lamp"
    }
    fn name(&self) -> &str {
        "Lamp"
    }
    fn water(&self) -> bool {
        self.water
    }
    fn snows(&self) -> bool {
        false
    }
    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, _mood: Mood) {
        self.passes.push(("draw", seconds));
        canvas.fill(0xc0c0c0);
    }
    fn lights(&mut self, canvas: &mut Canvas, seconds: f64, _mood: Mood) {
        self.passes.push(("lights", seconds));
        canvas.light(0.0, 0.0, 0xfff3a0);
    }
    fn wet(&self, _x: i32, _y: i32) -> bool {
        self.wet_asked.set(self.wet_asked.get() + 1);
        false
    }
}

fn lamp(water: bool) -> Lamp {
    Lamp {
        water,
        passes: Vec::new(),
        wet_asked: Cell::new(0),
    }
}

#[test]
fn pixels_are_drawn_every_125ms_up_to_the_target_in_pass_order() {
    let mut scene = lamp(false);
    let night = target_mood(MoodSetting::Night, fixture_now());
    let pixels = render_pixels(&mut scene, night, 0.5, 3, 2);
    let mut expected = Vec::new();
    for at in [0.0, 0.125, 0.25, 0.375, 0.5] {
        expected.extend([("draw", at), ("lights", at)]);
    }
    assert_eq!(scene.passes, expected);
    let mut graded = Canvas::new(1, 1);
    graded.fill(0xc0c0c0);
    grade(&mut graded, night);
    assert_eq!(
        pixels[0], 0xfff3a0,
        "lit after grading, recorded without its LIT bit"
    );
    assert!(pixels[1..].iter().all(|&pixel| pixel == graded.pixels[0]));
}

#[test]
fn rain_asks_only_water_scenes_where_the_water_is() {
    let rainy = target_mood(MoodSetting::Rain, fixture_now());
    let mut dry = lamp(false);
    render_pixels(&mut dry, rainy, 0.0, 40, 20);
    assert_eq!(dry.wet_asked.get(), 0);
    let mut pond = lamp(true);
    render_pixels(&mut pond, rainy, 0.0, 40, 20);
    assert!(pond.wet_asked.get() > 0);
}
