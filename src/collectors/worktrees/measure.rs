//! Disk usage the way `du` counts it, within a budget so one huge tree can't hold the poller.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const WALK_TIME: Duration = Duration::from_secs(20);
pub const WALK_ENTRIES: u64 = 5_000_000;
const BLOCK_BYTES: u64 = 512;

pub struct Budget<'a> {
    pub deadline: Instant,
    pub max_entries: u64,
    pub cancel: &'a AtomicBool,
}

/// The bytes `path` takes on disk, not following symlinks or leaving its device, counting a
/// hard-linked file once. `None` when the budget ran out or was cancelled, or `path` can't be
/// read.
pub fn disk_usage(path: &Path, budget: &Budget) -> Option<u64> {
    let root = fs::symlink_metadata(path).ok()?;
    let device = root.dev();
    let mut total = root.blocks() * BLOCK_BYTES;
    let mut entries: u64 = 1;
    let mut linked = HashSet::new();
    let mut folders = if root.is_dir() {
        vec![path.to_path_buf()]
    } else {
        Vec::new()
    };
    while let Some(folder) = folders.pop() {
        if budget.cancel.load(Ordering::Relaxed) || Instant::now() >= budget.deadline {
            return None;
        }
        let Ok(listing) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in listing.flatten() {
            entries += 1;
            if entries > budget.max_entries {
                return None;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.dev() != device {
                continue;
            }
            if meta.nlink() > 1 && !meta.is_dir() && !linked.insert((meta.dev(), meta.ino())) {
                continue;
            }
            total += meta.blocks() * BLOCK_BYTES;
            if meta.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    (!budget.cancel.load(Ordering::Relaxed)).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_dir;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, symlink};

    fn budget(cancel: &AtomicBool) -> Budget<'_> {
        Budget {
            deadline: Instant::now() + WALK_TIME,
            max_entries: WALK_ENTRIES,
            cancel,
        }
    }

    fn blocks(paths: &[&Path]) -> u64 {
        paths
            .iter()
            .map(|path| fs::symlink_metadata(path).unwrap().blocks() * 512)
            .sum()
    }

    #[test]
    fn a_tree_sums_its_blocks() {
        let root = test_dir("measure-sum");
        let nested = root.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("one"), vec![1u8; 10_000]).unwrap();
        fs::write(nested.join("two"), vec![2u8; 20_000]).unwrap();
        let cancel = AtomicBool::new(false);
        let total = disk_usage(&root, &budget(&cancel)).unwrap();
        let expected = blocks(&[
            &root,
            &root.join("a"),
            &nested,
            &root.join("one"),
            &nested.join("two"),
        ]);
        assert!(total >= 30_000);
        assert_eq!(total, expected);
    }

    #[test]
    fn symlinks_are_not_followed() {
        let outside = test_dir("measure-outside");
        fs::write(outside.join("big"), vec![0u8; 1_000_000]).unwrap();
        let root = test_dir("measure-links");
        fs::write(root.join("small"), b"x").unwrap();
        let cancel = AtomicBool::new(false);
        let before = disk_usage(&root, &budget(&cancel)).unwrap();
        symlink(outside.join("big"), root.join("to-big")).unwrap();
        symlink("/", root.join("to-root")).unwrap();
        let after = disk_usage(&root, &budget(&cancel)).unwrap();
        let links = blocks(&[&root.join("to-big"), &root.join("to-root")]);
        assert_eq!(after, before + links);
    }

    #[test]
    fn hard_links_count_once() {
        let root = test_dir("measure-hard");
        fs::write(root.join("file"), vec![0u8; 100_000]).unwrap();
        let cancel = AtomicBool::new(false);
        let once = disk_usage(&root, &budget(&cancel)).unwrap();
        fs::hard_link(root.join("file"), root.join("again")).unwrap();
        fs::hard_link(root.join("file"), root.join("and-again")).unwrap();
        assert_eq!(disk_usage(&root, &budget(&cancel)).unwrap(), once);
    }

    #[test]
    fn a_cancelled_walk_gives_none() {
        let root = test_dir("measure-cancel");
        fs::write(root.join("file"), b"x").unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(disk_usage(&root, &budget(&cancel)), None);
    }

    #[test]
    fn an_exhausted_budget_gives_none() {
        let root = test_dir("measure-budget");
        for name in ["a", "b", "c"] {
            fs::write(root.join(name), b"x").unwrap();
        }
        let cancel = AtomicBool::new(false);
        let tight = Budget {
            max_entries: 1,
            ..budget(&cancel)
        };
        assert_eq!(disk_usage(&root, &tight), None);
    }

    #[test]
    fn a_missing_folder_gives_none() {
        let cancel = AtomicBool::new(false);
        let gone = test_dir("measure-gone").join("nope");
        assert_eq!(disk_usage(&gone, &budget(&cancel)), None);
    }
}
