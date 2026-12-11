//! A place for fish, painted in layers around them (`pond.ts`).

use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::fish::FishKind;
use crate::wallpaper::mood::Mood;
use crate::wallpaper::paint::Stepper;
use crate::wallpaper::scenes::Scene;
use crate::wallpaper::species;
use crate::wallpaper::swimmers::{Area, Layer, Point, Shade, Stocking, Swimmers};
use std::marker::PhantomData;

/// A pond scene that can be stocked with any kind of fish.
pub trait Pond {
    /// The fish drawn for this place, shown when the fish setting is `auto`.
    fn fish(&self) -> FishKind;
    fn stock(&mut self, kind: FishKind);
}

/// A place for fish, painted in layers around them: `under` is the bottom of the pond, `veil` the water over
/// the deepest swimmers, `surface` floats on the water over the fish but under the ducks, and `top` is
/// everything above the water.
pub trait Place {
    type Layout;
    const ID: &'static str;
    const NAME: &'static str;
    /// The fish drawn for this place, shown when the fish setting is `auto`.
    const FISH: FishKind;

    /// Lays the place out for a canvas size. Runs once per size, so it can afford per-pixel work.
    fn plan(width: usize, height: usize) -> Self::Layout;
    /// Where the fish swim.
    fn area(layout: &Self::Layout) -> Area;
    fn under(canvas: &mut Canvas, seconds: f64, mood: Mood, layout: &mut Self::Layout);
    /// How far a shadow falls from a swimmer at a depth.
    fn offset(layout: &Self::Layout, x: f64, y: f64, deep: f64) -> Point;
    fn shadow(layout: &Self::Layout, x: f64, y: f64, color: u32) -> u32;
    /// The water's colour over a swimmer, and how much of it shows at a depth.
    fn sink(layout: &Self::Layout, x: f64, y: f64, deep: f64) -> (u32, f64);
    fn wet(_layout: &Self::Layout, _x: f64, _y: f64) -> bool {
        true
    }
    fn veil(_canvas: &mut Canvas, _seconds: f64, _mood: Mood, _layout: &Self::Layout) {}
    fn surface(_canvas: &mut Canvas, _seconds: f64, _mood: Mood, _layout: &Self::Layout) {}
    fn top(_canvas: &mut Canvas, _seconds: f64, _mood: Mood, _layout: &Self::Layout) {}
}

const BIG_POND: usize = 3000;

struct Planned<L> {
    width: usize,
    height: usize,
    layout: L,
}

/// A place with its fish. The stepper and phase run on across sizes and restocking.
pub struct PondScene<P: Place> {
    tick: Stepper,
    phase: f64,
    planned: Option<Planned<P::Layout>>,
    kind: FishKind,
    swimmers: Option<Box<dyn Swimmers>>,
    place: PhantomData<P>,
}

impl<P: Place> PondScene<P> {
    pub fn new() -> PondScene<P> {
        PondScene {
            tick: Stepper::default(),
            phase: 0.0,
            planned: None,
            kind: P::FISH,
            swimmers: None,
            place: PhantomData,
        }
    }
}

impl<P: Place> Default for PondScene<P> {
    fn default() -> Self {
        PondScene::new()
    }
}

struct Shading<'a, P: Place>(&'a P::Layout);

impl<P: Place> Shade for Shading<'_, P> {
    fn offset(&self, x: f64, y: f64, deep: f64) -> Point {
        P::offset(self.0, x, y, deep)
    }

    fn paint(&self, x: f64, y: f64, color: u32) -> u32 {
        P::shadow(self.0, x, y, color)
    }
}

impl<P: Place> Pond for PondScene<P> {
    fn fish(&self) -> FishKind {
        P::FISH
    }

    fn stock(&mut self, kind: FishKind) {
        if kind == self.kind {
            return;
        }
        self.kind = kind;
        self.swimmers = None;
    }
}

impl<P: Place> Scene for PondScene<P> {
    fn id(&self) -> &str {
        P::ID
    }

    fn name(&self) -> &str {
        P::NAME
    }

    fn water(&self) -> bool {
        true
    }

    fn snows(&self) -> bool {
        false
    }

    fn wet(&self, x: i32, y: i32) -> bool {
        self.planned
            .as_ref()
            .is_none_or(|planned| P::wet(&planned.layout, f64::from(x), f64::from(y)))
    }

    fn as_pond(&mut self) -> Option<&mut dyn Pond> {
        Some(self)
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood) {
        let step = self.tick.delta(seconds) * (0.45 + 0.55 * mood.daylight) * 0.6;
        self.phase += step;
        let (width, height) = (canvas.width, canvas.height);
        let stale = self
            .planned
            .as_ref()
            .is_none_or(|planned| planned.width != width || planned.height != height);
        if stale {
            self.planned = Some(Planned {
                width,
                height,
                layout: P::plan(width, height),
            });
            self.swimmers = None;
        }
        let Some(Planned { layout, .. }) = &mut self.planned else {
            return;
        };
        let kind = self.kind;
        let swimmers = self.swimmers.get_or_insert_with(|| {
            let stocking = Stocking {
                big: width * height > BIG_POND,
                seed: 0.0,
                count: None,
            };
            species::create(kind, P::area(layout), stocking)
        });
        swimmers.update(self.phase, seconds, step);
        P::under(canvas, seconds, mood, layout);
        let layout = &*layout;
        let sink = |x: f64, y: f64, deep: f64| P::sink(layout, x, y, deep);
        let wet = |x: f64, y: f64| P::wet(layout, x, y);
        swimmers.shadows(canvas, &Shading::<P>(layout));
        P::veil(canvas, seconds, mood, layout);
        swimmers.draw(canvas, seconds, &sink, Layer::Under, &wet);
        P::surface(canvas, seconds, mood, layout);
        swimmers.draw(canvas, seconds, &sink, Layer::Surface, &wet);
        P::top(canvas, seconds, mood, layout);
    }
}
