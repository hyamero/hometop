//! How fast each volume's disk reads and writes, from the byte counters of the disk beneath it;
//! each OS's reader finds the disk and its counters.

use std::collections::HashMap;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::DiskIoReader;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::DiskIoReader;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::DiskIoReader;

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

/// An id for each mount that it keeps for the reader's life, so a reading taken after a drive
/// comes or goes still compares each volume with itself.
#[cfg(any(windows, test))]
#[derive(Default)]
pub struct MountIds(HashMap<String, u64>);

#[cfg(any(windows, test))]
impl MountIds {
    pub fn owners(&mut self, mounts: &[String]) -> Vec<(String, u64)> {
        mounts
            .iter()
            .map(|mount| {
                let next = self.0.len() as u64;
                (mount.clone(), *self.0.entry(mount.clone()).or_insert(next))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_is_compared_with_itself_after_a_drive_is_listed_before_it() {
        let mounts =
            |list: &[&str]| -> Vec<String> { list.iter().map(|mount| mount.to_string()).collect() };
        let read = |owners: &[(String, u64)], bytes: &[u64]| -> HashMap<u64, Counters> {
            owners
                .iter()
                .zip(bytes)
                .map(|((_, id), &read)| (*id, Counters { read, written: 0 }))
                .collect()
        };
        let mut ids = MountIds::default();
        let before = ids.owners(&mounts(&["C:", "E:"]));
        let after = ids.owners(&mounts(&["C:", "D:", "E:"]));
        let rates = rates(
            &after,
            &read(&before, &[100, 1000]),
            &read(&after, &[300, 5_000_000_000, 1100]),
            1.0,
        );
        assert_eq!(rates.volumes.get("C:"), Some(&200.0));
        assert_eq!(rates.volumes.get("E:"), Some(&100.0));
        assert_eq!(rates.volumes.get("D:"), None);
    }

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
}
