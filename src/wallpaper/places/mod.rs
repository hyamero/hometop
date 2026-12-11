//! The built-in scenes that are not ponds (`places/`).

pub mod meadow;
pub mod nebula;
pub mod orbit;
pub mod ridgeline;
pub mod sky;

#[cfg(test)]
mod tests {
    use crate::wallpaper::canvas::{Canvas, grade};
    use crate::wallpaper::mood::Mood;
    use crate::wallpaper::scenes::Scenes;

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
            .map(|id| scenes.find(id).unwrap().snows())
            .collect();
        assert_eq!(snows, [false, true, false, false]);
    }

    #[test]
    fn every_scene_not_on_water_answers_a_click_and_plays_it_out() {
        for id in NOT_ON_WATER {
            let mut scenes = Scenes::new();
            let scene = scenes.find(id).unwrap();
            assert!(!scene.water(), "{id}");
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
