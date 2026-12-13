//! Sizes and the repos seen, kept between runs so a restart need not walk every worktree again.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::logs::cache::write_atomically;

pub const CACHE_FILE: &str = "worktrees.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
    pub bytes: u64,
    pub at: f64,
    pub index_mtime: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cache {
    /// Common git dirs.
    pub repos: Vec<String>,
    /// By worktree path.
    pub sizes: BTreeMap<String, Measured>,
    /// When a walk last ran out of time or entries, by worktree path.
    #[serde(default)]
    pub failed: BTreeMap<String, f64>,
}

pub fn load_cache(dir: &Path) -> Cache {
    std::fs::read_to_string(dir.join(CACHE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_cache(dir: &Path, cache: &Cache) -> Result<(), String> {
    let json = serde_json::to_string(cache).map_err(|error| error.to_string())?;
    write_atomically(dir, CACHE_FILE, |out| out.write_all(json.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_dir;

    #[test]
    fn the_cache_round_trips() {
        let dir = test_dir("wt-cache");
        let mut cache = Cache {
            repos: vec!["/r/.git".into()],
            ..Cache::default()
        };
        cache.sizes.insert(
            "/r/wt".into(),
            Measured {
                bytes: 42,
                at: 1.0,
                index_mtime: Some(2.0),
            },
        );
        save_cache(&dir, &cache).unwrap();
        assert_eq!(load_cache(&dir), cache);
    }

    #[test]
    fn a_corrupt_or_absent_cache_reads_as_empty() {
        let dir = test_dir("wt-cache-bad");
        assert_eq!(load_cache(&dir), Cache::default());
        std::fs::write(dir.join(CACHE_FILE), "{not json").unwrap();
        assert_eq!(load_cache(&dir), Cache::default());
    }
}
