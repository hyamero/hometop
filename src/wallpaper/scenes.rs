//! What a wallpaper scene is, and the registry of built-in and custom scenes.

use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, scene_choices};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::set;

/// A wallpaper: built in, or a script in the wallpapers folder.
pub trait Scene {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood);
    /// Whether hometop grades the scene's light by the mood after it draws. The built-ins paint
    /// their own day and night.
    fn graded(&self) -> bool {
        true
    }
    /// Whether it paints the finest of `set::FINE` and `set::FINER` that a window is wide enough
    /// for, rather than the built-in scenes' own size.
    fn paints_fine(&self) -> bool {
        false
    }
    /// Lanterns and other lights, drawn after grading so night does not dim them.
    fn lights(&mut self, _canvas: &mut Canvas, _seconds: f64, _mood: Mood) {}
    /// Which load of its script a custom scene is. A scan that finds the file unchanged hands back
    /// the same scene, so the same number; built-ins are never reloaded.
    fn loading(&self) -> u64 {
        0
    }
    /// Why a custom scene stopped drawing, once it has.
    fn failure(&self) -> Option<&str> {
        None
    }
}

/// Below half daylight a built-in shows its night.
const NIGHT_BELOW: f64 = 0.5;

/// One of the built-in day and night paintings, anchored to the canvas's bottom left so a shorter
/// window keeps the ground.
struct Painting {
    index: usize,
}

impl Painting {
    /// The frame for a canvas `width` pixels wide, finer when it is wide enough, and its width.
    fn frame(&self, width: usize, night: bool, seconds: f64) -> (Vec<u32>, usize) {
        match set::detail_for(width) {
            Some(detail) => (
                set::paint_fine(self.index, night, seconds, detail),
                detail.width,
            ),
            None => (set::paint(self.index, night, seconds), set::WIDTH),
        }
    }
}

impl Scene for Painting {
    fn id(&self) -> &str {
        set::SCENES[self.index].id
    }

    fn name(&self) -> &str {
        set::SCENES[self.index].name
    }

    fn paints_fine(&self) -> bool {
        true
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood) {
        let night = mood.daylight < NIGHT_BELOW;
        let (frame, width) = self.frame(canvas.width, night, seconds);
        let height = frame.len() / width;
        let skipped = height.saturating_sub(canvas.height);
        let columns = canvas.width.min(width);
        canvas.fill(0);
        for (row, line) in frame.chunks(width).skip(skipped).enumerate() {
            let Some(target) = canvas.pixels.get_mut(row * canvas.width..) else {
                break;
            };
            for (pixel, &color) in target.iter_mut().zip(&line[..columns]) {
                *pixel = color;
            }
        }
    }

    fn graded(&self) -> bool {
        false
    }
}

/// The scenes the wallpaper can show.
pub struct Scenes {
    builtins: Vec<Box<dyn Scene>>,
    customs: Vec<Box<dyn Scene>>,
}

impl Default for Scenes {
    fn default() -> Self {
        Scenes::new()
    }
}

impl Scenes {
    /// Every built-in scene, in the catalog's order.
    pub fn new() -> Scenes {
        let builtins = (0..set::SCENES.len())
            .map(|index| Box::new(Painting { index }) as Box<dyn Scene>)
            .collect();
        Scenes::with_builtins(builtins)
    }

    fn with_builtins(builtins: Vec<Box<dyn Scene>>) -> Scenes {
        Scenes {
            builtins,
            customs: Vec::new(),
        }
    }

    /// The built-ins, then the customs.
    pub fn listed(&self) -> Vec<SceneInfo> {
        let customs = self.customs.iter().map(|scene| SceneInfo {
            id: scene.id().to_string(),
            name: scene.name().to_string(),
        });
        builtin_scenes().into_iter().chain(customs).collect()
    }

    /// What the scene option steps through: the built-ins, the customs, then none.
    pub fn choices(&self) -> Vec<SceneInfo> {
        scene_choices(&self.listed())
    }

    /// `none` shows nothing; an id that matches no scene falls back on the first built-in.
    pub fn find(&mut self, id: &str) -> Option<&mut dyn Scene> {
        if id == NO_SCENE_ID {
            return None;
        }
        let position = self
            .builtins
            .iter()
            .chain(&self.customs)
            .position(|scene| scene.id() == id);
        let scene = match position {
            Some(at) => self
                .builtins
                .iter_mut()
                .chain(self.customs.iter_mut())
                .nth(at),
            None => self.builtins.first_mut(),
        };
        scene.map(|scene| scene.as_mut() as &mut dyn Scene)
    }

    /// The custom scene `id`, with no fallback.
    pub fn custom(&self, id: &str) -> Option<&dyn Scene> {
        self.customs
            .iter()
            .find(|scene| scene.id() == id)
            .map(|scene| scene.as_ref())
    }

    pub fn set_custom(&mut self, scenes: Vec<Box<dyn Scene>>) {
        self.customs = scenes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wallpaper::catalog::no_scene;

    struct Flat {
        id: &'static str,
        name: &'static str,
        color: u32,
    }

    impl Scene for Flat {
        fn id(&self) -> &str {
            self.id
        }
        fn name(&self) -> &str {
            self.name
        }
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64, _mood: Mood) {
            canvas.fill(self.color);
        }
    }

    fn flat(id: &'static str, name: &'static str) -> Box<dyn Scene> {
        Box::new(Flat { id, name, color: 0 })
    }

    fn ids(choices: &[SceneInfo]) -> Vec<&str> {
        choices.iter().map(|choice| choice.id.as_str()).collect()
    }

    fn light(daylight: f64) -> Mood {
        Mood {
            daylight,
            warmth: 0.0,
        }
    }

    #[test]
    fn registered_builtins_follow_the_catalog() {
        let mut scenes = Scenes::new();
        for info in builtin_scenes() {
            let scene = scenes.find(&info.id).expect("a built-in");
            assert_eq!(
                (scene.id(), scene.name()),
                (info.id.as_str(), info.name.as_str())
            );
            assert!(!scene.graded());
        }
    }

    #[test]
    fn a_built_in_paints_its_day_or_night_by_the_light() {
        let mut scenes = Scenes::new();
        let scene = scenes.find("launch").expect("launch");
        let mut canvas = Canvas::new(set::WIDTH, set::HEIGHT);
        scene.draw(&mut canvas, 20.0, light(1.0));
        assert_eq!(canvas.pixels, set::paint(4, false, 20.0));
        scene.draw(&mut canvas, 20.0, light(0.2));
        assert_eq!(canvas.pixels, set::paint(4, true, 20.0));
    }

    #[test]
    fn a_shorter_canvas_keeps_the_bottom_of_the_painting() {
        let mut scenes = Scenes::new();
        let scene = scenes.find("koi").expect("koi");
        let mut canvas = Canvas::new(set::WIDTH, 10);
        scene.draw(&mut canvas, 0.0, light(1.0));
        let full = set::paint(0, false, 0.0);
        assert_eq!(canvas.pixels[..], full[6 * set::WIDTH..]);
    }

    #[test]
    fn a_built_in_paints_each_finer_canvas_only_once_it_is_that_wide() {
        let mut scenes = Scenes::new();
        for (index, id) in [(0, "koi"), (4, "launch")] {
            let scene = scenes.find(id).expect(id);
            assert!(scene.paints_fine());
            let mut narrow = Canvas::new(set::FINE.width - 1, set::HEIGHT);
            scene.draw(&mut narrow, 3.0, light(1.0));
            let frame = set::paint(index, false, 3.0);
            assert_eq!(narrow.pixels[..set::WIDTH], frame[..set::WIDTH]);
            for (width, detail) in [
                (set::FINER.width - 1, set::FINE),
                (set::FINER.width, set::FINER),
            ] {
                let mut wide = Canvas::new(width, detail.height);
                scene.draw(&mut wide, 3.0, light(1.0));
                let frame = set::paint_fine(index, false, 3.0, detail);
                assert_eq!(
                    wide.pixels[..detail.width],
                    frame[..detail.width],
                    "{id} at {width}"
                );
            }
        }
    }

    #[test]
    fn choices_list_the_builtins_then_customs_then_none() {
        let mut scenes = Scenes::new();
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        let choices = scenes.choices();
        let mut expected: Vec<String> = builtin_scenes().into_iter().map(|info| info.id).collect();
        expected.extend(["custom:lava".to_string(), "none".to_string()]);
        assert_eq!(ids(&choices), expected);
        assert_eq!(choices[choices.len() - 2].name, "Lava");
        assert_eq!(choices.last(), Some(&no_scene()));
    }

    #[test]
    fn an_unknown_id_falls_back_on_the_first_builtin_and_none_shows_nothing() {
        let mut scenes = Scenes::with_builtins(vec![flat("dunes", "Dunes")]);
        assert!(scenes.find("none").is_none());

        let mut scenes = Scenes::with_builtins(vec![flat("dunes", "Dunes"), flat("koi", "Koi")]);
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        assert_eq!(scenes.find("koi").map(|scene| scene.id()), Some("koi"));
        assert_eq!(
            scenes.find("custom:lava").map(|scene| scene.id()),
            Some("custom:lava")
        );
        assert_eq!(
            scenes.find("custom:gone").map(|scene| scene.id()),
            Some("dunes")
        );

        let mut scenes = Scenes::with_builtins(Vec::new());
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        assert!(scenes.find("custom:gone").is_none());
        assert_eq!(
            scenes.find("custom:lava").map(|scene| scene.name()),
            Some("Lava")
        );
    }

    #[test]
    fn set_custom_replaces_the_customs() {
        let mut scenes = Scenes::with_builtins(Vec::new());
        scenes.set_custom(vec![flat("custom:a", "A")]);
        scenes.set_custom(vec![flat("custom:b", "B")]);
        assert!(scenes.find("custom:a").is_none());
        assert!(scenes.find("custom:b").is_some());
    }
}
