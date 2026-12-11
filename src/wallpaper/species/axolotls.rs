//! Axolotls walking along the bottom (`species/axolotls.ts`).

use crate::core::color::mix;
use crate::core::jsmath::sin;
use crate::core::num::js_max;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{disc, hash, pick};
use crate::wallpaper::swimmers::{
    Area, Member, Part, Roamer, Stocking, Swimmers, Tone, roamer, segment, spined, swayed,
};

struct Morph {
    skin: u32,
    edge: u32,
    gill: u32,
    gill_tip: u32,
    eye: u32,
}

const MORPHS: [Morph; 4] = [
    Morph {
        skin: 0xf4b3c2,
        edge: 0xe597aa,
        gill: 0xd9527a,
        gill_tip: 0xf27c99,
        eye: 0x1b1b1f,
    },
    Morph {
        skin: 0xf0d48a,
        edge: 0xdcbb6c,
        gill: 0xe0866a,
        gill_tip: 0xf2a585,
        eye: 0xc0475a,
    },
    Morph {
        skin: 0x4c5038,
        edge: 0x3c402c,
        gill: 0x5a4a3c,
        gill_tip: 0x7a6450,
        eye: 0xd8c050,
    },
    Morph {
        skin: 0x26262e,
        edge: 0x1e1e26,
        gill: 0x3a2e4a,
        gill_tip: 0x5a4a72,
        eye: 0x0a0a0e,
    },
];

const RADII: [f64; 13] = [
    2.4, 2.6, 2.1, 1.8, 1.9, 1.9, 1.7, 1.4, 1.1, 0.9, 0.7, 0.5, 0.4,
];
const FRONT_LEGS: usize = 3;
const BACK_LEGS: usize = 6;
const FIN_FROM: usize = 6;

struct Axolotl {
    index: f64,
    morph: &'static Morph,
    deep: f64,
    travel: f64,
    path: Roamer,
}

impl Member for Axolotl {
    fn deep(&self) -> f64 {
        self.deep
    }
}

fn draw_legs(canvas: &mut Canvas, lotl: &Axolotl, body: &[Part], seconds: f64, tone: Tone) {
    let stride = sin(seconds * 3.0 + lotl.index * 2.0);
    for (at, swing) in [(FRONT_LEGS, stride), (BACK_LEGS, -stride)] {
        let part = segment(body, at);
        let next = segment(body, at + 1);
        let along_x = next.x - part.x;
        let along_y = next.y - part.y;
        for side in [-1.0, 1.0] {
            for step in 1..=3 {
                let step = f64::from(step);
                let out = part.radius + step * 0.8;
                canvas.set(
                    part.x + part.normal_x * out * side + along_x * swing * side * step * 0.35,
                    part.y + part.normal_y * out * side + along_y * swing * side * step * 0.35,
                    tone.of(lotl.morph.edge),
                );
            }
        }
    }
}

fn draw_axolotl(canvas: &mut Canvas, lotl: &Axolotl, body: &[Part], seconds: f64, tone: Tone) {
    let morph = lotl.morph;
    draw_legs(canvas, lotl, body, seconds, tone);
    for at in (0..body.len()).rev() {
        let part = segment(body, at);
        if at >= FIN_FROM {
            disc(
                canvas,
                part.x,
                part.y,
                part.radius + 0.9,
                |_, _, color, _, _| mix(color, tone.of(morph.skin), 0.4),
            );
        }
        let skin = if at == 0 {
            morph.skin
        } else {
            mix(morph.skin, morph.edge, at as f64 / RADII.len() as f64)
        };
        disc(canvas, part.x, part.y, part.radius, |_, _, _, _, _| {
            tone.of(skin)
        });
    }
    let head = segment(body, 0);
    let neck = segment(body, 1);
    let back_x = neck.x - head.x;
    let back_y = neck.y - head.y;
    for side in [-1.0, 1.0] {
        for stalk in 0..3 {
            let stalk = f64::from(stalk);
            let flutter = sin(seconds * 2.5 + stalk + side) * 0.3;
            let spread = 1.2 + stalk * 0.9;
            for step in 1..=3 {
                let tip = step == 3;
                let step = f64::from(step);
                let x = neck.x
                    + head.normal_x * side * (neck.radius + step * 0.9)
                    + back_x * (spread * step * 0.25 + flutter);
                let y = neck.y
                    + head.normal_y * side * (neck.radius + step * 0.9)
                    + back_y * (spread * step * 0.25 + flutter);
                canvas.set(x, y, tone.of(if tip { morph.gill_tip } else { morph.gill }));
            }
        }
        canvas.set(
            head.x - back_x * 0.6 + head.normal_x * side * 1.4,
            head.y - back_y * 0.6 + head.normal_y * side * 1.4,
            tone.of(morph.eye),
        );
    }
}

/// Each axolotl walks in its own slow surges instead of at the pond's pace.
fn walk(lotl: &mut Axolotl, _phase: f64, seconds: f64, step: f64) -> Vec<Part> {
    lotl.travel += step * (0.35 + 0.65 * js_max(0.0, sin(seconds * 0.21 + lotl.index)));
    swayed(
        &lotl.path,
        lotl.travel,
        &RADII,
        seconds,
        2.2,
        1.1,
        lotl.index,
    )
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let count = stocking.count.unwrap_or(if stocking.big { 3 } else { 2 });
    let members = (0..count)
        .map(|at| {
            let index = stocking.seed + 70.0 + at as f64;
            Axolotl {
                index,
                morph: pick(&MORPHS, at as f64),
                deep: 0.35,
                travel: hash(index) * 30.0,
                path: roamer(index, area, 0.55),
            }
        })
        .collect();
    Box::new(spined(members, walk, draw_axolotl))
}
