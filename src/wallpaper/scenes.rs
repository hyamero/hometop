//! What a wallpaper scene is, and the registry of built-in and custom scenes.

use crate::wallpaper::canvas::Canvas;
use crate::wallpaper::catalog::{NO_SCENE_ID, SceneInfo, builtin_scenes, scene_choices};
use crate::wallpaper::reels::{self, REELS, Reel};

/// How wide a canvas a wallpaper script paints at most; a wider window widens its pixels.
pub const SCRIPT_WIDTH: usize = 58;

/// A wallpaper: built in, or a script in the wallpapers folder.
pub trait Scene {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn draw(&mut self, canvas: &mut Canvas, seconds: f64);
    /// How many pixels wide a canvas it paints for a window `columns` pixels wide is. The window
    /// widens or narrows each of its pixels to fill.
    fn canvas_width(&self, columns: usize) -> usize {
        columns.min(SCRIPT_WIDTH)
    }
    /// Whether hometop holds each colour until it moves visibly, which damps a script's shimmer;
    /// drawn frames show exactly.
    fn steadied(&self) -> bool {
        true
    }
    /// Milliseconds from `seconds` until its picture next changes, for a scene that changes in
    /// steps; one that moves all the time is drawn at the wallpaper's frame rate.
    fn next_change_ms(&self, _seconds: f64) -> Option<f64> {
        None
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
}

/// One of the drawn wallpapers, its frames unpacked the first time it shows, kept against the
/// canvas's bottom left so a shorter window keeps the ground. It shows the same at every hour.
struct Playing {
    reel: &'static Reel,
    frames: Vec<Vec<u32>>,
}

/// Scene time to the reel's whole milliseconds, which its steps are counted in.
fn reel_ms(seconds: f64) -> f64 {
    (seconds * 1000.0).round()
}

impl Scene for Playing {
    fn id(&self) -> &str {
        self.reel.id
    }

    fn name(&self) -> &str {
        self.reel.name
    }

    fn canvas_width(&self, _columns: usize) -> usize {
        reels::WIDTH
    }

    fn draw(&mut self, canvas: &mut Canvas, seconds: f64) {
        if self.frames.is_empty() {
            self.frames = self.reel.frames();
        }
        let frame = &self.frames[self.reel.frame_at(reel_ms(seconds))];
        let skipped = reels::HEIGHT.saturating_sub(canvas.height);
        let below = canvas.height.saturating_sub(reels::HEIGHT);
        let columns = canvas.width.min(reels::WIDTH);
        canvas.fill(0);
        for (row, line) in frame.chunks(reels::WIDTH).skip(skipped).enumerate() {
            let start = (below + row) * canvas.width;
            canvas.pixels[start..start + columns].copy_from_slice(&line[..columns]);
        }
    }

    fn steadied(&self) -> bool {
        false
    }

    fn next_change_ms(&self, seconds: f64) -> Option<f64> {
        Some(self.reel.next_change_ms(reel_ms(seconds)))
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
    /// Every reel, in the catalog's order.
    pub fn new() -> Scenes {
        let builtins = REELS
            .iter()
            .map(|reel| {
                Box::new(Playing {
                    reel,
                    frames: Vec::new(),
                }) as Box<dyn Scene>
            })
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
            caption: String::new(),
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
    }

    impl Scene for Flat {
        fn id(&self) -> &str {
            self.id
        }
        fn name(&self) -> &str {
            self.name
        }
        fn draw(&mut self, canvas: &mut Canvas, _seconds: f64) {
            canvas.fill(0);
        }
    }

    fn flat(id: &'static str, name: &'static str) -> Box<dyn Scene> {
        Box::new(Flat { id, name })
    }

    fn ids(choices: &[SceneInfo]) -> Vec<&str> {
        choices.iter().map(|choice| choice.id.as_str()).collect()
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
            assert!(!scene.steadied());
        }
    }

    #[test]
    fn a_reel_shows_its_frames_in_sequence_and_keeps_its_ground_in_a_short_canvas() {
        let mut scenes = Scenes::new();
        let scene = scenes.find("kage").expect("kage");
        let frames = REELS[6].frames();
        let mut canvas = Canvas::new(reels::WIDTH, reels::HEIGHT);
        for (seconds, frame) in [(0.0, 0), (0.45, 1), (2.7, 2), (3.15, 1), (3.6, 0)] {
            scene.draw(&mut canvas, seconds);
            assert_eq!(canvas.pixels, frames[frame], "at {seconds} s");
        }
        assert_eq!(scene.next_change_ms(0.1), Some(350.0));

        let mut short = Canvas::new(reels::WIDTH, 12);
        scene.draw(&mut short, 0.0);
        assert_eq!(short.pixels[..], frames[0][8 * reels::WIDTH..]);
        let mut tall = Canvas::new(reels::WIDTH, 22);
        scene.draw(&mut tall, 0.0);
        assert!(
            tall.pixels[..2 * reels::WIDTH]
                .iter()
                .all(|&pixel| pixel == 0)
        );
        assert_eq!(tall.pixels[2 * reels::WIDTH..], frames[0][..]);
    }

    #[test]
    fn a_reel_paints_its_own_width_in_any_window() {
        let mut scenes = Scenes::new();
        let scene = scenes.find("zip").expect("zip");
        for columns in [40, 87, 130, 200] {
            assert_eq!(scene.canvas_width(columns), reels::WIDTH);
        }
        let script = Flat {
            id: "custom:a",
            name: "A",
        };
        assert_eq!(script.canvas_width(40), 40);
        assert_eq!(script.canvas_width(130), SCRIPT_WIDTH);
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
