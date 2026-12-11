//! Paths, bodies and schools the pond's swimmers are made of (`swimmers.ts`).

use crate::core::color::mix;
use crate::core::jsmath::{hypot, sin};
use crate::core::num::{js_max, truthy};
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::paint::{Joint, Round, disc, hash, shadow_of, spine};
use std::collections::HashSet;

pub type Point = (f64, f64);

/// The box fish swim in (`Box` in `swimmers.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a swimmer's shadow falls and how it darkens what is under it.
pub trait Shade {
    fn offset(&self, x: f64, y: f64, deep: f64) -> Point;
    fn paint(&self, x: f64, y: f64, color: u32) -> u32;
}

/// The water's colour over a swimmer at a depth, and how much of it shows.
pub type Sink<'a> = &'a dyn Fn(f64, f64, f64) -> (u32, f64);
pub type Wet<'a> = &'a dyn Fn(f64, f64) -> bool;

/// Fish swim under the floating leaves; ducks paddle on top of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Under,
    Surface,
}

pub trait Swimmers {
    fn update(&mut self, phase: f64, seconds: f64, step: f64);
    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade);
    fn draw(&self, canvas: &mut Canvas, seconds: f64, sink: Sink, layer: Layer, wet: Wet);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stocking {
    pub big: bool,
    pub seed: f64,
    pub count: Option<usize>,
}

/// A slow figure-of-eight through a box.
#[derive(Clone, Copy, Debug)]
pub struct Roamer {
    index: f64,
    speed: f64,
    across: f64,
    down: f64,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
}

impl Roamer {
    pub fn at(&self, phase: f64) -> Point {
        let wander = self.ry * sin(phase * self.speed * self.down + self.index * 2.9);
        (
            self.cx + self.rx * sin(phase * self.speed * self.across + self.index * 1.7),
            self.cy + wander,
        )
    }
}

pub fn roamer(index: f64, area: Area, pace: f64) -> Roamer {
    Roamer {
        index,
        speed: (0.09 + hash(index + 11.0) * 0.05) * pace,
        across: 1.0 + (index % 2.0) * 0.5,
        down: 1.3 + (index % 3.0) * 0.4,
        cy: area.y + area.height / 2.0,
        ry: js_max(0.0, area.height / 2.0 - 4.0),
        cx: area.x + area.width / 2.0,
        rx: js_max(0.0, area.width / 2.0 - 10.0),
    }
}

pub fn track(path: &Roamer, phase: f64, joints: usize) -> Vec<Joint> {
    spine(|phase| path.at(phase), phase, joints)
}

/// A joint of a swimmer's body, with the disc drawn there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub normal_x: f64,
    pub normal_y: f64,
    pub radius: f64,
}

impl Part {
    pub fn round(&self) -> Round {
        Round {
            x: self.x,
            y: self.y,
            radius: self.radius,
        }
    }
}

pub fn swayed(
    path: &Roamer,
    phase: f64,
    radii: &[f64],
    seconds: f64,
    rate: f64,
    amount: f64,
    index: f64,
) -> Vec<Part> {
    let count = radii.len() as f64;
    track(path, phase, radii.len())
        .into_iter()
        .zip(radii)
        .enumerate()
        .map(|(segment, (joint, &radius))| {
            let segment = segment as f64;
            let sway = sin(seconds * rate - segment * 0.8 + index) * (segment / count) * amount;
            Part {
                x: joint.x + joint.normal_x * sway,
                y: joint.y + joint.normal_y * sway,
                normal_x: joint.normal_x,
                normal_y: joint.normal_y,
                radius,
            }
        })
        .collect()
}

const RESTING: Part = Part {
    x: 0.0,
    y: 0.0,
    normal_x: 0.0,
    normal_y: 1.0,
    radius: 0.5,
};

/// The part at `index`, clamped into the body.
pub fn segment(parts: &[Part], index: usize) -> Part {
    parts
        .get(index.min(parts.len().saturating_sub(1)))
        .copied()
        .unwrap_or(RESTING)
}

/// The unit vector from a segment toward the tail.
pub fn backward(parts: &[Part], index: usize) -> Point {
    let part = segment(parts, index);
    let after = parts.get(index + 1);
    let before = index.checked_sub(1).and_then(|before| parts.get(before));
    let next = after.or(before).copied().unwrap_or(part);
    let sign = if after.is_some() { 1.0 } else { -1.0 };
    let gap = hypot(next.x - part.x, next.y - part.y);
    let length = if truthy(gap) { gap } else { 1.0 };
    (
        ((next.x - part.x) / length) * sign,
        ((next.y - part.y) / length) * sign,
    )
}

/// Where a swimmer is and which way it faces, for bodies drawn whole rather than as a spine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub ax: f64,
    pub ay: f64,
}

pub fn pose(path: &Roamer, travel: f64) -> Pose {
    let (x0, y0) = path.at(travel - 0.05);
    let (x1, y1) = path.at(travel);
    let gap = hypot(x1 - x0, y1 - y0);
    let length = if truthy(gap) { gap } else { 1.0 };
    Pose {
        x: x1,
        y: y1,
        ax: (x1 - x0) / length,
        ay: (y1 - y0) / length,
    }
}

impl Pose {
    /// A point in the swimmer's own frame: `along` toward its nose, `side` to its right.
    pub fn at(&self, along: f64, side: f64) -> Point {
        (
            self.x + self.ax * along - self.ay * side,
            self.y + self.ay * along + self.ax * side,
        )
    }
}

/// The water's tint over a swimmer, and how much of it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    tint: u32,
    amount: f64,
}

impl Tone {
    pub fn of(self, color: u32) -> u32 {
        mix(color, self.tint, self.amount)
    }
}

pub fn sunk(sink: Sink, x: f64, y: f64, deep: f64) -> Tone {
    let (tint, amount) = sink(x, y, deep);
    Tone { tint, amount }
}

pub fn lit_disc(canvas: &mut Canvas, part: Part, color: u32, tone: Tone) {
    disc(canvas, part.x, part.y, part.radius, |_, _, _, dx, dy| {
        let lit = -(dx + dy) / (part.radius * 1.41);
        tone.of(if lit > 0.4 {
            mix(color, 0xffffff, 0.14)
        } else if lit < -0.5 {
            mix(color, 0x101418, 0.16)
        } else {
            color
        })
    })
}

/// Paints see-through pixels once each, so a fin's overlapping strokes do not build up into a solid patch.
#[derive(Default)]
pub struct Veil {
    seen: HashSet<u64>,
}

impl Veil {
    pub fn paint(&mut self, canvas: &mut Canvas, x: f64, y: f64, color: u32, alpha: f64) {
        if !self
            .seen
            .insert(same_value_zero(y.floor() * 8192.0 + x.floor()))
        {
            return;
        }
        canvas.set(x, y, mix(canvas.get(x, y), color, alpha));
    }
}

/// A `Set<number>` key: -0 is 0 and every NaN is one key.
fn same_value_zero(key: f64) -> u64 {
    if key == 0.0 {
        0
    } else if key.is_nan() {
        f64::NAN.to_bits()
    } else {
        key.to_bits()
    }
}

pub trait Member {
    fn deep(&self) -> f64;
}

/// Swimmers whose bodies are a spine of discs.
pub struct Spined<M> {
    members: Vec<M>,
    bodies: Vec<Vec<Part>>,
    body: fn(&mut M, f64, f64, f64) -> Vec<Part>,
    paint: fn(&mut Canvas, &M, &[Part], f64, Tone),
}

pub fn spined<M: Member>(
    members: Vec<M>,
    body: fn(&mut M, f64, f64, f64) -> Vec<Part>,
    paint: fn(&mut Canvas, &M, &[Part], f64, Tone),
) -> Spined<M> {
    Spined {
        members,
        bodies: Vec::new(),
        body,
        paint,
    }
}

impl<M: Member> Swimmers for Spined<M> {
    fn update(&mut self, phase: f64, seconds: f64, step: f64) {
        let body = self.body;
        self.bodies = self
            .members
            .iter_mut()
            .map(|member| body(member, phase, seconds, step))
            .collect();
    }

    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade) {
        for (member, parts) in self.members.iter().zip(self.parts()) {
            let head = segment(parts, 0);
            let (dx, dy) = shade.offset(head.x, head.y, member.deep());
            shadow_of(
                canvas,
                parts.iter().map(Part::round),
                dx,
                dy,
                |x, y, color| shade.paint(x, y, color),
            );
        }
    }

    fn draw(&self, canvas: &mut Canvas, seconds: f64, sink: Sink, layer: Layer, _wet: Wet) {
        if layer != Layer::Under {
            return;
        }
        for (member, parts) in self.members.iter().zip(self.parts()) {
            let head = segment(parts, 0);
            let tone = sunk(sink, head.x, head.y, member.deep());
            (self.paint)(canvas, member, parts, seconds, tone);
        }
    }
}

impl<M> Spined<M> {
    /// Each member's body; empty before the first update.
    fn parts(&self) -> impl Iterator<Item = &[Part]> {
        (0..self.members.len()).map(|at| self.bodies.get(at).map_or(&[][..], Vec::as_slice))
    }
}

/// Swimmers drawn whole from a pose rather than as a spine.
pub trait Posture {
    fn pose(&self) -> Pose;
}

impl Posture for Pose {
    fn pose(&self) -> Pose {
        *self
    }
}

/// Swimmers drawn whole; `outline` gives the discs a swimmer's shadow is made of.
pub struct Posed<M, P> {
    members: Vec<M>,
    poses: Vec<P>,
    place: fn(&mut M, f64, f64, f64) -> P,
    outline: fn(&P) -> Vec<Round>,
    paint: fn(&mut Canvas, &M, &P, f64, Tone),
}

pub fn posed<M: Member, P: Posture>(
    members: Vec<M>,
    place: fn(&mut M, f64, f64, f64) -> P,
    outline: fn(&P) -> Vec<Round>,
    paint: fn(&mut Canvas, &M, &P, f64, Tone),
) -> Posed<M, P> {
    Posed {
        members,
        poses: Vec::new(),
        place,
        outline,
        paint,
    }
}

impl<M: Member, P: Posture> Swimmers for Posed<M, P> {
    fn update(&mut self, phase: f64, seconds: f64, step: f64) {
        let place = self.place;
        self.poses = self
            .members
            .iter_mut()
            .map(|member| place(member, phase, seconds, step))
            .collect();
    }

    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade) {
        for (member, posed) in self.members.iter().zip(&self.poses) {
            let pose = posed.pose();
            let (dx, dy) = shade.offset(pose.x, pose.y, member.deep());
            shadow_of(canvas, (self.outline)(posed), dx, dy, |x, y, color| {
                shade.paint(x, y, color)
            });
        }
    }

    fn draw(&self, canvas: &mut Canvas, seconds: f64, sink: Sink, layer: Layer, _wet: Wet) {
        if layer != Layer::Under {
            return;
        }
        for (member, posed) in self.members.iter().zip(&self.poses) {
            let pose = posed.pose();
            let tone = sunk(sink, pose.x, pose.y, member.deep());
            (self.paint)(canvas, member, posed, seconds, tone);
        }
    }
}

/// Several groups of swimmers drawn as one, in order.
pub struct Together(pub Vec<Box<dyn Swimmers>>);

impl Swimmers for Together {
    fn update(&mut self, phase: f64, seconds: f64, step: f64) {
        for group in &mut self.0 {
            group.update(phase, seconds, step);
        }
    }

    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade) {
        for group in &self.0 {
            group.shadows(canvas, shade);
        }
    }

    fn draw(&self, canvas: &mut Canvas, seconds: f64, sink: Sink, layer: Layer, wet: Wet) {
        for group in &self.0 {
            group.draw(canvas, seconds, sink, layer, wet);
        }
    }
}

/// One fish of a school, following its leader at a lag and to one side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shoaler {
    pub shoal: f64,
    pub index: f64,
    lag: f64,
    side: f64,
    pub kind: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Darter {
    pub x: f64,
    pub y: f64,
    pub ax: f64,
    pub ay: f64,
    pub one: Shoaler,
}

pub struct ShoalShape {
    pub shoals: usize,
    pub size: usize,
    pub pace: f64,
    /// How wide the school spreads across its leader's path.
    pub spread: f64,
    /// How far behind the leader, in phase, the last fish trails.
    pub lag_span: f64,
    pub jitter: f64,
    pub deep: f64,
    pub trail: usize,
    pub paint: fn(&mut Canvas, &Darter, f64, Tone),
}

pub struct Shoal {
    shape: ShoalShape,
    leaders: Vec<Roamer>,
    fish: Vec<Shoaler>,
    darters: Vec<Darter>,
}

pub fn shoal(area: Area, stocking: Stocking, shape: ShoalShape) -> Shoal {
    let seed = stocking.seed;
    let leaders = (0..shape.shoals)
        .map(|at| roamer(seed + at as f64 * 7.0 + 3.0, area, shape.pace))
        .collect();
    let mut fish = Vec::with_capacity(shape.shoals * shape.size);
    for at in 0..shape.shoals {
        for one in 0..shape.size {
            let index = seed * 31.0 + at as f64 * 17.0 + one as f64;
            fish.push(Shoaler {
                shoal: at as f64,
                index,
                lag: hash(index + 0.1) * shape.lag_span,
                side: (hash(index + 0.2) - 0.5) * shape.spread,
                kind: hash(index + 0.3),
            });
        }
    }
    Shoal {
        shape,
        leaders,
        fish,
        darters: Vec::new(),
    }
}

impl Swimmers for Shoal {
    fn update(&mut self, phase: f64, seconds: f64, _step: f64) {
        let jitter = self.shape.jitter;
        self.darters.clear();
        for &one in &self.fish {
            let Some(leader) = self.leaders.get(one.shoal as usize) else {
                continue;
            };
            let (x0, y0) = leader.at(phase - one.lag - 0.04);
            let (x1, y1) = leader.at(phase - one.lag);
            let gap = hypot(x1 - x0, y1 - y0);
            let length = if truthy(gap) { gap } else { 1.0 };
            let ax = (x1 - x0) / length;
            let ay = (y1 - y0) / length;
            let side = one.side + sin(seconds * jitter + one.index) * 0.8;
            let surge = sin(seconds * jitter * 0.6 + one.index * 1.9) * 0.7;
            self.darters.push(Darter {
                one,
                ax,
                ay,
                x: x1 - ay * side + ax * surge,
                y: y1 + ax * side + ay * surge,
            });
        }
    }

    fn shadows(&self, canvas: &mut Canvas, shade: &dyn Shade) {
        for darter in &self.darters {
            let (dx, dy) = shade.offset(darter.x, darter.y, self.shape.deep);
            for step in 0..self.shape.trail {
                let step = step as f64;
                let x = darter.x - darter.ax * step + dx;
                let y = darter.y - darter.ay * step + dy;
                canvas.set(x, y, shade.paint(x, y, canvas.get(x, y)));
            }
        }
    }

    fn draw(&self, canvas: &mut Canvas, seconds: f64, sink: Sink, layer: Layer, _wet: Wet) {
        if layer != Layer::Under {
            return;
        }
        for darter in &self.darters {
            let tone = sunk(sink, darter.x, darter.y, self.shape.deep);
            (self.shape.paint)(canvas, darter, seconds, tone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 10.0,
        y: 4.0,
        width: 100.0,
        height: 30.0,
    };

    #[test]
    fn a_roamer_stays_in_its_box_for_hours() {
        for index in 0..6 {
            let path = roamer(f64::from(index), AREA, 1.6);
            let mut phase = 0.0;
            while phase < 5000.0 {
                let (x, y) = path.at(phase);
                assert!(
                    (AREA.x..=AREA.x + AREA.width).contains(&x),
                    "fish {index} x {x} at {phase}"
                );
                assert!(
                    (AREA.y..=AREA.y + AREA.height).contains(&y),
                    "fish {index} y {y} at {phase}"
                );
                phase += 0.7;
            }
        }
    }

    fn part(x: f64, y: f64) -> Part {
        Part {
            x,
            y,
            normal_x: 0.0,
            normal_y: 1.0,
            radius: 1.0,
        }
    }

    #[test]
    fn backward_points_toward_the_tail_and_from_the_last_part_away_from_the_one_before() {
        let parts = [part(0.0, 0.0), part(3.0, 4.0), part(3.0, 4.0)];
        assert_eq!(backward(&parts, 0), (0.6, 0.8));
        assert_eq!(backward(&parts, 1), (0.0, 0.0));
        assert_eq!(backward(&parts, 2), (-0.0, -0.0));
        assert_eq!(backward(&[], 0), (0.0, 0.0));
        assert_eq!(segment(&parts, 9), parts[2]);
        assert_eq!(segment(&[], 0), RESTING);
    }

    #[test]
    fn a_nan_gap_counts_as_no_gap() {
        let parts = [part(0.0, 0.0), part(f64::NAN, 1.0)];
        let (x, y) = backward(&parts, 0);
        assert!(x.is_nan());
        assert_eq!(y, 1.0);
    }

    #[test]
    fn a_veil_paints_each_pixel_once_and_counts_every_nan_as_one() {
        let mut canvas = Canvas::new(4, 4);
        let mut veil = Veil::default();
        veil.paint(&mut canvas, 1.2, 1.7, 0xffffff, 0.5);
        veil.paint(&mut canvas, 1.9, 1.1, 0xffffff, 0.5);
        assert_eq!(canvas.get(1.0, 1.0), 0x808080);
        assert_eq!(same_value_zero(-0.0), same_value_zero(0.0));
        assert_eq!(same_value_zero(f64::NAN), same_value_zero(-f64::NAN));
    }
}
