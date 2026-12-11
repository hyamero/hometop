//! What a wallpaper scene is, and the registry of built-in and custom scenes (`scenes.ts`).

use crate::config::WallpaperConfig;
use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, scene_choices};
use crate::wallpaper::fish::{FishKind, FishSetting};
use crate::wallpaper::mood::Mood;
use crate::wallpaper::places;
use crate::wallpaper::pond::Pond;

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
    /// Whether a click on this scene reaches `touch`. Wallpaper scripts have no touch, so a click on
    /// one is no click at all.
    fn touches(&self) -> bool {
        false
    }
    /// A click on a scene not on water, in canvas pixels. Water scenes ripple instead.
    fn touch(&mut self, _x: i32, _y: i32) {}
    /// True while a touch is still playing out, so the wallpaper draws at full speed.
    fn busy(&self) -> bool {
        false
    }
    /// Which load of its script a custom scene is. A scan that finds the file unchanged hands back
    /// the same scene, so the same number; built-ins are never reloaded.
    fn loading(&self) -> u64 {
        0
    }
    /// Why a custom scene stopped drawing, once it has.
    fn failure(&self) -> Option<&str> {
        None
    }
    /// The pond this scene is, so it can be stocked with other fish.
    fn as_pond(&mut self) -> Option<&mut dyn Pond> {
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
    ("lily", places::lily::create),
    ("shallows", places::shallows::create),
    ("maple", places::maple::create),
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

    /// The built-ins, then the customs.
    pub fn listed(&self) -> Vec<SceneInfo> {
        let customs = self.customs.iter().map(|scene| SceneInfo {
            id: scene.id().to_string(),
            name: scene.name().to_string(),
            pond_fish: None,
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

    /// The scene the wallpaper shows, with its pond stocked with the chosen fish.
    pub fn wallpaper_scene(&mut self, wallpaper: &WallpaperConfig) -> Option<&mut dyn Scene> {
        let scene = self.find(&wallpaper.scene)?;
        let fish = fish_shown_in(scene, wallpaper.fish);
        if let (Some(fish), Some(pond)) = (fish, scene.as_pond()) {
            pond.stock(fish);
        }
        Some(scene)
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

/// The fish `fish` puts in `scene`, or `None` when it is no pond. Asks the scene itself, so a frame
/// builds no list of scenes.
pub fn fish_shown_in(scene: &mut dyn Scene, fish: FishSetting) -> Option<FishKind> {
    let pond = scene.as_pond()?;
    match fish {
        FishSetting::Auto => Some(pond.fish()),
        chosen => chosen.kind(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::wallpaper::catalog::{no_scene, shown_fish};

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

    fn pond_picture(scene: &mut dyn Scene) -> Vec<u32> {
        let mut canvas = Canvas::new(120, 40);
        for seconds in [0.0, 0.5, 1.0] {
            scene.draw(
                &mut canvas,
                seconds,
                Mood {
                    daylight: 1.0,
                    rain: 0.0,
                    warmth: 0.0,
                },
            );
        }
        canvas.pixels
    }

    #[test]
    fn the_wallpaper_scene_stocks_its_pond_with_the_chosen_fish() {
        let mut config = default_config().wallpaper;
        config.scene = "maple".to_string();
        config.fish = FishSetting::Frogs;
        let mut shown = Scenes::new();
        let frogs = pond_picture(shown.wallpaper_scene(&config).unwrap());
        let mut stocked = Scenes::new();
        let maple = stocked.find("maple").unwrap();
        maple.as_pond().unwrap().stock(FishKind::Frogs);
        assert_eq!(frogs, pond_picture(maple));
        config.fish = FishSetting::Auto;
        let ducks = pond_picture(Scenes::new().wallpaper_scene(&config).unwrap());
        assert_eq!(ducks, pond_picture(Scenes::new().find("maple").unwrap()));
        assert_ne!(ducks, frogs);
    }

    #[test]
    fn the_fish_a_frame_shows_matches_the_listed_scenes() {
        let mut scenes = Scenes::new();
        scenes.set_custom(vec![flat("custom:lava", "Lava")]);
        let ids = [
            "nebula",
            "lily",
            "shallows",
            "maple",
            "custom:lava",
            "custom:gone",
            "none",
        ];
        let mut config = default_config().wallpaper;
        for id in ids {
            for fish in FishSetting::ALL {
                config.scene = id.to_string();
                config.fish = fish;
                let listed = shown_fish(&config, &scenes.listed());
                let shown = scenes.find(id).and_then(|scene| fish_shown_in(scene, fish));
                assert_eq!(shown, listed, "{id} {fish:?}");
            }
        }
    }

    #[test]
    fn each_pond_draws_the_fish_its_catalog_entry_names() {
        let mut scenes = Scenes::new();
        for info in builtin_scenes() {
            let scene = scenes.find(&info.id).unwrap();
            let own = scene.as_pond().map(|pond| pond.fish());
            assert_eq!(own, info.pond_fish, "{}", info.id);
        }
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
