//! Disk counters from `/sys/block`, found through each mount's device number.

use std::collections::HashMap;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::PathBuf;

use super::{Counters, DiskRates, rates};
use crate::collectors::system::linux_parse;

/// `/sys`'s `major:minor` as one number.
fn device_number(text: &str) -> Option<u64> {
    let (major, minor) = text.trim().split_once(':')?;
    Some((major.parse::<u64>().ok()? << 32) | minor.parse::<u64>().ok()?)
}

/// The whole disk under `mount`, by its device number, and its `stat` file. The number comes from
/// the mounted device node where there is one, since btrfs gives every mount an anonymous device;
/// partitions count against their disk so two partitions of one disk add up once in the totals.
/// Mounts with no block device behind them (overlays, network file systems) have none.
fn disk_of(mount: &str, source: Option<&str>) -> Option<(u64, PathBuf)> {
    let device = source
        .filter(|source| source.starts_with("/dev/"))
        .and_then(|source| std::fs::metadata(source).ok())
        .filter(|node| node.file_type().is_block_device())
        .map(|node| node.rdev())
        .or_else(|| std::fs::metadata(mount).ok().map(|mounted| mounted.dev()))?;
    let node = std::fs::canonicalize(format!(
        "/sys/dev/block/{}:{}",
        libc::major(device),
        libc::minor(device)
    ))
    .ok()?;
    let disk = if node.join("partition").exists() {
        node.parent()?.to_path_buf()
    } else {
        node
    };
    let id = device_number(&std::fs::read_to_string(disk.join("dev")).ok()?)?;
    Some((id, disk.join("stat")))
}

/// Reads the disks under the mounts it is given; each reading covers the time since the last.
#[derive(Default)]
pub struct DiskIoReader {
    owners: Vec<(String, u64)>,
    stats: HashMap<u64, PathBuf>,
    previous: Option<(HashMap<u64, Counters>, f64)>,
}

impl DiskIoReader {
    fn follow(&mut self, mounts: &[String]) {
        let known: Vec<&String> = self.owners.iter().map(|(mount, _)| mount).collect();
        if known.len() == mounts.len() && mounts.iter().all(|mount| known.contains(&mount)) {
            return;
        }
        self.owners.clear();
        self.stats.clear();
        let mounted =
            linux_parse::mounts(&std::fs::read_to_string("/proc/mounts").unwrap_or_default());
        for mount in mounts {
            if let Some((id, stat)) = disk_of(mount, linux_parse::source_of(&mounted, mount)) {
                self.owners.push((mount.clone(), id));
                self.stats.entry(id).or_insert(stat);
            }
        }
    }

    /// `None` on the first reading, which has nothing to compare with, and while no mount has a
    /// disk to read.
    pub fn read(&mut self, mounts: &[String], at_ms: f64) -> Option<DiskRates> {
        self.follow(mounts);
        if self.owners.is_empty() {
            return None;
        }
        let now: HashMap<u64, Counters> = self
            .stats
            .iter()
            .filter_map(|(id, stat)| {
                let text = std::fs::read_to_string(stat).ok()?;
                Some((*id, linux_parse::disk_stat(&text)?))
            })
            .collect();
        let previous = self.previous.replace((now.clone(), at_ms));
        let (before, then) = previous?;
        Some(rates(&self.owners, &before, &now, (at_ms - then) / 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_device_numbers_read_as_one_number() {
        assert_eq!(device_number("259:0\n"), Some(259 << 32));
        assert_eq!(device_number("8:17"), Some((8 << 32) | 17));
        assert_eq!(device_number("nope"), None);
    }

    #[test]
    fn mounts_with_no_disk_behind_them_have_no_rates() {
        let mut reader = DiskIoReader::default();
        let mounts = ["/proc".to_string()];
        assert_eq!(reader.read(&mounts, 0.0), None);
        assert_eq!(reader.read(&mounts, 1000.0), None);
    }

    #[test]
    fn a_mount_on_a_block_device_has_counters() {
        let mounts: Vec<String> = std::fs::read_to_string("/proc/mounts")
            .unwrap()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let source = fields.next()?;
                let mount = fields.next()?;
                (source.starts_with("/dev/") && std::path::Path::new(mount).is_dir())
                    .then(|| mount.to_string())
            })
            .take(1)
            .collect();
        assert!(!mounts.is_empty(), "no mount on a block device to read");
        let mut reader = DiskIoReader::default();
        assert_eq!(reader.read(&mounts, 0.0), None);
        let rates = reader.read(&mounts, 1000.0).expect("a second reading");
        assert!(rates.volumes[&mounts[0]] >= 0.0);
    }
}
