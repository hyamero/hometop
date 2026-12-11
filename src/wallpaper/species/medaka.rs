//! Schools of medaka (`species/medaka.ts`).

use crate::core::color::mix;
use crate::core::jsmath::sin;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::swimmers::{
    Area, Darter, Shoal, ShoalShape, Stocking, Swimmers, Tone, shoal,
};

fn draw_medaka(canvas: &mut Canvas, darter: &Darter, seconds: f64, tone: Tone) {
    let Darter { x, y, ax, ay, one } = *darter;
    let gold = one.kind > 0.65;
    let flash = sin(seconds * 0.8 + one.shoal * 2.0 - one.index * 0.05) > 0.985;
    let body = if gold { 0xf0963c } else { 0xa9b6aa };
    let head = if flash {
        0xffffff
    } else if gold {
        0xffc463
    } else {
        0xdce4d6
    };
    canvas.set(x, y, tone.of(head));
    canvas.set(x - ax, y - ay, tone.of(body));
    let (tail_x, tail_y) = (x - ax * 2.0, y - ay * 2.0);
    canvas.set(
        tail_x,
        tail_y,
        mix(canvas.get(tail_x, tail_y), tone.of(body), 0.45),
    );
}

pub fn shoals(area: Area, stocking: Stocking, shoals: usize) -> Shoal {
    let shape = ShoalShape {
        shoals,
        size: if stocking.big { 12 } else { 9 },
        pace: 1.6,
        spread: 9.0,
        lag_span: 3.2,
        jitter: 1.3,
        deep: 0.1,
        trail: 2,
        paint: draw_medaka,
    };
    let seeded = Stocking {
        seed: stocking.seed + 20.0,
        ..stocking
    };
    shoal(area, seeded, shape)
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    Box::new(shoals(area, stocking, if stocking.big { 2 } else { 1 }))
}
