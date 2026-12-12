//! Compares a drawn buffer with a recorded scene: the one in `tests/golden/rust/<file>.json` when that
//! has it, else the one 0.1.0 recorded in `tests/golden/<file>.json`. `HOMETOP_BLESS=1` records what
//! is drawn in the Rust file instead of failing, once it differs from the record.

use std::path::PathBuf;
use std::sync::Mutex;

use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use serde_json::{Map, Value, json};

use crate::ui::draw::rgb_of;
use crate::ui::screen::Screen;

fn colour(value: &str) -> Option<u32> {
    value
        .strip_prefix('#')
        .map(|hex| u32::from_str_radix(hex, 16).expect("a hex colour"))
}

/// Blessing rewrites one file per test thread, so only one thread may do it at a time.
static BLESSING: Mutex<()> = Mutex::new(());

pub fn blessing() -> bool {
    std::env::var_os("HOMETOP_BLESS").is_some_and(|value| value == "1")
}

fn golden_path(dir: &str, file: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests/golden", dir, file]
        .iter()
        .collect::<PathBuf>()
        .with_extension("json")
}

fn read_scenes(path: &PathBuf) -> Option<Map<String, Value>> {
    let source = std::fs::read_to_string(path).ok()?;
    let scenes = serde_json::from_str(&source).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    Some(scenes)
}

fn colour_text(rgb: Option<u32>) -> String {
    rgb.map_or_else(|| "default".to_string(), |rgb| format!("#{rgb:06x}"))
}

fn drawn_scene(buf: &Buffer) -> Value {
    let screen = Screen::from_buffer(buf);
    let width = usize::from(screen.columns);
    let cells: Vec<Value> = buf
        .content
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.symbol() != " ")
        .map(|(index, cell)| {
            json!([
                index % width,
                index / width,
                cell.symbol(),
                colour_text(rgb_of(cell.fg)),
                colour_text(rgb_of(cell.bg)),
                u8::from(cell.modifier.contains(Modifier::BOLD)),
            ])
        })
        .collect();
    json!({ "text": screen.text, "cells": cells })
}

fn recorded_scene(file: &str, name: &str) -> Value {
    let rust = read_scenes(&golden_path("rust", file)).and_then(|mut scenes| scenes.remove(name));
    rust.unwrap_or_else(|| {
        let scenes = read_scenes(&golden_path("", file)).expect("the 0.1.0 scenes");
        scenes[name].clone()
    })
}

fn bless_scene(file: &str, name: &str, drawn: Value) {
    let _one_at_a_time = BLESSING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = golden_path("rust", file);
    let mut scenes = read_scenes(&path).unwrap_or_default();
    scenes.insert(name.to_string(), drawn);
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("tests/golden/rust");
    std::fs::write(
        &path,
        serde_json::to_string(&scenes).expect("scenes as JSON"),
    )
    .unwrap_or_else(|error| panic!("{path:?}: {error}"));
}

/// Every text row, and the foreground, background and bold flag of every non-blank cell, against
/// scene `name` of `file` (`charts` or `widgets`).
pub fn assert_scene(buf: &Buffer, file: &str, name: &str) {
    let scene = recorded_scene(file, name);
    if blessing() {
        let drawn = drawn_scene(buf);
        if drawn != scene {
            bless_scene(file, name, drawn);
        }
        return;
    }
    let screen = Screen::from_buffer(buf);
    let expected: Vec<&str> = scene["text"]
        .as_array()
        .expect("text rows")
        .iter()
        .map(|row| row.as_str().expect("a row"))
        .collect();
    assert_eq!(
        screen.text,
        expected,
        "{name}: text\n{}",
        screen.text.join("\n")
    );
    for cell in scene["cells"].as_array().expect("cells") {
        let (x, y) = (
            cell[0].as_u64().expect("x") as u16,
            cell[1].as_u64().expect("y") as u16,
        );
        let at = &buf[(x, y)];
        let what = format!("{name}: cell ({x}, {y}) {}", cell[2]);
        assert_eq!(
            rgb_of(at.fg),
            colour(cell[3].as_str().expect("fg")),
            "{what} fg"
        );
        assert_eq!(
            rgb_of(at.bg),
            colour(cell[4].as_str().expect("bg")),
            "{what} bg"
        );
        let bold = at.modifier.contains(Modifier::BOLD);
        assert_eq!(bold, cell[5] == 1, "{what} bold");
    }
}
