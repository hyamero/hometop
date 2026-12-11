//! What a wallpaper scene is, and the registry of built-in and custom scenes (`scenes.ts`).

use crate::config::WallpaperConfig;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, scene_choices};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::places;

/// A wallpaper: built in, or a script in the wallpapers folder. hometop grades the light and adds rain
/// afterwards.
pub trait Scene {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    /// Water scenes get ripple rings when it rains.
    fn water(&self) -> bool;
    /// Snow scenes get snow instead of rain.
    fn snows(&self) -> bool;
    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, mood: Mood);
    /// Lanterns and other lights, drawn after grading so night does not dim them.
    fn lights(&mut self, _canvas: &mut Canvas, _seconds: f64, _mood: Mood) {}
    /// Where ripples can run, once the scene has drawn at this size.
    fn wet(&self, _x: i32, _y: i32) -> bool {
        true
    }
    /// A click on a scene not on water, in canvas pixels. Water scenes ripple instead.
    fn touch(&mut self, _x: i32, _y: i32) {}
    /// True while a touch is still playing out, so the wallpaper draws at full speed.
    fn busy(&self) -> bool {
        false
    }
    /// Why a custom scene stopped drawing, once it has.
    fn failure(&self) -> Option<&str> {
        None
    }
}

type Build = fn() -> Box<dyn Scene>;

/// How to make each built-in scene, by its catalog id.
const BUILDERS: &[(&str, Build)] = &[
    ("nebula", places::nebula::create),
    ("ridgeline", places::ridgeline::create),
    ("meadow", places::meadow::create),
    ("orbit", places::orbit::create),
];

/// The scenes the wallpaper can show, made fresh for each registry.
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
    /// A fresh instance of every built-in scene, in the catalog's order.
    pub fn new() -> Scenes {
        let builtins = builtin_scenes()
            .iter()
            .filter_map(|info| BUILDERS.iter().find(|(id, _)| *id == info.id))
            .map(|(_, build)| build())
            .collect();
        Scenes::with_builtins(builtins)
    }

    fn with_builtins(builtins: Vec<Box<dyn Scene>>) -> Scenes {
        Scenes {
            builtins,
            customs: Vec::new(),
        }
    }

    /// What the scene option steps through: the built-ins, the customs, then none.
    pub fn choices(&self) -> Vec<SceneInfo> {
        let customs = self.customs.iter().map(|scene| SceneInfo {
            id: scene.id().to_string(),
            name: scene.name().to_string(),
            pond_fish: None,
        });
        let listed: Vec<SceneInfo> = builtin_scenes().into_iter().chain(customs).collect();
        scene_choices(&listed)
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

    pub fn wallpaper_scene(&mut self, wallpaper: &WallpaperConfig) -> Option<&mut dyn Scene> {
        self.find(&wallpaper.scene)
    }

    pub fn set_custom(&mut self, scenes: Vec<Box<dyn Scene>>) {
        self.customs = scenes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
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
        fn water(&self) -> bool {
            false
        }
        fn snows(&self) -> bool {
            false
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

    #[test]
    fn registered_builtins_follow_the_catalog() {
        let catalog = builtin_scenes();
        let mut scenes = Scenes::new();
        for (id, _) in BUILDERS {
            let info = catalog.iter().find(|info| info.id == *id).unwrap();
            let scene = scenes.find(id).unwrap();
            assert_eq!((scene.id(), scene.name()), (*id, info.name.as_str()));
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
        assert_eq!(choices.last().unwrap(), &no_scene());
    }

    #[test]
    fn none_shows_nothing() {
        let mut scenes = Scenes::with_builtins(vec![flat("nebula", "Nebula")]);
        assert!(scenes.find("none").is_none());
    }

    #[test]
    fn an_unknown_id_falls_back_on_the_first_builtin() {
        let mut scenes =
            Scenes::with_builtins(vec![flat("nebula", "Nebula"), flat("orbit", "Orbit")]);
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        assert_eq!(scenes.find("orbit").unwrap().id(), "orbit");
        assert_eq!(scenes.find("custom:lava").unwrap().id(), "custom:lava");
        assert_eq!(scenes.find("custom:gone").unwrap().id(), "nebula");
    }

    #[test]
    fn with_no_builtins_an_unknown_id_finds_nothing() {
        let mut scenes = Scenes::with_builtins(Vec::new());
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        assert!(scenes.find("custom:gone").is_none());
        assert_eq!(scenes.find("custom:lava").unwrap().name(), "Lava");
    }

    #[test]
    fn set_custom_replaces_the_customs() {
        let mut scenes = Scenes::with_builtins(Vec::new());
        scenes.set_custom(vec![flat("custom:a", "A")]);
        scenes.set_custom(vec![flat("custom:b", "B")]);
        assert!(scenes.find("custom:a").is_none());
        assert!(scenes.find("custom:b").is_some());
    }

    #[test]
    fn the_wallpaper_scene_is_the_configured_one_and_draws() {
        let mut scenes = Scenes::with_builtins(vec![Box::new(Flat {
            id: "nebula",
            name: "Nebula",
            color: 0x123456,
        })]);
        let mut config = default_config().wallpaper;
        config.scene = "nebula".to_string();
        let scene = scenes.wallpaper_scene(&config).unwrap();
        let mut canvas = Canvas::new(2, 2);
        scene.draw(
            &mut canvas,
            0.0,
            Mood {
                daylight: 1.0,
                rain: 0.0,
                warmth: 0.0,
            },
        );
        assert!(scene.wet(0, 0) && !scene.busy() && scene.failure().is_none());
        assert_eq!(canvas.pixels, [0x123456; 4]);
        config.scene = NO_SCENE_ID.to_string();
        assert!(scenes.wallpaper_scene(&config).is_none());
    }
}
