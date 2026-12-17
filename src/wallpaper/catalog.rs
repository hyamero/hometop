use crate::wallpaper::reels::REELS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneInfo {
    pub id: String,
    pub name: String,
    /// A line on what it shows, empty when the scene has none.
    pub caption: String,
}

pub const NO_SCENE_ID: &str = "none";
pub const NO_SCENE_NAME: &str = "None";

pub fn no_scene() -> SceneInfo {
    SceneInfo {
        id: NO_SCENE_ID.to_string(),
        name: NO_SCENE_NAME.to_string(),
        caption: String::new(),
    }
}

/// Every built-in scene in the order c steps through them, the first being the default.
pub fn builtin_scenes() -> Vec<SceneInfo> {
    REELS
        .iter()
        .map(|reel| SceneInfo {
            id: reel.id.to_string(),
            name: reel.name.to_string(),
            caption: reel.caption.to_string(),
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
    fn a_retired_scene_falls_back_on_the_first() {
        let scenes = builtin_scenes();
        assert_eq!(
            find_scene("lighthouse", &scenes).map(|scene| scene.id.as_str()),
            Some("sandcastle")
        );
        assert_eq!(find_scene("none", &scenes), None);
    }
}
