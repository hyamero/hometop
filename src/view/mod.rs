//! The screen drawn through `ui`: the header, a tab's boxes, the hint bar, tips and clicks.

pub mod agents;
pub mod ai;
pub mod banner;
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
pub mod machine;
pub mod menu;
pub mod overview;
pub mod palette;
pub mod pixels;
pub mod proc;
#[cfg(test)]
mod properties;
pub mod root;
pub mod still;
pub mod summaries;
pub mod system;
#[cfg(test)]
mod testing;
pub mod wallpaper;
pub mod widgets;

pub use clicks::Action;
pub use root::{Drawn, Ui};
