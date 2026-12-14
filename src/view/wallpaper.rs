//! The wallpaper box: the scene in half-block pixels inside its frame, with the
//! buttons that step the scene, the fish and the mood.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::time::local;
use crate::state::State;
use crate::ui::color::shader;
use crate::ui::text::text;
use crate::view::clicks::{Action, Clicks};
use crate::view::frame::{BoxTitle, Button, Segment, box_inner, draw_box_frame};
use crate::view::palette::Inks;
use crate::wallpaper::canvas::{Canvas, grade, rain, snow};
use crate::wallpaper::catalog::{SceneInfo, find_scene};
use crate::wallpaper::mood::{Mood, Weather, ease_mood, mood_name, target_mood};
use crate::wallpaper::ripples::Ripples;
use crate::wallpaper::scenes::{Scene, Scenes, fish_shown_in};
use crate::wallpaper::steady::Steady;

/// Fewer leftover rows than this leave the wallpaper out.
pub const WALLPAPER_MIN_ROWS: i32 = 5;

const CALM_FPS: f64 = 8.0;
const BUSY_FPS: f64 = 30.0;
const IDLE_FPS: f64 = 1.0;
const IDLE_AFTER_MS: u64 = 5 * 60_000;
const CLICK_STRENGTH: f64 = 3.0;
const TRAIL_STRENGTH: f64 = 0.6;

pub fn wants_wallpaper(state: &State) -> bool {
    find_scene(&state.config.wallpaper.scene, &state.scenes).is_some()
}

/// Five minutes without input slow the wallpaper to a frame a second.
pub fn is_idle(idle_ms: u64) -> bool {
    idle_ms >= IDLE_AFTER_MS
}

/// Milliseconds to the next wallpaper tick, unrounded: the caller rounds up to whole milliseconds,
/// as `setTimeout` does.
pub fn delay_ms(idle_ms: u64, busy: bool) -> f64 {
    let fps = if busy {
        BUSY_FPS
    } else if is_idle(idle_ms) {
        IDLE_FPS
    } else {
        CALM_FPS
    };
    1000.0 / fps
}

/// How a draw treats the wallpaper. `Frozen` repaints the last picture without asking the scene;
/// `Still` keeps the border restored from the last full frame, buttons and click targets included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Live,
    Frozen,
    Still,
}

/// Where the wallpaper box is drawn and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub rect: Rect,
    pub pass: Pass,
    pub number: Option<u32>,
}

/// The wallpaper and everything it keeps between frames. The scenes live as long as the view, so a
/// pond's stepper, phase and swimmers carry on across scene switches; the canvas and its steady
/// colours are made again only when the box changes size.
pub struct WallpaperView {
    scenes: Scenes,
    canvas: Option<Canvas>,
    steady: Steady,
    mood: Option<Mood>,
    mood_at: f64,
    started_at: Option<f64>,
    ripples: Option<Ripples>,
    /// The id of the scene the ripples run on.
    ripples_for: String,
    shored: bool,
    rippled_at: f64,
    pointer_at: Option<(i32, i32)>,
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
            ripples: None,
            ripples_for: String::new(),
            shored: false,
            rippled_at: 0.0,
            pointer_at: None,
        }
    }
}

/// The canvas pixel at the middle of a cell's two half-block pixels.
fn pond_pixel(inner: Rect, x: u16, y: u16) -> (f64, f64) {
    let column = f64::from(x) - f64::from(inner.x);
    let row = f64::from(y) - f64::from(inner.y);
    (column + 0.5, row * 2.0 + 1.0)
}

fn contains(rect: Rect, (x, y): (i32, i32)) -> bool {
    let (left, top) = (i32::from(rect.x), i32::from(rect.y));
    x >= left && x < left + i32::from(rect.width) && y >= top && y < top + i32::from(rect.height)
}

/// Fills `inner` with the canvas-sized `pixels`, two to a cell.
fn show(buf: &mut Buffer, inner: Rect, pixels: &[u32], width: usize) {
    shader(buf, inner, |x, y| {
        let at = usize::from(y) * width + usize::from(x);
        pixels.get(at).copied().unwrap_or(0)
    });
}

impl WallpaperView {
    /// Through `Ui::set_custom_scenes`, which also drops the kept frame. Returns every scene the
    /// wallpaper can now show. Ripples on a script scene go when the scene is loaded afresh, and
    /// stay when the scan handed back the scene they ran on.
    pub(crate) fn set_custom_scenes(&mut self, scenes: Vec<Box<dyn Scene>>) -> Vec<SceneInfo> {
        let rippling = |scenes: &Scenes| {
            scenes
                .custom(&self.ripples_for)
                .map(|scene| scene.loading())
        };
        let before = rippling(&self.scenes);
        self.scenes.set_custom(scenes);
        if rippling(&self.scenes) != before {
            self.ripples = None;
        }
        self.scenes.listed()
    }

    /// Draws the wallpaper box and returns whether the wallpaper keeps moving.
    pub fn draw(
        &mut self,
        buf: &mut Buffer,
        clicks: &mut Clicks,
        pointer: (i32, i32),
        at: Placement,
        state: &State,
        look: &Inks,
    ) -> bool {
        let Some(scene) = self.scenes.wallpaper_scene(&state.config.wallpaper) else {
            return false;
        };
        let target = target_mood(state.config.wallpaper.mood, state.now);
        let mood = match self.mood {
            Some(mood) => ease_mood(mood, target, state.now - self.mood_at),
            None => target,
        };
        self.mood = Some(mood);
        self.mood_at = state.now;
        let inner = match at.pass {
            Pass::Still => box_inner(at.rect),
            Pass::Live | Pass::Frozen => draw_pond_frame(buf, clicks, at, scene, mood, state, look),
        };
        if inner.width == 0 || inner.height == 0 {
            return false;
        }
        let (width, height) = (usize::from(inner.width), usize::from(inner.height) * 2);
        let fits = self
            .canvas
            .as_ref()
            .is_some_and(|canvas| canvas.width == width && canvas.height == height);
        if at.pass == Pass::Frozen && fits {
            show(buf, inner, self.steady.shown(), width);
            return false;
        }
        let canvas = match &mut self.canvas {
            Some(canvas) if fits => canvas,
            slot => {
                self.steady = Steady::default();
                self.ripples = None;
                slot.insert(Canvas::new(width, height))
            }
        };
        let ripples = match &mut self.ripples {
            Some(ripples) if self.ripples_for == scene.id() => ripples,
            slot => {
                self.ripples_for.clear();
                self.ripples_for.push_str(scene.id());
                self.shored = false;
                slot.insert(Ripples::new(width, height))
            }
        };
        let water = scene.water();
        if at.pass == Pass::Live {
            if water {
                clicks.on(inner, Action::Stir(inner));
                let over = contains(inner, pointer);
                if over && self.pointer_at.is_some_and(|at| at != pointer) {
                    let (x, y) = (pointer.0 as u16, pointer.1 as u16);
                    let (x, y) = pond_pixel(inner, x, y);
                    ripples.drop(x, y, TRAIL_STRENGTH);
                }
                self.pointer_at = over.then_some(pointer);
            } else if scene.touches() {
                clicks.on(inner, Action::Touch(inner));
            }
        }
        ripples.advance(state.now - self.rippled_at);
        self.rippled_at = state.now;
        let started_at = *self.started_at.get_or_insert(state.now);
        let seconds = (state.now - started_at) / 1000.0;
        scene.draw(canvas, seconds, mood);
        if water && !self.shored {
            ripples.shore(Some(&|x, y| scene.wet(x, y)));
            self.shored = true;
        }
        if water {
            ripples.refract(canvas);
        }
        if let Some(failure) = scene.failure() {
            let (x, y) = (i32::from(inner.x), i32::from(inner.y));
            text(buf, x, y, failure, &look.faint, Some(inner));
            return false;
        }
        grade(canvas, mood);
        scene.lights(canvas, seconds, mood);
        if scene.snows() {
            snow(canvas, seconds, mood);
        } else {
            let wet = |x, y| scene.wet(x, y);
            let wet: &dyn Fn(i32, i32) -> bool = &wet;
            rain(canvas, seconds, mood, water.then_some(wet));
        }
        let shown = self.steady.settle(&canvas.pixels);
        show(buf, inner, shown, width);
        at.pass != Pass::Frozen
    }

    /// True while a ripple or a click on the scene is still playing out.
    pub fn busy(&mut self, state: &State) -> bool {
        let moving = self.ripples.as_ref().is_some_and(Ripples::moving);
        let scene = self.scenes.find(&state.config.wallpaper.scene);
        moving || scene.is_some_and(|scene| scene.busy())
    }

    /// A click on the water at cell (`x`, `y`) of the pond filling `inner`.
    pub fn stir(&mut self, inner: Rect, x: u16, y: u16) {
        let (x, y) = pond_pixel(inner, x, y);
        if let Some(ripples) = &mut self.ripples {
            ripples.drop(x, y, CLICK_STRENGTH);
        }
    }

    /// A click at cell (`x`, `y`) of a scene not on water filling `inner`.
    pub fn touch(&mut self, state: &State, inner: Rect, x: u16, y: u16) {
        let (x, y) = pond_pixel(inner, x, y);
        if let Some(scene) = self.scenes.wallpaper_scene(&state.config.wallpaper) {
            scene.touch(x.floor() as i32, y.floor() as i32);
        }
    }
}

/// The box's border: the scene, its fish, the mood and their buttons. Returns where the pixels go.
fn draw_pond_frame(
    buf: &mut Buffer,
    clicks: &mut Clicks,
    at: Placement,
    scene: &mut dyn Scene,
    mood: Mood,
    state: &State,
    look: &Inks,
) -> Rect {
    let wallpaper = &state.config.wallpaper;
    let hour = local(state.now).map_or(f64::NAN, |time| f64::from(time.hours));
    let weather = if scene.snows() {
        Weather::Snow
    } else {
        Weather::Rain
    };
    let right = mood_name(wallpaper.mood, mood, hour, weather);
    let fish = fish_shown_in(scene, wallpaper.fish);
    let name = match fish {
        Some(fish) => format!("{} · {}", scene.name(), fish.as_str()),
        None => scene.name().to_string(),
    }
    .to_lowercase();
    let button = |label, hotkey, action| Button {
        label,
        hotkey: Some(hotkey),
        on_press: Some(action),
    };
    let mut buttons = vec![button("scene", "c", Action::NextScene)];
    if fish.is_some() {
        buttons.push(button("fish", "f", Action::NextFish));
    }
    buttons.push(button("mood", "d", Action::StepMood));
    let title = BoxTitle {
        number: at.number,
        name: &name,
        buttons,
        right: vec![Segment::muted(&right)],
        border: None,
        accent: None,
    };
    draw_box_frame(buf, at.rect, &title, look, clicks).rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::view::testing::{App, column_of};
    use crate::wallpaper::custom::Library;
    use crate::wallpaper::custom::tests::touch;
    use crate::wallpaper::fish::FishSetting;
    use crate::wallpaper::mood::MoodSetting;
    use std::cell::Cell;
    use std::rc::Rc;

    const MINUTE: u64 = 60_000;

    fn row_of(app: &App, pieces: &[&str]) -> Option<usize> {
        app.screen()
            .iter()
            .position(|line| pieces.iter().all(|piece| line.contains(piece)))
    }

    fn open_scene(scene: &str) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.to_string();
        App::open(state, 200, 60)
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
        fn water(&self) -> bool {
            false
        }
        fn snows(&self) -> bool {
            false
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

    /// Opens a 200×60 overview showing one script scene.
    fn open_script(scene: Script) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.id.to_string();
        let mut app = App::open(state, 200, 60);
        set_custom(&mut app.state, &mut app.ui, vec![scene]);
        app.press("tab");
        app.press("shift+tab");
        app
    }

    #[test]
    fn a_tall_overview_fills_its_leftover_rows_with_the_wallpaper_above_github() {
        let app = App::open(fixture_state(), 200, 60);
        let pond = row_of(&app, &["nebula├"]).expect("the nebula box is drawn");
        assert!(pond > 0);
        assert!(
            pond < row_of(&app, &["github"]).unwrap(),
            "github stays at the bottom"
        );
        assert!(app.screen()[pond].contains("auto · "));
        assert!(app.drawn.animating);
    }

    #[test]
    fn no_leftover_rows_means_no_wallpaper_and_nothing_to_animate() {
        let app = App::open(fixture_state(), 100, 30);
        assert_eq!(row_of(&app, &["nebula"]), None);
        assert!(!app.drawn.animating);
    }

    #[test]
    fn another_place_and_the_none_scene() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "maple".to_string();
        state.config.wallpaper.mood = MoodSetting::Rain;
        let mut app = App::open(state, 200, 60);
        assert!(row_of(&app, &["maple bridge · ducks├", "rain"]).is_some_and(|row| row > 0));
        app.state.config.wallpaper.scene = "none".to_string();
        app.state.config.wallpaper.mood = MoodSetting::Auto;
        app.press("tab");
        app.press("shift+tab");
        assert_eq!(row_of(&app, &["pond"]), None);
        assert!(!app.drawn.animating);
    }

    #[test]
    fn rain_falls_as_snow_on_the_ridgeline_and_the_border_says_so() {
        let mut state = fixture_state();
        state.config.wallpaper.scene = "ridgeline".to_string();
        state.config.wallpaper.mood = MoodSetting::Rain;
        let app = App::open(state, 200, 60);
        assert!(row_of(&app, &["ridgeline├", "snow├"]).is_some_and(|row| row > 0));
    }

    #[test]
    fn a_wallpaper_tick_repaints_only_the_pond_and_keeps_the_rest_of_the_last_frame() {
        let mut app = App::open(fixture_state(), 200, 60);
        app.draw();
        assert!(app.text().contains("23%"));
        if let Some(system) = &mut app.state.system {
            system.cpu_total = 87.0;
        }
        app.tick();
        assert!(
            app.text().contains("23%"),
            "the boxes come from the last full frame"
        );
        assert!(app.text().contains("nebula"));
        assert!(app.drawn.animating);
        app.ui.invalidate_still();
        app.tick();
        assert!(app.text().contains("87%"), "new data draws a full frame");
    }

    #[test]
    fn a_tick_redraws_the_pond_itself() {
        let mut app = App::open(fixture_state(), 200, 60);
        let top = row_of(&app, &["nebula├"]).unwrap() as u16;
        let before = pond_colors(&app, top);
        app.state.now += 5000.0;
        app.tick();
        assert_ne!(pond_colors(&app, top), before);
    }

    #[test]
    fn the_pond_holds_still_while_the_menu_is_open() {
        let mut app = App::open(fixture_state(), 200, 60);
        app.press("m");
        assert!(row_of(&app, &["nebula"]).is_some_and(|row| row > 0));
        assert!(!app.drawn.animating);
    }

    #[test]
    fn new_custom_scenes_are_listed_after_the_builtins() {
        let mut app = App::open(fixture_state(), 200, 60);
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
        assert_eq!(ids.len(), 8);
        assert_eq!(ids.last(), Some(&"custom:lava"));
        assert_eq!(app.state.scenes[7].name, "Lava");
        set_custom(&mut app.state, &mut app.ui, Vec::new());
        assert_eq!(
            app.state.scenes.len(),
            7,
            "a scan that finds none lists none"
        );
    }

    #[test]
    fn a_click_on_a_wallpaper_script_hits_nothing() {
        let mut app = open_script(script("custom:plain", "plain", 0x336699));
        let top = row_of(&app, &["plain├"]).unwrap() as u16;
        assert!(!app.ui.click(100, top + 4, &mut app.state));
        let mut app = App::open(fixture_state(), 200, 60);
        let top = row_of(&app, &["nebula├"]).unwrap() as u16;
        assert!(
            app.ui.click(100, top + 4, &mut app.state),
            "the nebula flares"
        );
    }

    fn fixtures() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wallpapers")
    }

    /// An overview showing `scene` from the scripts in `dir`, scanned by `library`.
    fn open_luau_in(dir: &std::path::Path, library: &mut Library, scene: &str) -> App {
        let mut state = fixture_state();
        state.config.wallpaper.scene = scene.to_string();
        state.config.wallpaper.mood = MoodSetting::Day;
        let mut app = App::open(state, 200, 60);
        app.ui.set_custom_scenes(&mut app.state, library.scan(dir));
        app.draw();
        app
    }

    fn open_luau(scene: &str) -> App {
        open_luau_in(&fixtures(), &mut Library::default(), scene)
    }

    #[test]
    fn a_luau_wallpaper_paints_the_box() {
        let app = open_luau("custom:red");
        let top = row_of(&app, &["┤⁵red sky├"]).unwrap() as u16;
        assert_eq!(app.bg(100, top + 4), Some(0xff0000));
        assert!(app.drawn.animating);
    }

    #[test]
    fn a_luau_wallpaper_that_hangs_says_so_in_the_box() {
        let app = open_luau("custom:loops");
        let top = row_of(&app, &["┤⁵loops├"]).unwrap();
        assert!(app.screen()[top + 1].contains("loops stopped: too slow ("));
        assert!(!app.drawn.animating);
    }

    #[test]
    fn a_new_scan_keeps_the_ripples_on_an_unchanged_script_pond_and_drops_them_on_an_edited_one() {
        let dir = crate::core::test_dir("wallpaper-view");
        let pond = dir.join("pond.luau");
        std::fs::copy(fixtures().join("pond.luau"), &pond).expect("copy fixture");
        let mut library = Library::default();
        let mut app = open_luau_in(&dir, &mut library, "custom:pond");
        let top = row_of(&app, &["still water├"]).unwrap() as u16;
        app.click(100, top + 4);
        assert!(app.ui.wallpaper_busy(&app.state));
        app.ui.set_custom_scenes(&mut app.state, library.scan(&dir));
        assert!(
            app.ui.wallpaper_busy(&app.state),
            "the same scene keeps its ripples"
        );
        touch(&pond);
        app.ui.set_custom_scenes(&mut app.state, library.scan(&dir));
        assert!(
            !app.ui.wallpaper_busy(&app.state),
            "a reloaded scene starts calm"
        );
    }

    #[test]
    fn a_new_scan_leaves_the_ripples_on_a_builtin_pond() {
        let mut app = open_scene("lily");
        let top = row_of(&app, &["lily cover · koi├"]).unwrap() as u16;
        app.click(100, top + 6);
        assert!(app.ui.wallpaper_busy(&app.state));
        set_custom(&mut app.state, &mut app.ui, Vec::new());
        assert!(app.ui.wallpaper_busy(&app.state));
    }

    #[test]
    fn a_wallpaper_that_failed_says_why_and_stops_animating() {
        let mut bad = script("custom:bad", "bad", 0x336699);
        bad.failure = Some("bad stopped: boom");
        let app = open_script(bad);
        assert!(app.text().contains("bad stopped: boom"));
        assert!(!app.drawn.animating);
    }

    #[test]
    fn the_menu_freezes_the_pond_without_asking_the_scene_to_draw() {
        let count = script("custom:count", "count", 0x336699);
        let draws = Rc::clone(&count.draws);
        let mut app = open_script(count);
        app.press("m");
        let before = draws.get();
        app.press("down");
        app.press("down");
        assert_eq!(draws.get(), before);
        assert!(
            row_of(&app, &["count├"]).is_some_and(|row| row > 0),
            "the frozen pond is still drawn under the menu"
        );
    }

    #[test]
    fn the_pond_is_box_5_on_the_overview_its_number_hides_it_and_shows_it_again() {
        let mut app = App::open(fixture_state(), 200, 60);
        assert!(row_of(&app, &["┤⁵nebula├"]).is_some_and(|row| row > 0));
        app.press("5");
        assert_eq!(app.state.config.hidden.overview, ["wallpaper"]);
        assert_eq!(row_of(&app, &["nebula"]), None);
        assert!(app.screen().last().unwrap().contains("⁵wallpaper"));
        app.press("5");
        assert!(row_of(&app, &["┤⁵nebula├"]).is_some_and(|row| row > 0));
        assert_eq!(
            app.state.config.wallpaper.scene, "nebula",
            "hiding keeps the scene"
        );
    }

    fn border(app: &App) -> String {
        let row = row_of(app, &["┤scene├"]).unwrap_or(0);
        app.screen()[row].clone()
    }

    #[test]
    fn c_steps_scenes_and_d_moods_and_a_pond_border_shows_them_with_the_fish() {
        let mut app = open_scene("lily");
        assert!(border(&app).contains("lily cover · koi├─┤scene├─┤fish├─┤mood├"));
        app.press("c");
        assert_eq!(app.state.config.wallpaper.scene, "shallows");
        for _ in 0..6 {
            app.press("c");
        }
        assert_eq!(
            app.state.config.wallpaper.scene, "lily",
            "none is left to hiding the box"
        );
        app.press("d");
        assert_eq!(app.state.config.wallpaper.mood, MoodSetting::Day);
        assert!(border(&app).contains("day├"));
        let line = border(&app);
        let x = column_of(&line, line.find("scene").unwrap());
        let y = row_of(&app, &["┤scene├"]).unwrap() as u16;
        app.click(x + 1, y);
        assert_eq!(app.state.config.wallpaper.scene, "shallows");
        app.press("c");
        app.press("c");
        assert!(
            border(&app).contains("nebula├─┤scene├─┤mood├"),
            "a scene with no pond has no fish to step"
        );
    }

    #[test]
    fn the_fish_and_mood_buttons_step_them_too() {
        let mut app = open_scene("lily");
        let line = border(&app);
        let y = row_of(&app, &["┤scene├"]).unwrap() as u16;
        let fish = column_of(&line, line.find("┤fish").unwrap()) + 1;
        app.click(fish, y);
        assert_eq!(app.state.config.wallpaper.fish, FishSetting::Goldfish);
        let line = border(&app);
        let mood = column_of(&line, line.find("┤mood").unwrap()) + 1;
        app.click(mood, y);
        assert_eq!(app.state.config.wallpaper.mood, MoodSetting::Day);
    }

    #[test]
    fn f_steps_the_fish_and_every_press_changes_what_swims() {
        let mut app = open_scene("lily");
        let shown = |app: &App| {
            let text = app.text();
            let after = &text[text.find("lily cover · ").unwrap() + "lily cover · ".len()..];
            after[..after.find('├').unwrap()].to_string()
        };
        let seen: Vec<String> = (0..9)
            .map(|_| {
                app.press("f");
                shown(&app)
            })
            .collect();
        assert_eq!(
            seen,
            [
                "goldfish", "medaka", "turtles", "frogs", "catfish", "ducks", "axolotls", "mixed",
                "koi"
            ]
        );
        assert_eq!(
            app.state.config.wallpaper.fish,
            FishSetting::Auto,
            "the place's own fish comes back as auto"
        );
    }

    #[test]
    fn a_chosen_fish_follows_from_pond_to_pond_and_auto_lets_each_pond_pick() {
        let mut app = open_scene("lily");
        app.press("c");
        assert!(row_of(&app, &["clear shallows · mixed├"]).is_some_and(|row| row > 0));
        app.press("c");
        assert!(row_of(&app, &["maple bridge · ducks├"]).is_some_and(|row| row > 0));
        app.press("f");
        let chosen = app.state.config.wallpaper.fish;
        assert_ne!(chosen, FishSetting::Auto);
        for _ in 0..5 {
            app.press("c");
        }
        let name = format!("lily cover · {}├", chosen.as_str());
        assert!(row_of(&app, &[&name]).is_some_and(|row| row > 0));
    }

    #[test]
    fn a_wallpaper_script_has_no_fish_to_step() {
        let mut app = open_script(script("custom:plain", "plain", 0x336699));
        let row = row_of(&app, &["plain├"]).unwrap();
        assert!(app.screen()[row].contains("┤⁵plain├─┤scene├─┤mood├"));
        app.press("f");
        assert_eq!(app.state.config.wallpaper.fish, FishSetting::Auto);
    }

    #[test]
    fn with_no_scene_there_is_no_wallpaper_number_in_the_hint_bar() {
        let app = open_scene("none");
        assert!(!app.screen().last().unwrap().contains("wallpaper"));
    }

    fn pond_colors(app: &App, top: u16) -> Vec<(Option<u32>, Option<u32>)> {
        let mut colors = Vec::new();
        for y in top + 2..top + 12 {
            for x in 60..140 {
                colors.push((app.fg(x, y), app.bg(x, y)));
            }
        }
        colors
    }

    #[test]
    fn the_pointer_over_other_boxes_leaves_the_pond_still() {
        let mut app = open_scene("lily");
        app.hover(10, 3);
        app.hover(20, 3);
        assert!(!app.ui.wallpaper_busy(&app.state));
    }

    #[test]
    fn clicking_the_pond_drops_a_ripple_that_bends_the_water_and_speeds_up_the_frames() {
        let mut app = open_scene("lily");
        let top = row_of(&app, &["lily cover · koi├"]).unwrap() as u16;
        let calm = pond_colors(&app, top);
        assert!(!app.ui.wallpaper_busy(&app.state));
        app.click(100, top + 6);
        app.state.now += 150.0;
        app.hover(10, 3);
        assert!(app.ui.wallpaper_busy(&app.state));
        assert_ne!(pond_colors(&app, top), calm);
    }

    #[test]
    fn moving_the_pointer_across_the_pond_leaves_a_trail_of_ripples() {
        let mut app = open_scene("lily");
        let top = row_of(&app, &["lily cover · koi├"]).unwrap() as u16;
        app.hover(90, top + 5);
        app.hover(96, top + 5);
        assert!(app.ui.wallpaper_busy(&app.state));
    }

    #[test]
    fn clicking_the_bank_leaves_the_pond_still_and_clicking_the_water_ripples_it() {
        let mut app = open_scene("maple");
        let top = row_of(&app, &["maple bridge · ducks├"]).unwrap() as u16;
        app.click(100, top + 1);
        assert!(!app.ui.wallpaper_busy(&app.state), "the top bank");
        app.click(100, top + 8);
        assert!(app.ui.wallpaper_busy(&app.state), "the middle of the pond");
    }

    #[test]
    fn the_wallpaper_runs_at_8_fps_30_while_a_click_plays_out_and_1_after_five_idle_minutes() {
        assert_eq!(delay_ms(0, false), 125.0);
        assert_eq!(crate::core::num::js_round(delay_ms(0, true)), 33.0);
        assert_eq!(delay_ms(5 * MINUTE - 1, false), 125.0);
        assert_eq!(delay_ms(5 * MINUTE, false), 1000.0);
    }

    #[test]
    fn clicking_the_nebula_flares_a_star_and_speeds_up_the_frames_until_it_fades() {
        let mut app = App::open(fixture_state(), 200, 60);
        let top = row_of(&app, &["nebula├"]).unwrap() as u16;
        let calm = pond_colors(&app, top);
        assert!(!app.ui.wallpaper_busy(&app.state));
        app.click(100, top + 6);
        app.state.now += 300.0;
        app.hover(10, 3);
        assert!(app.ui.wallpaper_busy(&app.state));
        assert_ne!(pond_colors(&app, top), calm);
        app.state.now += 5000.0;
        app.hover(12, 3);
        assert!(!app.ui.wallpaper_busy(&app.state));
    }

    #[test]
    fn the_pond_counts_as_idle_from_five_minutes_without_input() {
        assert!(!is_idle(5 * MINUTE - 1));
        assert!(is_idle(5 * MINUTE));
    }

    #[test]
    fn still_pass_keeps_click_targets() {
        let mut app = App::open(fixture_state(), 200, 60);
        let line = border(&app);
        let x = column_of(&line, line.find("scene").unwrap()) + 1;
        let y = row_of(&app, &["┤scene├"]).unwrap() as u16;
        let menu = app.find("m menu").unwrap();
        app.tick();
        app.tick();
        assert!(
            app.ui.click(x, y, &mut app.state),
            "the pond's scene button"
        );
        assert_eq!(app.state.config.wallpaper.scene, "ridgeline");
        assert!(
            app.ui.click(menu.0, menu.1, &mut app.state),
            "the hint bar's menu"
        );
        assert!(app.state.menu.is_some());
    }

    #[test]
    fn a_tip_on_screen_keeps_ticks_full() {
        let mut app = App::open(fixture_state(), 200, 60);
        let (x, y) = app.find("tokens · per day").expect("tokens");
        app.hover(x + 40, y + 4);
        assert!(app.ui.hover.shown(), "the tokens chart's tip");
        if let Some(system) = &mut app.state.system {
            system.cpu_total = 87.0;
        }
        app.tick();
        assert!(app.text().contains("87%"));
    }

    #[test]
    fn a_state_change_in_the_same_turn_as_a_tick_draws_a_full_frame() {
        let mut app = App::open(fixture_state(), 200, 60);
        if let Some(system) = &mut app.state.system {
            system.cpu_total = 87.0;
        }
        app.ui.request_wallpaper_frame();
        app.ui.invalidate_still();
        app.draw();
        assert!(app.text().contains("87%"));
    }

    #[test]
    fn new_custom_scenes_draw_a_full_frame() {
        let mut app = App::open(fixture_state(), 200, 60);
        app.state.config.wallpaper.scene = "custom:plain".to_string();
        set_custom(
            &mut app.state,
            &mut app.ui,
            vec![script("custom:plain", "plain", 1)],
        );
        app.tick();
        assert!(row_of(&app, &["┤⁵plain├"]).is_some());
    }

    /// Busy is read before the tick's frame is drawn, so the tick on which
    /// the ripples come to rest was still armed at 30 fps.
    #[test]
    fn the_tick_that_stills_the_ripples_is_timed_by_busy_read_before_it() {
        let mut app = open_scene("lily");
        let top = row_of(&app, &["lily cover · koi├"]).unwrap() as u16;
        app.click(100, top + 6);
        let mut armed = Vec::new();
        for _ in 0..200 {
            let busy = app.ui.wallpaper_busy(&app.state);
            assert_eq!(
                app.ui.wallpaper_busy(&app.state),
                busy,
                "reading draws nothing"
            );
            let delay = delay_ms(0, busy);
            armed.push(delay);
            app.state.now += delay.ceil();
            app.tick();
            if !app.ui.wallpaper_busy(&app.state) {
                break;
            }
        }
        assert!(
            !app.ui.wallpaper_busy(&app.state),
            "the ripples come to rest"
        );
        assert_eq!(armed.last(), Some(&(1000.0 / 30.0)));
    }

    fn canvas_size(app: &App) -> Option<(usize, usize)> {
        let canvas = app.ui.wallpaper.canvas.as_ref()?;
        Some((canvas.width, canvas.height))
    }

    #[test]
    fn resize_recreates_canvas() {
        let mut app = App::open(fixture_state(), 200, 60);
        let top = row_of(&app, &["nebula├"]).unwrap();
        let below = row_of(&app, &["github"]).unwrap();
        let size = canvas_size(&app).unwrap();
        assert_eq!(size, (200 - 2 - 4, (below - top - 2) * 2));
        let pixels = app
            .ui
            .wallpaper
            .canvas
            .as_ref()
            .map(|canvas| canvas.pixels.as_ptr());
        app.draw();
        app.tick();
        app.state.config.wallpaper.scene = "orbit".to_string();
        app.draw();
        let same = app
            .ui
            .wallpaper
            .canvas
            .as_ref()
            .map(|canvas| canvas.pixels.as_ptr());
        assert_eq!(same, pixels, "a frame of the same size reuses the canvas");
        app.buf = Buffer::empty(Rect::new(0, 0, 180, 60));
        app.draw();
        assert_eq!(canvas_size(&app).map(|(width, _)| width), Some(180 - 2 - 4));
    }

    #[test]
    fn steady_resets_only_on_resize() {
        let mut state = fixture_state();
        state.config.wallpaper.mood = MoodSetting::Day;
        state.config.wallpaper.scene = "custom:a".to_string();
        let mut app = App::open(state, 200, 60);
        let scenes = vec![
            script("custom:a", "a", 0x404040),
            script("custom:b", "b", 0x424242),
        ];
        set_custom(&mut app.state, &mut app.ui, scenes);
        app.draw();
        let top = row_of(&app, &["a├"]).unwrap() as u16;
        let first = pond_colors(&app, top);
        app.state.config.wallpaper.scene = "custom:b".to_string();
        app.draw();
        assert_eq!(pond_colors(&app, top), first, "b is within a shimmer of a");
        app.buf = Buffer::empty(Rect::new(0, 0, 200, 61));
        app.draw();
        app.buf = Buffer::empty(Rect::new(0, 0, 200, 60));
        app.draw();
        assert_ne!(pond_colors(&app, top), first, "a new size shows b as it is");
    }

    /// The lily's own state, read by drawing it once more onto a canvas the size of the view's.
    fn lily_after(app: &mut App) -> Vec<u32> {
        let (width, height) = canvas_size(app).unwrap();
        let mut canvas = Canvas::new(width, height);
        let lily = app.ui.wallpaper.scenes.find("lily").unwrap();
        lily.draw(
            &mut canvas,
            9.0,
            Mood {
                daylight: 1.0,
                rain: 0.0,
                warmth: 0.0,
            },
        );
        canvas.pixels
    }

    #[test]
    fn scene_switch_keeps_pond_stepper() {
        let mut switched = open_scene("lily");
        let mut stayed = open_scene("lily");
        switched.state.config.wallpaper.scene = "nebula".to_string();
        switched.draw();
        for app in [&mut switched, &mut stayed] {
            app.state.now += 5000.0;
            app.state.config.wallpaper.scene = "lily".to_string();
            app.draw();
        }
        assert_eq!(lily_after(&mut switched), lily_after(&mut stayed));
    }
}
