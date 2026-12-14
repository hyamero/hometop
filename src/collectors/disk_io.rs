//! How fast each volume's disk reads and writes, from the byte counters of the block storage
//! driver beneath it. APFS volumes in one container share a disk, so they share its rate.

use std::collections::HashMap;
use std::ffi::{CStr, CString};

use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};

use crate::collectors::registry::Entry;

const DRIVER_CLASS: &CStr = c"IOBlockStorageDriver";
/// Registry levels between a volume and its disk's driver; an APFS volume sits about ten deep.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counters {
    pub read: u64,
    pub written: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskRates {
    /// Bytes a second read and written together, by mount point.
    pub volumes: HashMap<String, f64>,
    pub read: f64,
    pub write: f64,
}

fn per_second(before: u64, after: u64, seconds: f64) -> f64 {
    after.saturating_sub(before) as f64 / seconds
}

/// Rates between two readings of each driver's counters; `owners` names the driver under each
/// mount, and a driver under several mounts counts once in the totals.
pub fn rates(
    owners: &[(String, u64)],
    before: &HashMap<u64, Counters>,
    after: &HashMap<u64, Counters>,
    seconds: f64,
) -> DiskRates {
    let mut out = DiskRates::default();
    if seconds <= 0.0 {
        return out;
    }
    let driver_rate = |driver: &u64| {
        let (then, now) = (before.get(driver)?, after.get(driver)?);
        Some((
            per_second(then.read, now.read, seconds),
            per_second(then.written, now.written, seconds),
        ))
    };
    for (mount, driver) in owners {
        if let Some((read, write)) = driver_rate(driver) {
            out.volumes.insert(mount.clone(), read + write);
        }
    }
    let mut drivers: Vec<u64> = owners.iter().map(|(_, driver)| *driver).collect();
    drivers.sort_unstable();
    drivers.dedup();
    for (read, write) in drivers.iter().filter_map(driver_rate) {
        out.read += read;
        out.write += write;
    }
    out
}

fn device_of(mount: &str) -> Option<String> {
    let path = CString::new(mount).ok()?;
    // SAFETY: `statfs` is plain C data, for which all-zero bytes are a valid value.
    let mut stats: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is NUL-terminated and `stats` is a writable `statfs`.
    if unsafe { libc::statfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    // SAFETY: the kernel NUL-terminates `f_mntfromname`.
    let device = unsafe { CStr::from_ptr(stats.f_mntfromname.as_ptr()) };
    Some(device.to_str().ok()?.strip_prefix("/dev/")?.to_string())
}

fn driver_of(mount: &str) -> Option<Entry> {
    let device = CString::new(device_of(mount)?).ok()?;
    let mut entry = Entry::of_bsd_name(&device)?;
    for _ in 0..MAX_DEPTH {
        if entry.conforms_to(DRIVER_CLASS) {
            return Some(entry);
        }
        entry = entry.parent()?;
    }
    None
}

fn counters(driver: &Entry) -> Option<Counters> {
    let statistics = driver
        .property("Statistics")?
        .downcast::<CFDictionary>()
        .ok()?;
    // SAFETY: the statistics are keyed by strings with CF values.
    let statistics = unsafe { statistics.cast_unchecked::<CFString, CFType>() };
    let count = |key: &str| -> Option<u64> {
        let value = statistics.get(&CFString::from_str(key))?;
        u64::try_from(value.downcast::<CFNumber>().ok()?.as_i64()?).ok()
    };
    Some(Counters {
        read: count("Bytes (Read)")?,
        written: count("Bytes (Write)")?,
    })
}

/// Reads the drivers under the mounts it is given; each reading covers the time since the last.
#[derive(Default)]
pub struct DiskIoReader {
    owners: Vec<(String, u64)>,
    drivers: HashMap<u64, Entry>,
    previous: Option<(HashMap<u64, Counters>, f64)>,
}

impl DiskIoReader {
    fn follow(&mut self, mounts: &[String]) {
        let known: Vec<&String> = self.owners.iter().map(|(mount, _)| mount).collect();
        if known.len() == mounts.len() && mounts.iter().all(|mount| known.contains(&mount)) {
            return;
        }
        self.owners.clear();
        self.drivers.clear();
        for mount in mounts {
            let Some(driver) = driver_of(mount) else {
                continue;
            };
            let Some(id) = driver.id() else {
                continue;
            };
            self.owners.push((mount.clone(), id));
            self.drivers.entry(id).or_insert(driver);
        }
    }

    /// `None` on the first reading, which has nothing to compare with.
    pub fn read(&mut self, mounts: &[String], at_ms: f64) -> Option<DiskRates> {
        self.follow(mounts);
        let now: HashMap<u64, Counters> = self
            .drivers
            .iter()
            .filter_map(|(id, driver)| Some((*id, counters(driver)?)))
            .collect();
        let previous = self.previous.replace((now.clone(), at_ms));
        let (before, then) = previous?;
        Some(rates(&self.owners, &before, &now, (at_ms - then) / 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(list: &[(u64, u64, u64)]) -> HashMap<u64, Counters> {
        list.iter()
            .map(|&(driver, read, written)| (driver, Counters { read, written }))
            .collect()
    }

    #[test]
    fn volumes_on_one_disk_share_its_rate_and_count_once_in_the_totals() {
        let owners = [
            ("/System/Volumes/Data".to_string(), 1),
            ("/".to_string(), 1),
            ("/Volumes/Backup".to_string(), 7),
        ];
        let before = counted(&[(1, 1000, 500), (7, 0, 0)]);
        let after = counted(&[(1, 5000, 2500), (7, 200, 0)]);
        let rates = rates(&owners, &before, &after, 2.0);
        assert_eq!(rates.volumes["/"], 3000.0);
        assert_eq!(rates.volumes["/System/Volumes/Data"], 3000.0);
        assert_eq!(rates.volumes["/Volumes/Backup"], 100.0);
        assert_eq!((rates.read, rates.write), (2100.0, 1000.0));
    }

    #[test]
    fn a_driver_missing_from_either_reading_or_a_counter_that_went_back_reads_nothing() {
        let owners = [("/a".to_string(), 1), ("/b".to_string(), 2)];
        let before = counted(&[(1, 900, 900)]);
        let after = counted(&[(1, 100, 100), (2, 50, 50)]);
        let rates = rates(&owners, &before, &after, 1.0);
        assert_eq!(rates.volumes.get("/a"), Some(&0.0));
        assert_eq!(rates.volumes.get("/b"), None);
        assert_eq!(
            super::rates(&owners, &before, &after, 0.0),
            DiskRates::default()
        );
    }

    #[test]
    fn the_data_volume_has_a_disk_driver_with_counters() {
        let mut reader = DiskIoReader::default();
        let mounts = ["/System/Volumes/Data".to_string()];
        assert_eq!(reader.read(&mounts, 0.0), None);
        let rates = reader.read(&mounts, 1000.0).expect("a second reading");
        assert!(rates.volumes["/System/Volumes/Data"] >= 0.0);
    }
}
