//! Disk usage the way `du` counts it, within a budget so one huge tree can't hold the poller.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const WALK_TIME: Duration = Duration::from_secs(20);
pub const WALK_ENTRIES: u64 = 5_000_000;

pub struct Budget<'a> {
    pub deadline: Instant,
    pub max_entries: u64,
    pub cancel: &'a AtomicBool,
}

/// Which entries a walk counts, and how many bytes each takes: the blocks of every entry on the
/// root's device, a hard-linked file once.
#[cfg(unix)]
struct Tally {
    device: u64,
    linked: std::collections::HashSet<(u64, u64)>,
}

#[cfg(unix)]
impl Tally {
    const BLOCK_BYTES: u64 = 512;

    fn new(root: &fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Tally {
            device: root.dev(),
            linked: std::collections::HashSet::new(),
        }
    }

    fn bytes(meta: &fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        meta.blocks() * Self::BLOCK_BYTES
    }

    fn counts(&mut self, meta: &fs::Metadata) -> bool {
        use std::os::unix::fs::MetadataExt;
        meta.dev() == self.device
            && !(meta.nlink() > 1
                && !meta.is_dir()
                && !self.linked.insert((meta.dev(), meta.ino())))
    }
}

/// Which entries a walk counts, and how many bytes each takes: the length of every regular file.
#[cfg(windows)]
struct Tally;

#[cfg(windows)]
impl Tally {
    fn new(_root: &fs::Metadata) -> Self {
        Tally
    }

    fn bytes(meta: &fs::Metadata) -> u64 {
        if meta.is_file() { meta.len() } else { 0 }
    }

    fn counts(&mut self, _meta: &fs::Metadata) -> bool {
        true
    }
}

/// The bytes `path` takes on disk, not following symlinks (or junctions) or, on Unix, leaving its
/// device, counting a hard-linked file once. `None` when the budget ran out or was cancelled, or
/// `path` can't be read.
pub fn disk_usage(path: &Path, budget: &Budget) -> Option<u64> {
    let root = fs::symlink_metadata(path).ok()?;
    let mut tally = Tally::new(&root);
    let mut total = Tally::bytes(&root);
    let mut entries: u64 = 1;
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
            if !tally.counts(&meta) {
                continue;
            }
            total += Tally::bytes(&meta);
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
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, symlink};

    fn budget(cancel: &AtomicBool) -> Budget<'_> {
        Budget {
            deadline: Instant::now() + WALK_TIME,
            max_entries: WALK_ENTRIES,
            cancel,
        }
    }

    #[cfg(unix)]
    fn blocks(paths: &[&Path]) -> u64 {
        paths
            .iter()
            .map(|path| fs::symlink_metadata(path).unwrap().blocks() * 512)
            .sum()
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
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

    #[cfg(unix)]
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

    #[cfg(windows)]
    #[test]
    fn a_tree_sums_its_file_lengths() {
        let root = test_dir("measure-sum");
        let nested = root.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("one"), vec![1u8; 10_000]).unwrap();
        fs::write(nested.join("two"), vec![2u8; 20_000]).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(disk_usage(&root, &budget(&cancel)), Some(30_000));
    }

    #[test]
    fn a_cancelled_walk_an_exhausted_budget_or_a_missing_folder_gives_none() {
        let root = test_dir("measure-cancel");
        fs::write(root.join("file"), b"x").unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(disk_usage(&root, &budget(&cancel)), None);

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

        let cancel = AtomicBool::new(false);
        let gone = test_dir("measure-gone").join("nope");
        assert_eq!(disk_usage(&gone, &budget(&cancel)), None);
    }
}
