//! Koi (`species/koi.ts`).

use crate::core::color::mix;
use crate::core::jsmath::sin;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{hash, pick};
use crate::wallpaper::swimmers::{
    Area, Member, Part, Roamer, Stocking, Swimmers, Tone, backward, lit_disc, roamer, segment,
    spined, swayed,
};

struct Pattern {
    base: u32,
    spots: &'static [(usize, u32)],
    fin: u32,
}

const PATTERNS: [Pattern; 5] = [
    Pattern {
        base: 0xf5f0e6,
        spots: &[(1, 0xe24a30), (2, 0xe24a30), (5, 0xe24a30), (6, 0xe24a30)],
        fin: 0xdcd6cc,
    },
    Pattern {
        base: 0xf39a2b,
        spots: &[(0, 0xf8b850), (1, 0xf6a83a)],
        fin: 0xf2b46a,
    },
    Pattern {
        base: 0xf5f0e6,
        spots: &[(0, 0xd8402c), (3, 0xd8402c), (4, 0xd8402c), (7, 0xd8402c)],
        fin: 0xe2dcd2,
    },
    Pattern {
        base: 0x2a2a30,
        spots: &[(1, 0xf2efe8), (3, 0xd9442e), (4, 0xd9442e), (7, 0xf2efe8)],
        fin: 0x55555e,
    },
    Pattern {
        base: 0xf2cf55,
        spots: &[(0, 0xf6dd86)],
        fin: 0xe8d58e,
    },
];

impl Pattern {
    fn at(&self, segment: usize) -> u32 {
        self.spots
            .iter()
            .find(|(at, _)| *at == segment)
            .map_or(self.base, |&(_, color)| color)
    }
}

const RADII: [f64; 10] = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5];

struct Koi {
    index: f64,
    pattern: &'static Pattern,
    deep: f64,
    path: Roamer,
}

impl Member for Koi {
    fn deep(&self) -> f64 {
        self.deep
    }
}

fn fin(canvas: &mut Canvas, fish: &Koi, parts: &[Part], flick: f64, tone: Tone, fin: Fin) {
    let part = segment(parts, fin.at);
    let (along_x, along_y) = backward(parts, fin.at);
    for side in [-1.0, 1.0] {
        let mut step = 0.0;
        while step <= fin.reach {
            let out = fin.spread * side * (step / fin.reach) + flick * side * (step / fin.reach);
            let x = part.x + along_x * (fin.back + step) - along_y * out;
            let y = part.y + along_y * (fin.back + step) + along_x * out;
            canvas.set(x, y, mix(canvas.get(x, y), tone.of(fish.pattern.fin), 0.75));
            step += 0.5;
        }
    }
}

struct Fin {
    at: usize,
    reach: f64,
    back: f64,
    spread: f64,
}

fn draw_koi(canvas: &mut Canvas, fish: &Koi, parts: &[Part], seconds: f64, tone: Tone) {
    let flick = sin(seconds * 6.0 + fish.index) * 0.7;
    let tail = Fin {
        at: RADII.len() - 1,
        reach: 2.5,
        back: 0.5,
        spread: 2.2,
    };
    let chest = Fin {
        at: 2,
        reach: 2.0,
        back: 0.0,
        spread: 3.4,
    };
    fin(canvas, fish, parts, flick, tone, tail);
    fin(canvas, fish, parts, flick, tone, chest);
    for at in (0..parts.len()).rev() {
        lit_disc(canvas, segment(parts, at), fish.pattern.at(at), tone);
    }
}

fn body(fish: &mut Koi, phase: f64, seconds: f64, _step: f64) -> Vec<Part> {
    swayed(&fish.path, phase, &RADII, seconds, 6.0, 0.8, fish.index)
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let count = stocking.count.unwrap_or(if stocking.big { 5 } else { 3 });
    let members = (0..count)
        .map(|at| {
            let index = at as f64 + stocking.seed;
            Koi {
                index,
                pattern: pick(&PATTERNS, index),
                deep: if at == 2 {
                    0.9
                } else {
                    hash(index + 40.0) * 0.2
                },
                path: roamer(index, area, 1.0),
            }
        })
        .collect();
    Box::new(spined(members, body, draw_koi))
}
