//! The built-in scenes (`places/`).

pub mod lily;
pub mod maple;
pub mod meadow;
pub mod nebula;
pub mod orbit;
pub mod ridgeline;
pub mod shallows;
pub mod sky;

#[cfg(test)]
mod tests {
    use crate::wallpaper::canvas::{Canvas, grade};
    use crate::wallpaper::fish::FishKind;
    use crate::wallpaper::mood::Mood;
    use crate::wallpaper::scenes::{Scene, Scenes};

    const DAY: Mood = Mood {
        daylight: 1.0,
        rain: 0.0,
        warmth: 0.0,
    };
    const NIGHT: Mood = Mood {
        daylight: 0.0,
        rain: 0.0,
        warmth: 0.0,
    };
    const NOT_ON_WATER: [&str; 4] = ["nebula", "ridgeline", "meadow", "orbit"];
    const PONDS: [&str; 3] = ["lily", "shallows", "maple"];

    #[test]
    fn the_scenes_in_the_order_c_steps_through_them_the_nebula_first() {
        let mut scenes = Scenes::new();
        let ids: Vec<String> = scenes.choices().into_iter().map(|info| info.id).collect();
        assert_eq!(
            ids,
            [
                "nebula",
                "ridgeline",
                "meadow",
                "orbit",
                "lily",
                "shallows",
                "maple",
                "none"
            ]
        );
        for id in &ids[..7] {
            assert_eq!(scenes.find(id).unwrap().id(), id);
        }
        let ponds: Vec<&str> = ids[..7]
            .iter()
            .map(String::as_str)
            .filter(|id| scenes.find(id).unwrap().as_pond().is_some())
            .collect();
        assert_eq!(ponds, PONDS);
    }

    #[test]
    fn every_place_paints_its_whole_canvas_with_every_fish_at_any_size_and_hour() {
        let mut scenes = Scenes::new();
        for id in PONDS {
            let pond = scenes.find(id).unwrap();
            assert!(pond.water(), "{id}");
            for kind in FishKind::ALL {
                pond.as_pond().unwrap().stock(kind);
                for (width, height) in [(1, 1), (7, 3), (92, 34), (196, 60)] {
                    let mut canvas = Canvas::new(width, height);
                    for seconds in [0.0, 1.5, 3600.0] {
                        let mood = if seconds > 100.0 { NIGHT } else { DAY };
                        pond.draw(&mut canvas, seconds, mood);
                        let blank = canvas.pixels.iter().filter(|&&pixel| pixel == 0).count();
                        assert_eq!(
                            blank,
                            0,
                            "{id} with {} at {width}x{height}, {seconds}s",
                            kind.as_str()
                        );
                        grade(&mut canvas, mood);
                        pond.lights(&mut canvas, seconds, mood);
                    }
                }
            }
        }
    }

    #[test]
    fn each_place_has_its_own_fish_until_it_is_stocked_with_another() {
        let mut scenes = Scenes::new();
        let own: Vec<FishKind> = PONDS
            .iter()
            .map(|id| scenes.find(id).unwrap().as_pond().unwrap().fish())
            .collect();
        assert_eq!(own, [FishKind::Koi, FishKind::Mixed, FishKind::Ducks]);
    }

    #[test]
    fn restocking_a_pond_changes_what_swims_in_it() {
        let mut scenes = Scenes::new();
        let pond = scenes.find("lily").unwrap();
        fn paint(pond: &mut dyn Scene) -> Vec<u32> {
            let mut canvas = Canvas::new(120, 40);
            pond.draw(&mut canvas, 4.0, DAY);
            canvas.pixels
        }
        let koi = paint(pond);
        pond.as_pond().unwrap().stock(FishKind::Turtles);
        assert_ne!(paint(pond), koi);
    }

    #[test]
    fn the_nebula_comes_first_and_the_land_and_sky_scenes_follow() {
        let mut scenes = Scenes::new();
        for id in NOT_ON_WATER {
            assert_eq!(scenes.find(id).unwrap().id(), id);
        }
    }

    #[test]
    fn every_scene_draws_at_any_size_and_hour() {
        for id in NOT_ON_WATER {
            let mut scenes = Scenes::new();
            let scene = scenes.find(id).unwrap();
            for (width, height) in [(1, 1), (7, 3), (92, 34), (196, 60)] {
                let mut canvas = Canvas::new(width, height);
                for seconds in [0.0, 1.5, 3600.0] {
                    let mood = if seconds > 100.0 { NIGHT } else { DAY };
                    scene.draw(&mut canvas, seconds, mood);
                    grade(&mut canvas, mood);
                    scene.lights(&mut canvas, seconds, mood);
                }
            }
        }
    }

    #[test]
    fn the_ridgeline_snows_instead_of_raining() {
        let mut scenes = Scenes::new();
        let snows: Vec<bool> = NOT_ON_WATER
            .iter()
            .chain(&PONDS)
            .map(|id| scenes.find(id).unwrap().snows())
            .collect();
        assert_eq!(snows, [false, true, false, false, false, false, false]);
    }

    #[test]
    fn every_scene_not_on_water_answers_a_click_and_plays_it_out() {
        for id in NOT_ON_WATER {
            let mut scenes = Scenes::new();
            let scene = scenes.find(id).unwrap();
            assert!(!scene.water(), "{id}");
            assert!(scene.touches(), "{id}");
            let mut canvas = Canvas::new(120, 40);
            scene.draw(&mut canvas, 10.0, DAY);
            let calm = canvas.pixels.clone();
            assert!(!scene.busy(), "{id} starts calm");
            scene.touch(60, 20);
            assert!(scene.busy(), "{id} is busy once clicked");
            scene.draw(&mut canvas, 10.5, DAY);
            let touched = canvas.pixels.clone();
            scene.draw(&mut canvas, 10.5, DAY);
            assert_eq!(
                canvas.pixels, touched,
                "{id} draws the same picture twice at one time"
            );
            assert_ne!(touched, calm, "{id} shows the click");
            scene.draw(&mut canvas, 30.0, DAY);
            assert!(!scene.busy(), "{id} settles again");
        }
    }

    #[test]
    fn the_nebula_and_the_orbit_shine_the_same_by_day_and_by_night() {
        for id in ["nebula", "orbit"] {
            let mut scenes = Scenes::new();
            let scene = scenes.find(id).unwrap();
            let mut shot = |mood: Mood| {
                let mut canvas = Canvas::new(120, 40);
                scene.draw(&mut canvas, 5.0, mood);
                grade(&mut canvas, mood);
                canvas.pixels
            };
            assert_eq!(shot(NIGHT), shot(DAY), "{id}");
        }
    }

    #[test]
    fn the_meadows_fireflies_come_out_only_at_night() {
        for (mood, lit) in [(DAY, false), (NIGHT, true)] {
            let mut scenes = Scenes::new();
            let meadow = scenes.find("meadow").unwrap();
            let mut canvas = Canvas::new(160, 50);
            let mut changed = false;
            for seconds in [1.0, 2.0, 3.0, 4.0, 5.0] {
                meadow.draw(&mut canvas, seconds, mood);
                grade(&mut canvas, mood);
                let before = canvas.pixels.clone();
                meadow.lights(&mut canvas, seconds, mood);
                changed |= canvas.pixels != before;
            }
            assert_eq!(changed, lit);
        }
    }
}
