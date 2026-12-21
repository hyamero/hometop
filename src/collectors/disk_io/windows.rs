//! Windows disk throughput from `IOCTL_DISK_PERFORMANCE` on each volume.

use std::collections::HashMap;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE};

use super::{Counters, DiskRates, rates};
use crate::collectors::system::windows::QuietErrors;

fn counters(mount: &str) -> Option<Counters> {
    let path: Vec<u16> = format!(r"\\.\{mount}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the path is NUL-terminated; zero access asks the volume for nothing but its handle.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut performance = DISK_PERFORMANCE::default();
    let mut returned = 0u32;
    // SAFETY: the output buffer is one `DISK_PERFORMANCE` and the size passed says so.
    let answered = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_DISK_PERFORMANCE,
            std::ptr::null(),
            0,
            std::ptr::addr_of_mut!(performance).cast(),
            size_of::<DISK_PERFORMANCE>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: `handle` was opened above and is not used again.
    unsafe { CloseHandle(handle) };
    (answered != 0).then(|| Counters {
        read: performance.BytesRead.max(0) as u64,
        written: performance.BytesWritten.max(0) as u64,
    })
}

/// Reads the volumes it is given; each reading covers the time since the last.
#[derive(Default)]
pub struct DiskIoReader {
    previous: Option<(HashMap<u64, Counters>, f64)>,
}

impl DiskIoReader {
    /// `None` on the first reading, which has nothing to compare with, and while no volume
    /// answers the counter request.
    pub fn read(&mut self, mounts: &[String], at_ms: f64) -> Option<DiskRates> {
        let _quiet = QuietErrors::begin();
        let now: HashMap<u64, Counters> = mounts
            .iter()
            .enumerate()
            .filter_map(|(index, mount)| Some((index as u64, counters(mount)?)))
            .collect();
        if now.is_empty() {
            self.previous = None;
            return None;
        }
        let owners: Vec<(String, u64)> = mounts
            .iter()
            .enumerate()
            .map(|(index, mount)| (mount.clone(), index as u64))
            .collect();
        let (before, then) = self.previous.replace((now.clone(), at_ms))?;
        Some(rates(&owners, &before, &now, (at_ms - then) / 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_answers_with_finite_rates_or_not_at_all() {
        let mounts = ["C:".to_string()];
        let mut reader = DiskIoReader::default();
        assert_eq!(reader.read(&mounts, 0.0), None);
        std::thread::sleep(std::time::Duration::from_millis(200));
        match reader.read(&mounts, 200.0) {
            None => eprintln!("IOCTL_DISK_PERFORMANCE refused"),
            Some(rates) => {
                eprintln!("{rates:?}");
                assert!(rates.read.is_finite() && rates.read >= 0.0);
                assert!(rates.write.is_finite() && rates.write >= 0.0);
                assert!(rates.volumes["C:"] >= 0.0);
            }
        }
    }

    #[test]
    fn a_mount_that_is_not_a_volume_has_no_rates() {
        let mut reader = DiskIoReader::default();
        let mounts = ["#:".to_string()];
        assert_eq!(reader.read(&mounts, 0.0), None);
        assert_eq!(reader.read(&mounts, 1000.0), None);
    }
}
