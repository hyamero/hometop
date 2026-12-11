//! Compares a drawn buffer with a scene recorded from 0.1.0 (`tests/golden/charts.json`, `widgets.json`).

use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use serde_json::Value;

use crate::ui::draw::rgb_of;
use crate::ui::screen::Screen;

fn colour(value: &str) -> Option<u32> {
    value
        .strip_prefix('#')
        .map(|hex| u32::from_str_radix(hex, 16).expect("a hex colour"))
}

/// Every text row, and the foreground, background and bold flag of every non-blank cell.
pub fn assert_scene(buf: &Buffer, scene: &Value, name: &str) {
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
