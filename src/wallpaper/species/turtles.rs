//! Turtles paddling slowly (`species/turtles.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, sin};
use crate::core::num::truthy;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{Round, blob, disc, line, pick};
use crate::wallpaper::swimmers::{
    Area, Member, Point, Pose, Roamer, Stocking, Swimmers, Tone, pose, posed, roamer,
};
use std::f64::consts::PI;

struct Look {
    shell: [u32; 4],
    rim: u32,
    mark: u32,
    skin: u32,
    stripe: u32,
    ear: Option<u32>,
}

const LOOKS: [Look; 2] = [
    Look {
        shell: [0x3a4a22, 0x56682e, 0x728a3a, 0x94aa4c],
        rim: 0x26301a,
        mark: 0xd8c850,
        skin: 0x5e7440,
        stripe: 0xe0d060,
        ear: Some(0xd8402e),
    },
    Look {
        shell: [0x3a342a, 0x585040, 0x786c54, 0x9a8c6c],
        rim: 0x2a241c,
        mark: 0xc8b47a,
        skin: 0x6a6854,
        stripe: 0xd0c890,
        ear: None,
    },
];

struct Turtle {
    index: f64,
    look: &'static Look,
    deep: f64,
    path: Roamer,
}

impl Member for Turtle {
    fn deep(&self) -> f64 {
        self.deep
    }
}

fn stroke(canvas: &mut Canvas, from: Point, to: Point, color: u32) {
    line(canvas, from.0, from.1, to.0, to.1, color);
}

fn draw_turtle(canvas: &mut Canvas, turtle: &Turtle, at: &Pose, seconds: f64, tone: Tone) {
    let Pose { x, y, ax, ay } = *at;
    let look = turtle.look;
    let paddle = sin(seconds * 2.2 + turtle.index * 2.0);
    for side in [-1.0, 1.0] {
        let sweep = paddle * side;
        let skin = tone.of(look.skin);
        stroke(
            canvas,
            at.at(1.5, side * 1.8),
            at.at(2.6 + sweep * 1.1, side * 4.4),
            skin,
        );
        stroke(
            canvas,
            at.at(-1.8, side * 1.6),
            at.at(-3.6 + sweep * 0.8, side * 3.5),
            skin,
        );
    }
    let reach = 4.4 + sin(seconds * 0.5 + turtle.index) * 0.4;
    let (hx, hy) = at.at(reach, 0.0);
    disc(canvas, hx, hy, 1.4, |_, _, _, _, _| tone.of(look.skin));
    let (sx, sy) = at.at(reach - 0.3, 0.0);
    canvas.set(sx, sy, tone.of(look.stripe));
    for side in [-1.0, 1.0] {
        let (ex, ey) = at.at(reach + 0.5, side * 0.75);
        canvas.set(ex, ey, tone.of(0x14140c));
        if let Some(ear) = look.ear {
            let (ex, ey) = at.at(reach - 0.9, side * 1.05);
            canvas.set(ex, ey, tone.of(ear));
        }
    }
    let (tx, ty) = at.at(-4.4, 0.0);
    canvas.set(tx, ty, tone.of(look.skin));
    blob(
        canvas,
        x,
        y,
        4.0,
        3.1,
        atan2(ay, ax),
        |px, py, _, along, across| {
            let lit = -(px + 0.5 - x + (py + 0.5 - y)) / 4.0;
            if along * along + across * across > 0.76 {
                let scute = ((atan2(across, along) + PI) * 1.6).floor() % 2.0;
                return tone.of(if truthy(scute) {
                    look.rim
                } else {
                    mix(look.rim, look.mark, 0.45)
                });
            }
            if across.abs() < 0.16 {
                return tone.of(mix(look.shell[2], look.shell[3], 0.6));
            }
            let shell = if lit > 0.45 {
                3
            } else if lit > -0.1 {
                2
            } else if lit > -0.55 {
                1
            } else {
                0
            };
            tone.of(look.shell[shell])
        },
    );
}

fn round((x, y): Point, radius: f64) -> Round {
    Round { x, y, radius }
}

fn outline(at: &Pose) -> Vec<Round> {
    vec![
        round(at.at(0.0, 0.0), 3.2),
        round(at.at(1.3, 0.0), 2.9),
        round(at.at(-1.3, 0.0), 2.9),
        round(at.at(4.4, 0.0), 1.4),
    ]
}

fn place(turtle: &mut Turtle, phase: f64, _seconds: f64, _step: f64) -> Pose {
    pose(&turtle.path, phase)
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let count = stocking.count.unwrap_or(if stocking.big { 2 } else { 1 });
    let members = (0..count)
        .map(|at| {
            let index = stocking.seed + 30.0 + at as f64 * 5.0;
            Turtle {
                index,
                look: pick(&LOOKS, at as f64),
                deep: 0.25,
                path: roamer(index, area, 0.4),
            }
        })
        .collect();
    Box::new(posed(members, place, outline, draw_turtle))
}
