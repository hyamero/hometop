//! A hen and her ducklings, and a drake on a big pond, paddling on the surface (`species/ducks.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, hypot, sin};
use crate::core::num::{js_round, truthy};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{Joint, Round, blob, disc, hash, shadow_of};
use crate::wallpaper::swimmers::{
    Area, Layer, Point, Pose, Roamer, Shade, Sink, Stocking, Swimmers, Veil, Wet, roamer, track,
};

struct Look {
    body: u32,
    fleck: u32,
    wing: u32,
    speculum: u32,
    tail: u32,
    head: u32,
    head_lit: u32,
    bill: u32,
    eye: u32,
    breast: Option<u32>,
    ring: Option<u32>,
}

const HEN: Look = Look {
    body: 0x8a6a46,
    fleck: 0x6a4e32,
    wing: 0x5e4430,
    speculum: 0x3a5cc8,
    tail: 0x4a3422,
    head: 0x7a5c3c,
    head_lit: 0x947250,
    bill: 0xd88a30,
    eye: 0x1e140c,
    breast: None,
    ring: None,
};
const DRAKE: Look = Look {
    body: 0xb4b0a4,
    fleck: 0xa09c90,
    wing: 0x8a7c6a,
    speculum: 0x3a5cc8,
    tail: 0x1e1e24,
    head: 0x1a5e34,
    head_lit: 0x2e8a4c,
    bill: 0xe6c440,
    eye: 0x0c0c0c,
    breast: Some(0x6a3220),
    ring: Some(0xf0f0e6),
};

const STILL: Joint = Joint {
    x: 0.0,
    y: 0.0,
    normal_x: 0.0,
    normal_y: 1.0,
};

fn point(trail: &[Joint], index: usize) -> Joint {
    trail.get(index).or(trail.last()).copied().unwrap_or(STILL)
}

fn heading(trail: &[Joint], index: usize) -> Point {
    let a = point(trail, index);
    let b = trail.get(index + 1).copied().unwrap_or(a);
    let gap = hypot(a.x - b.x, a.y - b.y);
    let length = if truthy(gap) { gap } else { 1.0 };
    ((a.x - b.x) / length, (a.y - b.y) / length)
}

fn set_at(canvas: &mut Canvas, (x, y): Point, color: u32) {
    canvas.set(x, y, color);
}

fn draw_duck(canvas: &mut Canvas, x: f64, y: f64, (ax, ay): Point, look: &Look) {
    let at = Pose { x, y, ax, ay };
    blob(
        canvas,
        x,
        y,
        3.6,
        2.5,
        atan2(ay, ax),
        |px, py, _, along, across| {
            let lit = -(px + 0.5 - x + (py + 0.5 - y)) / 3.6;
            if along < -0.72 {
                return look.tail;
            }
            if across.abs() > 0.6 && along > -0.55 && along < -0.05 {
                return look.speculum;
            }
            if across.abs() > 0.5 && along < 0.35 {
                return look.wing;
            }
            if let Some(breast) = look.breast
                && along > 0.5
            {
                return breast;
            }
            let base = if hash(js_round(along * 3.0) * 7.0 + js_round(across * 2.0) * 3.0) > 0.6 {
                look.fleck
            } else {
                look.body
            };
            if lit > 0.35 {
                mix(base, 0xffffff, 0.15)
            } else {
                base
            }
        },
    );
    if let Some(ring) = look.ring {
        for side in [-1.0, 0.0, 1.0] {
            set_at(canvas, at.at(2.6, side), ring);
        }
    }
    let (hx, hy) = at.at(3.6, 0.0);
    disc(canvas, hx, hy, 1.5, |_, _, _, dx, dy| {
        if -(dx + dy) > 0.4 {
            look.head_lit
        } else {
            look.head
        }
    });
    for side in [-0.5, 0.5] {
        set_at(canvas, at.at(5.1, side), look.bill);
        set_at(canvas, at.at(5.7, side), look.bill);
    }
    for side in [-1.0, 1.0] {
        set_at(canvas, at.at(3.9, side * 1.1), look.eye);
    }
}

fn draw_duckling(canvas: &mut Canvas, x: f64, y: f64, (ax, ay): Point) {
    let at = Pose { x, y, ax, ay };
    disc(canvas, x, y, 1.6, |_, _, _, dx, dy| {
        if hypot(dx, dy) < 0.9 {
            0x6a5030
        } else {
            0xe8c850
        }
    });
    let (bx, by) = at.at(1.9, 0.0);
    disc(canvas, bx, by, 0.9, |_, _, _, _, _| 0xf2d462);
    set_at(canvas, at.at(2.9, 0.0), 0x4a3a28);
}

const WAKE_TINT: u32 = 0xcfe6ea;

struct Wake {
    start: usize,
    length: usize,
    spread: f64,
}

fn wake(canvas: &mut Canvas, ripple: &mut Veil, wet: Wet, trail: &[Joint], wake: Wake) {
    let length = wake.length as f64;
    for behind in 2..wake.length {
        let Some(joint) = trail.get(wake.start + behind) else {
            break;
        };
        let behind = behind as f64;
        let arm = 0.8 + (behind - 1.0) * 0.45 * wake.spread;
        for side in [-1.0, 1.0] {
            let x = joint.x + joint.normal_x * arm * side;
            let y = joint.y + joint.normal_y * arm * side;
            if wet(x, y) {
                ripple.paint(canvas, x, y, WAKE_TINT, 0.32 * (1.0 - behind / length));
            }
        }
    }
}

const fn spot(duckling: usize) -> usize {
    9 + duckling * 6
}

struct Ducks {
    hen_path: Roamer,
    drake_path: Option<Roamer>,
    brood: usize,
    hen_trail: Vec<Joint>,
    drake_trail: Vec<Joint>,
}

impl Swimmers for Ducks {
    fn update(&mut self, phase: f64, seconds: f64, _step: f64) {
        self.hen_trail = track(&self.hen_path, phase, spot(self.brood) + 2)
            .into_iter()
            .enumerate()
            .map(|(index, joint)| {
                let bob = if index > 4 {
                    sin(seconds * 3.0 + index as f64) * 0.35
                } else {
                    0.0
                };
                Joint {
                    x: joint.x + joint.normal_x * bob,
                    y: joint.y + joint.normal_y * bob,
                    ..joint
                }
            })
            .collect();
        if let Some(drake) = &self.drake_path {
            self.drake_trail = track(drake, phase, 20);
        }
    }

    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade) {
        let mother = point(&self.hen_trail, 0);
        let mut rounds = vec![Round {
            x: mother.x,
            y: mother.y,
            radius: 3.0,
        }];
        for duckling in 0..self.brood {
            let Joint { x, y, .. } = point(&self.hen_trail, spot(duckling));
            rounds.push(Round { x, y, radius: 1.6 });
        }
        if self.drake_path.is_some() {
            let drake = point(&self.drake_trail, 0);
            rounds.push(Round {
                x: drake.x,
                y: drake.y,
                radius: 3.0,
            });
        }
        let (dx, dy) = shade.offset(mother.x, mother.y, 0.0);
        shadow_of(canvas, rounds, dx, dy, |x, y, color| {
            shade.paint(x, y, color)
        });
    }

    fn draw(&self, canvas: &mut Canvas, _seconds: f64, _sink: Sink, layer: Layer, wet: Wet) {
        if layer != Layer::Surface {
            return;
        }
        let mut ripple = Veil::default();
        let hen = &self.hen_trail;
        let long = |start| Wake {
            start,
            length: 16,
            spread: 1.0,
        };
        wake(canvas, &mut ripple, wet, hen, long(2));
        for duckling in 0..self.brood {
            let short = Wake {
                start: spot(duckling),
                length: 6,
                spread: 0.6,
            };
            wake(canvas, &mut ripple, wet, hen, short);
        }
        if self.drake_path.is_some() {
            wake(canvas, &mut ripple, wet, &self.drake_trail, long(2));
        }
        for duckling in (0..self.brood).rev() {
            let Joint { x, y, .. } = point(hen, spot(duckling));
            draw_duckling(canvas, x, y, heading(hen, spot(duckling)));
        }
        let mother = point(hen, 0);
        draw_duck(canvas, mother.x, mother.y, heading(hen, 0), &HEN);
        if self.drake_path.is_some() {
            let drake = point(&self.drake_trail, 0);
            draw_duck(
                canvas,
                drake.x,
                drake.y,
                heading(&self.drake_trail, 0),
                &DRAKE,
            );
        }
    }
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let Stocking { big, seed, .. } = stocking;
    Box::new(Ducks {
        hen_path: roamer(seed + 5.0, area, 0.55),
        drake_path: big.then(|| roamer(seed + 8.0, area, 0.5)),
        brood: if big { 4 } else { 3 },
        hen_trail: Vec::new(),
        drake_trail: Vec::new(),
    })
}
