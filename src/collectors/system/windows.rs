//! Windows machine stats; load, pressure, temperatures, fans and the GPU's clock, power and cores
//! are absent by design.

use super::windows_parse::{self, Adapter, Drive, DriveKind, IfRow, PerfInfo, PerfRow};
use super::{CpuTicks, Disks, GpuReading, GpuUsage, Swap};
use crate::collectors::disk_io::{DiskIoReader, DiskRates};
use crate::state::{Battery, Memory, Pressure};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERREGISTRYINFO,
};
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, FILETIME, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::GetSystemTimes;
use windows_sys::Win32::System::WindowsProgramming::{
    DRIVE_FIXED, DRIVE_REMOVABLE, SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
};

const ROW_BYTES: usize = size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>();

pub fn read_cpu_ticks() -> Vec<CpuTicks> {
    let rows = processor_rows()
        .filter(|rows| !rows.is_empty())
        .or_else(|| system_times().map(|row| vec![row]))
        .unwrap_or_default();
    windows_parse::cpu_ticks(&rows)
}

fn processor_rows() -> Option<Vec<PerfRow>> {
    let capacity = std::thread::available_parallelism().map_or(1, usize::from);
    let mut buffer = vec![SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); capacity];
    let mut returned = 0u32;
    // SAFETY: the buffer is `capacity` rows long and the length passed says so.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buffer.as_mut_ptr().cast(),
            (capacity * ROW_BYTES) as u32,
            &mut returned,
        )
    };
    if status < 0 {
        return None;
    }
    let filled = (returned as usize / ROW_BYTES).min(capacity);
    Some(
        buffer[..filled]
            .iter()
            .map(|row| PerfRow {
                idle: row.IdleTime,
                kernel: row.KernelTime,
                user: row.UserTime,
            })
            .collect(),
    )
}

fn system_times() -> Option<PerfRow> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the three pointers are to live FILETIMEs.
    let read = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    let ticks = |time: FILETIME| {
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as i64
    };
    (read != 0).then(|| PerfRow {
        idle: ticks(idle),
        kernel: ticks(kernel),
        user: ticks(user),
    })
}

fn read_cpu_name() -> Option<String> {
    let subkey = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let value = wide("ProcessorNameString");
    let mut units = [0u16; 256];
    let mut bytes = size_of_val(&units) as u32;
    // SAFETY: `units` holds `bytes` bytes and both names are NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            units.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let text = &units[..bytes as usize / 2];
    let end = text
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(text.len());
    windows_parse::cpu_name(&String::from_utf16_lossy(&text[..end]))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn perf_info() -> Option<PerfInfo> {
    let mut raw = PERFORMANCE_INFORMATION {
        cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: `raw` is a PERFORMANCE_INFORMATION with `cb` set to its size.
    if unsafe { GetPerformanceInfo(&mut raw, raw.cb) } == 0 {
        return None;
    }
    Some(PerfInfo {
        page_size: raw.PageSize as u64,
        physical_total: raw.PhysicalTotal as u64,
        physical_available: raw.PhysicalAvailable as u64,
        system_cache: raw.SystemCache as u64,
        kernel_nonpaged: raw.KernelNonpaged as u64,
        commit_total: raw.CommitTotal as u64,
        commit_limit: raw.CommitLimit as u64,
    })
}

pub fn read_swap() -> Swap {
    perf_info().map_or_else(Swap::default, |info| windows_parse::memory(&info).1)
}

pub fn read_battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid out-pointer for the call.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    windows_parse::battery(
        status.ACLineStatus,
        status.BatteryFlag,
        status.BatteryLifePercent,
        status.BatteryLifeTime,
    )
}

/// Keeps a missing disk or an empty card reader from raising the "no disk in the drive" dialog,
/// and puts the thread's earlier error mode back when dropped.
pub(crate) struct QuietErrors(u32);

impl QuietErrors {
    pub(crate) fn begin() -> Self {
        let mut previous = 0;
        // SAFETY: `previous` is a live u32 for the call to fill.
        unsafe {
            SetThreadErrorMode(
                SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX,
                &mut previous,
            )
        };
        Self(previous)
    }
}

impl Drop for QuietErrors {
    fn drop(&mut self) {
        // SAFETY: a null old-mode pointer is allowed.
        unsafe { SetThreadErrorMode(self.0, std::ptr::null_mut()) };
    }
}

pub fn read_disks() -> Disks {
    let _quiet = QuietErrors::begin();
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    windows_parse::pick_drives(&logical_drives(), &system)
}

fn logical_drives() -> Vec<Drive> {
    // SAFETY: GetLogicalDrives has no preconditions.
    let letters = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| letters & (1 << bit) != 0)
        .map(|bit| {
            let root = format!("{}:", char::from(b'A' + bit));
            // SAFETY: the path is NUL-terminated.
            let kind = match unsafe { GetDriveTypeW(wide(&format!("{root}\\")).as_ptr()) } {
                DRIVE_FIXED => DriveKind::Fixed,
                DRIVE_REMOVABLE => DriveKind::Removable,
                _ => DriveKind::Other,
            };
            let space = (kind != DriveKind::Other)
                .then(|| drive_space(&root))
                .flatten();
            Drive { root, kind, space }
        })
        .collect()
}

fn drive_space(root: &str) -> Option<(u64, u64)> {
    let (mut size, mut free) = (0u64, 0u64);
    // SAFETY: the path is NUL-terminated and both pointers are to live u64s.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            wide(&format!("{root}\\")).as_ptr(),
            std::ptr::null_mut(),
            &mut size,
            &mut free,
        )
    };
    (read != 0).then_some((size, free))
}

const HARDWARE_INTERFACE: u8 = 1;

pub fn read_net_totals() -> (f64, f64) {
    windows_parse::net_rows(&interface_rows().unwrap_or_default())
}

fn interface_rows() -> Option<Vec<IfRow>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: on success `table` points at a table that `FreeMibTable` releases below.
    if unsafe { GetIfTable2(&mut table) } != NO_ERROR || table.is_null() {
        return None;
    }
    // SAFETY: `NumEntries` rows follow `Table` in the one allocation the call made.
    let rows = unsafe {
        let entries = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        entries.iter().map(interface_row).collect()
    };
    // SAFETY: `table` came from `GetIfTable2` and is not used again.
    unsafe { FreeMibTable(table.cast()) };
    Some(rows)
}

fn interface_row(row: &MIB_IF_ROW2) -> IfRow {
    IfRow {
        // SAFETY: every bit pattern is a valid `u64`.
        luid: unsafe { row.InterfaceLuid.Value },
        hardware: row.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0,
        up: row.OperStatus == IfOperStatusUp,
        received: row.InOctets,
        sent: row.OutOctets,
    }
}

pub fn read_pressure() -> Option<Pressure> {
    None
}

pub fn read_uptime() -> f64 {
    // SAFETY: GetTickCount64 has no preconditions.
    (unsafe { GetTickCount64() } / 1000) as f64
}

/// The `GPU Engine` performance counters Task Manager reads, which need no admin rights. They are
/// rates over the time between two collections, so the first reading after opening is empty.
struct GpuCounters {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

// SAFETY: PDH handles may be used from any thread, and these only through `&mut self`.
unsafe impl Send for GpuCounters {}

impl GpuCounters {
    fn open() -> Option<Self> {
        let mut query = std::ptr::null_mut();
        // SAFETY: a null data source means live data, and `query` receives the handle.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != ERROR_SUCCESS {
            return None;
        }
        let mut counters = Self {
            query,
            counter: std::ptr::null_mut(),
        };
        let path = wide(r"\GPU Engine(*)\Utilization Percentage");
        // SAFETY: the query is open and the path is NUL-terminated.
        let added =
            unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counters.counter) };
        if added != ERROR_SUCCESS {
            return None;
        }
        // SAFETY: the query is open.
        unsafe { PdhCollectQueryData(query) };
        Some(counters)
    }

    /// Each engine instance's name and utilization since the last collection.
    fn instances(&mut self) -> Option<Vec<(String, f64)>> {
        // SAFETY: the query is open.
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        // SAFETY: a null buffer with a zero size asks for the size needed.
        let sized = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        match sized {
            ERROR_SUCCESS => return Some(Vec::new()),
            PDH_MORE_DATA => {}
            _ => return None,
        }
        let item_bytes = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut items =
            vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(item_bytes)];
        // SAFETY: `items` holds at least `bytes` bytes, as the sizing call asked for.
        let filled = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                items.as_mut_ptr(),
            )
        };
        if filled != ERROR_SUCCESS {
            return None;
        }
        let fresh = [PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA];
        Some(
            items
                .iter()
                .take(count as usize)
                .filter(|item| fresh.contains(&item.FmtValue.CStatus))
                // SAFETY: PDH points each name at a NUL-terminated string inside `items`, and a
                // PDH_FMT_DOUBLE request fills the double.
                .map(|item| unsafe { (wide_at(item.szName), item.FmtValue.Anonymous.doubleValue) })
                .collect(),
        )
    }
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        // SAFETY: the query is open and closing it also frees its counter.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// # Safety
/// `text` points at a NUL-terminated UTF-16 string.
unsafe fn wide_at(text: *const u16) -> String {
    // SAFETY: the string ends at its NUL, as the caller promises.
    unsafe {
        let units = (0..).take_while(|&at| *text.add(at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, units))
    }
}

/// The display adapters and their names, from the kernel graphics interface that needs no admin
/// rights or COM.
fn read_adapters() -> Vec<Adapter> {
    let mut list = D3DKMT_ENUMADAPTERS2::default();
    // SAFETY: a null adapter pointer asks only for the count.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return Vec::new();
    }
    let mut infos = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
    list.pAdapters = infos.as_mut_ptr();
    // SAFETY: `pAdapters` holds `NumAdapters` entries.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return Vec::new();
    }
    infos.truncate(list.NumAdapters as usize);
    infos
        .iter()
        .filter_map(|info| {
            let name = adapter_name(info.hAdapter);
            // SAFETY: the handle came from the enumeration above and is closed once.
            unsafe {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                    hAdapter: info.hAdapter,
                })
            };
            let luid = info.AdapterLuid;
            Some(Adapter {
                luid: u64::from(luid.HighPart as u32) << 32 | u64::from(luid.LowPart),
                name: name?,
            })
        })
        .collect()
}

fn adapter_name(adapter: u32) -> Option<String> {
    let mut registry = D3DKMT_ADAPTERREGISTRYINFO::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: KMTQAITYPE_ADAPTERREGISTRYINFO,
        pPrivateDriverData: (&raw mut registry).cast(),
        PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERREGISTRYINFO>() as u32,
    };
    // SAFETY: the query points at a live registry-info struct of the size it states.
    if unsafe { D3DKMTQueryAdapterInfo(&mut query) } < 0 {
        return None;
    }
    let units = &registry.AdapterString;
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    let name = String::from_utf16_lossy(&units[..end]);
    (!name.trim().is_empty()).then_some(name)
}

pub struct MemoryReading(Option<PerfInfo>);

pub struct Readers {
    disk_io: DiskIoReader,
    cpu_name: Option<String>,
    gpu: Option<GpuCounters>,
    adapters: Vec<Adapter>,
}

impl Readers {
    pub fn new() -> Self {
        Self {
            disk_io: DiskIoReader::default(),
            cpu_name: read_cpu_name(),
            gpu: GpuCounters::open(),
            adapters: read_adapters(),
        }
    }

    pub fn read_memory(&self) -> MemoryReading {
        MemoryReading(perf_info())
    }

    pub fn memory(&mut self, reading: MemoryReading, _at: f64) -> (Memory, f64) {
        let memory = reading
            .0
            .map_or_else(Memory::default, |info| windows_parse::memory(&info).0);
        (memory, 0.0)
    }

    pub fn gpu_usage(&mut self) -> GpuUsage {
        self.gpu
            .as_mut()
            .and_then(GpuCounters::instances)
            .map_or_else(GpuUsage::default, |instances| {
                windows_parse::gpu_usage(&instances, &self.adapters)
            })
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

    pub fn disk_io(&mut self, mounts: &[String], at: f64) -> Option<DiskRates> {
        self.disk_io.read(mounts, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_is_absent_or_has_a_percentage() {
        if let Some(battery) = read_battery() {
            assert!((0.0..=100.0).contains(&battery.percent));
        }
    }

    #[test]
    fn memory_has_a_total_and_its_categories_fit_within_it() {
        let mut readers = Readers::new();
        let (memory, rate) = readers.memory(readers.read_memory(), 0.0);
        eprintln!("{memory:?}");
        assert!(memory.total > 0.0);
        assert!(memory.used <= memory.total, "{memory:?}");
        assert!(memory.app + memory.wired + memory.cached + memory.free <= memory.total + 1.0);
        assert_eq!(rate, 0.0);
        let swap = read_swap();
        assert!(swap.used <= swap.total);
        assert_eq!(memory.swap_total, swap.total);
    }

    #[test]
    fn the_system_drive_is_the_main_disk_and_its_use_fits_its_size() {
        let disks = read_disks();
        eprintln!("{disks:?}");
        let main = disks.main.expect("the system drive");
        assert!(main.size > 0.0);
        assert!(main.used <= main.size);
        assert!(disks.user.iter().all(|volume| volume.used <= volume.size));
    }

    #[test]
    fn network_totals_are_finite_and_not_negative() {
        let (inbound, outbound) = read_net_totals();
        eprintln!("{inbound} {outbound}");
        assert!(inbound.is_finite() && inbound >= 0.0);
        assert!(outbound.is_finite() && outbound >= 0.0);
    }

    #[test]
    fn gpu_load_is_absent_or_a_percentage_and_each_gpu_has_a_name() {
        let mut readers = Readers::new();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let usage = readers.gpu_usage();
        eprintln!("{usage:?}");
        assert!(
            usage
                .busiest
                .is_none_or(|load| (0.0..=100.0).contains(&load))
        );
        assert!(usage.each.iter().all(|gpu| !gpu.name.is_empty()));
    }

    #[test]
    fn the_cpu_has_a_name() {
        assert!(Readers::new().cpu_name().is_some());
    }
}
