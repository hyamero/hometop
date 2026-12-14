use crate::wallpaper::set::SCENES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneInfo {
    pub id: String,
    pub name: String,
}

pub const NO_SCENE_ID: &str = "none";
pub const NO_SCENE_NAME: &str = "None";

pub fn no_scene() -> SceneInfo {
    SceneInfo {
        id: NO_SCENE_ID.to_string(),
        name: NO_SCENE_NAME.to_string(),
    }
}

/// Every built-in scene in the order c steps through them, the first being the default.
pub fn builtin_scenes() -> Vec<SceneInfo> {
    SCENES
        .iter()
        .map(|scene| SceneInfo {
            id: scene.id.to_string(),
            name: scene.name.to_string(),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_ins_are_the_day_and_night_set_then_none() {
        let ids: Vec<String> = builtin_scenes().into_iter().map(|scene| scene.id).collect();
        assert_eq!(
            ids,
            [
                "lighthouse",
                "dunes",
                "pines",
                "viaduct",
                "harbor",
                "summit",
                "garden",
                "koi",
                "observatory",
                "orbit"
            ]
        );
        let choices = scene_choices(&builtin_scenes());
        assert_eq!(choices.last(), Some(&no_scene()));
        assert_eq!(choices.len(), 11);
    }

    #[test]
    fn a_retired_scene_falls_back_on_the_first() {
        let scenes = builtin_scenes();
        assert_eq!(
            find_scene("lily", &scenes).map(|scene| scene.id.as_str()),
            Some("lighthouse")
        );
        assert_eq!(find_scene("none", &scenes), None);
    }
}
