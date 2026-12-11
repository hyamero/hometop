//! The wallpaper box's place in the layout (`wallpaper.ts`).

use crate::state::State;
use crate::wallpaper::catalog::find_scene;

/// Fewer leftover rows than this leave the wallpaper out.
pub const WALLPAPER_MIN_ROWS: i32 = 5;

pub fn wants_wallpaper(state: &State) -> bool {
    find_scene(&state.config.wallpaper.scene, &state.scenes).is_some()
}
