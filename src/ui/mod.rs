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

/// FNV-1a over 32-bit values, for tests that pin a large table by its hash.
#[cfg(test)]
pub(crate) fn fnv(values: impl IntoIterator<Item = u32>) -> u32 {
    values.into_iter().fold(0x811c_9dc5_u32, |hash, value| {
        (hash ^ value).wrapping_mul(0x0100_0193)
    })
}
