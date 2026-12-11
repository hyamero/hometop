//! Frogs kicking through a school of tadpoles (`species/frogs.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{atan2, sin};
use crate::core::num::js_round;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{Round, blob, hash, line, pick, smoothstep};
use crate::wallpaper::swimmers::{
    Area, Darter, Member, Point, Pose, Posture, Roamer, ShoalShape, Stocking, Swimmers, Together,
    Tone, pose, posed, roamer, shoal,
};
use std::f64::consts::PI;

struct Look {
    base: u32,
    light: u32,
    dark: u32,
    stripe: u32,
    spot: u32,
    leg: u32,
    web: u32,
    eye: u32,
}

const LOOKS: [Look; 2] = [
    Look {
        base: 0x4a8a36,
        light: 0x6aa848,
        dark: 0x2c5a22,
        stripe: 0x9ad06a,
        spot: 0x2a4a1c,
        leg: 0x3e7a2e,
        web: 0x5a9a42,
        eye: 0xe0b83a,
    },
    Look {
        base: 0x7a6a3a,
        light: 0x9a8a4a,
        dark: 0x4a3e22,
        stripe: 0xb8a860,
        spot: 0x3a3018,
        leg: 0x6a5a30,
        web: 0x8a7a44,
        eye: 0xe0b83a,
    },
];

struct Frog {
    index: f64,
    look: &'static Look,
    deep: f64,
    travel: f64,
    path: Roamer,
}

impl Member for Frog {
    fn deep(&self) -> f64 {
        self.deep
    }
}

struct Kick {
    pose: Pose,
    extend: f64,
}

impl Posture for Kick {
    fn pose(&self) -> Pose {
        self.pose
    }
}

const KICK_SECONDS: f64 = 1.7;
const THRUST: f64 = 0.22;
const REST_SHARE: f64 = 0.35;

fn lerp(from: Point, to: Point, share: f64) -> Point {
    (
        from.0 + (to.0 - from.0) * share,
        from.1 + (to.1 - from.1) * share,
    )
}

/// Frogs travel in their own kicks instead of at the pond's pace.
fn kick(frog: &mut Frog, _phase: f64, seconds: f64, step: f64) -> Kick {
    let clock = seconds / KICK_SECONDS + hash(frog.index);
    let beat = clock % 1.0;
    let resting = hash(clock.floor() * 3.7 + frog.index) < REST_SHARE;
    let push = if resting || beat >= THRUST {
        0.0
    } else {
        sin((beat / THRUST) * PI)
    };
    frog.travel += step * (0.12 + push * 2.4);
    let extend = if resting {
        0.15
    } else if beat < THRUST {
        smoothstep(beat / THRUST)
    } else {
        1.0 - smoothstep((beat - THRUST) / 0.45)
    };
    Kick {
        pose: pose(&frog.path, frog.travel),
        extend,
    }
}

fn stroke(canvas: &mut Canvas, from: Point, to: Point, color: u32) {
    line(canvas, from.0, from.1, to.0, to.1, color);
}

fn draw_frog(canvas: &mut Canvas, frog: &Frog, kick: &Kick, _seconds: f64, tone: Tone) {
    let Kick { pose: at, extend } = *kick;
    let Pose { x, y, ax, ay } = at;
    let look = frog.look;
    let leg = tone.of(look.leg);
    for side in [-1.0, 1.0] {
        let knee = lerp(at.at(0.3, side * 3.2), at.at(-4.2, side * 2.0), extend);
        let foot = lerp(at.at(-2.4, side * 3.6), at.at(-7.4, side * 1.6), extend);
        stroke(canvas, at.at(-1.9, side * 1.1), knee, leg);
        stroke(canvas, knee, foot, leg);
        canvas.set(
            foot.0 - ax * 0.7 - ay * side * 0.7,
            foot.1 - ay * 0.7 + ax * side * 0.7,
            tone.of(look.web),
        );
        canvas.set(foot.0 - ax * 0.9, foot.1 - ay * 0.9, tone.of(look.web));
        stroke(
            canvas,
            at.at(1.1, side * 1.4),
            at.at(2.5 - extend * 0.9, side * 2.7),
            leg,
        );
    }
    blob(
        canvas,
        x,
        y,
        2.9,
        2.2,
        atan2(ay, ax),
        |px, py, _, along, across| {
            let lit = -(px + 0.5 - x + (py + 0.5 - y)) / 3.0;
            if across.abs() < 0.25 && along < 0.7 {
                return tone.of(look.stripe);
            }
            if along * along + across * across > 0.72 {
                return tone.of(if lit > 0.0 { look.base } else { look.dark });
            }
            if hash(js_round(along * 3.0) * 7.1 + js_round(across * 2.0) * 3.3 + frog.index) > 0.7 {
                return tone.of(look.spot);
            }
            tone.of(if lit > 0.35 { look.light } else { look.base })
        },
    );
    for side in [-1.0, 1.0] {
        let (ex, ey) = at.at(2.0, side * 1.4);
        canvas.set(ex, ey, tone.of(look.eye));
    }
}

fn draw_tadpole(canvas: &mut Canvas, darter: &Darter, seconds: f64, tone: Tone) {
    let Darter { x, y, ax, ay, one } = *darter;
    let body = 0x4a4430;
    canvas.set(x, y, tone.of(0x8a7e56));
    canvas.set(x - ax * 0.9, y - ay * 0.9, tone.of(body));
    canvas.set(x - ay * 0.8, y + ax * 0.8, tone.of(body));
    for reach in 1..=3 {
        let reach = f64::from(reach);
        let wag = sin(seconds * 14.0 + one.index * 2.0 + reach * 1.2) * 0.35 * reach;
        let px = x - ax * (1.0 + reach) - ay * wag;
        let py = y - ay * (1.0 + reach) + ax * wag;
        canvas.set(
            px,
            py,
            mix(canvas.get(px, py), tone.of(0x6a6044), 0.8 - reach * 0.17),
        );
    }
}

fn outline(kick: &Kick) -> Vec<Round> {
    vec![Round {
        x: kick.pose.x,
        y: kick.pose.y,
        radius: 2.6,
    }]
}

pub fn create(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let Stocking { big, seed, .. } = stocking;
    let tadpoles = shoal(
        area,
        Stocking {
            seed: seed + 50.0,
            ..stocking
        },
        ShoalShape {
            shoals: if big { 2 } else { 1 },
            size: if big { 10 } else { 8 },
            pace: 1.2,
            spread: 10.0,
            lag_span: 2.6,
            jitter: 3.2,
            deep: 0.15,
            trail: 2,
            paint: draw_tadpole,
        },
    );
    let members = (0..if big { 2 } else { 1 })
        .map(|at| {
            let index = seed + 40.0 + f64::from(at) * 9.0;
            Frog {
                index,
                look: pick(&LOOKS, f64::from(at)),
                deep: 0.05,
                travel: hash(index) * 40.0,
                path: roamer(index, area, 1.4),
            }
        })
        .collect();
    let frogs = posed(members, kick, outline, draw_frog);
    Box::new(Together(vec![Box::new(tadpoles), Box::new(frogs)]))
}
