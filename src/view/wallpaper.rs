//! The wallpaper: a scene in half-block pixels in the mac box's window, with the greeting and the
//! date over it.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::greeting::greeting;
use crate::state::State;
use crate::ui::draw::set_cell;
use crate::ui::text::{text, width_of};
use crate::view::header::long_clock_text;
use crate::view::palette::{Inks, WHITE, ink};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{SceneInfo, find_scene};
use crate::wallpaper::reels;
use crate::wallpaper::scenes::{Scene, Scenes};
use crate::wallpaper::steady::Steady;

/// The window's shape: a reel's, two pixels to a row.
pub const WINDOW_COLUMNS: i32 = reels::WIDTH as i32;
pub const WINDOW_ROWS: i32 = reels::HEIGHT as i32 / 2;

/// The rows a window `columns` wide takes to keep the fine canvas's shape.
pub fn window_rows(columns: i32) -> i32 {
    WINDOW_ROWS * columns / WINDOW_COLUMNS
}

const GREETING_INDENT: i32 = 2;
const DATE: u32 = 0xa9b0c0;
const UPPER_HALF: char = '\u{2580}';
/// WCAG AA for body text: the least contrast a greeting letter keeps against the pixels behind it.
const READABLE_CONTRAST: f64 = 4.5;
const DARKEN_STEP: f64 = 0.92;
const DARKEN_TRIES: usize = 30;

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
/// as `setTimeout` does. A scene that changes in steps says when its next one is due, `step_ms`;
/// idle, nothing ticks faster than a second.
pub fn delay_ms(idle_ms: u64, step_ms: Option<f64>) -> f64 {
    let fps = if is_idle(idle_ms) { IDLE_FPS } else { CALM_FPS };
    let frame = 1000.0 / fps;
    match step_ms {
        Some(step) if is_idle(idle_ms) => step.max(frame),
        Some(step) => step,
        None => frame,
    }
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// The scene moves, so the loop keeps ticking.
    pub moving: bool,
    /// Milliseconds until a scene that changes in steps takes its next.
    pub step_ms: Option<f64>,
    /// The greeting and the date fit over it, so the header leaves them out.
    pub greeted: bool,
}

/// The wallpaper and everything it keeps between frames. The canvas and its steady colours are made
/// again only when the window changes size.
#[derive(Default)]
pub struct WallpaperView {
    scenes: Scenes,
    canvas: Option<Canvas>,
    steady: Steady,
    started_at: Option<f64>,
    lines: Option<[Line; 2]>,
}

/// How a window shows a scene: on a canvas as wide as the scene paints for the window, each pixel
/// widened or narrowed to fill the window, the picture kept against the window's bottom edge so a
/// short window keeps the ground.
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
    fn new(rect: Rect, canvas_width: impl FnOnce(usize) -> usize) -> Fit {
        let columns = usize::from(rect.width).max(1);
        let rows = usize::from(rect.height) * 2;
        let width = canvas_width(columns).max(1);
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

/// The window the Overview gives a scene `columns` cells wide, at its usual shape.
fn window_fit(scene: &dyn Scene, columns: u16) -> Fit {
    let rows = window_rows(i32::from(columns)).clamp(1, i32::from(u16::MAX)) as u16;
    Fit::new(Rect::new(0, 0, columns, rows), |width| {
        scene.canvas_width(width)
    })
}

/// A blank canvas the size `scene` paints for a window `columns` cells wide.
pub fn window_canvas(scene: &dyn Scene, columns: u16) -> Canvas {
    let fit = window_fit(scene, columns);
    Canvas::new(fit.width, fit.height)
}

/// What a window shows: its pixels row by row, two rows to a line of cells.
pub struct WindowPixels {
    pub columns: usize,
    pub rows: usize,
    pub pixels: Vec<u32>,
}

/// The pixels a window `columns` cells wide shows of `canvas`, which `scene` painted at the size
/// `window_canvas` gave, each canvas pixel widened or narrowed as on screen.
pub fn window_pixels(scene: &dyn Scene, canvas: &Canvas, columns: u16) -> WindowPixels {
    let fit = window_fit(scene, columns);
    let pixels = (0..fit.rows)
        .flat_map(|y| (0..fit.columns).map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixels.get(fit.source(x, y)).copied().unwrap_or(0))
        .collect();
    WindowPixels {
        columns: fit.columns,
        rows: fit.rows,
        pixels,
    }
}

/// A scene's pixels and how the window shows them.
struct Picture<'a> {
    pixels: &'a [u32],
    fit: Fit,
}

/// The window's colours for cell (`x`, `y`): the upper pixel, then the lower.
fn cell_colors(picture: &Picture, x: usize, y: usize) -> (u32, u32) {
    let pixel = |row: usize| {
        let at = picture.fit.source(x, row);
        picture.pixels.get(at).copied().unwrap_or(0)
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

/// WCAG relative luminance of `0xrrggbb`.
fn luminance(color: u32) -> f64 {
    let linear = |shift: u32| {
        let channel = f64::from((color >> shift) & 255) / 255.0;
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

fn contrast(a: u32, b: u32) -> f64 {
    let (light, dark) = {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b), a.min(b))
    };
    (light + 0.05) / (dark + 0.05)
}

/// `background` darkened a step at a time until `text` reads on it, or the tries run out.
fn readable_behind(text: u32, background: u32) -> u32 {
    let darker = |color: u32| {
        let channel =
            |shift: u32| ((f64::from((color >> shift) & 255) * DARKEN_STEP) as u32) << shift;
        channel(16) | channel(8) | channel(0)
    };
    let mut color = background;
    for _ in 0..DARKEN_TRIES {
        if contrast(text, color) >= READABLE_CONTRAST {
            break;
        }
        color = darker(color);
    }
    color
}

fn greeting_lines(state: &State, name: &str) -> [Line; 2] {
    [
        (greeting(state.now, name), WHITE, true),
        (long_clock_text(state.now), DATE, false),
    ]
}

/// The greeting and the long date over the scene, each letter on the blend of the two pixels
/// behind it, darkened until it reads. False, drawing nothing, when they do not fit.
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
            let behind = readable_behind(*color, mix(upper, lower, 0.5));
            let style = ink(*color, behind, *bold, false);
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
        let fit = Fit::new(rect, |columns| scene.canvas_width(columns));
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
        if window.frozen
            && let Some(canvas) = self.canvas.as_ref().filter(|_| fits)
        {
            let pixels = if scene.steadied() {
                self.steady.shown()
            } else {
                &canvas.pixels
            };
            let picture = Picture { pixels, fit };
            show(buf, rect, &picture);
            let greeted = greet(buf, &picture);
            return Shown {
                greeted,
                ..Shown::default()
            };
        }
        let canvas = match &mut self.canvas {
            Some(canvas) if fits => canvas,
            slot => {
                self.steady = Steady::default();
                slot.insert(Canvas::new(width, height))
            }
        };
        let started_at = *self.started_at.insert(
            self.started_at
                .filter(|&at| at <= state.now)
                .unwrap_or(state.now),
        );
        let animate = state.config.wallpaper.animate;
        let seconds = if animate {
            (state.now - started_at) / 1000.0
        } else {
            0.0
        };
        scene.draw(canvas, seconds);
        if let Some(failure) = scene.failure() {
            show(buf, rect, &Picture { pixels: &[], fit });
            let (x, y) = (i32::from(rect.x), i32::from(rect.y));
            text(buf, x, y, failure, &look.faint, Some(rect));
            return Shown::default();
        }
        let pixels = if scene.steadied() {
            self.steady.settle(&canvas.pixels)
        } else {
            &canvas.pixels
        };
        let picture = Picture { pixels, fit };
        show(buf, rect, &picture);
        let greeted = greet(buf, &picture);
        let moving = animate && !window.frozen;
        Shown {
            moving,
            step_ms: scene.next_change_ms(seconds).filter(|_| moving),
            greeted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::ui::draw::rgb_of;
    use crate::view::clicks::Action;
    use crate::view::testing::App;
    use crate::wallpaper::custom::Library;
    use crate::wallpaper::reels::REELS;
    use crate::wallpaper::scenes::SCRIPT_WIDTH;
    use std::cell::Cell;
    use std::rc::Rc;

    /// The window's top left at 120 × 40: just inside the mac box's border, on its first row.
    const LEFT: u16 = 2;
    const TOP: u16 = 3;

    fn open_scene(scene: &str) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.to_string();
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
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64) {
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
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64) {
            self.size.set((canvas.width, canvas.height));
            let width = canvas.width;
            for (index, pixel) in canvas.pixels.iter_mut().enumerate() {
                *pixel = (((index % width) << 8) | (index / width)) as u32;
            }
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
    fn a_frozen_reel_keeps_showing_its_last_frame_behind_the_menu() {
        let mut view = WallpaperView::default();
        let mut state = fixture_state();
        state.config.wallpaper.scene = "zip".to_string();
        let rect = Rect::new(0, 0, COLUMNS_AT_120, ROWS_AT_120);
        let draw = |view: &mut WallpaperView, frozen: bool| {
            let mut buf = Buffer::empty(rect);
            let window = Window {
                rect,
                frozen,
                greeting: Greeting::None,
            };
            view.draw(&mut buf, window, &state, crate::view::palette::inks());
            buf
        };
        let live = draw(&mut view, false);
        assert_eq!(draw(&mut view, true), live);
    }

    #[test]
    fn a_window_twice_a_scripts_size_paints_it_at_its_own_size_and_doubles_each_pixel() {
        let (buf, size) = draw_places(2 * SCRIPT_WIDTH as u16, 16);
        assert_eq!(size, (SCRIPT_WIDTH, 16));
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
        let (buf, size) = draw_places(2 * SCRIPT_WIDTH as u16, 4);
        assert_eq!(size, (SCRIPT_WIDTH, 4));
        let rows: Vec<_> = (0..2).map(|y| rgb_of(buf[(0, y)].fg)).collect();
        assert_eq!(rows, [Some(0), Some(1)]);
    }

    /// At 120 columns the window spans the mac box, as many rows as keep a reel's shape.
    const COLUMNS_AT_120: u16 = 116;
    const ROWS_AT_120: u16 = 13;

    fn reel_fit(rect: Rect) -> Fit {
        Fit::new(rect, |_| reels::WIDTH)
    }

    /// The colour reel `id`'s first frame shows at pixel (`x`, `y`) of the window at 120 columns.
    fn shown_at_120(id: &str, x: usize, y: usize) -> u32 {
        let reel = REELS.iter().find(|reel| reel.id == id).expect("a reel");
        let fit = reel_fit(Rect::new(0, 0, COLUMNS_AT_120, ROWS_AT_120));
        reel.frames()[0][fit.source(x, y)]
    }

    #[test]
    fn the_reel_fills_the_mac_window_keeping_its_bottom() {
        let app = open_scene("zip");
        let bottom = TOP + ROWS_AT_120 - 1;
        let shown = TOP + 3;
        assert_eq!(symbol(&app, LEFT, shown), "▀");
        assert_eq!(app.fg(LEFT, shown), Some(shown_at_120("zip", 0, 6)));
        assert_eq!(app.bg(LEFT, shown), Some(shown_at_120("zip", 0, 7)));
        assert_eq!(
            app.bg(LEFT, bottom),
            Some(shown_at_120("zip", 0, 2 * usize::from(ROWS_AT_120) - 1)),
            "the bottom shows the scene, unfaded"
        );
        assert_eq!(symbol(&app, LEFT - 1, TOP), "│");
        let under = &app.screen()[usize::from(bottom) + 1];
        assert_eq!(column_in(under, "cpu "), Some(3), "{under}");
        assert!(app.drawn.animating);
    }

    #[test]
    fn a_reel_paints_its_own_size_in_any_window_and_a_window_its_size_shows_it_cell_for_cell() {
        let window = |columns: u16| Rect::new(0, 0, columns, window_rows(columns.into()) as u16);
        let wide = reel_fit(window(COLUMNS_AT_120));
        assert_eq!((wide.width, wide.height), (reels::WIDTH, reels::HEIGHT));
        assert_eq!(reel_fit(window(130)).width, reels::WIDTH);
        assert_eq!(reel_fit(window(60)).width, reels::WIDTH);
        let exact = reel_fit(window(87));
        assert_eq!((exact.rows, exact.height), (20, 20));
        assert_eq!(exact.source(5, 0), 5);
        assert_eq!(exact.source(86, 19), 19 * 87 + 86);
    }

    #[test]
    fn the_window_shows_every_pixel_row_as_drawn_down_to_its_last() {
        let pixels = vec![0xffffff; SCRIPT_WIDTH * 16];
        let fit = Fit::new(Rect::new(0, 0, SCRIPT_WIDTH as u16, 8), |columns: usize| {
            columns.min(SCRIPT_WIDTH)
        });
        let picture = Picture {
            pixels: &pixels,
            fit,
        };
        for row in 0..8 {
            assert_eq!(cell_colors(&picture, 0, row), (0xffffff, 0xffffff));
        }
    }

    #[test]
    fn the_greeting_and_date_sit_over_the_scene_and_leave_the_header() {
        let app = open_scene("kage");
        let screen = app.screen();
        let greeting = greeting(app.state.now, "octo");
        let line = &screen[usize::from(TOP) + 1];
        assert_eq!(column_in(line, &greeting), Some(4), "{line}");
        let date = long_clock_text(app.state.now);
        assert_eq!(column_in(&screen[usize::from(TOP) + 2], &date), Some(4));
        assert!(!screen[0].contains(&date), "the header leaves the date out");
        assert_eq!(app.fg(LEFT + 2, TOP + 1), Some(WHITE));
        assert_eq!(app.fg(LEFT + 2, TOP + 2), Some(DATE));
        let behind = mix(shown_at_120("kage", 2, 2), shown_at_120("kage", 2, 3), 0.5);
        assert_eq!(
            app.bg(LEFT + 2, TOP + 1),
            Some(readable_behind(WHITE, behind))
        );
    }

    #[test]
    fn a_letter_darkens_what_is_behind_it_until_it_reads() {
        assert_eq!(
            readable_behind(WHITE, 0x101820),
            0x101820,
            "already readable"
        );
        let lightened = readable_behind(WHITE, 0xd0d0d0);
        assert!(contrast(WHITE, lightened) >= READABLE_CONTRAST);
        assert!(contrast(WHITE, mix(lightened, 0xffffff, 0.05)) < READABLE_CONTRAST + 0.6);
        assert_eq!(
            readable_behind(0x000000, 0x000000),
            0x000000,
            "gives up after 30 tries"
        );
        assert!((contrast(0xffffff, 0x000000) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn every_reels_greeting_reads_over_any_of_its_frames() {
        for reel in &REELS {
            let mut app = open_scene(reel.id);
            let slot = f64::from(reel.slot_ms);
            for _ in 0..reel.sequence.len() {
                for (row, color) in [(1, WHITE), (2, DATE)] {
                    let y = TOP + row;
                    for x in LEFT + 2..LEFT + 30 {
                        let (fg, bg) = (app.fg(x, y), app.bg(x, y));
                        if fg == Some(color) {
                            let bg = bg.expect("a background");
                            assert!(
                                contrast(color, bg) >= READABLE_CONTRAST,
                                "{} at {x}, {y}",
                                reel.id
                            );
                        }
                    }
                }
                app.state.now += slot;
                app.tick();
            }
        }
    }

    #[test]
    fn a_reel_shows_the_same_art_at_any_hour() {
        let noon = open_scene("smoulder");
        let mut midnight = fixture_state();
        midnight.config.wallpaper.scene = "smoulder".to_string();
        midnight.now += 12.0 * 3_600_000.0;
        let midnight = App::open(midnight, 120, 62);
        let art = |app: &App| {
            (TOP + 3..TOP + ROWS_AT_120)
                .flat_map(|y| {
                    (LEFT..LEFT + COLUMNS_AT_120).map(move |x| (app.fg(x, y), app.bg(x, y)))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(art(&noon), art(&midnight));
    }

    #[test]
    fn a_reel_ticks_only_when_its_frame_changes() {
        let mut app = open_scene("kage");
        assert_eq!(app.drawn.step_ms, Some(450.0));
        app.state.now += 100.0;
        app.tick();
        assert_eq!(app.drawn.step_ms, Some(350.0));
    }

    #[test]
    fn a_clock_set_back_restarts_the_reel_instead_of_stalling_it() {
        let mut app = open_scene("kage");
        app.state.now -= 3_600_000.0;
        app.tick();
        assert_eq!(app.drawn.step_ms, Some(450.0));
    }

    #[test]
    fn with_animation_off_the_window_holds_the_first_frame_and_stops_ticking() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "zip".to_string();
        state.config.wallpaper.animate = false;
        let mut app = App::open(state, 120, 62);
        let first = window_colors(&app);
        assert!(!app.drawn.animating);
        assert_eq!(app.drawn.step_ms, None);
        app.state.now += 450.0;
        app.ui.invalidate_still();
        app.tick();
        assert_eq!(window_colors(&app), first);
        assert_eq!(app.fg(LEFT, TOP + 3), Some(shown_at_120("zip", 0, 6)));
    }

    #[test]
    fn too_short_a_mac_box_keeps_its_meters_and_no_window() {
        let app = App::open(fixture_state(), 80, 30);
        assert_ne!(symbol(&app, LEFT, TOP), "▀");
        assert!(!app.drawn.animating);
    }

    #[test]
    fn the_none_scene_shows_no_window() {
        let app = open_scene("none");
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
        assert_eq!(app.state.config.wallpaper.scene, "sandcastle");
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
    fn c_steps_the_scene() {
        let mut app = App::open(fixture_state(), 120, 40);
        app.press("c");
        assert_eq!(app.state.config.wallpaper.scene, "zip");
    }

    #[test]
    fn clicking_the_window_steps_the_scene() {
        let mut app = App::open(fixture_state(), 120, 40);
        assert_eq!(
            app.ui.clicks.at(LEFT + 20, TOP + 5),
            Some(Action::NextScene)
        );
        assert!(app.ui.click(LEFT + 20, TOP + 5, &mut app.state));
        assert_eq!(app.state.config.wallpaper.scene, "zip");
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
        assert_eq!(ids.len(), REELS.len() + 1);
        assert_eq!(ids.last(), Some(&"custom:lava"));
        set_custom(&mut app.state, &mut app.ui, Vec::new());
        assert_eq!(app.state.scenes.len(), REELS.len());
    }

    #[test]
    fn a_script_paints_the_window_as_drawn() {
        let app = open_script(script("custom:plain", "plain", 0x336699));
        assert_eq!(app.fg(LEFT + 114, TOP), Some(0x336699));
        let last = ROWS_AT_120 - 1;
        assert_eq!(app.fg(LEFT, TOP + last), Some(0x336699));
        assert_eq!(app.bg(LEFT, TOP + last), Some(0x336699));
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
