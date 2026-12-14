//! Linux machine stats, from `/proc` and `/sys`.

use std::ffi::CString;
use std::mem::MaybeUninit;
use std::path::Path;

use super::linux_parse;
use super::{CpuTicks, Disks, GpuReading, Swap};
use crate::collectors::disk_io::{DiskIoReader, DiskRates};
use crate::collectors::temps::hwmon;
use crate::state::{Battery, Memory, Pressure, Volume};

fn read_text(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn read_cpu_ticks() -> Vec<CpuTicks> {
    linux_parse::cpu_ticks(&read_text("/proc/stat"))
}

pub fn read_swap() -> Swap {
    linux_parse::memory(&read_text("/proc/meminfo")).1
}

pub fn read_battery() -> Option<Battery> {
    linux_parse::battery_from_supplies(&linux_parse::read_power_supplies(Path::new(
        "/sys/class/power_supply",
    )))
}

/// One volume per disk-backed directory; file bind mounts, as containers have, are skipped.
fn disk_mounts() -> Vec<String> {
    linux_parse::pick_mounts(&linux_parse::mounts(&read_text("/proc/mounts")))
        .into_iter()
        .filter(|mount| Path::new(mount).is_dir())
        .collect()
}

fn volume(mount: String) -> Option<Volume> {
    let path = CString::new(mount.as_str()).ok()?;
    let mut stats = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is a C string and `stats` has room for the one struct statvfs writes.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs returned 0, so it filled `stats`.
    let stats = unsafe { stats.assume_init() };
    let unit = stats.f_frsize as f64;
    Some(Volume {
        mount,
        size: stats.f_blocks as f64 * unit,
        used: stats.f_blocks.saturating_sub(stats.f_bfree) as f64 * unit,
        io: None,
    })
}

pub fn read_disks() -> Disks {
    let mut volumes: Vec<Volume> = disk_mounts().into_iter().filter_map(volume).collect();
    let main = volumes
        .first()
        .is_some_and(|volume| volume.mount == "/")
        .then(|| volumes.remove(0));
    Disks {
        main,
        user: volumes,
    }
}

pub fn read_net_totals() -> (f64, f64) {
    let physical = linux_parse::physical_interfaces(Path::new("/sys/class/net"));
    let rows = linux_parse::net_dev(&read_text("/proc/net/dev"));
    super::net_totals(
        rows.iter()
            .filter(|(name, _, _)| physical.contains(name))
            .map(|(name, received, sent)| (name.as_str(), *received, *sent)),
    )
}

pub fn read_pressure() -> Option<Pressure> {
    None
}

/// Whole seconds, as libuv counts them for `os.uptime()`.
pub fn read_uptime() -> f64 {
    linux_parse::uptime(&read_text("/proc/uptime")).map_or(0.0, f64::floor)
}

/// Memory and the swap counter, read together at the start of a sample.
pub struct MemoryReading {
    memory: Memory,
    swap_pages: u64,
}

/// The readers that keep state from one sample to the next.
pub struct Readers {
    cpu_name: Option<String>,
    previous_swap: Option<(u64, f64)>,
    disk_io: DiskIoReader,
}

impl Readers {
    pub fn new() -> Self {
        Self {
            cpu_name: linux_parse::cpu_name(&read_text("/proc/cpuinfo")),
            previous_swap: None,
            disk_io: DiskIoReader::default(),
        }
    }

    pub fn read_memory(&self) -> MemoryReading {
        MemoryReading {
            memory: linux_parse::memory(&read_text("/proc/meminfo")).0,
            swap_pages: linux_parse::swap_pages(&read_text("/proc/vmstat")),
        }
    }

    /// The memory split and the pages swapped a second since the last reading; a counter that went
    /// back reads as none.
    pub fn memory(&mut self, reading: MemoryReading, at: f64) -> (Memory, f64) {
        let previous = self.previous_swap.replace((reading.swap_pages, at));
        let rate = previous.map_or(0.0, |(before, then)| {
            let seconds = (at - then) / 1000.0;
            if seconds <= 0.0 {
                0.0
            } else {
                reading.swap_pages.saturating_sub(before) as f64 / seconds
            }
        });
        (reading.memory, rate)
    }

    pub fn gpu_usage(&mut self) -> Option<f64> {
        None
    }

    pub fn gpu_reading(&mut self, _at: f64) -> GpuReading {
        GpuReading::default()
    }

    pub fn gpu_cores(&self) -> Option<u32> {
        None
    }

    pub fn cpu_name(&self) -> Option<String> {
        self.cpu_name.clone()
    }

    pub fn fans(&self) -> Vec<f64> {
        hwmon::fans_from_chips(&hwmon::read_hwmon(
            Path::new("/sys/class/hwmon"),
            hwmon::Sensors::Fans,
        ))
    }

    pub fn disk_io(&mut self, mounts: &[String], at: f64) -> Option<DiskRates> {
        self.disk_io.read(mounts, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cpu_has_ticks_and_the_machine_has_been_up() {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let ticks = read_cpu_ticks();
        assert!(
            ticks.len() >= cores,
            "{} ticks for {cores} cpus",
            ticks.len()
        );
        assert!(ticks.iter().all(|core| core.user + core.idle > 0.0));
        assert!(read_uptime() > 0.0);
    }

    #[test]
    fn memory_has_a_total_and_uses_no_more_than_it() {
        let mut readers = Readers::new();
        let (memory, rate) = readers.memory(readers.read_memory(), 0.0);
        assert!(memory.total > 0.0);
        assert!(
            memory.used > 0.0 && memory.used <= memory.total,
            "{memory:?}"
        );
        assert_eq!(rate, 0.0, "no rate before a second reading");
        let (_, rate) = readers.memory(readers.read_memory(), 1000.0);
        assert!(rate >= 0.0);
        assert!(read_swap().used <= read_swap().total);
    }

    /// In a container `/` is an overlay with no block device, so only the bind-mounted volumes show.
    #[test]
    fn every_disk_mount_is_a_volume_with_a_size() {
        let wanted: Vec<String> =
            linux_parse::pick_mounts(&linux_parse::mounts(&read_text("/proc/mounts")))
                .into_iter()
                .filter(|mount| Path::new(mount).is_dir())
                .collect();
        let disks = read_disks();
        let volumes: Vec<_> = disks.main.iter().chain(&disks.user).collect();
        assert_eq!(
            volumes
                .iter()
                .map(|volume| &volume.mount)
                .collect::<Vec<_>>(),
            wanted.iter().collect::<Vec<_>>()
        );
        assert!(
            volumes
                .iter()
                .all(|volume| volume.size > 0.0 && volume.used <= volume.size)
        );
        assert_eq!(
            disks.main.is_some(),
            wanted.first().is_some_and(|mount| mount == "/")
        );
        eprintln!("root is a disk volume: {}", disks.main.is_some());
    }
}
