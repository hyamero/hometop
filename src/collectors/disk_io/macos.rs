//! The macOS reader: each volume's block storage driver in the IORegistry and its byte counters.
//! APFS volumes in one container share a disk, so they share its rate.

use std::collections::HashMap;
use std::ffi::{CStr, CString};

use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};

use super::{Counters, DiskRates, rates};
use crate::collectors::registry::Entry;

const DRIVER_CLASS: &CStr = c"IOBlockStorageDriver";
/// Registry levels between a volume and its disk's driver; an APFS volume sits about ten deep.
const MAX_DEPTH: usize = 32;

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

    #[test]
    fn the_data_volume_has_a_disk_driver_with_counters() {
        let mut reader = DiskIoReader::default();
        let mounts = ["/System/Volumes/Data".to_string()];
        assert_eq!(reader.read(&mounts, 0.0), None);
        let rates = reader.read(&mounts, 1000.0).expect("a second reading");
        assert!(rates.volumes["/System/Volumes/Data"] >= 0.0);
    }
}
