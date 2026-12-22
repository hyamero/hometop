//! `hometop wallpaper …`: list, make, check, preview and pick wallpapers without opening the
//! dashboard, so an agent that can't see a terminal UI can still write one and look at it.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use super::{DEFAULT_COLUMNS, Preview, printable, write_failed};
use crate::config::{config_path, load_config, save_config, wallpapers_dir};
use crate::core::paths::Env;
use crate::core::png;
use crate::view::wallpaper::{WindowPixels, window_canvas, window_pixels};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, find_scene, no_scene};
use crate::wallpaper::custom::{self, CUSTOM_PREFIX, EXTENSION, JUDGED_FRAMES, SLOW_MS, STALL};
use crate::wallpaper::scenes::{Scene, Scenes};

const GUIDE: &str = include_str!("guide.md");
const TEMPLATE: &str = include_str!("template.luau");

/// The wallpaper's frame rate while someone is using hometop.
const FPS: f64 = 8.0;
/// Enough frames for the slowness guard to judge an average, and a few more.
const CHECK_FRAMES: usize = JUDGED_FRAMES + 18;
/// After the frames at the usual size, a check runs a few in a wider window, whose canvas is a
/// row taller, as a resized terminal gives, to catch a script that keeps its first canvas's size.
const RESIZED_COLUMNS: u16 = 174;
const RESIZED_FRAMES: usize = 8;
/// A frame slower than this passes but leaves less room on a slower machine.
const COMFORTABLE_MS: f64 = 5.0;
/// Each window pixel becomes a square this many image pixels wide, up to a picture about this wide.
const PNG_MAX_SCALE: usize = 8;
const PNG_TARGET_WIDTH: usize = 960;

pub fn dir(env: &Env, out: &mut dyn Write) -> Result<(), String> {
    let dir = made_dir(env)?;
    writeln!(out, "{}", dir.display()).map_err(write_failed)
}

fn made_dir(env: &Env) -> Result<PathBuf, String> {
    let dir = wallpapers_dir(env);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("can't make {}: {error}", dir.display()))?;
    Ok(dir)
}

pub fn guide(env: &Env, out: &mut dyn Write) -> Result<(), String> {
    let text = GUIDE.replace("{{dir}}", &wallpapers_dir(env).display().to_string());
    out.write_all(text.as_bytes()).map_err(write_failed)
}

#[derive(Serialize)]
struct Entry {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    caption: String,
    source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
    current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl Entry {
    fn built_in(info: SceneInfo) -> Entry {
        Entry {
            id: info.id,
            name: info.name,
            caption: info.caption,
            source: "built-in",
            path: None,
            current: false,
            error: None,
        }
    }
}

pub fn list(env: &Env, json: bool, out: &mut dyn Write) -> Result<(), String> {
    let mut entries: Vec<Entry> = builtin_scenes().into_iter().map(Entry::built_in).collect();
    for path in custom::scripts(&wallpapers_dir(env)) {
        let (name, error) = match custom::load(&path) {
            Ok(scene) => (scene.name().to_string(), None),
            Err(reason) => (stem(&path), Some(reason)),
        };
        entries.push(Entry {
            id: custom::script_id(&path),
            name,
            caption: String::new(),
            source: "custom",
            path: Some(path),
            current: false,
            error,
        });
    }
    entries.push(Entry::built_in(no_scene()));
    mark_current(env, &mut entries);
    if json {
        let text = serde_json::to_string_pretty(&entries).map_err(|error| error.to_string())?;
        return writeln!(out, "{text}").map_err(write_failed);
    }
    out.write_all(printable(&list_text(&entries)).as_bytes())
        .map_err(write_failed)
}

/// Marks what the dashboard shows: the saved scene, or the first built-in when it names one
/// that isn't there.
fn mark_current(env: &Env, entries: &mut [Entry]) {
    let saved = load_config(&config_path(env)).wallpaper.scene;
    let showable: Vec<SceneInfo> = entries
        .iter()
        .filter(|entry| entry.error.is_none() && entry.id != NO_SCENE_ID)
        .map(|entry| SceneInfo {
            id: entry.id.clone(),
            name: entry.name.clone(),
            caption: String::new(),
        })
        .collect();
    let current = find_scene(&saved, &showable).map_or(NO_SCENE_ID, |scene| scene.id.as_str());
    let current = current.to_string();
    for entry in entries {
        entry.current = entry.id == current;
    }
}

fn list_text(entries: &[Entry]) -> String {
    let width = |text: &str| text.chars().count();
    let id_width = entries
        .iter()
        .map(|entry| width(&entry.id))
        .max()
        .unwrap_or(0);
    let name_width = entries
        .iter()
        .map(|entry| width(&entry.name))
        .max()
        .unwrap_or(0);
    let mut text = String::new();
    for entry in entries {
        let marker = if entry.current { '*' } else { ' ' };
        let source = match (&entry.path, &entry.error) {
            (Some(path), Some(error)) => format!("{}: doesn't load: {error}", path.display()),
            (Some(path), None) => path.display().to_string(),
            (None, _) => "built in".to_string(),
        };
        let _ = writeln!(
            text,
            "{marker} {:id_width$}  {:name_width$}  {source}",
            entry.id, entry.name
        );
    }
    text.push_str("\n* is the wallpaper hometop shows; `hometop wallpaper set <id>` changes it\n");
    text
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn new(env: &Env, name: &str, out: &mut dyn Write) -> Result<(), String> {
    let name = name.strip_suffix(".luau").unwrap_or(name);
    let fits = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || !name.chars().all(fits) {
        return Err(format!(
            "'{name}' won't do as a wallpaper name: use letters, digits, '-' and '_'"
        ));
    }
    let path = made_dir(env)?.join(format!("{name}.{EXTENSION}"));
    let file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&path);
    let mut file = match file {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "{} already exists; edit it, or pick another name",
                path.display()
            ));
        }
        Err(error) => return Err(format!("can't make {}: {error}", path.display())),
    };
    file.write_all(TEMPLATE.replace("{{name}}", name).as_bytes())
        .map_err(|error| format!("can't write {}: {error}", path.display()))?;
    writeln!(
        out,
        "{}\n\nNext: edit it, then\n  hometop wallpaper check {name}\n  hometop wallpaper preview {name} --png {name}.png\n  hometop wallpaper set {CUSTOM_PREFIX}{name}",
        path.display()
    )
    .map_err(write_failed)
}

/// Where the script for `target` is: a path as given, else the file of that name, or of that
/// `custom:` id, in the wallpapers folder.
fn script_path(dir: &Path, target: &str) -> PathBuf {
    let given = Path::new(target);
    if target.chars().any(std::path::is_separator) || (target.ends_with(".luau") && given.is_file())
    {
        return given.to_path_buf();
    }
    let name = target.strip_prefix(CUSTOM_PREFIX).unwrap_or(target);
    let name = name.strip_suffix(".luau").unwrap_or(name);
    dir.join(format!("{name}.{EXTENSION}"))
}

fn load_script(path: &Path) -> Result<Box<dyn Scene>, String> {
    if !path.exists() {
        return Err(format!(
            "no wallpaper script at {}; `hometop wallpaper list` shows what there is",
            path.display()
        ));
    }
    custom::load(path).map_err(|reason| format!("{} doesn't load: {reason}", path.display()))
}

fn is_builtin(id: &str) -> bool {
    builtin_scenes().iter().any(|scene| scene.id == id)
}

struct Timings {
    frames: usize,
    total_ms: f64,
    slowest_ms: f64,
}

impl Timings {
    fn average_ms(&self) -> f64 {
        self.total_ms / self.frames.max(1) as f64
    }
}

/// Draws `frames` frames at the wallpaper's frame rate from `first`, timing each, until the
/// scene is stopped.
fn run_frames(
    scene: &mut dyn Scene,
    canvas: &mut Canvas,
    first: usize,
    frames: usize,
    timings: &mut Timings,
) -> Result<(), String> {
    for frame in first..first + frames {
        let started = Instant::now();
        scene.draw(canvas, frame as f64 / FPS);
        let took_ms = started.elapsed().as_secs_f64() * 1000.0;
        timings.frames += 1;
        timings.total_ms += took_ms;
        timings.slowest_ms = timings.slowest_ms.max(took_ms);
        if let Some(failure) = scene.failure() {
            return Err(failure.to_string());
        }
    }
    Ok(())
}

pub fn check(env: &Env, target: &str, out: &mut dyn Write) -> Result<(), String> {
    if is_builtin(target) {
        return Err(format!(
            "{target} is built in; check runs your own scripts (try `hometop wallpaper preview {target}`)"
        ));
    }
    let dir = wallpapers_dir(env);
    let path = script_path(&dir, target);
    let report = |out: &mut dyn Write, line: String| {
        writeln!(out, "{}", printable(&line)).map_err(write_failed)
    };
    report(out, format!("checking {}", path.display()))?;
    let started = Instant::now();
    let mut scene = load_script(&path)?;
    let id = custom::script_id(&path);
    report(
        out,
        format!(
            "ok    loads in {:.1} ms (limit {} ms) as {id}, named \"{}\"",
            started.elapsed().as_secs_f64() * 1000.0,
            custom::LOAD_LIMIT.as_millis(),
            scene.name()
        ),
    )?;

    let mut canvas = window_canvas(scene.as_ref(), DEFAULT_COLUMNS);
    let size = format!("{}×{}", canvas.width, canvas.height);
    let mut timings = Timings {
        frames: 0,
        total_ms: 0.0,
        slowest_ms: 0.0,
    };
    let limits = format!(
        "limits {SLOW_MS} ms average, {} ms in one frame",
        STALL.as_millis()
    );
    let ran = run_frames(scene.as_mut(), &mut canvas, 0, 1, &mut timings);
    let first = canvas.pixels.clone();
    let ran = ran.and_then(|()| {
        run_frames(
            scene.as_mut(),
            &mut canvas,
            1,
            CHECK_FRAMES - 1,
            &mut timings,
        )
    });
    let last = canvas.pixels.clone();
    let mut resized = window_canvas(scene.as_ref(), RESIZED_COLUMNS);
    let resized_size = format!("{}×{}", resized.width, resized.height);
    let ran = ran.and_then(|()| {
        run_frames(
            scene.as_mut(),
            &mut resized,
            CHECK_FRAMES,
            RESIZED_FRAMES,
            &mut timings,
        )
    });
    let drew = format!(
        "{} frames on a {size} canvas, then on {resized_size}: {:.1} ms average, {:.1} ms slowest ({limits})",
        timings.frames,
        timings.average_ms(),
        timings.slowest_ms
    );
    if let Err(failure) = ran {
        report(out, format!("fail  {drew}"))?;
        report(out, format!("fail  {failure}"))?;
        return Err(format!("{id} fails the check: {failure}"));
    }
    report(out, format!("ok    {drew}"))?;
    if timings.average_ms() > COMFORTABLE_MS {
        report(
            out,
            format!(
                "note  aim for under {COMFORTABLE_MS} ms a frame so it stays light on slower machines"
            ),
        )?;
    }
    if last.iter().all(|&pixel| pixel == 0) {
        report(
            out,
            "note  the last frame is all black; paint every pixel on every call".to_string(),
        )?;
    } else if first == last {
        report(
            out,
            format!(
                "note  it looks the same at 0 s and {:.1} s; animate from `seconds` if it should move",
                (CHECK_FRAMES - 1) as f64 / FPS
            ),
        )?;
    }
    let next = if installed(&path, &dir) {
        format!("`hometop wallpaper set {id}` shows it")
    } else {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let home = dir.join(format!("{name}.{EXTENSION}"));
        format!("save it as {} to use it", home.display())
    };
    report(
        out,
        format!("pass  {id} runs within hometop's limits; {next}"),
    )
}

/// Whether hometop picks the script up: a `.luau` file right in the wallpapers folder.
fn installed(path: &Path, dir: &Path) -> bool {
    let folder = |path: &Path| Some(path.canonicalize().ok()?.parent()?.to_path_buf());
    path.extension()
        .is_some_and(|extension| extension == EXTENSION)
        && folder(path).is_some_and(|folder| Some(folder) == dir.canonicalize().ok())
}

pub fn preview(env: &Env, preview: &Preview, out: &mut dyn Write) -> Result<(), String> {
    let mut builtins = Scenes::default();
    let mut loaded;
    let scene: &mut dyn Scene = if is_builtin(&preview.target) {
        builtins
            .find(&preview.target)
            .ok_or_else(|| format!("no built-in wallpaper {}", preview.target))?
    } else {
        loaded = load_script(&script_path(&wallpapers_dir(env), &preview.target))?;
        loaded.as_mut()
    };
    let mut canvas = window_canvas(scene, preview.columns);
    let frames = (preview.at * FPS).floor() as usize;
    for frame in 0..frames {
        scene.draw(&mut canvas, frame as f64 / FPS);
        if let Some(failure) = scene.failure() {
            return Err(failure.to_string());
        }
    }
    scene.draw(&mut canvas, preview.at);
    if let Some(failure) = scene.failure() {
        return Err(failure.to_string());
    }
    let window = window_pixels(scene, &canvas, preview.columns);
    let Some(file) = &preview.png else {
        return out
            .write_all(half_blocks(&window).as_bytes())
            .map_err(write_failed);
    };
    let scale = (PNG_TARGET_WIDTH / window.columns).clamp(1, PNG_MAX_SCALE);
    let image = scaled(&window, scale);
    std::fs::write(file, png::encode(window.columns * scale, &image))
        .map_err(|error| format!("can't write {}: {error}", file.display()))?;
    let wrote = format!(
        "wrote {}: {}×{} pixels, {} at {} s, its {}×{} canvas as a {}-column window shows it",
        file.display(),
        window.columns * scale,
        window.rows * scale,
        scene.id(),
        preview.at,
        canvas.width,
        canvas.height,
        window.columns
    );
    writeln!(out, "{}", printable(&wrote)).map_err(write_failed)
}

/// The window as a truecolor terminal shows it: an upper half block per cell, its top pixel the
/// foreground and its bottom one the background.
fn half_blocks(window: &WindowPixels) -> String {
    let mut text = String::new();
    let rgb = |pixel: u32| (pixel >> 16, (pixel >> 8) & 0xff, pixel & 0xff);
    for row in window
        .pixels
        .chunks(window.columns)
        .collect::<Vec<_>>()
        .chunks(2)
    {
        let (upper, lower) = (row[0], row.get(1).copied().unwrap_or(row[0]));
        for (&top, &bottom) in upper.iter().zip(lower) {
            let ((r, g, b), (r2, g2, b2)) = (rgb(top), rgb(bottom));
            let _ = write!(
                text,
                "\x1b[38;2;{r};{g};{b}m\x1b[48;2;{r2};{g2};{b2}m\u{2580}"
            );
        }
        text.push_str("\x1b[0m\n");
    }
    text
}

fn scaled(window: &WindowPixels, scale: usize) -> Vec<u32> {
    let mut image = Vec::with_capacity(window.pixels.len() * scale * scale);
    for row in window.pixels.chunks(window.columns) {
        let line: Vec<u32> = row
            .iter()
            .flat_map(|&pixel| std::iter::repeat_n(pixel, scale))
            .collect();
        for _ in 0..scale {
            image.extend_from_slice(&line);
        }
    }
    image
}

/// `load_config` falls back to the defaults for a file it can't use, and saving those would wipe
/// every other setting, so `set` stops instead.
fn refuse_unreadable_config(path: &Path) -> Result<(), String> {
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("can't read {}: {error}", path.display())),
    };
    match crate::core::json::parse_json(&text) {
        Some(serde_json::Value::Object(_)) => Ok(()),
        _ => Err(format!(
            "{} isn't a JSON object, so saving would reset your other settings; fix or remove it first",
            path.display()
        )),
    }
}

pub fn set(env: &Env, id: &str, out: &mut dyn Write) -> Result<(), String> {
    let id = if id == NO_SCENE_ID || is_builtin(id) {
        id.to_string()
    } else {
        let name = id.strip_prefix(CUSTOM_PREFIX).unwrap_or(id);
        let dir = wallpapers_dir(env);
        let path = dir.join(format!("{name}.{EXTENSION}"));
        if name.chars().any(std::path::is_separator) || !path.is_file() {
            return Err(format!(
                "no wallpaper '{id}': `hometop wallpaper list` shows the ids; your own scripts go in {}",
                dir.display()
            ));
        }
        load_script(&path)
            .map_err(|reason| format!("{reason}\n`hometop wallpaper check {name}` says more"))?;
        custom::script_id(&path)
    };
    let path = config_path(env);
    refuse_unreadable_config(&path)?;
    let mut config = load_config(&path);
    let was = std::mem::replace(&mut config.wallpaper.scene, id.clone());
    if was == id {
        let already = format!("the wallpaper is already {id}");
        return writeln!(out, "{}", printable(&already)).map_err(write_failed);
    }
    save_config(&path, &config)
        .map_err(|error| format!("can't save {}: {error}", path.display()))?;
    let changed = format!(
        "wallpaper: {was} → {id}\nhometop shows it the next time it starts. Restart an open one first: changing an option there saves its own pick over this one"
    );
    writeln!(out, "{}", printable(&changed)).map_err(write_failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env() -> Env {
        let home = crate::core::test_dir("cli");
        Env {
            path: String::new(),
            cache_home: home.join("cache"),
            data_home: home.join("data"),
            vars: HashMap::from([(
                "XDG_CONFIG_HOME".to_string(),
                home.join("config").display().to_string(),
            )]),
            home,
        }
    }

    fn output(
        run: impl FnOnce(&mut dyn Write) -> Result<(), String>,
    ) -> (String, Result<(), String>) {
        let mut out = Vec::new();
        let result = run(&mut out);
        (String::from_utf8(out).expect("utf8"), result)
    }

    fn write_script(env: &Env, name: &str, source: &str) -> PathBuf {
        let dir = wallpapers_dir(env);
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(format!("{name}.luau"));
        std::fs::write(&path, source).expect("write");
        path
    }

    /// The first ```lua block in `text`.
    fn lua_block(text: &str) -> &str {
        let start = text.find("```lua\n").expect("a lua block") + "```lua\n".len();
        &text[start..start + text[start..].find("```").expect("its end")]
    }

    #[test]
    fn new_writes_a_template_that_passes_its_check_and_never_overwrites() {
        let env = env();
        let (printed, made) = output(|out| new(&env, "dusk", out));
        assert_eq!(made, Ok(()));
        let path = wallpapers_dir(&env).join("dusk.luau");
        assert!(
            printed.starts_with(&format!("{}\n", path.display())),
            "{printed}"
        );
        let source = std::fs::read_to_string(&path).expect("the script");
        assert!(source.contains("name = \"dusk\""));
        assert!(!source.contains("{{"));

        let (printed, checked) = output(|out| check(&env, "dusk", out));
        assert_eq!(checked, Ok(()), "{printed}");
        assert!(printed.contains("pass  custom:dusk"), "{printed}");
        assert!(!printed.contains("note"), "{printed}");

        std::fs::write(&path, "kept").expect("edit");
        let (_, again) = output(|out| new(&env, "dusk.luau", out));
        assert!(again.unwrap_err().contains("already exists"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept");
        let (_, bad) = output(|out| new(&env, "../escape", out));
        assert!(bad.unwrap_err().contains("won't do"));
    }

    #[test]
    fn check_fails_a_script_that_errors_is_too_slow_or_will_not_load() {
        let env = env();
        write_script(
            &env,
            "boom",
            "return { draw = function() error('boom') end }\n",
        );
        let (printed, checked) = output(|out| check(&env, "boom", out));
        assert_eq!(
            checked,
            Err("custom:boom fails the check: boom stopped: boom.luau:1: boom".to_string())
        );
        assert!(printed.contains("fail  boom stopped"), "{printed}");

        write_script(
            &env,
            "slow",
            "return { draw = function() while true do end end }\n",
        );
        let (_, checked) = output(|out| check(&env, "custom:slow", out));
        assert!(checked.unwrap_err().contains("too slow"));

        write_script(&env, "nodraw", "return { name = 'x' }\n");
        let (_, checked) = output(|out| check(&env, "nodraw", out));
        assert!(
            checked
                .unwrap_err()
                .ends_with("doesn't load: its table has no draw function")
        );
        write_script(&env, "syntax", "return {\n");
        let (_, checked) = output(|out| check(&env, "syntax", out));
        assert!(checked.unwrap_err().contains("syntax.luau:2"));
        let (_, checked) = output(|out| check(&env, "missing", out));
        assert!(checked.unwrap_err().starts_with("no wallpaper script at "));
        let (_, checked) = output(|out| check(&env, "zip", out));
        assert!(checked.unwrap_err().contains("built in"));
    }

    #[test]
    fn check_catches_a_script_that_keeps_its_first_canvas_size() {
        let env = env();
        let script = |refresh: &str| {
            format!(
                "local rows
                return {{ draw = function(canvas)
                    if {refresh} then
                        rows = {{}}
                        for y = 1, canvas.height do rows[y] = y * 0x10 end
                    end
                    for y = 0, canvas.height - 1 do
                        for x = 0, canvas.width - 1 do canvas:set(x, y, rows[y + 1] + x) end
                    end
                end }}\n"
            )
        };
        write_script(&env, "rows", &script("not rows or #rows ~= canvas.height"));
        let (printed, checked) = output(|out| check(&env, "rows", out));
        assert!(checked.is_ok(), "{printed}");
        write_script(&env, "rows", &script("not rows"));
        let (printed, checked) = output(|out| check(&env, "rows", out));
        assert!(checked.unwrap_err().contains("nil"), "{printed}");
        assert!(printed.contains("then on 58×14"), "{printed}");
    }

    #[test]
    fn check_notes_a_still_or_black_picture() {
        let env = env();
        write_script(
            &env,
            "still",
            "return { draw = function(c) c:fill(0x203040) end }\n",
        );
        let (printed, checked) = output(|out| check(&env, "still", out));
        assert!(checked.is_ok());
        assert!(printed.contains("note  it looks the same"), "{printed}");
        write_script(
            &env,
            "black",
            "return { draw = function(c) c:fill(0) end }\n",
        );
        let (printed, _) = output(|out| check(&env, "black", out));
        assert!(
            printed.contains("note  the last frame is all black"),
            "{printed}"
        );
    }

    #[test]
    fn list_shows_built_ins_scripts_and_what_is_current() {
        let env = env();
        write_script(
            &env,
            "a-good",
            "return { name = 'Good', draw = function() end }\n",
        );
        write_script(&env, "b-bad", "return 7\n");
        let (printed, listed) = output(|out| list(&env, false, out));
        assert_eq!(listed, Ok(()));
        let lines: Vec<&str> = printed.lines().collect();
        assert!(lines[0].starts_with("* sandcastle "), "{printed}");
        assert!(printed.contains("  custom:a-good "), "{printed}");
        assert!(
            printed.contains("doesn't load: it returns a number, not a table"),
            "{printed}"
        );

        let (_, set_result) = output(|out| set(&env, "custom:a-good", out));
        assert_eq!(set_result, Ok(()));
        let (printed, _) = output(|out| list(&env, true, out));
        let entries: serde_json::Value = serde_json::from_str(&printed).expect("json");
        let entries = entries.as_array().expect("an array");
        assert_eq!(entries.len(), builtin_scenes().len() + 3);
        let current: Vec<&str> = entries
            .iter()
            .filter(|entry| entry["current"] == true)
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(current, ["custom:a-good"]);
        let good = entries
            .iter()
            .find(|entry| entry["id"] == "custom:a-good")
            .unwrap();
        assert_eq!(good["name"], "Good");
        assert_eq!(good["source"], "custom");
        assert!(good["path"].as_str().unwrap().ends_with("a-good.luau"));
        let bad = entries
            .iter()
            .find(|entry| entry["id"] == "custom:b-bad")
            .unwrap();
        assert!(bad["error"].is_string());
        assert_eq!(entries.last().unwrap()["id"], "none");
    }

    #[test]
    fn a_scripts_name_and_error_cannot_send_escape_sequences() {
        let env = env();
        write_script(
            &env,
            "sly",
            "return { name = '\\27]0;owned\\7', draw = function() error('\\27[2J') end }\n",
        );
        let (printed, checked) = output(|out| check(&env, "sly", out));
        let error = super::super::run(
            super::super::Command::WallpaperCheck("sly".into()),
            &env,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(checked.is_err());
        assert!(!printed.contains('\x1b'), "{printed:?}");
        assert!(!error.contains('\x1b'), "{error:?}");
        let (printed, _) = output(|out| list(&env, false, out));
        assert!(!printed.contains('\x1b'), "{printed:?}");
    }

    #[test]
    fn check_sends_a_script_hometop_would_ignore_to_where_it_would_show() {
        let env = env();
        let installed = write_script(
            &env,
            "dusk",
            "return { draw = function(c) c:fill(1) end }\n",
        );
        let lua = installed.with_extension("lua");
        std::fs::rename(&installed, &lua).expect("rename");
        let target = lua.display().to_string();
        let (printed, checked) = output(|out| check(&env, &target, out));
        assert_eq!(checked, Ok(()), "{printed}");
        let home = wallpapers_dir(&env).join("dusk.luau");
        assert!(
            printed.contains(&format!("save it as {} to use it", home.display())),
            "{printed}"
        );
        assert!(!printed.contains("wallpaper set"), "{printed}");
    }

    #[test]
    fn set_leaves_a_config_it_cant_read_alone() {
        let env = env();
        let path = config_path(&env);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("dir");
        let broken = "{\"hidden\": {\"overview\": [\"github\"]},}\n";
        std::fs::write(&path, broken).expect("write");
        let (_, result) = output(|out| set(&env, "kage", out));
        assert!(result.unwrap_err().contains("fix or remove it first"));
        assert_eq!(std::fs::read_to_string(&path).expect("kept"), broken);
    }

    #[test]
    fn set_saves_known_ids_and_refuses_the_rest() {
        let env = env();
        let saved = || load_config(&config_path(&env)).wallpaper.scene;
        let (printed, result) = output(|out| set(&env, "kage", out));
        assert_eq!(result, Ok(()));
        assert!(
            printed.starts_with("wallpaper: sandcastle → kage\n"),
            "{printed}"
        );
        assert_eq!(saved(), "kage");
        let (printed, _) = output(|out| set(&env, "kage", out));
        assert_eq!(printed, "the wallpaper is already kage\n");
        assert!(output(|out| set(&env, "none", out)).1.is_ok());
        assert_eq!(saved(), "none");

        let (_, result) = output(|out| set(&env, "lighthouse", out));
        assert!(result.unwrap_err().starts_with("no wallpaper 'lighthouse'"));
        write_script(&env, "broken", "error('no')\n");
        let (_, result) = output(|out| set(&env, "broken", out));
        assert!(result.unwrap_err().contains("doesn't load"));
        write_script(&env, "dusk", "return { draw = function() end }\n");
        assert!(output(|out| set(&env, "dusk", out)).1.is_ok());
        assert_eq!(saved(), "custom:dusk");
        assert_eq!(saved(), load_config(&config_path(&env)).wallpaper.scene);
    }

    #[test]
    fn preview_draws_half_blocks_or_writes_a_png() {
        let env = env();
        write_script(
            &env,
            "halves",
            "return { draw = function(c, s)
                for y = 0, c.height - 1 do for x = 0, c.width - 1 do
                    c:set(x, y, if y < c.height / 2 then 0xff0000 else math.floor(s))
                end end
            end }\n",
        );
        let request = |target: &str, png: Option<PathBuf>| Preview {
            target: target.to_string(),
            at: 3.0,
            columns: 4,
            png,
        };
        let (printed, result) = output(|out| preview(&env, &request("halves", None), out));
        assert_eq!(result, Ok(()));
        let lines: Vec<&str> = printed.lines().collect();
        assert_eq!(
            lines.len(),
            1,
            "a window 4 columns wide is one row tall: {printed}"
        );
        let cell = "\x1b[38;2;255;0;0m\x1b[48;2;0;0;3m\u{2580}";
        assert_eq!(lines[0], format!("{}\x1b[0m", cell.repeat(4)));

        let file = env.home.join("zip.png");
        let (printed, result) =
            output(|out| preview(&env, &request("zip", Some(file.clone())), out));
        assert_eq!(result, Ok(()));
        assert!(
            printed.starts_with(&format!("wrote {}", file.display())),
            "{printed}"
        );
        let image = std::fs::read(&file).expect("the png");
        assert_eq!(&image[1..4], b"PNG");
        let (_, result) = output(|out| preview(&env, &request("nothing-here", None), out));
        assert!(result.unwrap_err().starts_with("no wallpaper script at"));
    }

    #[test]
    fn a_script_canvas_at_the_usual_width_is_the_guides_size() {
        let env = env();
        let path = write_script(&env, "probe", "return { draw = function() end }\n");
        let scene = custom::load(&path).expect("loads");
        let canvas = window_canvas(scene.as_ref(), DEFAULT_COLUMNS);
        assert!(GUIDE.contains(&format!("{}×{}", canvas.width, canvas.height)));
    }

    #[test]
    fn the_guide_states_the_limits_the_app_applies_and_its_example_works() {
        for limit in [
            format!("{SLOW_MS} ms"),
            format!("{} ms", STALL.as_millis()),
            format!("{} s", custom::LOAD_LIMIT.as_secs()),
            "1 MiB".to_string(),
            format!("{} MiB", custom::MEMORY_LIMIT / 1024 / 1024),
        ] {
            assert!(GUIDE.contains(&limit), "the guide says {limit}");
        }
        let env = env();
        let (printed, _) = output(|out| guide(&env, out));
        assert!(printed.contains(&wallpapers_dir(&env).display().to_string()));
        assert!(!printed.contains("{{"));

        write_script(&env, "example", lua_block(GUIDE));
        let (printed, checked) = output(|out| check(&env, "example", out));
        assert_eq!(checked, Ok(()), "{printed}");
        assert!(!printed.contains("note"), "{printed}");
    }
}
