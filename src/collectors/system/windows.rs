//! Windows machine stats; every reading is still absent.

use super::{CpuTicks, Disks, GpuReading, Swap};
use crate::collectors::disk_io::{DiskIoReader, DiskRates};
use crate::state::{Battery, Memory, Pressure};

pub fn read_cpu_ticks() -> Vec<CpuTicks> {
    Vec::new()
}

pub fn read_swap() -> Swap {
    Swap::default()
}

pub fn read_battery() -> Option<Battery> {
    None
}

pub fn read_disks() -> Disks {
    Disks::default()
}

pub fn read_net_totals() -> (f64, f64) {
    (0.0, 0.0)
}

pub fn read_pressure() -> Option<Pressure> {
    None
}

pub fn read_uptime() -> f64 {
    0.0
}

pub struct MemoryReading;

pub struct Readers {
    disk_io: DiskIoReader,
}

impl Readers {
    pub fn new() -> Self {
        Self {
            disk_io: DiskIoReader::default(),
        }
    }

    pub fn read_memory(&self) -> MemoryReading {
        MemoryReading
    }

    pub fn memory(&mut self, _reading: MemoryReading, _at: f64) -> (Memory, f64) {
        (Memory::default(), 0.0)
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
        None
    }

    pub fn fans(&self) -> Vec<f64> {
        Vec::new()
    }

    pub fn disk_io(&mut self, mounts: &[String], at: f64) -> Option<DiskRates> {
        self.disk_io.read(mounts, at)
    }
}
