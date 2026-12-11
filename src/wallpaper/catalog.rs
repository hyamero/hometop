use crate::config::WallpaperConfig;
use crate::wallpaper::fish::{FishKind, FishSetting};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneInfo {
    pub id: String,
    pub name: String,
    /// The fish drawn for this scene's pond; `None` for scenes that are not ponds.
    pub pond_fish: Option<FishKind>,
}

pub const NO_SCENE_ID: &str = "none";
pub const NO_SCENE_NAME: &str = "None";

pub fn no_scene() -> SceneInfo {
    SceneInfo {
        id: NO_SCENE_ID.to_string(),
        name: NO_SCENE_NAME.to_string(),
        pond_fish: None,
    }
}

fn scene(id: &str, name: &str, pond_fish: Option<FishKind>) -> SceneInfo {
    SceneInfo {
        id: id.to_string(),
        name: name.to_string(),
        pond_fish,
    }
}

/// Every built-in scene in the order c steps through them, the first being the default.
pub fn builtin_scenes() -> Vec<SceneInfo> {
    vec![
        scene("nebula", "Nebula", None),
        scene("ridgeline", "Ridgeline", None),
        scene("meadow", "Meadow", None),
        scene("orbit", "Orbit", None),
        scene("lily", "Lily cover", Some(FishKind::Koi)),
        scene("shallows", "Clear shallows", Some(FishKind::Mixed)),
        scene("maple", "Maple bridge", Some(FishKind::Ducks)),
    ]
}

/// What the scene option steps through: the scenes, then none.
pub fn scene_choices(scenes: &[SceneInfo]) -> Vec<SceneInfo> {
    scenes
        .iter()
        .cloned()
        .chain(std::iter::once(no_scene()))
        .collect()
}

/// `none` shows nothing; an id that matches no scene falls back on the first.
pub fn find_scene<'a>(id: &str, scenes: &'a [SceneInfo]) -> Option<&'a SceneInfo> {
    if id == NO_SCENE_ID {
        return None;
    }
    scenes
        .iter()
        .find(|scene| scene.id == id)
        .or_else(|| scenes.first())
}

/// The fish the wallpaper shows, or `None` when it shows no pond.
pub fn shown_fish(wallpaper: &WallpaperConfig, scenes: &[SceneInfo]) -> Option<FishKind> {
    let pond = find_scene(&wallpaper.scene, scenes)?.pond_fish?;
    match wallpaper.fish {
        FishSetting::Auto => Some(pond),
        chosen => chosen.kind(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;

    fn showing(scene: &str, fish: FishSetting) -> Option<FishKind> {
        let mut config = default_config().wallpaper;
        config.scene = scene.to_string();
        config.fish = fish;
        shown_fish(&config, &builtin_scenes())
    }

    #[test]
    fn scenes_keep_0_1_0s_order_and_names() {
        let ids: Vec<String> = builtin_scenes().into_iter().map(|scene| scene.id).collect();
        assert_eq!(
            ids,
            [
                "nebula",
                "ridgeline",
                "meadow",
                "orbit",
                "lily",
                "shallows",
                "maple"
            ]
        );
        let choices = scene_choices(&builtin_scenes());
        assert_eq!(choices.last().unwrap(), &no_scene());
        assert_eq!(choices.len(), 8);
    }

    #[test]
    fn ponds_show_their_own_fish_on_auto() {
        assert_eq!(showing("lily", FishSetting::Auto), Some(FishKind::Koi));
        assert_eq!(
            showing("shallows", FishSetting::Auto),
            Some(FishKind::Mixed)
        );
        assert_eq!(showing("maple", FishSetting::Auto), Some(FishKind::Ducks));
        assert_eq!(showing("maple", FishSetting::Frogs), Some(FishKind::Frogs));
    }

    #[test]
    fn other_scenes_show_no_pond() {
        assert_eq!(showing("nebula", FishSetting::Koi), None);
        assert_eq!(showing("none", FishSetting::Koi), None);
        assert_eq!(showing("custom:lava", FishSetting::Koi), None);
    }
}
