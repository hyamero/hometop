//! The whole app drawn into a buffer, opened as the golden scenarios were recorded.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::keys::Key;
use crate::state::{State, handle_key};
use crate::ui::draw::rgb_of;
use crate::ui::screen::Screen;
use crate::view::{Drawn, Ui};

pub struct App {
    pub state: State,
    pub ui: Ui,
    pub buf: Buffer,
    /// What the last draw left for the app loop.
    pub drawn: Drawn,
    pointer: Option<(u16, u16)>,
}

impl App {
    pub fn open(state: State, columns: u16, rows: u16) -> App {
        let mut app = App {
            state,
            ui: Ui::default(),
            buf: Buffer::empty(Rect::new(0, 0, columns, rows)),
            drawn: Drawn::default(),
            pointer: None,
        };
        app.draw();
        app
    }

    /// A redraw that is not a wallpaper tick, so it is a full one.
    pub fn draw(&mut self) {
        self.drawn = self.ui.draw(&mut self.buf, &mut self.state, self.pointer);
    }

    /// The wallpaper timer's tick: a redraw that may restore the last full frame.
    pub fn tick(&mut self) {
        self.ui.request_wallpaper_frame();
        self.draw();
    }

    /// A pointer move to (`x`, `y`), which redraws.
    pub fn hover(&mut self, x: u16, y: u16) {
        self.ui.invalidate_still();
        self.pointer = Some((x, y));
        self.draw();
    }

    /// A key press, which redraws when it is handled. Every key drops the kept frame, as the app's
    /// key handling does.
    pub fn press(&mut self, shortcut: &str) {
        self.ui.invalidate_still();
        if handle_key(&mut self.state, &Key::press(shortcut)) {
            self.draw();
        }
    }

    /// A left press and release on (`x`, `y`): the press runs the target under it and redraws.
    pub fn click(&mut self, x: u16, y: u16) {
        self.ui.invalidate_still();
        self.pointer = Some((x, y));
        if self.ui.click(x, y, &mut self.state) {
            self.draw();
        }
        self.ui.invalidate_still();
    }

    pub fn screen(&self) -> Vec<String> {
        Screen::from_buffer(&self.buf).text
    }

    pub fn text(&self) -> String {
        self.screen().join("\n")
    }

    /// The cell `needle` starts at, first row first.
    pub fn find(&self, needle: &str) -> Option<(u16, u16)> {
        self.screen().iter().enumerate().find_map(|(y, line)| {
            let at = line.find(needle)?;
            Some((column_of(line, at), y as u16))
        })
    }

    pub fn fg(&self, x: u16, y: u16) -> Option<u32> {
        rgb_of(self.buf[(x, y)].fg)
    }

    pub fn bg(&self, x: u16, y: u16) -> Option<u32> {
        rgb_of(self.buf[(x, y)].bg)
    }
}

/// The cell a byte offset of a screen line falls in; wide characters take two cells.
pub fn column_of(line: &str, at: usize) -> u16 {
    crate::ui::text::width_of(&line[..at])
}

/// Whether `from` appears in `text` with `next` the first thing after it but blanks.
pub fn followed_by(text: &str, from: &str, next: &str) -> bool {
    text.match_indices(from)
        .any(|(at, _)| text[at + from.len()..].trim_start().starts_with(next))
}
