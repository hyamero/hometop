//! Windows disk throughput; absent until the Win32 reader lands.

use super::DiskRates;

#[derive(Default)]
pub struct DiskIoReader;

impl DiskIoReader {
    pub fn read(&mut self, _mounts: &[String], _at_ms: f64) -> Option<DiskRates> {
        None
    }
}
