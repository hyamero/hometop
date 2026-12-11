//! The backdrop behind the menu (`dim.ts`): every cell's colours blended toward the background.

use ratatui::buffer::Buffer;

use crate::core::color::mix;
use crate::ui::color::packed;
use crate::ui::draw::restyle;
use crate::view::palette::{BACKGROUND, TEXT};

/// Packed colours carry no attributes, so every dimmed cell also loses its bold and strikethrough.
pub fn dim_screen(buf: &mut Buffer, share: f64) {
    restyle(buf, |ink| {
        let fg = mix(ink.fg.unwrap_or(TEXT), BACKGROUND, share);
        let bg = mix(ink.bg.unwrap_or(BACKGROUND), BACKGROUND, share);
        packed(fg, bg, 0.5, 0.5)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::draw::{Ink, write};
    use crate::ui::screen::Screen;
    use ratatui::layout::Rect;
    use ratatui::style::Modifier;

    #[test]
    fn dim_clears_bold() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 3, 1));
        let bold = Ink {
            fg: Some(0xffffff),
            bg: Some(0x0a0a0a),
            modifier: Modifier::BOLD | Modifier::CROSSED_OUT,
        };
        write(&mut buf, 0, 0, "ab", &bold, 3);
        dim_screen(&mut buf, 0.5);
        let screen = Screen::from_buffer(&buf);
        assert_eq!(screen.text[0], "ab");
        assert_eq!(screen.attrs[0], [Modifier::empty(); 3]);
        // Values from 0.1.0's dimScreen at share 0.5 under Node.
        assert_eq!(
            screen.fg[0],
            [Some(0x848484), Some(0x848484), Some(0x737373)]
        );
        assert_eq!(
            screen.bg[0],
            [Some(0x080808), Some(0x080808), Some(0x000000)]
        );
    }
}
