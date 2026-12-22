//! `config.json`, in the format 0.1.0 reads and writes too, so either version can open the other's file.

use crate::core::paths::Env;
use crate::core::types::ToolId;
use crate::tabs::{TABS, TabId, box_ids};
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interval {
    Ms1000,
    Ms2000,
    Ms5000,
}

impl Interval {
    pub const ALL: [Interval; 3] = [Interval::Ms1000, Interval::Ms2000, Interval::Ms5000];

    pub fn ms(self) -> u64 {
        match self {
            Interval::Ms1000 => 1000,
            Interval::Ms2000 => 2000,
            Interval::Ms5000 => 5000,
        }
    }

    fn from_number(n: f64) -> Option<Interval> {
        Interval::ALL
            .into_iter()
            .find(|interval| interval.ms() as f64 == n)
    }
}

impl Serialize for Interval {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.ms())
    }
}

/// Hidden box ids per tab.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Hidden {
    pub overview: Vec<String>,
    pub system: Vec<String>,
    pub ai: Vec<String>,
}

impl Hidden {
    pub fn get(&self, tab: TabId) -> &Vec<String> {
        match tab {
            TabId::Overview => &self.overview,
            TabId::System => &self.system,
            TabId::Ai => &self.ai,
        }
    }

    pub fn get_mut(&mut self, tab: TabId) -> &mut Vec<String> {
        match tab {
            TabId::Overview => &mut self.overview,
            TabId::System => &mut self.system,
            TabId::Ai => &mut self.ai,
        }
    }
}

/// `scene` may name a wallpaper script that is not installed yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WallpaperConfig {
    pub scene: String,
    /// Off, every scene holds its first moment and the window never redraws on its own.
    pub animate: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub hidden: Hidden,
    pub unticked_tools: Vec<ToolId>,
    /// `None` until the user picks, so the default can follow whether this Mac can read them.
    pub temps: Option<bool>,
    pub interval_ms: Interval,
    pub wallpaper: WallpaperConfig,
}

pub fn default_config() -> Config {
    Config {
        hidden: Hidden::default(),
        unticked_tools: Vec::new(),
        temps: None,
        interval_ms: Interval::Ms2000,
        wallpaper: WallpaperConfig {
            scene: "sandcastle".to_string(),
            animate: true,
        },
    }
}

/// Scenes taken out of the built-in set: the 0.1 scenes, those the planet set replaced, then the
/// day and night paintings the drawn reels replaced. Their users move to the default scene.
const RETIRED_SCENES: [&str; 29] = [
    "nebula",
    "ridgeline",
    "meadow",
    "lily",
    "shallows",
    "maple",
    "lanterns",
    "frozen",
    "stream",
    "zen",
    "lighthouse",
    "dunes",
    "pines",
    "viaduct",
    "harbor",
    "summit",
    "garden",
    "observatory",
    "koi",
    "orbit",
    "ringed",
    "red",
    "launch",
    "ice",
    "lava",
    "spore",
    "twin",
    "storm",
    "hole",
];

/// The Agents tab's box for an id the AI tab used: its models and chart boxes became history.
pub fn migrate_ai_box(id: &str) -> &str {
    match id {
        "models" | "chart" => "history",
        other => other,
    }
}

/// The Overview's box for an id it used: its ai box became the agents box.
fn migrate_overview_box(id: &str) -> &str {
    match id {
        "ai" => "agents",
        other => other,
    }
}

/// `hidden.ai` as the Agents tab reads it, each box once.
fn hidden_agents_boxes(saved: Option<&Value>) -> Vec<String> {
    let saved: Vec<&str> = saved
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(migrate_ai_box)
                .collect()
        })
        .unwrap_or_default();
    let ids = TABS
        .iter()
        .position(|spec| spec.id == TabId::Ai)
        .map(box_ids)
        .unwrap_or_default();
    let mut hidden: Vec<String> = Vec::new();
    for id in saved.into_iter().filter(|id| ids.contains(id)) {
        if !hidden.iter().any(|kept| kept == id) {
            hidden.push(id.to_string());
        }
    }
    hidden
}

/// The strings of a JSON array that are in `allowed`, in order and with repeats.
fn strings_in<'a>(value: Option<&'a Value>, allowed: &[&str]) -> Vec<&'a str> {
    value
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .filter(|entry| allowed.contains(entry))
                .collect()
        })
        .unwrap_or_default()
}

/// A JSON object or array is a config and each field that is missing or wrong
/// falls back on its own; anything else gives `defaults`. Read through `Value` so a duplicate key keeps its last
/// value and `2000.0` is 2000, as `JSON.parse` has it.
pub fn parse_config(text: &str, defaults: Config) -> Config {
    let no_fields = Map::new();
    let raw = match crate::core::json::parse_json(text) {
        Some(Value::Object(object)) => object,
        Some(Value::Array(_)) => no_fields.clone(),
        _ => return defaults,
    };
    let hidden_raw = raw
        .get("hidden")
        .and_then(Value::as_object)
        .unwrap_or(&no_fields);
    let hidden_for = |tab: usize, migrate: fn(&str) -> &str| {
        let ids = box_ids(tab);
        let saved = hidden_raw
            .get(TABS[tab].id.as_str())
            .and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(Value::as_str).map(migrate));
        saved
            .into_iter()
            .flatten()
            .filter(|id| ids.contains(id))
            .map(str::to_string)
            .collect()
    };
    let tool_names = ToolId::ALL.map(ToolId::as_str);
    let wallpaper = raw
        .get("wallpaper")
        .and_then(Value::as_object)
        .unwrap_or(&no_fields);
    let saved = wallpaper
        .get("scene")
        .and_then(Value::as_str)
        .filter(|scene| !scene.is_empty());
    let scene = match saved {
        Some(scene) if RETIRED_SCENES.contains(&scene) => defaults.wallpaper.scene,
        Some(scene) => scene.to_string(),
        None => defaults.wallpaper.scene,
    };
    Config {
        hidden: Hidden {
            overview: hidden_for(0, migrate_overview_box),
            system: hidden_for(1, |id| id),
            ai: hidden_agents_boxes(hidden_raw.get(TabId::Ai.as_str())),
        },
        unticked_tools: strings_in(raw.get("untickedTools"), &tool_names)
            .into_iter()
            .filter_map(ToolId::from_name)
            .collect(),
        temps: raw.get("temps").and_then(Value::as_bool),
        interval_ms: raw
            .get("intervalMs")
            .and_then(Value::as_f64)
            .and_then(Interval::from_number)
            .unwrap_or(defaults.interval_ms),
        wallpaper: WallpaperConfig {
            scene,
            animate: wallpaper
                .get("animate")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.wallpaper.animate),
        },
    }
}

/// The saved config, or the defaults when it is missing or unreadable.
pub fn load_config(path: &Path) -> Config {
    match std::fs::read(path) {
        Ok(bytes) => parse_config(&String::from_utf8_lossy(&bytes), default_config()),
        Err(_) => default_config(),
    }
}

/// Writes `JSON.stringify(config, null, 2)` and a newline through a temporary file, so a crash never leaves half a file.
pub fn save_config(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(config).map_err(io::Error::other)? + "\n";
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

fn config_dir(env: &Env) -> PathBuf {
    let base = env
        .vars
        .get("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| env.home.join(".config"), PathBuf::from);
    base.join("hometop")
}

pub fn config_path(env: &Env) -> PathBuf {
    config_dir(env).join("config.json")
}

pub fn wallpapers_dir(env: &Env) -> PathBuf {
    config_dir(env).join("wallpapers")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::ToolId;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn defaults() -> Config {
        default_config()
    }

    fn wallpaper(scene: &str) -> WallpaperConfig {
        WallpaperConfig {
            scene: scene.to_string(),
            animate: true,
        }
    }

    const SAVED: &str = "{\n  \"hidden\": {\n    \"overview\": [\n      \"github\",\n      \"tokens\"\n    ],\n    \"system\": [],\n    \"ai\": []\n  },\n  \"untickedTools\": [\n    \"copilot\",\n    \"gemini\"\n  ],\n  \"temps\": true,\n  \"intervalMs\": 5000,\n  \"wallpaper\": {\n    \"scene\": \"custom:lava\",\n    \"animate\": true\n  }\n}\n";

    const DEFAULT: &str = "{\n  \"hidden\": {\n    \"overview\": [],\n    \"system\": [],\n    \"ai\": []\n  },\n  \"untickedTools\": [],\n  \"temps\": null,\n  \"intervalMs\": 2000,\n  \"wallpaper\": {\n    \"scene\": \"sandcastle\",\n    \"animate\": true\n  }\n}\n";

    #[test]
    fn a_saved_config_loads_back_the_same() {
        let path = crate::core::test_dir("config")
            .join("nested")
            .join("config.json");
        let mut config = defaults();
        config.hidden.overview = vec!["github".to_string()];
        config.unticked_tools = vec![ToolId::Copilot];
        config.interval_ms = Interval::Ms5000;
        save_config(&path, &config).expect("save");
        assert_eq!(load_config(&path), config);
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults() {
        let dir = crate::core::test_dir("config");
        assert_eq!(load_config(&dir.join("missing.json")), defaults());
        std::fs::write(dir.join("broken.json"), "{").expect("write");
        assert_eq!(load_config(&dir.join("broken.json")), defaults());
    }

    #[test]
    fn bad_fields_fall_back_one_by_one_and_unknown_ids_are_dropped() {
        let config = parse_config(
            r#"{"intervalMs":7,"untickedTools":["nope","codex"],"hidden":{"system":["proc","x"]},"temps":"yes"}"#,
            defaults(),
        );
        assert_eq!(config.interval_ms, Interval::Ms2000);
        assert_eq!(config.unticked_tools, [ToolId::Codex]);
        assert_eq!(config.hidden.system, ["proc"]);
        assert!(config.hidden.overview.is_empty());
        assert_eq!(config.temps, None);
    }

    #[test]
    fn wallpaper_animation_stays_on_unless_turned_off() {
        let animate = |text: &str| parse_config(text, defaults()).wallpaper.animate;
        assert!(animate("{}"));
        assert!(animate(r#"{"wallpaper":{"animate":"no"}}"#));
        assert!(!animate(r#"{"wallpaper":{"animate":false}}"#));
    }

    #[test]
    fn temperatures_stay_unset_until_the_user_picks() {
        assert_eq!(default_config().temps, None);
        assert_eq!(parse_config(r#"{"temps":null}"#, defaults()).temps, None);
        assert_eq!(
            parse_config(r#"{"temps":false}"#, defaults()).temps,
            Some(false)
        );
    }

    #[test]
    fn the_config_lives_under_xdg_config_home_else_dot_config() {
        let env = |vars: HashMap<String, String>| crate::core::paths::Env {
            home: PathBuf::from("/h"),
            path: String::new(),
            cache_home: PathBuf::from("/h/.cache"),
            data_home: PathBuf::from("/h/.local/share"),
            vars,
        };
        let xdg = env(HashMap::from([(
            "XDG_CONFIG_HOME".to_string(),
            "/x".to_string(),
        )]));
        assert_eq!(config_path(&xdg), PathBuf::from("/x/hometop/config.json"));
        assert_eq!(
            config_path(&env(HashMap::new())),
            PathBuf::from("/h/.config/hometop/config.json")
        );
        let empty = env(HashMap::from([(
            "XDG_CONFIG_HOME".to_string(),
            String::new(),
        )]));
        assert_eq!(
            wallpapers_dir(&empty),
            PathBuf::from("/h/.config/hometop/wallpapers")
        );
    }

    #[test]
    fn the_wallpaper_defaults_to_the_sandcastle_and_a_saved_mood_is_dropped() {
        let sandcastle = wallpaper("sandcastle");
        assert_eq!(default_config().wallpaper, sandcastle);
        assert_eq!(parse_config("{}", defaults()).wallpaper, sandcastle);
        assert_eq!(
            parse_config(r#"{"wallpaper":{"scene":"","mood":"stormy"}}"#, defaults()).wallpaper,
            sandcastle
        );
        assert_eq!(
            parse_config(
                r#"{"wallpaper":{"scene":"kage","fish":"ducks","mood":"night"}}"#,
                defaults()
            )
            .wallpaper,
            wallpaper("kage")
        );
    }

    #[test]
    fn replaced_wallpaper_scenes_move_to_the_sandcastle_and_known_or_unknown_names_are_kept() {
        for (case, scenes, moved_to) in [
            (
                "a 0.1 scene",
                &["nebula", "lily", "maple", "zen"][..],
                Some("sandcastle"),
            ),
            (
                "a scene the planet set replaced",
                &[
                    "lighthouse",
                    "dunes",
                    "pines",
                    "viaduct",
                    "harbor",
                    "summit",
                    "garden",
                    "observatory",
                ][..],
                Some("sandcastle"),
            ),
            (
                "a day and night painting",
                &[
                    "koi", "orbit", "ringed", "red", "launch", "ice", "lava", "spore", "twin",
                    "storm", "hole",
                ][..],
                Some("sandcastle"),
            ),
            ("a reel", &["zip", "big-one"][..], None),
            (
                "a name hometop does not know yet, for a script added later",
                &["custom:lava"][..],
                None,
            ),
        ] {
            for &scene in scenes {
                let text = format!(r#"{{"wallpaper":{{"scene":"{scene}","mood":"night"}}}}"#);
                assert_eq!(
                    parse_config(&text, defaults()).wallpaper,
                    wallpaper(moved_to.unwrap_or(scene)),
                    "{case}: {scene}"
                );
            }
        }
    }

    #[test]
    fn a_0_1_0_file_loads_and_saves_back_without_the_fish_the_mood_or_an_agents_wallpaper() {
        let saved_by_0_1_0 = SAVED
            .replace(
                "\"custom:lava\",\n",
                "\"custom:lava\",\n    \"fish\": \"ducks\",\n    \"mood\": \"night\",\n",
            )
            .replace("\"ai\": []", "\"ai\": [\n      \"wallpaper\"\n    ]")
            .replace(",\n    \"animate\": true", "");
        let config = parse_config(&saved_by_0_1_0, defaults());
        assert_eq!(config.hidden.overview, ["github", "tokens"]);
        assert!(config.hidden.ai.is_empty());
        assert_eq!(config.unticked_tools, [ToolId::Copilot, ToolId::Gemini]);
        assert_eq!(config.temps, Some(true));
        assert_eq!(config.interval_ms, Interval::Ms5000);
        assert_eq!(config.wallpaper, wallpaper("custom:lava"));
        let path = crate::core::test_dir("config").join("config.json");
        save_config(&path, &config).expect("save");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), SAVED);
        save_config(&path, &defaults()).expect("save defaults");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), DEFAULT);
    }

    #[test]
    fn old_ai_boxes_map_to_history_and_the_overviews_ai_box_to_agents() {
        let config = parse_config(
            r#"{"hidden":{"ai":["chart","models","limits"]}}"#,
            defaults(),
        );
        assert_eq!(config.hidden.ai, ["history", "limits"]);
        assert_eq!(migrate_ai_box("models"), "history");
        assert_eq!(migrate_ai_box("chart"), "history");
        assert_eq!(migrate_ai_box("limits"), "limits");
        let config = parse_config(r#"{"hidden":{"overview":["ai","github"]}}"#, defaults());
        assert_eq!(config.hidden.overview, ["agents", "github"]);
    }

    #[test]
    fn interval_float_is_accepted() {
        assert_eq!(
            parse_config(r#"{"intervalMs":1000.0}"#, defaults()).interval_ms,
            Interval::Ms1000
        );
        assert_eq!(
            parse_config(r#"{"intervalMs":5e3}"#, defaults()).interval_ms,
            Interval::Ms5000
        );
        assert_eq!(
            parse_config(r#"{"intervalMs":"1000"}"#, defaults()).interval_ms,
            Interval::Ms2000
        );
        let mut slow = defaults();
        slow.interval_ms = Interval::Ms5000;
        assert_eq!(
            parse_config(
                r#"{"intervalMs":2000.0,"hidden":["x"],"wallpaper":[]}"#,
                slow.clone()
            )
            .interval_ms,
            Interval::Ms2000
        );
        assert_eq!(
            parse_config(r#"{"intervalMs":3000}"#, slow).interval_ms,
            Interval::Ms5000
        );
    }

    #[test]
    fn duplicate_key_last_wins() {
        let config = parse_config(
            r#"{"intervalMs":1000,"intervalMs":5000,"hidden":{"system":["cpu","cpu","mem"]},"temps":true}"#,
            defaults(),
        );
        assert_eq!(config.interval_ms, Interval::Ms5000);
        assert_eq!(config.hidden.system, ["cpu", "cpu", "mem"]);
        assert_eq!(config.temps, Some(true));
    }

    #[test]
    fn only_objects_and_arrays_are_configs() {
        assert_eq!(parse_config("[1,2]", defaults()), defaults());
        let mut picky = defaults();
        picky.temps = Some(true);
        picky.unticked_tools = vec![ToolId::Claude];
        picky.hidden.ai = vec!["history".to_string()];
        assert_eq!(parse_config("[]", picky.clone()), defaults());
        for text in ["null", "1", "\"x\"", "true", "", "\u{FEFF}{}"] {
            assert_eq!(parse_config(text, picky.clone()), picky, "{text:?}");
        }
    }

    mod props {
        use super::*;
        use crate::tabs::box_ids;
        use proptest::prelude::*;
        use serde_json::json;

        /// Box ids a tab has, ids it used to have, and ids it never had.
        fn ids(tab: usize) -> impl Strategy<Value = Vec<String>> {
            let mut choices: Vec<String> = box_ids(tab).into_iter().map(String::from).collect();
            choices.extend(["ai", "models", "chart", "nope", ""].map(String::from));
            prop::collection::vec(prop::sample::select(choices), 0..6)
        }

        fn odd_value() -> impl Strategy<Value = Value> {
            prop_oneof![
                Just(Value::Null),
                Just(json!(1)),
                Just(json!("x")),
                Just(json!([])),
                Just(json!({}))
            ]
        }

        /// A saved config with every field present, missing or of the wrong kind.
        fn saved() -> impl Strategy<Value = Value> {
            let hidden = (ids(0), ids(1), ids(2), odd_value(), any::<bool>()).prop_map(
                |(overview, system, ai, odd, broken)| {
                    if broken {
                        odd
                    } else {
                        json!({"overview": overview, "system": system, "ai": ai})
                    }
                },
            );
            let tools = prop::collection::vec(
                prop::sample::select(vec![
                    "claude", "codex", "opencode", "gemini", "copilot", "x", "",
                ]),
                0..5,
            );
            let interval = prop_oneof![
                Just(json!(1000)),
                Just(json!(2000.0)),
                Just(json!(5000)),
                Just(json!(3000)),
                Just(json!("2000"))
            ];
            let scene = prop_oneof![
                Just(json!("sandcastle")),
                Just(json!("koi")),
                Just(json!("")),
                Just(json!("my-scene")),
                Just(json!(7))
            ];
            (
                hidden,
                tools,
                prop::option::of(any::<bool>()),
                interval,
                scene,
                prop_oneof![Just(json!(true)), Just(json!(false)), Just(json!("no"))],
                prop::collection::vec(any::<bool>(), 6),
            )
                .prop_map(
                    |(hidden, tools, temps, interval, scene, animate, present)| {
                        let mut config = Map::new();
                        let fields = [
                            ("hidden", hidden),
                            ("untickedTools", json!(tools)),
                            ("temps", json!(temps)),
                            ("intervalMs", interval),
                            ("wallpaper", json!({"scene": scene, "animate": animate})),
                            ("extra", json!(1)),
                        ];
                        for ((key, value), present) in fields.into_iter().zip(present) {
                            if present {
                                config.insert(key.to_string(), value);
                            }
                        }
                        Value::Object(config)
                    },
                )
        }

        proptest! {
            #[test]
            fn a_read_config_saves_and_reads_back_unchanged(saved in saved()) {
                let read = parse_config(&saved.to_string(), default_config());
                let written = serde_json::to_string_pretty(&read).unwrap() + "\n";
                prop_assert_eq!(parse_config(&written, default_config()), read.clone());
                for (tab, hidden) in [read.hidden.overview, read.hidden.system, read.hidden.ai].iter().enumerate() {
                    let known = box_ids(tab);
                    prop_assert!(hidden.iter().all(|id| known.contains(&id.as_str())));
                }
                prop_assert!(!read.wallpaper.scene.is_empty() && !RETIRED_SCENES.contains(&read.wallpaper.scene.as_str()));
            }
        }
    }
}
