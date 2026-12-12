//! The click targets one full frame registered.

use ratatui::layout::Rect;

/// What a click on a target does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenMenu,
    SelectTab(usize),
    ToggleBox(&'static str),
    CycleSort,
    ReverseProcs,
    /// A row of the agents list, as an index into `agent_order`.
    SelectAgent(usize),
    /// The menu's backdrop: takes the click so nothing beneath it runs.
    Swallow,
    MenuItem(usize),
    OptionPress(usize),
    NextScene,
    NextFish,
    StepMood,
    /// A click on the water of the wallpaper whose pixels fill this rect drops a ripple.
    Stir(Rect),
    /// A click on a wallpaper not on water, whose pixels fill this rect, touches its scene.
    Touch(Rect),
}

#[derive(Debug, Default)]
pub struct Clicks {
    targets: Vec<(Rect, Action)>,
}

impl Clicks {
    pub fn begin(&mut self) {
        self.targets.clear();
    }

    pub fn on(&mut self, rect: Rect, action: Action) {
        self.targets.push((rect, action));
    }

    /// A target from cell coordinates as the views compute them, clipped to the screen's origin.
    pub fn on_cells(&mut self, x: i32, y: i32, columns: i32, rows: i32, action: Action) {
        let (left, top) = (x.max(0), y.max(0));
        let width = (x + columns - left).clamp(0, i32::from(u16::MAX));
        let height = (y + rows - top).clamp(0, i32::from(u16::MAX));
        let cell = |value: i32| value.min(i32::from(u16::MAX)) as u16;
        self.on(
            Rect::new(cell(left), cell(top), cell(width), cell(height)),
            action,
        );
    }

    /// The action of the last target registered under (`x`, `y`): later targets are drawn on top.
    pub fn at(&self, x: u16, y: u16) -> Option<Action> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| contains(*rect, x, y))
            .map(|(_, action)| *action)
    }
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    let (x, y) = (u32::from(x), u32::from(y));
    let (left, top) = (u32::from(rect.x), u32::from(rect.y));
    x >= left && x < left + u32::from(rect.width) && y >= top && y < top + u32::from(rect.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_target_under_the_pointer_wins() {
        let mut clicks = Clicks::default();
        clicks.on(Rect::new(0, 0, 10, 10), Action::OpenMenu);
        clicks.on(Rect::new(2, 2, 2, 1), Action::SelectTab(1));
        assert_eq!(clicks.at(3, 2), Some(Action::SelectTab(1)));
        assert_eq!(clicks.at(4, 2), Some(Action::OpenMenu));
        assert_eq!(clicks.at(10, 0), None);
        clicks.begin();
        assert_eq!(clicks.at(3, 2), None);
    }
}
