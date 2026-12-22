//! The drawing layer every view draws through. It reproduces Vercel tui's layout, text, cells and
//! colours, not ratatui's: the golden fixtures, recorded from 0.1.0, compare its cells one by one.

#[cfg(test)]
pub(crate) mod arb;
pub mod color;
pub mod draw;
pub mod layout;
pub mod render;
pub mod screen;
pub mod text;
pub mod width;
mod width_data;
