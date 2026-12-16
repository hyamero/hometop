//! The wallpaper: a scene in half-block pixels in the mac box's window, sinking into the panel at
//! its bottom, with the greeting and the date over it.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::greeting::greeting;
use crate::state::State;
use crate::ui::draw::set_cell;
use crate::ui::text::{text, width_of};
use crate::view::header::long_clock_text;
use crate::view::palette::{Inks, PANEL, WHITE, ink};
use crate::wallpaper::canvas::{Canvas, grade};
use crate::wallpaper::catalog::{SceneInfo, find_scene};
use crate::wallpaper::mood::{Mood, ease_mood, target_mood};
use crate::wallpaper::scenes::{Scene, Scenes};
use crate::wallpaper::set;
use crate::wallpaper::steady::Steady;

/// The window's shape: the fine canvas, two pixels to a row.
pub const WINDOW_COLUMNS: i32 = set::FINE.width as i32;
pub const WINDOW_ROWS: i32 = set::FINE.height as i32 / 2;

/// The rows a window `columns` wide takes to keep the fine canvas's shape.
pub fn window_rows(columns: i32) -> i32 {
    WINDOW_ROWS * columns / WINDOW_COLUMNS
}

/// The share of the window's height, from the bottom, over which the scene sinks into the panel.
const SINK_SHARE: f64 = 6.0 / 32.0;
const GREETING_INDENT: i32 = 2;
const DATE: u32 = 0xa9b0c0;
const UPPER_HALF: char = '\u{2580}';

const CALM_FPS: f64 = 8.0;
const IDLE_FPS: f64 = 1.0;
const IDLE_AFTER_MS: u64 = 5 * 60_000;

pub fn wants_wallpaper(state: &State) -> bool {
    find_scene(&state.config.wallpaper.scene, &state.scenes).is_some()
}

/// Five minutes without input slow the wallpaper to a frame a second.
pub fn is_idle(idle_ms: u64) -> bool {
    idle_ms >= IDLE_AFTER_MS
}

/// Milliseconds to the next wallpaper tick, unrounded: the caller rounds up to whole milliseconds,
/// as `setTimeout` does.
pub fn delay_ms(idle_ms: u64) -> f64 {
    let fps = if is_idle(idle_ms) { IDLE_FPS } else { CALM_FPS };
    1000.0 / fps
}

/// Where the window is and whether the scene moves in it: an open menu freezes it on the last
/// picture without asking the scene to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window<'a> {
    pub rect: Rect,
    pub frozen: bool,
    pub greeting: Greeting<'a>,
}

/// What goes over the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting<'a> {
    None,
    /// The greeting for this name, and the date.
    For(&'a str),
    /// What the last full frame wrote, so a tick makes no new text.
    Kept,
}

/// A line over the scene: its text, colour and weight.
type Line = (String, u32, bool);

/// What drawing the window did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The scene moves, so the loop keeps ticking.
    pub moving: bool,
    /// The greeting and the date fit over it, so the header leaves them out.
    pub greeted: bool,
}

/// The wallpaper and everything it keeps between frames. The canvas and its steady colours are made
/// again only when the window changes size.
pub struct WallpaperView {
    scenes: Scenes,
    canvas: Option<Canvas>,
    steady: Steady,
    mood: Option<Mood>,
    mood_at: f64,
    started_at: Option<f64>,
    lines: Option<[Line; 2]>,
}

impl Default for WallpaperView {
    fn default() -> WallpaperView {
        WallpaperView {
            scenes: Scenes::new(),
            canvas: None,
            steady: Steady::default(),
            mood: None,
            mood_at: 0.0,
            started_at: None,
            lines: None,
        }
    }
}

/// How a window shows a scene: painted at the scenes' own width, or on the fine canvas when the
/// window is that wide and the scene paints it, each pixel widened to fill the window, the picture
/// kept against the window's bottom edge so a short window keeps the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fit {
    /// The canvas the scene paints, in pixels.
    width: usize,
    height: usize,
    /// The window, in pixels: a cell holds two, one above the other.
    columns: usize,
    rows: usize,
}

impl Fit {
    fn new(rect: Rect, fine: bool) -> Fit {
        let columns = usize::from(rect.width).max(1);
        let rows = usize::from(rect.height) * 2;
        let widest = set::detail_for(columns)
            .filter(|_| fine)
            .map_or(set::WIDTH, |detail| detail.width);
        let width = columns.min(widest);
        Fit {
            width,
            height: (rows * width).div_ceil(columns),
            columns,
            rows,
        }
    }

    /// The canvas pixel shown at window pixel (`x`, `y`).
    fn source(&self, x: usize, y: usize) -> usize {
        let column = x * self.width / self.columns;
        let up = (self.rows - 1 - y) * self.width / self.columns;
        (self.height - 1 - up) * self.width + column
    }
}

/// A scene's pixels and how the window shows them.
struct Picture<'a> {
    pixels: &'a [u32],
    fit: Fit,
}

/// How far pixel row `y` of a window `rows` pixels tall has sunk into the panel: none above the
/// last few rows, all of it on the last, eased so no band shows.
fn sink(y: usize, rows: usize) -> f64 {
    let sinking = rows as f64 * SINK_SHARE;
    let k = ((y as f64 - (rows as f64 - 1.0 - sinking)) / sinking).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The window's colours for cell (`x`, `y`): the upper pixel, then the lower.
fn cell_colors(picture: &Picture, x: usize, y: usize) -> (u32, u32) {
    let rows = picture.fit.rows;
    let pixel = |row: usize| {
        let at = picture.fit.source(x, row);
        let color = picture.pixels.get(at).copied().unwrap_or(0);
        mix(color, PANEL, sink(row, rows))
    };
    (pixel(y * 2), pixel(y * 2 + 1))
}

fn show(buf: &mut Buffer, rect: Rect, picture: &Picture) {
    for row in 0..rect.height {
        for column in 0..rect.width {
            let (upper, lower) = cell_colors(picture, column.into(), row.into());
            let (x, y) = (i32::from(rect.x + column), i32::from(rect.y + row));
            set_cell(buf, x, y, UPPER_HALF, &ink(upper, lower, false, false));
        }
    }
}

fn greeting_lines(state: &State, name: &str) -> [Line; 2] {
    [
        (greeting(state.now, name), WHITE, true),
        (long_clock_text(state.now), DATE, false),
    ]
}

/// The greeting and the long date over the scene, each letter on the blend of the two pixels
/// behind it. False, drawing nothing, when they do not fit.
fn draw_greeting(buf: &mut Buffer, rect: Rect, picture: &Picture, lines: &[Line; 2]) -> bool {
    let room = i32::from(rect.width) - GREETING_INDENT;
    let fits = lines
        .iter()
        .all(|(line, ..)| i32::from(width_of(line)) <= room);
    if !fits || i32::from(rect.height) < lines.len() as i32 + 1 {
        return false;
    }
    for (row, (line, color, bold)) in (1..).zip(lines) {
        let mut x = GREETING_INDENT;
        for letter in line.chars() {
            let (upper, lower) = cell_colors(picture, x as usize, row);
            let style = ink(*color, mix(upper, lower, 0.5), *bold, false);
            let at = (i32::from(rect.x) + x, i32::from(rect.y) + row as i32);
            x = text(
                buf,
                at.0,
                at.1,
                letter.encode_utf8(&mut [0; 4]),
                &style,
                Some(rect),
            ) - i32::from(rect.x);
        }
    }
    true
}

impl WallpaperView {
    /// Through `Ui::set_custom_scenes`, which also drops the kept frame. Returns every scene the
    /// wallpaper can now show.
    pub(crate) fn set_custom_scenes(&mut self, scenes: Vec<Box<dyn Scene>>) -> Vec<SceneInfo> {
        self.scenes.set_custom(scenes);
        self.scenes.listed()
    }

    /// Paints the scene into the window and the greeting over it.
    pub fn draw(&mut self, buf: &mut Buffer, window: Window, state: &State, look: &Inks) -> Shown {
        let rect = window.rect;
        let Some(scene) = self.scenes.find(&state.config.wallpaper.scene) else {
            return Shown::default();
        };
        if rect.width == 0 || rect.height == 0 {
            return Shown::default();
        }
        let target = target_mood(state.config.wallpaper.mood, state.now);
        let mood = match self.mood {
            Some(mood) => ease_mood(mood, target, state.now - self.mood_at),
            None => target,
        };
        self.mood = Some(mood);
        self.mood_at = state.now;
        let fit = Fit::new(rect, scene.paints_fine());
        let (width, height) = (fit.width, fit.height);
        let fits = self
            .canvas
            .as_ref()
            .is_some_and(|canvas| canvas.width == width && canvas.height == height);
        match window.greeting {
            Greeting::None => self.lines = None,
            Greeting::For(name) => self.lines = Some(greeting_lines(state, name)),
            Greeting::Kept => {}
        }
        let lines = &self.lines;
        let greet = |buf: &mut Buffer, picture: &Picture| {
            lines
                .as_ref()
                .is_some_and(|lines| draw_greeting(buf, rect, picture, lines))
        };
        if window.frozen && fits {
            let picture = Picture {
                pixels: self.steady.shown(),
                fit,
            };
            show(buf, rect, &picture);
            let greeted = greet(buf, &picture);
            return Shown {
                moving: false,
                greeted,
            };
        }
        let canvas = match &mut self.canvas {
            Some(canvas) if fits => canvas,
            slot => {
                self.steady = Steady::default();
                slot.insert(Canvas::new(width, height))
            }
        };
        let started_at = *self.started_at.get_or_insert(state.now);
        let seconds = (state.now - started_at) / 1000.0;
        scene.draw(canvas, seconds, mood);
        if let Some(failure) = scene.failure() {
            show(buf, rect, &Picture { pixels: &[], fit });
            let (x, y) = (i32::from(rect.x), i32::from(rect.y));
            text(buf, x, y, failure, &look.faint, Some(rect));
            return Shown::default();
        }
        if scene.graded() {
            grade(canvas, mood);
        }
        scene.lights(canvas, seconds, mood);
        let picture = Picture {
            pixels: self.steady.settle(&canvas.pixels),
            fit,
        };
        show(buf, rect, &picture);
        let greeted = greet(buf, &picture);
        Shown {
            moving: !window.frozen,
            greeted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::ui::draw::rgb_of;
    use crate::view::Action;
    use crate::view::testing::App;
    use crate::wallpaper::custom::Library;
    use crate::wallpaper::mood::MoodSetting;
    use std::cell::Cell;
    use std::rc::Rc;

    /// The window's top left at 120 × 40: just inside the mac box's border, on its first row.
    const LEFT: u16 = 2;
    const TOP: u16 = 3;

    fn open_scene(scene: &str, mood: MoodSetting) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.to_string();
        state.config.wallpaper.mood = mood;
        App::open(state, 120, 62)
    }

    /// The column `needle` starts at on `line`, counting cells rather than bytes.
    fn column_in(line: &str, needle: &str) -> Option<usize> {
        line.find(needle).map(|at| line[..at].chars().count())
    }

    fn symbol(app: &App, x: u16, y: u16) -> String {
        app.buf[(x, y)].symbol().to_string()
    }

    /// The window's cells as (upper, lower) colours.
    fn window_colors(app: &App) -> Vec<(Option<u32>, Option<u32>)> {
        let rows = TOP..TOP + ROWS_AT_120;
        rows.flat_map(|y| (LEFT..LEFT + COLUMNS_AT_120).map(move |x| (x, y)))
            .map(|(x, y)| (app.fg(x, y), app.bg(x, y)))
            .collect()
    }

    /// A script scene: fills with one colour, counts its draws, and may have failed.
    struct Script {
        id: &'static str,
        name: &'static str,
        color: u32,
        draws: Rc<Cell<u32>>,
        failure: Option<&'static str>,
    }

    impl Scene for Script {
        fn id(&self) -> &str {
            self.id
        }
        fn name(&self) -> &str {
            self.name
        }
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64, _mood: Mood) {
            self.draws.set(self.draws.get() + 1);
            canvas.fill(self.color);
        }
        fn failure(&self) -> Option<&str> {
            self.failure
        }
    }

    fn script(id: &'static str, name: &'static str, color: u32) -> Script {
        Script {
            id,
            name,
            color,
            draws: Rc::default(),
            failure: None,
        }
    }

    fn set_custom(state: &mut State, ui: &mut crate::view::Ui, scenes: Vec<Script>) {
        let boxed = scenes
            .into_iter()
            .map(|scene| Box::new(scene) as Box<dyn Scene>)
            .collect();
        ui.set_custom_scenes(state, boxed);
    }

    /// Opens a 120 × 40 overview showing one script scene.
    fn open_script(scene: Script) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.id.to_string();
        let mut app = App::open(state, 120, 62);
        set_custom(&mut app.state, &mut app.ui, vec![scene]);
        app.draw();
        app
    }

    /// Paints each pixel with where it is, its column above its row, and keeps the canvas's size.
    struct Places {
        size: Rc<Cell<(usize, usize)>>,
    }

    impl Scene for Places {
        fn id(&self) -> &str {
            "places"
        }
        fn name(&self) -> &str {
            "Places"
        }
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64, _mood: Mood) {
            self.size.set((canvas.width, canvas.height));
            let width = canvas.width;
            for (index, pixel) in canvas.pixels.iter_mut().enumerate() {
                *pixel = (((index % width) << 8) | (index / width)) as u32;
            }
        }
        fn graded(&self) -> bool {
            false
        }
    }

    /// Draws the places scene into a window `columns` × `rows` and returns its buffer and the size
    /// of the canvas it was painted on.
    fn draw_places(columns: u16, rows: u16) -> (Buffer, (usize, usize)) {
        let size = Rc::default();
        let mut view = WallpaperView::default();
        let places = Places {
            size: Rc::clone(&size),
        };
        view.set_custom_scenes(vec![Box::new(places)]);
        let mut state = fixture_state();
        state.config.wallpaper.scene = "places".to_string();
        let rect = Rect::new(0, 0, columns, rows);
        let mut buf = Buffer::empty(rect);
        let window = Window {
            rect,
            frozen: false,
            greeting: Greeting::None,
        };
        view.draw(&mut buf, window, &state, crate::view::palette::inks());
        (buf, size.get())
    }

    #[test]
    fn a_window_twice_the_scenes_size_paints_it_at_its_own_size_and_doubles_each_pixel() {
        let (buf, size) = draw_places(2 * set::WIDTH as u16, set::HEIGHT as u16);
        assert_eq!(size, (set::WIDTH, set::HEIGHT));
        let place = |column: u32, row: u32| Some(column << 8 | row);
        for (x, y) in [(0, 0), (1, 0), (2, 1), (51, 5), (90, 7)] {
            let cell = &buf[(x, y)];
            let column = u32::from(x / 2);
            assert_eq!(
                rgb_of(cell.fg),
                place(column, u32::from(y)),
                "upper at {x}, {y}"
            );
            assert_eq!(
                rgb_of(cell.bg),
                place(column, u32::from(y)),
                "lower at {x}, {y}"
            );
        }
    }

    #[test]
    fn a_wider_window_cut_short_paints_a_canvas_as_short_at_the_same_scale() {
        let (buf, size) = draw_places(2 * set::WIDTH as u16, 4);
        assert_eq!(size, (set::WIDTH, 4));
        let rows: Vec<_> = (0..2).map(|y| rgb_of(buf[(0, y)].fg)).collect();
        assert_eq!(rows, [Some(0), Some(1)]);
    }

    /// At 120 columns the window spans the mac box: twice the scenes' width, and as many rows as
    /// keep the fine canvas's shape.
    const COLUMNS_AT_120: u16 = 116;
    const ROWS_AT_120: u16 = 13;
    /// The colour built-in `scene` paints at pixel (`x`, `y`) of the window at 120 columns.
    fn shown_at_120(scene: usize, night: bool, x: usize, y: usize) -> u32 {
        let fit = Fit::new(Rect::new(0, 0, COLUMNS_AT_120, ROWS_AT_120), true);
        set::paint_fine(scene, night, 0.0, set::FINE)[fit.source(x, y)]
    }

    #[test]
    fn the_scene_fills_the_mac_window_with_its_fine_canvas_keeping_its_bottom() {
        let app = open_scene("launch", MoodSetting::Day);
        let bottom = TOP + ROWS_AT_120 - 1;
        let shown = TOP + 3;
        assert_eq!(symbol(&app, LEFT, shown), "▀");
        assert_eq!(app.fg(LEFT, shown), Some(shown_at_120(4, false, 0, 6)));
        assert_eq!(app.bg(LEFT, shown), Some(shown_at_120(4, false, 0, 7)));
        assert_eq!(
            app.fg(LEFT + 1, shown),
            app.fg(LEFT, shown),
            "a pixel a cell and a third wide"
        );
        assert_eq!(
            app.bg(LEFT, bottom),
            Some(PANEL),
            "the bottom sinks into the panel"
        );
        assert_eq!(symbol(&app, LEFT - 1, TOP), "│");
        let under = &app.screen()[usize::from(bottom) + 1];
        assert_eq!(column_in(under, "cpu "), Some(3), "{under}");
        assert!(app.drawn.animating);
    }

    #[test]
    fn a_scene_that_paints_finer_gets_the_finer_canvas_only_once_the_window_is_that_much_wider() {
        let window = |columns: u16| Rect::new(0, 0, columns, window_rows(columns.into()) as u16);
        let wide = Fit::new(window(COLUMNS_AT_120), true);
        assert_eq!(
            (wide.width, wide.height),
            (set::FINE.width, set::FINE.height)
        );
        let finer = Fit::new(window(130), true);
        assert_eq!((finer.width, finer.height), (130, 28));
        assert_eq!(Fit::new(window(129), true).width, 87);
        assert_eq!(Fit::new(window(87), true).width, 87);
        assert_eq!(Fit::new(window(86), true).width, set::WIDTH);
        let plain = Fit::new(window(COLUMNS_AT_120), false);
        assert_eq!(plain.width, set::WIDTH);
    }

    #[test]
    fn the_window_sinks_into_the_panel_over_its_last_six_of_thirty_two_pixel_rows() {
        let rows = 32;
        assert_eq!(sink(24, rows), 0.0);
        assert_eq!(sink(25, rows), 0.0);
        assert!((sink(28, rows) - 0.5).abs() < 0.05);
        assert_eq!(sink(31, rows), 1.0);
        assert_eq!(
            (sink(5, 8), sink(7, 8)),
            (0.0, 1.0),
            "a short window sinks over its share"
        );
        let pixels = vec![0xffffff; set::WIDTH * set::HEIGHT];
        let fit = Fit::new(
            Rect::new(0, 0, set::WIDTH as u16, set::HEIGHT as u16 / 2),
            false,
        );
        let picture = Picture {
            pixels: &pixels,
            fit,
        };
        assert_eq!(cell_colors(&picture, 57, 0), (0xffffff, 0xffffff));
        let (upper, lower) = cell_colors(&picture, 0, 6);
        assert_eq!(upper, mix(0xffffff, PANEL, sink(12, 16)));
        assert_eq!(lower, mix(0xffffff, PANEL, sink(13, 16)));
        assert_eq!(cell_colors(&picture, 20, 7).1, PANEL);
    }

    #[test]
    fn the_greeting_and_date_sit_over_the_scene_and_leave_the_header() {
        let app = open_scene("launch", MoodSetting::Night);
        let screen = app.screen();
        let greeting = greeting(app.state.now, "octo");
        let line = &screen[usize::from(TOP) + 1];
        assert_eq!(column_in(line, &greeting), Some(4), "{line}");
        let date = long_clock_text(app.state.now);
        assert_eq!(column_in(&screen[usize::from(TOP) + 2], &date), Some(4));
        assert!(!screen[0].contains(&date), "the header leaves the date out");
        assert_eq!(app.fg(LEFT + 2, TOP + 1), Some(WHITE));
        assert_eq!(app.fg(LEFT + 2, TOP + 2), Some(DATE));
        let behind = mix(
            shown_at_120(4, true, 2, 2),
            shown_at_120(4, true, 2, 3),
            0.5,
        );
        assert_eq!(app.bg(LEFT + 2, TOP + 1), Some(behind));
    }

    #[test]
    fn night_follows_the_mood_setting() {
        let day = open_scene("ringed", MoodSetting::Day);
        let night = open_scene("ringed", MoodSetting::Night);
        assert_eq!(night.fg(LEFT, TOP + 5), Some(shown_at_120(2, true, 0, 10)));
        assert_ne!(window_colors(&day), window_colors(&night));
    }

    #[test]
    fn too_short_a_mac_box_keeps_its_meters_and_no_window() {
        let app = App::open(fixture_state(), 80, 30);
        assert_ne!(symbol(&app, LEFT, TOP), "▀");
        assert!(!app.drawn.animating);
    }

    #[test]
    fn the_none_scene_shows_no_window() {
        let app = open_scene("none", MoodSetting::Auto);
        assert_ne!(symbol(&app, LEFT, TOP), "▀");
        assert!(!app.drawn.animating);
        assert!(!app.screen().last().unwrap().contains("wallpaper"));
    }

    #[test]
    fn box_5_hides_the_window_and_shows_it_again() {
        let mut app = App::open(fixture_state(), 120, 40);
        assert!(app.screen().last().unwrap().contains("⁵wallpaper"));
        app.press("5");
        assert_eq!(app.state.config.hidden.overview, ["wallpaper"]);
        assert_ne!(symbol(&app, LEFT, TOP), "▀");
        app.press("5");
        assert_eq!(symbol(&app, LEFT, TOP), "▀");
        assert_eq!(app.state.config.wallpaper.scene, "koi");
    }

    #[test]
    fn only_the_overview_has_a_window() {
        let mut app = App::open(fixture_state(), 120, 40);
        app.press("tab");
        assert!(!app.drawn.animating);
        assert!(!app.screen().last().unwrap().contains("wallpaper"));
    }

    #[test]
    fn a_tick_repaints_only_the_window_and_keeps_the_rest_of_the_last_frame() {
        let mut app = App::open(fixture_state(), 120, 40);
        let before = window_colors(&app);
        assert!(app.text().contains("23%"));
        if let Some(system) = &mut app.state.system {
            system.cpu_total = 87.0;
        }
        app.state.now += 5000.0;
        app.tick();
        assert!(
            app.text().contains("23%"),
            "the boxes come from the last frame"
        );
        assert_ne!(window_colors(&app), before, "the scene moved");
        let greeting = greeting(app.state.now, "octo");
        assert!(
            app.screen()[usize::from(TOP) + 1].contains(&greeting),
            "the greeting stays"
        );
        assert!(app.drawn.animating);
        app.ui.invalidate_still();
        app.tick();
        assert!(app.text().contains("87%"), "new data draws a full frame");
    }

    #[test]
    fn c_steps_the_scene_and_d_the_mood() {
        let mut app = App::open(fixture_state(), 120, 40);
        app.press("c");
        assert_eq!(app.state.config.wallpaper.scene, "orbit");
        app.press("d");
        assert_eq!(app.state.config.wallpaper.mood, MoodSetting::Day);
    }

    #[test]
    fn clicking_the_window_steps_the_scene() {
        let mut app = App::open(fixture_state(), 120, 40);
        assert_eq!(
            app.ui.clicks.at(LEFT + 20, TOP + 5),
            Some(Action::NextScene)
        );
        assert!(app.ui.click(LEFT + 20, TOP + 5, &mut app.state));
        assert_eq!(app.state.config.wallpaper.scene, "orbit");
    }

    #[test]
    fn new_custom_scenes_are_listed_after_the_builtins() {
        let mut app = App::open(fixture_state(), 120, 40);
        set_custom(
            &mut app.state,
            &mut app.ui,
            vec![script("custom:lava", "Lava", 1)],
        );
        let ids: Vec<&str> = app
            .state
            .scenes
            .iter()
            .map(|info| info.id.as_str())
            .collect();
        assert_eq!(ids.len(), set::SCENES.len() + 1);
        assert_eq!(ids.last(), Some(&"custom:lava"));
        set_custom(&mut app.state, &mut app.ui, Vec::new());
        assert_eq!(app.state.scenes.len(), set::SCENES.len());
    }

    #[test]
    fn a_script_paints_the_window_graded_and_faded() {
        let app = open_script(script("custom:plain", "plain", 0x336699));
        let mood = target_mood(MoodSetting::Auto, app.state.now);
        let mut canvas = Canvas::new(1, 1);
        canvas.fill(0x336699);
        grade(&mut canvas, mood);
        assert_eq!(app.fg(LEFT + 114, TOP), Some(canvas.pixels[0]));
        let rows = 2 * ROWS_AT_120 as usize;
        let last = ROWS_AT_120 - 1;
        assert_eq!(
            app.fg(LEFT, TOP + last),
            Some(mix(canvas.pixels[0], PANEL, sink(rows - 2, rows)))
        );
        assert_eq!(app.bg(LEFT, TOP + last), Some(PANEL));
    }

    #[test]
    fn a_wallpaper_that_failed_says_why_and_stops_animating() {
        let mut bad = script("custom:bad", "bad", 0x336699);
        bad.failure = Some("bad stopped: boom");
        let app = open_script(bad);
        assert!(app.screen()[usize::from(TOP)].contains("bad stopped: boom"));
        assert!(!app.drawn.animating);
    }

    #[test]
    fn the_menu_freezes_the_window_without_asking_the_scene_to_draw() {
        let count = script("custom:count", "count", 0x336699);
        let draws = Rc::clone(&count.draws);
        let mut app = open_script(count);
        app.press("m");
        let before = draws.get();
        app.press("down");
        app.press("down");
        assert_eq!(draws.get(), before);
        assert!(!app.drawn.animating);
    }

    fn fixtures() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wallpapers")
    }

    fn open_luau(scene: &str) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.to_string();
        state.config.wallpaper.mood = MoodSetting::Day;
        let mut app = App::open(state, 120, 40);
        let scenes = Library::default().scan(&fixtures());
        app.ui.set_custom_scenes(&mut app.state, scenes);
        app.draw();
        app
    }

    #[test]
    fn a_luau_wallpaper_paints_the_window() {
        let app = open_luau("custom:red");
        assert_eq!(app.bg(LEFT + 20, TOP + 6), Some(0xff0000));
        assert!(app.drawn.animating);
    }

    #[test]
    fn a_luau_wallpaper_that_hangs_says_so_in_the_window() {
        let app = open_luau("custom:loops");
        assert!(app.screen()[usize::from(TOP)].contains("loops stopped: too slow ("));
        assert!(!app.drawn.animating);
    }
}
