//! Fancy goldfish with fanned tails (`species/goldfish.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, sin};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{hash, pick};
use crate::wallpaper::swimmers::{
    Area, Member, Part, Roamer, Stocking, Swimmers, Tone, Veil, backward, lit_disc, roamer,
    segment, spined, swayed,
};

struct Pattern {
    base: u32,
    spots: &'static [(usize, u32)],
    fin: u32,
    eye: u32,
    bulge: bool,
}

const PATTERNS: [Pattern; 5] = [
    Pattern {
        base: 0xf25a26,
        spots: &[(0, 0xf68a3c)],
        fin: 0xffa274,
        eye: 0x1a120c,
        bulge: false,
    },
    Pattern {
        base: 0xf1ede6,
        spots: &[(0, 0xe8402a)],
        fin: 0xf0e6de,
        eye: 0x2a2020,
        bulge: false,
    },
    Pattern {
        base: 0xe9e6f0,
        spots: &[(0, 0x2c2c40), (2, 0xf08a3c), (3, 0x3c3c62)],
        fin: 0xb8bce0,
        eye: 0x101018,
        bulge: false,
    },
    Pattern {
        base: 0x24222a,
        spots: &[(0, 0x34303c)],
        fin: 0x4a4656,
        eye: 0x5a5668,
        bulge: true,
    },
    Pattern {
        base: 0xf6bf3a,
        spots: &[],
        fin: 0xf8d98a,
        eye: 0x2a1a0a,
        bulge: false,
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

const RADII: [f64; 6] = [1.8, 2.4, 2.6, 2.4, 1.9, 1.2];

struct Goldfish {
    index: f64,
    pattern: &'static Pattern,
    deep: f64,
    path: Roamer,
}

impl Member for Goldfish {
    fn deep(&self) -> f64 {
        self.deep
    }
}

fn draw_tail(
    canvas: &mut Canvas,
    fan: &mut Veil,
    fish: &Goldfish,
    parts: &[Part],
    seconds: f64,
    tone: Tone,
) {
    let pattern = fish.pattern;
    let last = segment(parts, parts.len().saturating_sub(1));
    let (bx, by) = backward(parts, parts.len().saturating_sub(1));
    let back = atan2(by, bx);
    let mut reach = 5.5;
    while reach >= 0.5 {
        let spread = 0.14 + reach * 0.085;
        let sweep = sin(seconds * 3.5 + fish.index * 1.3 - reach * 0.5) * 0.06 * reach;
        let mut turn = -spread;
        while turn <= spread + 0.01 {
            let notch = reach > 3.8 && turn.abs() < 0.14;
            if !notch {
                let angle = back + turn + sweep;
                let edge = reach > 4.9 || turn.abs() > spread - 0.5 / reach;
                let color = if edge {
                    mix(pattern.fin, 0xffffff, 0.35)
                } else {
                    pattern.fin
                };
                fan.paint(
                    canvas,
                    last.x + cos(angle) * reach,
                    last.y + sin(angle) * reach,
                    tone.of(color),
                    if edge { 0.85 } else { 0.65 },
                );
            }
            turn += 0.5 / reach;
        }
        reach -= 0.5;
    }
}

fn draw_goldfish(canvas: &mut Canvas, fish: &Goldfish, parts: &[Part], seconds: f64, tone: Tone) {
    let pattern = fish.pattern;
    let mut fan = Veil::default();
    draw_tail(canvas, &mut fan, fish, parts, seconds, tone);
    let chest = segment(parts, 1);
    let (ax, ay) = backward(parts, 1);
    let flap = sin(seconds * 5.0 + fish.index) * 0.5;
    for side in [-1.0, 1.0] {
        let mut step = 0.5;
        while step <= 1.5 {
            let out = chest.radius + step;
            let along = step * 0.8 + flap * side * 0.5;
            fan.paint(
                canvas,
                chest.x - ay * side * out + ax * along,
                chest.y + ax * side * out + ay * along,
                tone.of(pattern.fin),
                0.6,
            );
            step += 0.5;
        }
    }
    for at in (0..parts.len()).rev() {
        lit_disc(canvas, segment(parts, at), pattern.at(at), tone);
    }
    let nose = segment(parts, 0);
    let (hx, hy) = backward(parts, 0);
    let bulge = if pattern.bulge { 1.9 } else { 1.1 };
    for side in [-1.0, 1.0] {
        canvas.set(
            nose.x - hx * 0.6 - hy * side * bulge,
            nose.y - hy * 0.6 + hx * side * bulge,
            tone.of(pattern.eye),
        );
    }
}

fn body(fish: &mut Goldfish, phase: f64, seconds: f64, _step: f64) -> Vec<Part> {
    swayed(&fish.path, phase, &RADII, seconds, 4.5, 0.6, fish.index)
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let count = stocking.count.unwrap_or(if stocking.big { 5 } else { 3 });
    let members = (0..count)
        .map(|at| {
            let index = at as f64 + stocking.seed + 10.0;
            Goldfish {
                index,
                pattern: pick(&PATTERNS, index),
                deep: if at == 1 {
                    0.7
                } else {
                    hash(index + 40.0) * 0.2
                },
                path: roamer(index, area, 0.75),
            }
        })
        .collect();
    Box::new(spined(members, body, draw_goldfish))
}
