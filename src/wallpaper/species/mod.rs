//! Every kind of fish a pond can be stocked with (`species/`).

mod axolotls;
mod catfish;
mod ducks;
mod frogs;
mod goldfish;
mod koi;
mod medaka;
mod turtles;

use crate::wallpaper::fish::FishKind;
use crate::wallpaper::swimmers::{Area, Stocking, Swimmers, Together};

pub fn create(kind: FishKind, area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    match kind {
        FishKind::Koi => koi::create(area, stocking),
        FishKind::Goldfish => goldfish::create(area, stocking),
        FishKind::Medaka => medaka::create(area, stocking),
        FishKind::Turtles => turtles::create(area, stocking),
        FishKind::Frogs => frogs::create(area, stocking),
        FishKind::Catfish => catfish::create(area, stocking),
        FishKind::Ducks => ducks::create(area, stocking),
        FishKind::Axolotls => axolotls::create(area, stocking),
        FishKind::Mixed => mixed(area, stocking),
    }
}

fn mixed(area: Area, stocking: Stocking) -> Box<dyn Swimmers> {
    let counted = |count: usize| Stocking {
        count: Some(count),
        ..stocking
    };
    let big = stocking.big;
    Box::new(Together(vec![
        turtles::create(area, counted(1)),
        koi::create(area, counted(if big { 3 } else { 2 })),
        goldfish::create(area, counted(if big { 2 } else { 1 })),
        Box::new(medaka::shoals(area, stocking, 1)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wallpaper::canvas::Canvas;
    use crate::wallpaper::swimmers::{Layer, Point, Shade};

    const AREA: Area = Area {
        x: 10.0,
        y: 4.0,
        width: 100.0,
        height: 30.0,
    };

    struct Still;

    impl Shade for Still {
        fn offset(&self, _x: f64, _y: f64, _deep: f64) -> Point {
            (2.0, 3.0)
        }
        fn paint(&self, _x: f64, _y: f64, color: u32) -> u32 {
            color ^ 0x101010
        }
    }

    fn clear(_x: f64, _y: f64, _deep: f64) -> (u32, f64) {
        (0, 0.0)
    }

    fn everywhere(_x: f64, _y: f64) -> bool {
        true
    }

    fn snapshot(kind: FishKind, phase: f64) -> Vec<u32> {
        let mut canvas = Canvas::new(120, 40);
        canvas.fill(0x204050);
        let stocking = Stocking {
            big: true,
            seed: 0.0,
            count: None,
        };
        let mut swimmers = create(kind, AREA, stocking);
        swimmers.update(phase, phase, 0.1);
        swimmers.shadows(&mut canvas, &Still);
        swimmers.draw(&mut canvas, phase, &clear, Layer::Under, &everywhere);
        swimmers.draw(&mut canvas, phase, &clear, Layer::Surface, &everywhere);
        canvas.pixels
    }

    #[test]
    fn every_kind_of_fish_shows_up_and_moves() {
        for kind in FishKind::ALL {
            let first = snapshot(kind, 3.0);
            let painted = first.iter().filter(|&&pixel| pixel != 0x204050).count();
            assert!(painted > 20, "{} paints itself", kind.as_str());
            assert_ne!(snapshot(kind, 9.0), first, "{} moves", kind.as_str());
        }
    }

    #[test]
    fn fish_fit_a_pond_too_small_to_swim_in() {
        let tiny = Area {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        let stocking = Stocking {
            big: false,
            seed: 0.0,
            count: None,
        };
        for kind in FishKind::ALL {
            let mut canvas = Canvas::new(1, 1);
            let mut swimmers = create(kind, tiny, stocking);
            for seconds in [0.0, 1.0, 60.0] {
                swimmers.update(seconds, seconds, 0.1);
                swimmers.shadows(&mut canvas, &Still);
                swimmers.draw(&mut canvas, seconds, &clear, Layer::Under, &everywhere);
                swimmers.draw(&mut canvas, seconds, &clear, Layer::Surface, &everywhere);
            }
        }
    }
}
