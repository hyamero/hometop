//! The whole app drawn into a buffer, as 0.1.0's view tests open it (`test/view/helpers.ts`).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::keys::Key;
use crate::state::{State, handle_key};
use crate::ui::draw::rgb_of;
use crate::ui::screen::Screen;
use crate::view::Ui;

pub struct App {
    pub state: State,
    pub ui: Ui,
    pub buf: Buffer,
}

impl App {
    pub fn open(state: State, columns: u16, rows: u16) -> App {
        let mut app = App {
            state,
            ui: Ui::default(),
            buf: Buffer::empty(Rect::new(0, 0, columns, rows)),
        };
        app.ui.draw(&mut app.buf, &mut app.state, None);
        app
    }

    /// A pointer move to (`x`, `y`), which redraws.
    pub fn hover(&mut self, x: u16, y: u16) {
        self.ui.draw(&mut self.buf, &mut self.state, Some((x, y)));
    }

    /// A key press, which redraws when it is handled.
    pub fn press(&mut self, shortcut: &str) {
        if handle_key(&mut self.state, &Key::press(shortcut)) {
            self.ui.draw(&mut self.buf, &mut self.state, None);
        }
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
}

/// The cell a byte offset of a screen line falls in; wide characters take two cells.
pub fn column_of(line: &str, at: usize) -> u16 {
    crate::ui::text::width_of(&line[..at])
}
