//! Lights the scenes share (`scenery.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{cos, sin};
use crate::core::num::js_max;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::hash;

pub fn draw_fireflies(canvas: &mut Canvas, seconds: f64, mood: Mood) {
    let dark = js_max(0.0, (0.6 - mood.daylight) / 0.6);
    if dark <= 0.0 {
        return;
    }
    let (width, height) = (canvas.width as f64, canvas.height as f64);
    for index in 0..9 {
        let index = f64::from(index);
        let blink = js_max(0.0, sin(seconds * 1.7 + index * 2.3)) * dark;
        if blink < 0.15 {
            continue;
        }
        let x = hash(index + 50.0) * width + sin(seconds * 0.35 + index * 2.0) * 5.0;
        let y = hash(index + 80.0) * height + cos(seconds * 0.28 + index) * 3.0;
        canvas.light(x, y, mix(0x1a2a20, 0xfff6a8, blink));
        canvas.light(x + 1.0, y, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
        canvas.light(x, y - 1.0, mix(0x1a2a20, 0xfff6a8, blink * 0.45));
    }
}
