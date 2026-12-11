//! 0.1.0's screen drawn through `ui`: the header, a tab's boxes, the hint bar, tips and clicks.

pub mod boxes;
pub mod braille;
pub mod chart;
pub mod clicks;
pub mod dim;
#[cfg(test)]
mod expected;
pub mod frame;
pub mod header;
pub mod hints;
pub mod hover;
pub mod palette;
pub mod root;
pub mod wallpaper;
pub mod widgets;

pub use clicks::Action;
pub use root::{Drawn, Ui};
