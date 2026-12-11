//! Catfish trailing their barbels (`species/catfish.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, cos, hypot, sin};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{disc, hash};
use crate::wallpaper::swimmers::{
    Area, Member, Part, Roamer, Stocking, Swimmers, Tone, backward, roamer, segment, spined, swayed,
};

#[derive(PartialEq)]
struct Look {
    base: u32,
    edge: u32,
    spot: u32,
    barbel: u32,
    fin: u32,
    eye: u32,
}

const DARK: Look = Look {
    base: 0x353c44,
    edge: 0x58616a,
    spot: 0x22272d,
    barbel: 0x8a7e66,
    fin: 0x444c55,
    eye: 0x0e0e10,
};
const ALBINO: Look = Look {
    base: 0xeccfae,
    edge: 0xf8e2c8,
    spot: 0xdcb08e,
    barbel: 0xf6d8c0,
    fin: 0xe8c4a2,
    eye: 0xc8445a,
};

const RADII: [f64; 12] = [2.0, 2.3, 2.2, 2.0, 1.8, 1.6, 1.4, 1.2, 1.0, 0.8, 0.6, 0.45];

struct Catfish {
    index: f64,
    look: &'static Look,
    deep: f64,
    path: Roamer,
}

impl Member for Catfish {
    fn deep(&self) -> f64 {
        self.deep
    }
}

fn draw_fins(canvas: &mut Canvas, fish: &Catfish, parts: &[Part], tone: Tone) {
    let fin = tone.of(fish.look.fin);
    let mut blend = |x: f64, y: f64| canvas.set(x, y, mix(canvas.get(x, y), fin, 0.8));
    let tail = parts.len().saturating_sub(1);
    let last = segment(parts, tail);
    let (bx, by) = backward(parts, tail);
    for lobe in [-1.0, 1.0] {
        let angle = atan2(by, bx) + lobe * 0.55;
        let mut reach = 0.5;
        while reach <= 2.5 {
            blend(last.x + cos(angle) * reach, last.y + sin(angle) * reach);
            reach += 0.5;
        }
    }
    let chest = segment(parts, 2);
    let (ax, ay) = backward(parts, 2);
    for side in [-1.0, 1.0] {
        let mut step = 0.5;
        while step <= 2.5 {
            let out = chest.radius + step * 0.8;
            blend(
                chest.x - ay * side * out + ax * step * 0.9,
                chest.y + ax * side * out + ay * step * 0.9,
            );
            step += 0.5;
        }
    }
}

fn draw_head(canvas: &mut Canvas, fish: &Catfish, parts: &[Part], seconds: f64, tone: Tone) {
    let look = fish.look;
    let head = segment(parts, 0);
    let (hx, hy) = backward(parts, 0);
    let forward = atan2(-hy, -hx);
    disc(
        canvas,
        head.x - hx * 0.9,
        head.y - hy * 0.9,
        1.7,
        |_, _, _, _, _| tone.of(look.base),
    );
    for side in [-1.0, 1.0] {
        let mut x = head.x - hx * 1.6 - hy * side * 1.2;
        let mut y = head.y - hy * 1.6 + hx * side * 1.2;
        let mut reach = 0.0;
        while reach < 6.0 {
            let angle = forward
                + side * (0.5 + reach * 0.32)
                + sin(seconds * 1.8 + fish.index + side + reach * 0.4) * 0.12;
            x += cos(angle) * 0.5;
            y += sin(angle) * 0.5;
            canvas.set(x, y, mix(canvas.get(x, y), tone.of(look.barbel), 0.85));
            reach += 0.5;
        }
        let short = forward + side * 0.3;
        let mut reach = 0.5;
        while reach <= 2.0 {
            canvas.set(
                head.x - hx * 2.4 + cos(short) * reach,
                head.y - hy * 2.4 + sin(short) * reach,
                tone.of(look.barbel),
            );
            reach += 0.5;
        }
        canvas.set(
            head.x - hx * 1.2 - hy * side * 1.3,
            head.y - hy * 1.2 + hx * side * 1.3,
            tone.of(look.eye),
        );
    }
}

fn draw_catfish(canvas: &mut Canvas, fish: &Catfish, parts: &[Part], seconds: f64, tone: Tone) {
    let look = fish.look;
    draw_fins(canvas, fish, parts, tone);
    for at in (0..parts.len()).rev() {
        let part = segment(parts, at);
        let spotted = hash(at as f64 + fish.index * 13.0) > 0.55;
        disc(canvas, part.x, part.y, part.radius, |_, _, _, dx, dy| {
            let reach = hypot(dx, dy) / part.radius;
            let lit = -(dx + dy) / (part.radius * 1.41);
            let mut color = if reach > 0.72 {
                look.edge
            } else if spotted && reach < 0.45 {
                look.spot
            } else {
                look.base
            };
            if lit > 0.45 {
                color = mix(color, 0xffffff, 0.1);
            }
            if lit < -0.5 {
                color = mix(color, 0x000000, 0.18);
            }
            tone.of(color)
        });
    }
    draw_head(canvas, fish, parts, seconds, tone);
}

fn body(fish: &mut Catfish, phase: f64, seconds: f64, _step: f64) -> Vec<Part> {
    swayed(&fish.path, phase, &RADII, seconds, 3.2, 0.9, fish.index)
}

/// A small pond keeps only the albino: the dark one vanishes against the bottom at that size.
pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let looks: &[&'static Look] = if stocking.big {
        &[&DARK, &ALBINO]
    } else {
        &[&ALBINO]
    };
    let count = stocking.count.unwrap_or(looks.len()).min(looks.len());
    let members = looks[..count]
        .iter()
        .enumerate()
        .map(|(at, &look)| {
            let index = stocking.seed + 60.0 + at as f64 * 3.0;
            Catfish {
                index,
                look,
                deep: if look == &DARK { 0.6 } else { 0.35 },
                path: roamer(index, area, 0.45),
            }
        })
        .collect();
    Box::new(spined(members, body, draw_catfish))
}
