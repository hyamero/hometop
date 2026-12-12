//! Wallpapers written in Luau, from the wallpapers folder. A script returns
//! `{ name?, surface? = "water", draw = function(canvas, seconds, mood) }` and runs in its own
//! sandboxed VM, stopped when it is too slow or fails, until its file changes.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use mlua::chunk::ChunkMode;
use mlua::thread::{Thread, ThreadStatus};
use mlua::{
    AnyUserData, FromLuaMulti, Function, InterruptHandle, IntoLuaMulti, Lua, LuaOptions,
    MultiValue, StdLib, Table, UserData, UserDataFields, UserDataMethods, Value, VmState,
};

use crate::core::num::{js_round, to_int32};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::scenes::Scene;

const EXTENSION: &str = "luau";
/// What every script scene's id starts with.
pub const CUSTOM_PREFIX: &str = "custom:";
const SLOW_MS: f64 = 25.0;
const STALL: Duration = Duration::from_millis(250);
const JUDGED_FRAMES: usize = 30;
const LOAD_LIMIT: Duration = Duration::from_secs(2);
const MEMORY_LIMIT: usize = 64 * 1024 * 1024;
/// How often the watchdog asks again once a script is past its deadline and still running.
const NUDGE: Duration = Duration::from_millis(5);

/// A script file as it was when loaded: its scene id and modification time.
type Version = (String, SystemTime);

/// A script longer than this is left out rather than read.
const MAX_SCRIPT_BYTES: u64 = 1024 * 1024;

/// The scripts found so far, kept across scans. A file that has not changed hands back the scene
/// already loaded, its VM, state and any failure included; a file that would not load is not run
/// again until it changes. The app keeps one for
/// its whole life.
#[derive(Default)]
pub struct Library {
    loaded: HashMap<Version, Rc<CustomScene>>,
    unloadable: HashSet<Version>,
}

impl Library {
    /// Every `*.luau` script in `dir` that returns a table with a `draw` function, sorted by file
    /// name. Runs the top level of each new or edited script here, for up to two seconds each.
    pub fn scan(&mut self, dir: &Path) -> Vec<Box<dyn Scene>> {
        self.scan_within(dir, LOAD_LIMIT)
    }

    fn scan_within(&mut self, dir: &Path, limit: Duration) -> Vec<Box<dyn Scene>> {
        let mut loaded = HashMap::new();
        let mut unloadable = HashSet::new();
        let mut scenes: Vec<Box<dyn Scene>> = Vec::new();
        for path in list_scripts(dir) {
            let Some((file, version)) = open_script(&path) else {
                continue;
            };
            let scene = match self.loaded.remove(&version) {
                Some(scene) => Some(scene),
                None if self.unloadable.contains(&version) => None,
                None => load_script(&path, file, &version, limit).map(Rc::new),
            };
            match scene {
                Some(scene) => {
                    scenes.push(Box::new(Rc::clone(&scene)));
                    loaded.insert(version, scene);
                }
                None => {
                    unloadable.insert(version);
                }
            }
        }
        self.loaded = loaded;
        self.unloadable = unloadable;
        scenes
    }
}

/// Sorted as JavaScript's `sort()` compares names: by UTF-16 code units.
fn list_scripts(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut scripts: Vec<(Vec<u16>, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == EXTENSION)
        })
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().encode_utf16().collect();
            Some((name, path))
        })
        .collect();
    scripts.sort();
    scripts.into_iter().map(|(_, path)| path).collect()
}

/// The script at `path`, if it is a regular file, or a link to one. Opened without blocking, so a
/// FIFO named like a script cannot hold up the scan.
fn open_script(path: &Path) -> Option<(File, Version)> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok().filter(Metadata::is_file)?;
    let stem = path.file_stem()?.to_string_lossy();
    Some((
        file,
        (format!("{CUSTOM_PREFIX}{stem}"), meta.modified().ok()?),
    ))
}

fn read_script(file: File) -> Option<Vec<u8>> {
    let mut source = Vec::new();
    file.take(MAX_SCRIPT_BYTES + 1)
        .read_to_end(&mut source)
        .ok()?;
    (source.len() as u64 <= MAX_SCRIPT_BYTES).then_some(source)
}

fn load_script(path: &Path, file: File, version: &Version, limit: Duration) -> Option<CustomScene> {
    let source = read_script(file)?;
    let (script, exports) = Script::load(&path.file_name()?.to_string_lossy(), &source, limit)?;
    let stem = version.0.strip_prefix(CUSTOM_PREFIX).unwrap_or(&version.0);
    Some(CustomScene {
        id: version.0.clone(),
        name: exports.name.unwrap_or_else(|| stem.to_string()),
        water: exports.water,
        loading: LOADINGS.fetch_add(1, Ordering::Relaxed),
        running: RefCell::new(Running {
            script,
            guard: Guard::default(),
        }),
        failure: OnceCell::new(),
    })
}

/// Counts every load of a script, so each loaded scene is told apart from the one before it.
static LOADINGS: AtomicU64 = AtomicU64::new(1);

/// A script's own VM and what it handed back. The runner goes first so its watchdog is joined
/// before the VM it interrupts is closed.
struct Script {
    runner: Runner,
    draw: Function,
    canvas: AnyUserData,
    mood: Table,
    _lua: Lua,
}

/// What the script's table says about the scene besides how to draw it.
struct Exports {
    name: Option<String>,
    water: bool,
}

enum Outcome {
    Drawn,
    Stalled,
    Failed(String),
}

/// The deadline the watchdog thread waits for, under the lock both sides take to arm or disarm.
#[derive(Default)]
struct Alarm {
    deadline: Option<Instant>,
    closed: bool,
}

/// Stops a script at a deadline from a thread of its own. Luau only calls an interrupt callback
/// once one is armed, so a script that is on time pays nothing for it, where a callback that
/// checks the clock runs at every loop and call and costs the nebula fixture 40%.
struct Watchdog {
    alarm: Arc<(Mutex<Alarm>, Condvar)>,
    interrupt: InterruptHandle,
    thread: Option<JoinHandle<()>>,
}

impl Watchdog {
    fn new(interrupt: InterruptHandle) -> std::io::Result<Watchdog> {
        let alarm = Arc::new((Mutex::new(Alarm::default()), Condvar::new()));
        let watched = Arc::clone(&alarm);
        let handle = interrupt.clone();
        let thread = std::thread::Builder::new()
            .name("wallpaper-watchdog".to_string())
            .spawn(move || watch(&watched, &handle))?;
        Ok(Watchdog {
            alarm,
            interrupt,
            thread: Some(thread),
        })
    }

    fn arm(&self, deadline: Instant) {
        let (alarm, wake) = &*self.alarm;
        lock(alarm).deadline = Some(deadline);
        wake.notify_one();
    }

    /// Under the lock, so an alarm that went off as the script returned cannot carry over into
    /// the next run.
    fn disarm(&self) {
        let mut alarm = lock(&self.alarm.0);
        alarm.deadline = None;
        self.interrupt.disarm();
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        let (alarm, wake) = &*self.alarm;
        lock(alarm).closed = true;
        wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A poisoned lock still holds a usable deadline.
fn lock(alarm: &Mutex<Alarm>) -> MutexGuard<'_, Alarm> {
    alarm.lock().unwrap_or_else(PoisonError::into_inner)
}

fn watch(alarm: &(Mutex<Alarm>, Condvar), interrupt: &InterruptHandle) {
    let (alarm, wake) = alarm;
    let mut state = lock(alarm);
    while !state.closed {
        state = match state.deadline {
            None => wake.wait(state).unwrap_or_else(PoisonError::into_inner),
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    interrupt.arm();
                    state.deadline = Some(now + NUDGE);
                    state
                } else {
                    let (state, _) = wake
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(PoisonError::into_inner);
                    state
                }
            }
        };
    }
}

/// A VM with only maths, strings, tables and bit32: no files, processes, loaders or terminal.
/// Past its deadline the script is first yielded, which `pcall` cannot catch; where it cannot
/// yield, inside a library function calling back into it, it is sent errors until one gets out,
/// and its own `pcall` and `xpcall` pass them on.
fn sandbox() -> mlua::Result<(Lua, Runner)> {
    let libs = StdLib::MATH | StdLib::STRING | StdLib::TABLE | StdLib::BIT;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    let stopped = Rc::new(Cell::new(false));
    pass_stops_through_catches(&lua, &stopped)?;
    let globals = lua.globals();
    // mlua adds a file-system `require` and `loadstring` to every Luau VM.
    globals.raw_set("require", Value::Nil)?;
    globals.raw_set("loadstring", Value::Nil)?;
    // Luau's `print` writes to stdout, which would tear the screen hometop draws there.
    globals.raw_set("print", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    lua.sandbox(true)?;
    let flag = Rc::clone(&stopped);
    let interrupt = lua.set_interrupt_oneshot(move |_| {
        if flag.replace(true) {
            Err(mlua::Error::runtime("stopped"))
        } else {
            Ok(VmState::Yield)
        }
    });
    let watchdog = Watchdog::new(interrupt).map_err(mlua::Error::external)?;
    let thread = lua.create_thread(lua.create_function(|_, ()| Ok(()))?)?;
    let runner = Runner {
        watchdog,
        stopped,
        thread,
    };
    Ok((lua, runner))
}

/// Wraps `pcall` and `xpcall` in Luau functions, which stay yieldable, that raise the stop again
/// once it has come. The originals live only in the wrappers' upvalues, out of the script's reach.
const CATCHES: &str = "local pcall, xpcall, check = ...
return function(...) return check(pcall(...)) end, function(...) return check(xpcall(...)) end";

fn pass_stops_through_catches(lua: &Lua, stopped: &Rc<Cell<bool>>) -> mlua::Result<()> {
    let stopped = Rc::clone(stopped);
    let check = lua.create_function(move |_, results: MultiValue| {
        if stopped.get() {
            Err(mlua::Error::runtime("stopped"))
        } else {
            Ok(results)
        }
    })?;
    let globals = lua.globals();
    let originals = (
        globals.raw_get::<Function>("pcall")?,
        globals.raw_get::<Function>("xpcall")?,
        check,
    );
    let (pcall, xpcall) = lua
        .load(CATCHES)
        .set_name("=hometop")
        .call::<(Function, Function)>(originals)?;
    globals.raw_set("pcall", pcall)?;
    globals.raw_set("xpcall", xpcall)
}

impl Script {
    /// Runs the script's top level, stopped at `limit`. `None` when it fails, takes too long or
    /// returns no table with a `draw` function.
    fn load(file: &str, source: &[u8], limit: Duration) -> Option<(Script, Exports)> {
        let (lua, runner) = sandbox().ok()?;
        let chunk = lua
            .load(source)
            .set_name(format!("@{file}"))
            .set_mode(ChunkMode::Text)
            .into_function()
            .ok()?;
        let Ran::Returned(Value::Table(table)) = runner.run(&chunk, (), Instant::now() + limit)
        else {
            return None;
        };
        let draw = table.raw_get::<Option<Function>>("draw").ok()??;
        let name = match table.raw_get::<Value>("name").ok()? {
            Value::String(name) if !name.as_bytes().is_empty() => Some(name.to_string_lossy()),
            _ => None,
        };
        let water = matches!(
            table.raw_get::<Value>("surface").ok()?,
            Value::String(surface) if surface.as_bytes() == b"water"
        );
        let canvas = lua.create_userdata(ScriptCanvas(Canvas::new(0, 0))).ok()?;
        let mood = lua.create_table().ok()?;
        let script = Script {
            runner,
            draw,
            canvas,
            mood,
            _lua: lua,
        };
        Some((script, Exports { name, water }))
    }

    /// Lends `canvas` to the script for one call of `draw`, stopped at `deadline`.
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        seconds: f64,
        mood: Mood,
        deadline: Instant,
    ) -> Outcome {
        if let Err(error) = self.set_mood(mood) {
            return Outcome::Failed(message(&error));
        }
        if self.lend(canvas).is_err() {
            return Outcome::Failed("the canvas is in use".to_string());
        }
        let args = (&self.canvas, seconds, &self.mood);
        let ran = self.runner.run(&self.draw, args, deadline);
        let returned = self.lend(canvas);
        match (ran, returned) {
            (Ran::Stopped, _) => Outcome::Stalled,
            (Ran::Failed(error), _) | (Ran::Returned(()), Err(error)) => {
                Outcome::Failed(message(&error))
            }
            (Ran::Returned(()), Ok(())) => Outcome::Drawn,
        }
    }

    fn set_mood(&self, mood: Mood) -> mlua::Result<()> {
        self.mood.raw_set("daylight", mood.daylight)?;
        self.mood.raw_set("rain", mood.rain)?;
        self.mood.raw_set("warmth", mood.warmth)
    }

    /// Swaps `canvas` with the one the script holds, so no pixel is copied.
    fn lend(&self, canvas: &mut Canvas) -> mlua::Result<()> {
        self.canvas
            .borrow_mut_scoped::<ScriptCanvas, _>(|held| std::mem::swap(&mut held.0, canvas))
    }
}

enum Ran<R> {
    Returned(R),
    Stopped,
    Failed(mlua::Error),
}

/// Runs a script's functions under its watchdog, each as the one coroutine the VM keeps for it,
/// so the watchdog's yield ends a function wherever it is.
struct Runner {
    watchdog: Watchdog,
    /// Set by the interrupt once the watchdog has stopped the running function.
    stopped: Rc<Cell<bool>>,
    thread: Thread,
}

impl Runner {
    fn run<R: FromLuaMulti>(
        &self,
        function: &Function,
        args: impl IntoLuaMulti,
        deadline: Instant,
    ) -> Ran<R> {
        if let Err(error) = self.thread.reset(function.clone()) {
            return Ran::Failed(error);
        }
        self.stopped.set(false);
        self.watchdog.arm(deadline);
        let resumed = self.thread.resume::<R>(args);
        self.watchdog.disarm();
        let yielded = self.thread.status() == ThreadStatus::Resumable;
        match resumed {
            _ if self.stopped.get() || yielded => Ran::Stopped,
            Ok(returned) => Ran::Returned(returned),
            Err(error) => Ran::Failed(error),
        }
    }
}

/// What the box shows after "stopped: ": the error's own words, without mlua's prefix or a
/// traceback.
fn message(error: &mlua::Error) -> String {
    let words = match error {
        mlua::Error::CallbackError { cause, .. } => return message(cause),
        mlua::Error::BadArgument { to, pos, cause, .. } => {
            return bad_argument(to.as_deref(), *pos, cause);
        }
        mlua::Error::RuntimeError(words) | mlua::Error::MemoryError(words) => words.clone(),
        other => other.to_string(),
    };
    words.lines().next().unwrap_or_default().to_string()
}

/// mlua names a canvas method by its Rust type and counts the canvas itself as argument 1; a
/// script author wrote `canvas:set(x, y, color)`, so the message counts as they do.
fn bad_argument(to: Option<&str>, pos: usize, cause: &mlua::Error) -> String {
    let Some(method) = to.and_then(|to| to.strip_prefix("ScriptCanvas.")) else {
        return format!("bad argument #{pos}: {}", expected(cause));
    };
    if pos <= 1 {
        return format!("call {method} with a colon: canvas:{method}(...)");
    }
    format!(
        "bad argument #{} to canvas:{method}: {}",
        pos - 1,
        expected(cause)
    )
}

fn expected(cause: &mlua::Error) -> String {
    match cause {
        mlua::Error::FromLuaConversionError { from, to, .. } => {
            let wanted = if to.starts_with('f') || to.starts_with('i') || to.starts_with('u') {
                "a number"
            } else {
                to.as_str()
            };
            format!("expected {wanted}, got {from}")
        }
        other => message(other),
    }
}

/// The canvas as a script sees it: `width`, `height`, `get`, `set`, `light` and `fill`.
struct ScriptCanvas(Canvas);

/// `color & 0xffffff` as JavaScript computes it, through `ToInt32`.
fn pixel(color: f64) -> u32 {
    to_int32(color) as u32
}

impl UserData for ScriptCanvas {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // Luau's type errors and `typeof` read `__type`, which mlua fills with the Rust type's name.
        fields.add_meta_field(mlua::MetaMethod::Type, "canvas");
        fields.add_field_method_get("width", |_, canvas| Ok(canvas.0.width));
        fields.add_field_method_get("height", |_, canvas| Ok(canvas.0.height));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("get", |_, canvas, (x, y): (f64, f64)| {
            Ok(canvas.0.get(x, y))
        });
        methods.add_method_mut("set", |_, canvas, (x, y, color): (f64, f64, f64)| {
            canvas.0.set(x, y, pixel(color));
            Ok(())
        });
        methods.add_method_mut("light", |_, canvas, (x, y, color): (f64, f64, f64)| {
            canvas.0.light(x, y, pixel(color));
            Ok(())
        });
        methods.add_method_mut("fill", |_, canvas, color: f64| {
            canvas.0.fill(pixel(color));
            Ok(())
        });
    }
}

/// The times of the last 30 frames, from which a scene is judged too slow to keep.
#[derive(Default)]
struct Guard {
    spent: VecDeque<f64>,
}

impl Guard {
    /// Why the scene must stop after a frame that took `took_ms`, if it must.
    fn judge(&mut self, took_ms: f64) -> Option<String> {
        self.spent.push_back(took_ms);
        if self.spent.len() > JUDGED_FRAMES {
            self.spent.pop_front();
        }
        let average = self.spent.iter().sum::<f64>() / self.spent.len() as f64;
        if took_ms > STALL.as_secs_f64() * 1000.0 {
            Some(too_slow(took_ms))
        } else if self.spent.len() == JUDGED_FRAMES && average > SLOW_MS {
            Some(too_slow(average))
        } else {
            None
        }
    }
}

fn too_slow(ms: f64) -> String {
    format!("too slow ({} ms a frame)", js_round(ms))
}

/// A wallpaper script, guarded: it stops for good, until its file changes, when it fails or
/// is too slow. Shared between the library and the scene list, so a scan can hand it back.
struct CustomScene {
    id: String,
    name: String,
    water: bool,
    loading: u64,
    running: RefCell<Running>,
    failure: OnceCell<String>,
}

struct Running {
    script: Script,
    guard: Guard,
}

impl Scene for Rc<CustomScene> {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn water(&self) -> bool {
        self.water
    }

    fn snows(&self) -> bool {
        false
    }

    fn loading(&self) -> u64 {
        self.loading
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood) {
        if self.failure.get().is_some() {
            return;
        }
        let Running { script, guard } = &mut *self.running.borrow_mut();
        let started = Instant::now();
        let outcome = script.draw(canvas, seconds, mood, started + STALL);
        let took_ms = started.elapsed().as_secs_f64() * 1000.0;
        let reason = match outcome {
            Outcome::Drawn => guard.judge(took_ms),
            Outcome::Stalled => Some(too_slow(took_ms)),
            Outcome::Failed(reason) => Some(reason),
        };
        if let Some(reason) = reason {
            let _ = self.failure.set(format!("{} stopped: {reason}", self.name));
        }
    }

    fn failure(&self) -> Option<&str> {
        self.failure.get().map(String::as_str)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::wallpaper::canvas::Canvas;
    use crate::wallpaper::mood::Mood;
    use std::fs::write;
    use std::path::PathBuf;
    use std::time::Instant;

    const DAY: Mood = Mood {
        daylight: 1.0,
        rain: 0.0,
        warmth: 0.0,
    };

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wallpapers")
    }

    fn ids(scenes: &[Box<dyn Scene>]) -> Vec<(&str, &str)> {
        scenes
            .iter()
            .map(|scene| (scene.id(), scene.name()))
            .collect()
    }

    fn fixture(file: &str) -> Box<dyn Scene> {
        let dir = crate::core::test_dir("wallpaper");
        std::fs::copy(fixtures().join(file), dir.join(file)).expect("copy fixture");
        Library::default()
            .scan(&dir)
            .pop()
            .expect("the fixture loads")
    }

    fn script(dir: &Path, file: &str, source: &str) -> PathBuf {
        let path = dir.join(file);
        write(&path, source).expect("write script");
        path
    }

    /// Moves the file's modification time on, as an edit does.
    pub(crate) fn touch(path: &Path) {
        let edited = SystemTime::now() + Duration::from_secs(5);
        File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(edited))
            .expect("touch the script");
    }

    fn only(dir: &Path, library: &mut Library) -> Box<dyn Scene> {
        let mut scenes = library.scan(dir);
        assert_eq!(scenes.len(), 1);
        scenes.pop().unwrap()
    }

    #[test]
    fn loads_name_and_draws() {
        let scenes = Library::default().scan(&fixtures());
        assert_eq!(
            ids(&scenes),
            [
                ("custom:loops", "loops"),
                ("custom:nebula", "Luau nebula"),
                ("custom:plain", "plain"),
                ("custom:pond", "Still water"),
                ("custom:red", "Red sky"),
            ],
            "scripts that return draw become scenes; others are left out"
        );
        let mut red = fixture("red.luau");
        let mut canvas = Canvas::new(4, 3);
        red.draw(&mut canvas, 0.0, DAY);
        assert_eq!(canvas.pixels, [0xff0000; 12]);
        assert!(red.failure().is_none());
        assert!(!red.water() && !red.snows() && !red.touches());
    }

    #[test]
    fn missing_draw_is_left_out() {
        let dir = crate::core::test_dir("wallpaper");
        std::fs::copy(fixtures().join("nodraw.luau"), dir.join("nodraw.luau")).unwrap();
        std::fs::copy(fixtures().join("broken.luau"), dir.join("broken.luau")).unwrap();
        script(&dir, "number.luau", "return 7\n");
        script(&dir, "throws.luau", "error('no')\n");
        assert!(Library::default().scan(&dir).is_empty());
    }

    #[test]
    fn compiled_bytecode_is_never_loaded() {
        let dir = crate::core::test_dir("wallpaper");
        let bytecode = mlua::chunk::Compiler::new()
            .compile("return { draw = function() end }")
            .expect("compile");
        write(dir.join("compiled.luau"), bytecode).expect("write bytecode");
        assert!(Library::default().scan(&dir).is_empty());
    }

    #[test]
    fn a_missing_wallpapers_folder_gives_no_scenes() {
        let dir = std::env::temp_dir().join("hometop-no-such-folder");
        assert!(Library::default().scan(&dir).is_empty());
    }

    #[test]
    fn an_empty_or_odd_name_falls_back_on_the_file_name() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "a.empty.luau",
            "return { name = '', draw = function() end }\n",
        );
        script(
            &dir,
            "b-number.luau",
            "return { name = 7, draw = function() end }\n",
        );
        let scenes = Library::default().scan(&dir);
        assert_eq!(
            ids(&scenes),
            [
                ("custom:a.empty", "a.empty"),
                ("custom:b-number", "b-number")
            ]
        );
    }

    #[test]
    fn surface_water_makes_a_water_scene() {
        assert!(fixture("pond.luau").water());
        assert!(!fixture("plain.luau").water());
    }

    #[test]
    fn the_script_canvas_reads_sizes_and_pixels_like_0_1_0() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "probe.luau",
            "return { draw = function(canvas, seconds, mood)
                canvas:fill(0x010203)
                canvas:set(0, 0, canvas.width * 16 + canvas.height)
                canvas:set(1.9, 0.2, canvas:get(0, 0) + 1)
                canvas:light(2, 0, 0xff00ff00)
                canvas:set(-1, 0, 0xffffff)
                canvas:set(0 / 0, 0, 0xffffff)
                canvas:set(0, 1, seconds)
                canvas:set(1, 1, mood.daylight * 100 + mood.rain * 10 + mood.warmth)
                canvas:set(2, 1, -1)
            end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        let mut canvas = Canvas::new(3, 2);
        let mood = Mood {
            daylight: 0.5,
            rain: 0.2,
            warmth: 0.3,
        };
        scene.draw(&mut canvas, 9.75, mood);
        assert_eq!(scene.failure(), None);
        assert_eq!(
            canvas.pixels,
            [
                0x32,
                0x33,
                crate::wallpaper::canvas::LIT | 0xff00,
                9,
                52,
                0xffffff
            ]
        );
    }

    #[test]
    fn runtime_error_turns_scene_off() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "bad.luau",
            "local calls = 0
            return { draw = function(canvas)
                calls += 1
                canvas:set(0, 0, calls)
                error('boom')
            end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        let mut canvas = Canvas::new(1, 1);
        scene.draw(&mut canvas, 0.0, DAY);
        scene.draw(&mut canvas, 0.0, DAY);
        assert_eq!(canvas.pixels, [1], "a stopped scene is not drawn again");
        assert_eq!(scene.failure(), Some("bad stopped: bad.luau:5: boom"));
    }

    #[test]
    fn calling_what_the_canvas_lacks_says_so() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "paint.luau",
            "return { draw = function(canvas) canvas:paint(1) end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        scene.draw(&mut Canvas::new(1, 1), 0.0, DAY);
        let failure = scene.failure().unwrap();
        assert!(failure.starts_with("paint stopped: "), "{failure}");
        assert!(failure.contains("paint"), "{failure}");
        assert!(!failure.contains('\n'), "{failure}");
    }

    #[test]
    fn a_wrong_canvas_call_never_names_the_internal_type() {
        let dir = crate::core::test_dir("wallpaper");
        for (file, call) in [
            ("dot.luau", "canvas.set(0, 0, 1)"),
            ("bare.luau", "canvas:set()"),
            ("nothing.luau", "canvas.get()"),
        ] {
            script(
                &dir,
                file,
                &format!("return {{ draw = function(canvas) {call} end }}\n"),
            );
        }
        let failures: Vec<String> = Library::default()
            .scan(&dir)
            .into_iter()
            .map(|mut scene| {
                scene.draw(&mut Canvas::new(1, 1), 0.0, DAY);
                scene.failure().expect("the call fails").to_string()
            })
            .collect();
        assert_eq!(
            failures,
            [
                "bare stopped: bad argument #1 to canvas:set: expected a number, got nil",
                "dot stopped: call set with a colon: canvas:set(...)",
                "nothing stopped: call get with a colon: canvas:get(...)",
            ]
        );
    }

    #[test]
    fn a_type_error_on_the_canvas_calls_it_canvas() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "assign.luau",
            "return { draw = function(canvas) canvas.x = 1 end }\n",
        );
        script(
            &dir,
            "typeof.luau",
            "return { draw = function(canvas) error(typeof(canvas)) end }\n",
        );
        let failures: Vec<String> = Library::default()
            .scan(&dir)
            .into_iter()
            .map(|mut scene| {
                scene.draw(&mut Canvas::new(1, 1), 0.0, DAY);
                scene.failure().expect("the script fails").to_string()
            })
            .collect();
        assert_eq!(
            failures,
            [
                "assign stopped: assign.luau:1: attempt to index canvas with 'x'",
                "typeof stopped: typeof.luau:1: canvas",
            ]
        );
    }

    #[test]
    fn a_scene_that_averages_over_25_ms_a_frame_is_turned_off() {
        let mut guard = Guard::default();
        let verdicts: Vec<_> = (0..30).map(|_| guard.judge(40.0)).collect();
        assert!(verdicts[..29].iter().all(Option::is_none));
        assert_eq!(verdicts[29].as_deref(), Some("too slow (40 ms a frame)"));
    }

    #[test]
    fn the_average_is_over_the_last_30_frames() {
        let mut guard = Guard::default();
        for _ in 0..30 {
            assert_eq!(guard.judge(20.0), None);
        }
        for _ in 0..14 {
            assert_eq!(guard.judge(30.0), None);
        }
        assert_eq!(
            guard.judge(30.4).as_deref(),
            Some("too slow (25 ms a frame)")
        );
    }

    #[test]
    fn one_frame_over_a_quarter_second_turns_a_scene_off_at_once() {
        assert_eq!(
            Guard::default().judge(400.0).as_deref(),
            Some("too slow (400 ms a frame)")
        );
        assert_eq!(Guard::default().judge(250.0), None);
    }

    /// A loaded machine can deschedule the watchdog for a while, so the upper bounds only tell a
    /// stop from a hang.
    const SLACK: Duration = Duration::from_secs(2);

    fn assert_stopped_after(started: Instant, limit: Duration) {
        let took = started.elapsed();
        assert!(took >= limit && took < limit + SLACK, "took {took:?}");
    }

    #[test]
    fn endless_loop_is_interrupted_at_the_stall_limit() {
        let mut scene = fixture("loops.luau");
        let started = Instant::now();
        scene.draw(&mut Canvas::new(2, 2), 0.0, DAY);
        assert_stopped_after(started, STALL);
        let failure = scene.failure().unwrap();
        let ms = failure
            .strip_prefix("loops stopped: too slow (")
            .and_then(|rest| rest.strip_suffix(" ms a frame)"))
            .and_then(|ms| ms.parse::<u128>().ok());
        let stall = STALL.as_millis();
        assert!(
            ms.is_some_and(|ms| ms >= stall && ms < stall + SLACK.as_millis()),
            "{failure}"
        );
    }

    fn stops_at_the_stall_limit(file: &str, source: &str) {
        let dir = crate::core::test_dir("wallpaper");
        script(&dir, file, source);
        let mut scene = only(&dir, &mut Library::default());
        let started = Instant::now();
        scene.draw(&mut Canvas::new(2, 2), 0.0, DAY);
        assert_stopped_after(started, STALL);
        let failure = scene.failure().unwrap_or_default();
        assert!(failure.contains("too slow"), "{failure}");
    }

    #[test]
    fn pcall_cannot_catch_the_stop() {
        stops_at_the_stall_limit(
            "catches.luau",
            "return { draw = function()
                while true do pcall(function() while true do end end) end
            end }\n",
        );
    }

    #[test]
    fn a_loop_inside_a_library_callback_is_stopped_too() {
        stops_at_the_stall_limit(
            "sorts.luau",
            "return { draw = function()
                table.sort({ 3, 2, 1 }, function(a, b) while true do end end)
            end }\n",
        );
    }

    /// A loop that catches every error, run where the script cannot yield.
    const CATCHER: &str =
        "function() while true do pcall(function() while true do end end) end end";

    #[test]
    fn a_catching_loop_in_a_sort_comparator_is_stopped() {
        stops_at_the_stall_limit(
            "sort.luau",
            &format!("return {{ draw = function() table.sort({{ 3, 2, 1 }}, {CATCHER}) end }}\n"),
        );
    }

    #[test]
    fn a_catching_loop_in_a_gsub_replacement_is_stopped() {
        stops_at_the_stall_limit(
            "gsub.luau",
            &format!("return {{ draw = function() string.gsub('abc', '%w', {CATCHER}) end }}\n"),
        );
    }

    #[test]
    fn a_catching_loop_in_a_metamethod_is_stopped() {
        stops_at_the_stall_limit(
            "index.luau",
            &format!(
                "local t = setmetatable({{}}, {{ __index = {CATCHER} }})
                return {{ draw = function() return t.x end }}\n"
            ),
        );
        stops_at_the_stall_limit(
            "less.luau",
            &format!(
                "local meta = {{ __lt = {CATCHER} }}
                local a, b = setmetatable({{}}, meta), setmetatable({{}}, meta)
                return {{ draw = function() return a < b end }}\n"
            ),
        );
    }

    #[test]
    fn a_catching_loop_in_an_xpcall_handler_is_stopped() {
        stops_at_the_stall_limit(
            "handler.luau",
            &format!(
                "return {{ draw = function() xpcall(function() error('x') end, {CATCHER}) end }}\n"
            ),
        );
    }

    #[test]
    fn pcall_and_xpcall_still_catch_errors() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "catch.luau",
            "return { draw = function(canvas)
                local ok, err = pcall(error, 'a')
                local ok2, err2 = xpcall(function() error('b', 0) end, function(e) return e .. '!' end)
                local ok3, a, b = pcall(function() return 1, 2 end)
                if not ok and string.find(err, 'a') and not ok2 and err2 == 'b!' and ok3 and a + b == 3 then
                    canvas:set(0, 0, 7)
                end
            end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        let mut canvas = Canvas::new(1, 1);
        scene.draw(&mut canvas, 0.0, DAY);
        assert_eq!(scene.failure(), None);
        assert_eq!(canvas.pixels, [7]);
    }

    #[test]
    fn a_fifo_a_device_and_an_oversized_file_are_left_out() {
        let dir = crate::core::test_dir("wallpaper");
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join("fifo.luau"))
            .status()
            .expect("run mkfifo");
        assert!(made.success());
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero.luau")).expect("symlink");
        let mut oversized = String::from("return { draw = function() end }\n");
        oversized.push_str(&format!("--{}\n", "x".repeat(1024 * 1024)));
        script(&dir, "huge.luau", &oversized);
        script(
            &dir,
            "linked-target.txt",
            "return { draw = function() end }\n",
        );
        std::os::unix::fs::symlink(dir.join("linked-target.txt"), dir.join("linked.luau"))
            .expect("symlink");
        assert_eq!(
            ids(&Library::default().scan(&dir)),
            [("custom:linked", "linked")],
            "a link to a regular file still counts"
        );
    }

    #[test]
    fn a_script_that_hangs_while_loading_is_skipped_and_the_others_still_load() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "a-good.luau",
            "return { draw = function(c) c:fill(1) end }\n",
        );
        script(&dir, "b-spin.luau", "while true do end\nreturn {}\n");
        script(
            &dir,
            "c-catch.luau",
            "while true do pcall(function() while true do end end) end\nreturn {}\n",
        );
        script(
            &dir,
            "d-sort.luau",
            &format!("table.sort({{ 3, 2, 1 }}, {CATCHER})\nreturn {{}}\n"),
        );
        let limit = Duration::from_millis(300);
        let started = Instant::now();
        let scenes = Library::default().scan_within(&dir, limit);
        assert_eq!(ids(&scenes), [("custom:a-good", "a-good")]);
        assert_stopped_after(started, limit * 3);
    }

    #[test]
    fn edited_file_comes_back() {
        let dir = crate::core::test_dir("wallpaper");
        let source = "return { draw = function() error('boom') end }\n";
        let path = script(&dir, "bad.luau", source);
        let mut library = Library::default();
        only(&dir, &mut library).draw(&mut Canvas::new(1, 1), 0.0, DAY);
        assert_eq!(
            only(&dir, &mut library).failure(),
            Some("bad stopped: bad.luau:1: boom"),
            "a scene stays off when the folder is scanned again"
        );
        touch(&path);
        assert_eq!(
            only(&dir, &mut library).failure(),
            None,
            "an edited script gets another try"
        );
    }

    #[test]
    fn an_unchanged_script_is_handed_back_and_an_edited_one_reloads() {
        let dir = crate::core::test_dir("wallpaper");
        let path = script(
            &dir,
            "count.luau",
            "local frames = 0
            return { draw = function(canvas) frames += 1; canvas:set(0, 0, frames) end }\n",
        );
        script(&dir, "gone.luau", "return { draw = function() end }\n");
        let mut library = Library::default();
        let mut canvas = Canvas::new(1, 1);
        let mut first = library.scan(&dir);
        first[0].draw(&mut canvas, 0.0, DAY);
        std::fs::remove_file(dir.join("gone.luau")).unwrap();
        let mut again = library.scan(&dir);
        assert_eq!(
            ids(&again),
            [("custom:count", "count")],
            "a removed file goes"
        );
        assert_eq!(again[0].loading(), first[0].loading());
        again[0].draw(&mut canvas, 0.0, DAY);
        assert_eq!(canvas.pixels, [2], "the same VM, its top level run once");
        touch(&path);
        let mut edited = library.scan(&dir);
        assert_ne!(edited[0].loading(), first[0].loading());
        edited[0].draw(&mut canvas, 0.0, DAY);
        assert_eq!(canvas.pixels, [1], "an edited script starts afresh");
    }

    #[test]
    fn the_sandbox_has_no_files_processes_or_loaders() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "peek.luau",
            "local seen = {}
            for _, name in { 'os', 'io', 'require', 'loadstring', 'load', 'dofile', 'loadfile',
                             'debug', 'package', 'coroutine', 'utf8', 'buffer' } do
                if _G[name] ~= nil then table.insert(seen, name) end
            end
            print('printing does not reach the terminal')
            local libs = (math and 'math ' or '') .. (string and 'string ' or '')
                .. (table and 'table ' or '') .. (bit32 and 'bit32' or '')
            return { name = table.concat(seen, ',') .. '|' .. libs, draw = function() end }\n",
        );
        let scene = only(&dir, &mut Library::default());
        assert_eq!(scene.name(), "|math string table bit32");
    }

    #[test]
    fn scripts_cannot_change_the_shared_libraries() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "a.luau",
            "return { draw = function(canvas) math.floor = nil end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        scene.draw(&mut Canvas::new(1, 1), 0.0, DAY);
        assert!(
            scene
                .failure()
                .is_some_and(|failure| failure.contains("readonly"))
        );
    }

    #[test]
    fn a_script_that_eats_memory_is_turned_off() {
        let dir = crate::core::test_dir("wallpaper");
        script(
            &dir,
            "hog.luau",
            "local kept = {}
            return { draw = function()
                while true do table.insert(kept, string.rep('x', 1000000) .. #kept) end
            end }\n",
        );
        let mut scene = only(&dir, &mut Library::default());
        scene.draw(&mut Canvas::new(1, 1), 0.0, DAY);
        let failure = scene.failure().unwrap();
        assert!(failure.contains("memory"), "{failure}");
    }

    #[test]
    fn luau_nebula_under_5ms_per_frame_at_200x120() {
        let mut nebula = fixture("nebula.luau");
        let mut canvas = Canvas::new(200, 120);
        let planned = Instant::now();
        nebula.draw(&mut canvas, 0.0, DAY);
        let plan_ms = planned.elapsed().as_secs_f64() * 1000.0;
        let frames = 60;
        let started = Instant::now();
        for frame in 1..=frames {
            nebula.draw(&mut canvas, f64::from(frame) * 0.125, DAY);
        }
        let average_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
        eprintln!(
            "luau nebula 200x120: first frame {plan_ms:.1} ms, then {average_ms:.2} ms a frame"
        );
        // Unoptimised, and sharing the machine with the rest of the suite, the planning frame can
        // pass the quarter-second limit.
        if cfg!(debug_assertions) {
            return;
        }
        assert!(nebula.failure().is_none(), "{:?}", nebula.failure());
        assert!(
            canvas
                .pixels
                .iter()
                .all(|&pixel| pixel & crate::wallpaper::canvas::LIT != 0)
        );
        assert!(average_ms < 5.0, "{average_ms:.2} ms a frame");
    }

    #[test]
    fn the_readme_example_loads_and_paints_every_pixel() {
        let readme = include_str!("../../README.md");
        let start = readme.find("```lua\n").expect("lua example") + "```lua\n".len();
        let example = &readme[start..start + readme[start..].find("```").expect("end")];
        let dir = crate::core::test_dir("wallpaper");
        script(&dir, "example.luau", example);
        let mut scene = only(&dir, &mut Library::default());
        let mut canvas = Canvas::new(40, 20);
        let mood = Mood {
            daylight: 1.0,
            rain: 0.0,
            warmth: 0.5,
        };
        scene.draw(&mut canvas, 3.0, mood);
        assert_eq!(scene.failure(), None);
        assert_eq!(scene.name(), "Dusk");
        assert!(scene.water());
        assert!(canvas.pixels.iter().all(|&pixel| pixel & 0xffffff != 0));
        assert!(
            canvas
                .pixels
                .iter()
                .any(|&pixel| pixel & crate::wallpaper::canvas::LIT != 0)
        );
    }
}
