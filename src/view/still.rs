//! The last full frame, kept so a wallpaper tick redraws only the wallpaper.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// A copy of the last full frame and where its wallpaper is. Invalidating keeps the copy's cells, so
/// the next full frame of the same size is copied in without allocating.
#[derive(Debug, Default)]
pub struct Still {
    frame: Option<Buffer>,
    wallpaper: Option<Rect>,
    tick: bool,
}

impl Still {
    /// The animation timer asks for a frame where only the wallpaper moves, so the boxes are not drawn
    /// again.
    pub fn request_wallpaper_frame(&mut self) {
        self.tick = true;
    }

    pub fn invalidate(&mut self) {
        self.wallpaper = None;
    }

    pub fn keep(&mut self, buf: &Buffer, wallpaper: Rect) {
        match &mut self.frame {
            Some(kept) if kept.area == buf.area => kept.content.clone_from_slice(&buf.content),
            _ => self.frame = Some(buf.clone()),
        }
        self.wallpaper = Some(wallpaper);
    }

    /// On a timer tick, copies the last full frame back into `buf` and returns its wallpaper's rect;
    /// `None` when this draw must be a full one. Either way the tick is used up.
    #[cfg(test)]
    pub fn kept_wallpaper(&self) -> Option<Rect> {
        self.wallpaper
    }

    pub fn restore(&mut self, buf: &mut Buffer) -> Option<Rect> {
        let tick = std::mem::take(&mut self.tick);
        let wallpaper = self.wallpaper.filter(|_| tick)?;
        let kept = self.frame.as_ref().filter(|kept| kept.area == buf.area)?;
        buf.content.clone_from_slice(&kept.content);
        Some(wallpaper)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(symbol: &str, columns: u16) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, 1));
        buf[(0, 0)].set_symbol(symbol);
        buf
    }

    const POND: Rect = Rect::new(0, 0, 1, 1);

    #[test]
    fn only_a_timer_tick_restores_the_kept_frame() {
        let mut still = Still::default();
        still.keep(&frame("a", 2), POND);
        let mut buf = frame("b", 2);
        assert_eq!(still.restore(&mut buf), None);
        still.request_wallpaper_frame();
        assert_eq!(still.restore(&mut buf), Some(POND));
        assert_eq!(buf[(0, 0)].symbol(), "a");
        assert_eq!(still.restore(&mut buf), None, "a tick is used up");
    }

    #[test]
    fn an_invalidated_or_resized_frame_is_not_restored_and_still_uses_up_the_tick() {
        let mut still = Still::default();
        still.keep(&frame("a", 2), POND);
        still.invalidate();
        still.request_wallpaper_frame();
        assert_eq!(still.restore(&mut frame("b", 2)), None);
        still.keep(&frame("a", 2), POND);
        still.request_wallpaper_frame();
        assert_eq!(still.restore(&mut frame("b", 3)), None);
        assert_eq!(still.restore(&mut frame("b", 2)), None);
    }

    #[test]
    fn keeping_a_frame_of_the_same_size_reuses_the_copy() {
        let mut still = Still::default();
        still.keep(&frame("a", 2), POND);
        let copy = still.frame.as_ref().map(|kept| kept.content.as_ptr());
        still.invalidate();
        still.keep(&frame("c", 2), POND);
        assert_eq!(still.frame.as_ref().map(|kept| kept.content.as_ptr()), copy);
        still.request_wallpaper_frame();
        let mut buf = frame("b", 2);
        still.restore(&mut buf);
        assert_eq!(buf[(0, 0)].symbol(), "c");
    }
}
