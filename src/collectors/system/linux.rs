//! Linux machine stats, from `/proc` and `/sys`.

use std::path::Path;

use super::linux_parse;
use super::{CpuTicks, Disks, GpuReading, Swap};
use crate::collectors::disk_io::DiskRates;
use crate::state::{Battery, Memory, Pressure};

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
    None
}

pub fn read_disks() -> Disks {
    Disks::default()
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
}

impl Readers {
    pub fn new() -> Self {
        Self {
            cpu_name: linux_parse::cpu_name(&read_text("/proc/cpuinfo")),
            previous_swap: None,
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
        Vec::new()
    }

    pub fn disk_io(&mut self, _mounts: &[String], _at: f64) -> Option<DiskRates> {
        None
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
}
