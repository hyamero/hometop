//! Machine stats for the System tab, read from the kernel instead of
//! `vm_stat`, `sysctl`, `netstat`, `df`, `pmset` and `ioreg`, with each command's arithmetic kept.

use crate::collectors::disk_io::DiskIoReader;
use crate::collectors::gpu::{GpuReader, gpu_cores};
use crate::collectors::smc::Smc;
use crate::core::num::{js_max, js_round};
use crate::state::{Battery, Memory, Pressure, SystemSample, Volume};
use libc::{
    CPU_STATE_IDLE, CPU_STATE_MAX, CPU_STATE_NICE, CPU_STATE_SYSTEM, CPU_STATE_USER, c_char, c_int,
};
use mach2::host_info::HOST_VM_INFO64_COUNT;
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_host::{host_processor_info, host_statistics64};
use mach2::mach_init::mach_host_self;
use mach2::mach_port::mach_port_deallocate;
use mach2::mach_types::host_t;
use mach2::message::mach_msg_type_number_t;
use mach2::processor_info::processor_info_array_t;
use mach2::traps::mach_task_self;
use mach2::vm::mach_vm_deallocate;
use mach2::vm_statistics::vm_statistics64;
use mach2::vm_types::{integer_t, mach_vm_address_t, natural_t};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFNumberType, CFRetained, CFString, CFType,
};
use objc2_io_kit::{
    IOPSCopyPowerSourcesInfo, IOPSCopyPowerSourcesList, IOPSGetPowerSourceDescription,
    kIOPSCurrentCapacityKey, kIOPSIsChargedKey, kIOPSIsChargingKey, kIOPSIsFinishingChargeKey,
    kIOPSMaxCapacityKey, kIOPSNameKey, kIOPSTimeToEmptyKey,
};
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::mem::{MaybeUninit, size_of};
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::Gpus;

/// On APFS the sealed `/` is tiny, so the data volume stands in for the main disk.
pub const DATA_VOLUME: &str = "/System/Volumes/Data";
const SLOW_SOURCES_EVERY_MS: f64 = 30_000.0;
const CPU_STATES: usize = CPU_STATE_MAX as usize;
const MEGABYTE: f64 = 1024.0 * 1024.0;
/// `df -k`'s block size.
const DF_BLOCK: u64 = 1024;

/// The page counts `vm_stat` prints that the memory split reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VmStats {
    pub page_size: u64,
    /// "Anonymous pages"
    pub anonymous: u64,
    /// "Pages purgeable"
    pub purgeable: u64,
    /// "Pages wired down"
    pub wired: u64,
    /// "Pages occupied by compressor"
    pub compressor: u64,
    /// "File-backed pages"
    pub file_backed: u64,
    /// "Swapins"
    pub swapins: u64,
    /// "Swapouts"
    pub swapouts: u64,
}

/// Pages swapped in and out a second between two readings; a counter that went back reads as none.
pub fn swap_rate(before: &VmStats, after: &VmStats, seconds: f64) -> f64 {
    if seconds <= 0.0 {
        return 0.0;
    }
    let swaps = |stats: &VmStats| stats.swapins.saturating_add(stats.swapouts);
    swaps(after).saturating_sub(swaps(before)) as f64 / seconds
}

/// The chip or processor name without the vendor Apple prefixes it with.
pub fn cpu_model(brand: &str) -> String {
    let brand = brand.trim();
    brand.strip_prefix("Apple ").unwrap_or(brand).to_string()
}

/// Splits memory into Activity Monitor's categories. Swap comes from its own sysctl,
/// so its fields are left at zero here.
pub fn memory_from_vm_stats(stats: &VmStats, total: f64) -> Memory {
    let bytes = |pages: u64| pages as f64 * stats.page_size as f64;
    let app = bytes(stats.anonymous) - bytes(stats.purgeable);
    let wired = bytes(stats.wired);
    let compressed = bytes(stats.compressor);
    let cached = bytes(stats.file_backed) + bytes(stats.purgeable);
    let used = app + wired + compressed;
    Memory {
        total,
        used,
        app,
        wired,
        compressed,
        cached,
        free: js_max(0.0, total - used - cached),
        swap_used: 0.0,
        swap_total: 0.0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swap {
    pub used: f64,
    pub total: f64,
}

/// Swap in megabytes rounded with `%.2f`, as `sysctl vm.swapusage` prints them, so the figures
/// match `sysctl`'s.
pub fn swap_from_usage(total_bytes: u64, used_bytes: u64) -> Swap {
    let printed = |bytes: u64| {
        format!("{:.2}", bytes as f64 / MEGABYTE)
            .parse::<f64>()
            .unwrap_or(0.0)
    };
    Swap {
        used: js_round(printed(used_bytes) * MEGABYTE),
        total: js_round(printed(total_bytes) * MEGABYTE),
    }
}

/// `kern.memorystatus_vm_pressure_level`'s values.
pub fn pressure_from_level(level: i32) -> Option<Pressure> {
    match level {
        1 => Some(Pressure::Normal),
        2 => Some(Pressure::Warn),
        4 => Some(Pressure::Critical),
        _ => None,
    }
}

/// One core's tick counters as `os.cpus()` reports them, which has no IRQ time on macOS.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTicks {
    pub user: f64,
    pub nice: f64,
    pub sys: f64,
    pub idle: f64,
}

fn busy_and_total(ticks: &CpuTicks) -> (f64, f64) {
    let busy = ticks.user + ticks.nice + ticks.sys;
    (busy, busy + ticks.idle)
}

/// Total and per-core busy percentages between two readings.
pub fn cpu_usage(prev: &[CpuTicks], next: &[CpuTicks]) -> (f64, Vec<f64>) {
    let mut busy_sum = 0.0;
    let mut total_sum = 0.0;
    let cores = next
        .iter()
        .enumerate()
        .map(|(index, ticks)| {
            let Some(before) = prev.get(index) else {
                return 0.0;
            };
            let (busy_before, total_before) = busy_and_total(before);
            let (busy_after, total_after) = busy_and_total(ticks);
            let busy = busy_after - busy_before;
            let total = total_after - total_before;
            busy_sum += busy;
            total_sum += total;
            if total > 0.0 {
                (busy / total) * 100.0
            } else {
                0.0
            }
        })
        .collect();
    let total = if total_sum > 0.0 {
        (busy_sum / total_sum) * 100.0
    } else {
        0.0
    };
    (total, cores)
}

/// Bytes in and out summed over every interface but loopback, each name once.
pub fn net_totals<'a>(interfaces: impl IntoIterator<Item = (&'a str, u64, u64)>) -> (f64, f64) {
    let mut seen = HashSet::new();
    interfaces
        .into_iter()
        .filter(|(name, _, _)| !name.starts_with("lo") && seen.insert(*name))
        .fold((0.0, 0.0), |(inbound, outbound), (_, received, sent)| {
            (inbound + received as f64, outbound + sent as f64)
        })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disks {
    pub main: Option<Volume>,
    pub user: Vec<Volume>,
}

fn is_user_volume(mount: &str) -> bool {
    mount.starts_with("/Volumes/") && mount != "/Volumes/Recovery"
}

/// The main disk and the user's volumes out of `df -kl`'s list.
pub fn pick_disks(all: Vec<Volume>) -> Disks {
    let main = all
        .iter()
        .find(|volume| volume.mount == DATA_VOLUME)
        .or_else(|| all.iter().find(|volume| volume.mount == "/"))
        .cloned();
    let user = all
        .into_iter()
        .filter(|volume| is_user_volume(&volume.mount))
        .collect();
    Disks { main, user }
}

/// `df`'s conversion of file system blocks to `unit`-byte blocks.
fn fsbtoblk(num: i64, block_size: u64, unit: u64) -> i64 {
    if num < 0 {
        0
    } else if block_size != 0 && block_size < unit {
        num / (unit / block_size) as i64
    } else {
        num.wrapping_mul((block_size / unit) as i64)
    }
}

/// What `pmset -g batt` reads from one power source's description.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerSource {
    pub name: Option<String>,
    pub charge: Option<i32>,
    pub capacity: Option<i32>,
    pub is_charging: Option<bool>,
    pub is_charged: bool,
    pub is_finishing_charge: bool,
    pub minutes_to_empty: Option<i32>,
}

/// The first internal battery with a percentage.
pub fn battery_from_sources(sources: &[PowerSource]) -> Option<Battery> {
    sources.iter().find_map(|source| {
        if !source.name.as_deref()?.contains("InternalBattery") {
            return None;
        }
        let capacity = source.capacity.unwrap_or(0);
        let charge = source.charge?;
        if capacity == 0 {
            return None;
        }
        // pmset prints C `int` arithmetic, and the `(\d+)%` match drops a minus sign.
        let percent = charge
            .wrapping_mul(100)
            .wrapping_div(capacity)
            .unsigned_abs();
        let charging =
            source.is_charging == Some(true) && !source.is_finishing_charge && !source.is_charged;
        let minutes_left = source
            .minutes_to_empty
            .filter(|&minutes| minutes > 0 && !charging)
            .map(f64::from);
        Some(Battery {
            percent: f64::from(percent),
            charging,
            minutes_left,
        })
    })
}

/// Swap, battery and volumes change slowly, so they are read every 30 seconds.
pub fn slow_sources_due(last: Option<f64>, now: f64) -> bool {
    last.is_none_or(|at| now - at >= SLOW_SOURCES_EVERY_MS)
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_millis() as f64)
}

/// A send right to the host port, released when dropped.
struct Host(host_t);

impl Host {
    fn new() -> Self {
        // SAFETY: no preconditions; returns a send right we release in `drop`.
        Self(unsafe { mach_host_self() })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: releases the one user reference `mach_host_self` gave us.
        unsafe { mach_port_deallocate(mach_task_self(), self.0) };
    }
}

fn read_cpu_ticks() -> Vec<CpuTicks> {
    let host = Host::new();
    let mut cpus: natural_t = 0;
    let mut info: processor_info_array_t = ptr::null_mut();
    let mut words: mach_msg_type_number_t = 0;
    // SAFETY: the out-pointers are valid for writes; on success the kernel maps `words` integers at
    // `info`, which we own until `mach_vm_deallocate`.
    let result = unsafe {
        host_processor_info(
            host.0,
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut cpus,
            &mut info,
            &mut words,
        )
    };
    if result != KERN_SUCCESS || info.is_null() {
        return Vec::new();
    }
    // SAFETY: as above, `info` points at `words` initialised integers until deallocated below.
    let raw = unsafe { std::slice::from_raw_parts(info, words as usize) };
    let tick =
        |core: &[integer_t; CPU_STATES], state: c_int| f64::from(core[state as usize] as u32);
    let ticks = raw
        .as_chunks::<CPU_STATES>()
        .0
        .iter()
        .take(cpus as usize)
        .map(|core| CpuTicks {
            user: tick(core, CPU_STATE_USER),
            nice: tick(core, CPU_STATE_NICE),
            sys: tick(core, CPU_STATE_SYSTEM),
            idle: tick(core, CPU_STATE_IDLE),
        })
        .collect();
    let bytes = u64::from(words) * size_of::<integer_t>() as u64;
    // SAFETY: frees exactly the region `host_processor_info` handed us; `raw` is not used again.
    unsafe { mach_vm_deallocate(mach_task_self(), info as mach_vm_address_t, bytes) };
    ticks
}

fn read_vm_stats(page_size: u64) -> VmStats {
    let host = Host::new();
    let mut stats = vm_statistics64::default();
    let mut count = HOST_VM_INFO64_COUNT;
    // SAFETY: `stats` has room for `count` integers, and `count` tells the kernel so.
    let result = unsafe {
        host_statistics64(
            host.0,
            libc::HOST_VM_INFO64,
            (&raw mut stats).cast::<integer_t>(),
            &mut count,
        )
    };
    if result != KERN_SUCCESS {
        return VmStats::default();
    }
    VmStats {
        page_size,
        anonymous: stats.internal_page_count.into(),
        purgeable: stats.purgeable_count.into(),
        wired: stats.wire_count.into(),
        compressor: stats.compressor_page_count.into(),
        file_backed: stats.external_page_count.into(),
        swapins: stats.swapins,
        swapouts: stats.swapouts,
    }
}

/// # Safety
///
/// `T` must be plain C data that any bytes of its size make a valid value of.
unsafe fn sysctl_value<T>(name: &CStr) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut size = size_of::<T>();
    // SAFETY: `value` has `size` writable bytes.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    // SAFETY: the kernel wrote all of `T`, and the caller vouches any bytes make a `T`.
    (result == 0 && size == size_of::<T>()).then(|| unsafe { value.assume_init() })
}

fn read_total_memory() -> f64 {
    // SAFETY: `hw.memsize` is a u64.
    unsafe { sysctl_value::<u64>(c"hw.memsize") }.map_or(0.0, |bytes| bytes as f64)
}

fn read_cpu_name() -> Option<String> {
    let name = c"machdep.cpu.brand_string";
    let mut size = 0;
    // SAFETY: a null buffer asks only for the size.
    if unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    let mut bytes = vec![0u8; size];
    // SAFETY: `bytes` has `size` writable bytes.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return None;
    }
    let brand = CStr::from_bytes_until_nul(&bytes).ok()?.to_str().ok()?;
    Some(cpu_model(brand)).filter(|model| !model.is_empty())
}

fn read_load() -> Option<[f64; 3]> {
    let mut load = [0.0; 3];
    // SAFETY: `load` has room for the three averages asked for.
    let filled = unsafe { libc::getloadavg(load.as_mut_ptr(), 3) };
    (filled == 3).then_some(load)
}

fn read_swap() -> Swap {
    // SAFETY: `vm.swapusage` is a `struct xsw_usage` of plain integers.
    unsafe { sysctl_value::<libc::xsw_usage>(c"vm.swapusage") }
        .map_or_else(Swap::default, |usage| {
            swap_from_usage(usage.xsu_total, usage.xsu_used)
        })
}

fn read_pressure() -> Option<Pressure> {
    // SAFETY: the level is a C int.
    unsafe { sysctl_value::<c_int>(c"kern.memorystatus_vm_pressure_level") }
        .and_then(pressure_from_level)
}

/// `os.uptime()`: whole seconds since `kern.boottime`, as libuv counts them.
fn read_uptime() -> f64 {
    // SAFETY: `kern.boottime` is a `struct timeval` of plain integers.
    let Some(boot) = (unsafe { sysctl_value::<libc::timeval>(c"kern.boottime") }) else {
        return 0.0;
    };
    // SAFETY: a null argument asks only for the return value.
    let now = unsafe { libc::time(ptr::null_mut()) };
    (now - boot.tv_sec) as f64
}

/// Each interface's (name, bytes in, bytes out). Read by this process, `NET_RT_IFLIST2` (which
/// `netstat -ib` prints from) has its byte counters cut to 32 bits and rounded to 1 KiB; the
/// interface MIB has the exact figures `netstat` shows.
fn interface_counters(interfaces: &[libc::ifmibdata]) -> Vec<(String, u64, u64)> {
    interfaces
        .iter()
        .map(|interface| {
            let data = interface.ifmd_data;
            (
                String::from_utf8_lossy(&c_bytes(&interface.ifmd_name)).into_owned(),
                data.ifi_ibytes,
                data.ifi_obytes,
            )
        })
        .collect()
}

const LINK_MIB: [c_int; 3] = [libc::CTL_NET, libc::PF_LINK, libc::NETLINK_GENERIC];

fn interface_count() -> Option<usize> {
    let mut mib = [
        LINK_MIB[0],
        LINK_MIB[1],
        LINK_MIB[2],
        libc::IFMIB_SYSTEM,
        libc::IFMIB_IFCOUNT,
    ];
    let mut count: u32 = 0;
    let mut size = size_of::<u32>();
    // SAFETY: `count` has `size` writable bytes.
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            (&raw mut count).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    (result == 0).then_some(count as usize)
}

fn read_interfaces_once() -> Option<Vec<libc::ifmibdata>> {
    // Room for interfaces that appear between the two calls.
    let capacity = interface_count()? + 4;
    // SAFETY: `ifmibdata` is plain C data, for which all-zero bytes are a valid value.
    let mut interfaces = vec![unsafe { std::mem::zeroed::<libc::ifmibdata>() }; capacity];
    let mut mib = [
        LINK_MIB[0],
        LINK_MIB[1],
        LINK_MIB[2],
        libc::IFMIB_IFALLDATA,
        0,
        libc::IFDATA_GENERAL,
    ];
    let mut size = capacity * size_of::<libc::ifmibdata>();
    // SAFETY: `interfaces` has `size` writable bytes, and the kernel writes at most that many.
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            interfaces.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return None;
    }
    interfaces.truncate(size / size_of::<libc::ifmibdata>());
    Some(interfaces)
}

/// Every interface's MIB data; empty, like a failed `netstat`, when it cannot be read.
fn read_interfaces() -> Vec<libc::ifmibdata> {
    read_interfaces_once()
        .or_else(read_interfaces_once)
        .unwrap_or_default()
}

fn read_net_totals() -> (f64, f64) {
    let rows = interface_counters(&read_interfaces());
    net_totals(
        rows.iter()
            .map(|(name, received, sent)| (name.as_str(), *received, *sent)),
    )
}

fn c_bytes(chars: &[c_char]) -> Vec<u8> {
    chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect()
}

fn mounted_file_systems() -> Vec<libc::statfs> {
    // SAFETY: a null buffer asks only for the count.
    let count = unsafe { libc::getfsstat(ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Room for mounts that appear between the two calls.
    let capacity = count + 8;
    // SAFETY: `statfs` is plain C data, for which all-zero bytes are a valid value.
    let mut buffer = vec![unsafe { std::mem::zeroed::<libc::statfs>() }; capacity];
    let bytes = c_int::try_from(capacity * size_of::<libc::statfs>()).unwrap_or(c_int::MAX);
    // SAFETY: `buffer` holds `bytes` bytes of `statfs` slots, and the kernel fills at most that.
    let filled = unsafe { libc::getfsstat(buffer.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    buffer.truncate(usize::try_from(filled).unwrap_or(0));
    buffer
}

/// `ATTR_VOL_SPACEUSED`, which `df` prefers to `f_blocks - f_bfree` for the Used column.
fn space_used(path: &CStr) -> Option<u64> {
    #[repr(C, packed(4))]
    struct SpaceUsed {
        length: u32,
        bytes: u64,
    }
    let mut attributes = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_SPACEUSED,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut reply = SpaceUsed {
        length: 0,
        bytes: 0,
    };
    // SAFETY: both buffers are live and `reply`'s size is passed with it.
    let result = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut attributes).cast(),
            (&raw mut reply).cast(),
            size_of::<SpaceUsed>(),
            0,
        )
    };
    (result == 0).then_some(reply.bytes)
}

/// One volume as `df -kl` lists it, or `None` for a file system without inodes, where `df` prints
/// `-` for the percentage and the list leaves the volume out.
fn df_volume(path: &CStr, mount: String, listed: &libc::statfs) -> Option<Volume> {
    let mut stats = *listed;
    // SAFETY: `path` is NUL-terminated and `stats` is a writable `statfs`.
    if unsafe { libc::statfs(path.as_ptr(), &mut stats) } != 0 {
        stats = *listed;
    }
    if stats.f_files == 0 || stats.f_files < stats.f_ffree {
        return None;
    }
    let block_size = if stats.f_bsize == 0 {
        512
    } else {
        u64::from(stats.f_bsize)
    };
    let used = if stats.f_blocks > stats.f_bfree {
        space_used(path).map_or(stats.f_blocks - stats.f_bfree, |bytes| bytes / block_size)
    } else {
        0
    };
    let bytes = |blocks: u64| fsbtoblk(blocks as i64, block_size, DF_BLOCK) as f64 * 1024.0;
    Some(Volume {
        mount,
        used: bytes(used),
        size: bytes(stats.f_blocks),
        io: None,
    })
}

/// The rows of `df -kl` that `pick_disks` can use, in the order `df` lists them.
fn read_volumes() -> Vec<Volume> {
    mounted_file_systems()
        .iter()
        .filter(|listed| listed.f_flags & libc::MNT_LOCAL as u32 != 0)
        .filter_map(|listed| {
            let bytes = c_bytes(&listed.f_mntonname);
            let mount = String::from_utf8_lossy(&bytes).into_owned();
            if mount != DATA_VOLUME && mount != "/" && !is_user_volume(&mount) {
                return None;
            }
            df_volume(&CString::new(bytes).ok()?, mount, listed)
        })
        .collect()
}

fn cf_key(name: &CStr) -> CFRetained<CFString> {
    CFString::from_str(&name.to_string_lossy())
}

/// `CFNumberGetValue(…, kCFNumberIntType, …)` as pmset calls it, ignoring whether the value was exact.
fn int_value(value: &CFType) -> i32 {
    let Some(number) = value.downcast_ref::<CFNumber>() else {
        return 0;
    };
    let mut int: c_int = 0;
    // SAFETY: `IntType` writes one C int into `int`.
    unsafe { number.value(CFNumberType::IntType, (&raw mut int).cast()) };
    int
}

fn power_source(description: &CFDictionary) -> PowerSource {
    // SAFETY: power source descriptions are keyed by strings, and every value is a CF object.
    let description = unsafe { description.cast_unchecked::<CFString, CFType>() };
    let get = |key: &CStr| description.get(&cf_key(key));
    let flag = |key: &CStr| {
        get(key).map(|value| {
            value
                .downcast_ref::<CFBoolean>()
                .is_some_and(CFBoolean::as_bool)
        })
    };
    PowerSource {
        name: get(kIOPSNameKey)
            .and_then(|value| value.downcast::<CFString>().ok())
            .map(|name| name.to_string()),
        charge: get(kIOPSCurrentCapacityKey).map(|value| int_value(&value)),
        capacity: get(kIOPSMaxCapacityKey).map(|value| int_value(&value)),
        is_charging: flag(kIOPSIsChargingKey),
        is_charged: flag(kIOPSIsChargedKey).unwrap_or(false),
        is_finishing_charge: flag(kIOPSIsFinishingChargeKey).unwrap_or(false),
        minutes_to_empty: get(kIOPSTimeToEmptyKey).map(|value| int_value(&value)),
    }
}

/// The power sources `pmset -g batt` lists, which stops at the first without a description.
fn read_power_sources() -> Vec<PowerSource> {
    let Some(info) = IOPSCopyPowerSourcesInfo() else {
        return Vec::new();
    };
    // SAFETY: `info` is the blob IOPSCopyPowerSourcesList expects.
    let Some(list) = (unsafe { IOPSCopyPowerSourcesList(Some(&info)) }) else {
        return Vec::new();
    };
    // SAFETY: the list holds CF objects (power source handles).
    let list = unsafe { list.cast_unchecked::<CFType>() };
    list.iter()
        .map_while(|source| {
            // SAFETY: `source` comes from the list made from this `info`.
            let description = unsafe { IOPSGetPowerSourceDescription(Some(&info), Some(&source)) }?;
            Some(power_source(&description))
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct NetReading {
    at: f64,
    inbound: f64,
    outbound: f64,
}

#[derive(Clone, Debug)]
struct SlowSources {
    at: f64,
    swap: Swap,
    battery: Option<Battery>,
    disks: Disks,
}

/// Samples the machine for the System tab. CPU percentages cover the time since the previous sample,
/// or since `new()` for the first one.
pub struct SystemSampler {
    read_cpus: fn() -> Vec<CpuTicks>,
    previous_cpus: Vec<CpuTicks>,
    previous_net: Option<NetReading>,
    previous_vm: Option<(VmStats, f64)>,
    gpus: Option<Gpus>,
    gpu_reader: Option<GpuReader>,
    smc: Option<Smc>,
    disk_io: DiskIoReader,
    slow: Option<SlowSources>,
    page_size: u64,
    total_memory: f64,
    cpu_name: Option<String>,
    gpu_cores: Option<u32>,
}

impl Default for SystemSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemSampler {
    pub fn new() -> Self {
        Self::with_cpu_source(read_cpu_ticks)
    }

    fn with_cpu_source(read_cpus: fn() -> Vec<CpuTicks>) -> Self {
        // SAFETY: libSystem sets the kernel page size before any Rust code runs and never changes it.
        // It is the unit of `host_statistics64`'s counts even for a translated x86_64 process.
        let page_size = unsafe { mach2::vm_page_size::vm_kernel_page_size } as u64;
        Self {
            read_cpus,
            previous_cpus: read_cpus(),
            previous_net: None,
            previous_vm: None,
            gpus: Gpus::new().ok(),
            gpu_reader: GpuReader::new(),
            smc: Smc::open(),
            disk_io: DiskIoReader::default(),
            slow: None,
            page_size,
            total_memory: read_total_memory(),
            cpu_name: read_cpu_name(),
            gpu_cores: gpu_cores(),
        }
    }

    /// The first accelerator's "Device Utilization %", as `ioreg`'s output gave it first.
    fn gpu(&mut self) -> Option<f64> {
        let gpus = self.gpus.as_mut()?;
        gpus.refresh(true);
        gpus.iter().find_map(|gpu| gpu.usage()).map(f64::from)
    }

    fn slow_sources(&mut self) -> SlowSources {
        let now = now_ms();
        match &self.slow {
            Some(slow) if !slow_sources_due(Some(slow.at), now) => slow.clone(),
            _ => {
                let slow = SlowSources {
                    swap: read_swap(),
                    battery: battery_from_sources(&read_power_sources()),
                    disks: pick_disks(read_volumes()),
                    at: now_ms(),
                };
                self.slow = Some(slow.clone());
                slow
            }
        }
    }

    pub fn sample(&mut self) -> SystemSample {
        let vm_stats = read_vm_stats(self.page_size);
        let (inbound, outbound) = read_net_totals();
        let gpu = self.gpu();
        let pressure = read_pressure();
        let slow = self.slow_sources();
        let at = now_ms();
        let cpus = (self.read_cpus)();
        let (cpu_total, cpu_cores) = cpu_usage(&self.previous_cpus, &cpus);
        self.previous_cpus = cpus;
        let previous = self.previous_net;
        let seconds = previous.map_or(0.0, |before| (at - before.at) / 1000.0);
        let rate = |now: f64, before: Option<f64>| match before {
            Some(before) if seconds > 0.0 => js_max(0.0, (now - before) / seconds),
            _ => 0.0,
        };
        let net_in = rate(inbound, previous.map(|before| before.inbound));
        let net_out = rate(outbound, previous.map(|before| before.outbound));
        self.previous_net = Some(NetReading {
            at,
            inbound,
            outbound,
        });
        let previous_vm = self.previous_vm.replace((vm_stats, at));
        let swap_rate = previous_vm.map_or(0.0, |(before, then)| {
            swap_rate(&before, &vm_stats, (at - then) / 1000.0)
        });
        let gpu_reading = self
            .gpu_reader
            .as_mut()
            .map(|reader| reader.read(at))
            .unwrap_or_default();
        let Disks { main, user } = slow.disks;
        let mut volumes: Vec<Volume> = main.into_iter().chain(user).collect();
        let mounts: Vec<String> = volumes.iter().map(|volume| volume.mount.clone()).collect();
        let disk_rates = self.disk_io.read(&mounts, at);
        if let Some(rates) = &disk_rates {
            for volume in &mut volumes {
                volume.io = rates.volumes.get(&volume.mount).copied();
            }
        }
        SystemSample {
            at,
            cpu_total,
            cpu_cores,
            memory: Memory {
                swap_used: slow.swap.used,
                swap_total: slow.swap.total,
                ..memory_from_vm_stats(&vm_stats, self.total_memory)
            },
            disk: volumes.first().cloned().unwrap_or(Volume {
                mount: "/".into(),
                used: 0.0,
                size: 0.0,
                io: None,
            }),
            volumes,
            net_in,
            net_out,
            battery: slow.battery,
            gpu,
            pressure,
            uptime: read_uptime(),
            cpu_name: self.cpu_name.clone(),
            load: read_load(),
            fans: self.smc.as_ref().map(Smc::fans).unwrap_or_default(),
            swap_rate,
            gpu_cores: self.gpu_cores,
            gpu_mhz: gpu_reading.mhz,
            gpu_watts: gpu_reading.watts,
            disk_read: disk_rates.as_ref().map(|rates| rates.read),
            disk_write: disk_rates.as_ref().map(|rates| rates.write),
            net_received: inbound,
            net_sent: outbound,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB16: f64 = 17179869184.0;

    fn fixture(name: &str) -> String {
        let path = format!(
            "{}/tests/fixtures/system/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).expect("fixture")
    }

    /// `vm_stat`'s page counts by the names it prints.
    fn vm_stats_from_text(text: &str) -> VmStats {
        let count = |name: &str| {
            text.lines()
                .find_map(|line| {
                    let (label, value) = line.split_once(':')?;
                    (label.trim_matches('"') == name)
                        .then(|| value.trim().trim_end_matches('.').parse().expect("count"))
                })
                .unwrap_or(0)
        };
        let page_size = text
            .split_once("page size of ")
            .and_then(|(_, rest)| rest.split_whitespace().next()?.parse().ok())
            .unwrap_or(4096);
        VmStats {
            page_size,
            anonymous: count("Anonymous pages"),
            purgeable: count("Pages purgeable"),
            wired: count("Pages wired down"),
            compressor: count("Pages occupied by compressor"),
            file_backed: count("File-backed pages"),
            swapins: count("Swapins"),
            swapouts: count("Swapouts"),
        }
    }

    #[test]
    fn memory_matches_vm_stat_fixture() {
        let stats = vm_stats_from_text(&fixture("vm_stat.txt"));
        assert_eq!(
            memory_from_vm_stats(&stats, GIB16),
            Memory {
                total: GIB16,
                app: 3346513920.0,
                wired: 2420244480.0,
                compressed: 7586349056.0,
                cached: 3109519360.0,
                used: 13353107456.0,
                free: 717242368.0,
                swap_used: 0.0,
                swap_total: 0.0,
            }
        );
    }

    #[test]
    fn memory_never_reports_negative_free() {
        let stats = vm_stats_from_text(&fixture("vm_stat.txt"));
        assert_eq!(memory_from_vm_stats(&stats, 1024.0).free, 0.0);
    }

    #[test]
    fn swap_reads_the_megabytes_sysctl_prints() {
        assert!(fixture("swapusage.txt").contains("total = 3072.00M  used = 1971.31M"));
        assert_eq!(
            swap_from_usage(3221225472, 2067068355),
            Swap {
                used: 2067068355.0,
                total: 3221225472.0
            }
        );
        assert_eq!(swap_from_usage(0, 131072).used, js_rounded_megabytes(0.12));
        assert_eq!(
            swap_from_usage(0, 1048576 + 131072).used,
            js_rounded_megabytes(1.12)
        );
    }

    fn js_rounded_megabytes(megabytes: f64) -> f64 {
        crate::core::num::js_round(megabytes * 1048576.0)
    }

    #[test]
    fn pressure_levels_map() {
        assert_eq!(pressure_from_level(1), Some(Pressure::Normal));
        assert_eq!(pressure_from_level(2), Some(Pressure::Warn));
        assert_eq!(pressure_from_level(4), Some(Pressure::Critical));
        assert_eq!(pressure_from_level(0), None);
        assert_eq!(pressure_from_level(3), None);
    }

    fn cpu(user: f64, sys: f64, idle: f64) -> CpuTicks {
        CpuTicks {
            user,
            nice: 0.0,
            sys,
            idle,
        }
    }

    #[test]
    fn cpu_usage_compares_two_readings() {
        let usage = cpu_usage(
            &[cpu(100.0, 100.0, 800.0), cpu(0.0, 0.0, 1000.0)],
            &[cpu(150.0, 150.0, 900.0), cpu(0.0, 0.0, 1200.0)],
        );
        assert_eq!(usage, (25.0, vec![50.0, 0.0]));
        assert_eq!(cpu_usage(&[], &[cpu(1.0, 1.0, 1.0)]), (0.0, vec![0.0]));
    }

    /// `netstat -ib`'s `<Link#` rows as (name, in bytes, out bytes), read from the right, as rows
    /// without a hardware address (lo0) have one column fewer.
    fn link_rows(text: &str) -> Vec<(String, u64, u64)> {
        text.lines()
            .filter(|line| line.contains("<Link#"))
            .map(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                let from_right = |n: usize| fields[fields.len() - n].parse().expect("bytes");
                (
                    fields[0].trim_end_matches('*').to_string(),
                    from_right(5),
                    from_right(2),
                )
            })
            .collect()
    }

    #[test]
    fn net_totals_sum_non_loopback_interfaces() {
        let rows = link_rows(&fixture("netstat.txt"));
        assert_eq!(
            net_totals(rows.iter().map(|(name, i, o)| (name.as_str(), *i, *o))),
            (54522908029.0, 5239082459.0)
        );
    }

    fn interface(name: &str, received: u64, sent: u64) -> libc::ifmibdata {
        // SAFETY: `ifmibdata` is plain C data, for which all-zero bytes are a valid value.
        let mut interface: libc::ifmibdata = unsafe { std::mem::zeroed() };
        for (slot, byte) in interface.ifmd_name.iter_mut().zip(name.bytes()) {
            *slot = byte as c_char;
        }
        interface.ifmd_data.ifi_ibytes = received;
        interface.ifmd_data.ifi_obytes = sent;
        interface
    }

    #[test]
    fn interface_counters_read_names_and_64_bit_byte_counts() {
        assert_eq!(
            interface_counters(&[interface("lo0", 9, 9), interface("en0", 73_596_374_960, 7)]),
            vec![
                ("lo0".to_string(), 9, 9),
                ("en0".to_string(), 73_596_374_960, 7)
            ]
        );
    }

    #[test]
    fn interface_counters_are_read_live() {
        let rows = interface_counters(&read_interfaces());
        assert!(rows.iter().any(|(name, _, _)| name.starts_with("lo")));
    }

    fn volume(mount: &str, used_k: f64, size_k: f64) -> Volume {
        Volume {
            mount: mount.into(),
            used: used_k * 1024.0,
            size: size_k * 1024.0,
            io: None,
        }
    }

    /// `df -kl`'s rows as volumes, the mount being everything from the ninth column on.
    fn df_rows(text: &str) -> Vec<Volume> {
        text.lines()
            .skip(1)
            .map(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                let k = |i: usize| fields[i].parse::<f64>().expect("blocks");
                volume(&fields[8..].join(" "), k(2), k(1))
            })
            .collect()
    }

    #[test]
    fn pick_disks_keeps_the_data_volume_and_user_volumes() {
        let df = df_rows(&fixture("df.txt"));
        assert_eq!(
            pick_disks(df.clone()),
            Disks {
                main: Some(volume("/System/Volumes/Data", 381136980.0, 482797652.0)),
                user: vec![],
            }
        );
        let mut with_usb = df;
        with_usb.push(volume("/Volumes/My Stick", 250.0, 1000.0));
        let mounts: Vec<String> = pick_disks(with_usb)
            .user
            .into_iter()
            .map(|volume| volume.mount)
            .collect();
        assert_eq!(mounts, ["/Volumes/My Stick"]);
        assert_eq!(
            pick_disks(vec![volume("/", 400.0, 1000.0)]),
            Disks {
                main: Some(volume("/", 400.0, 1000.0)),
                user: vec![],
            }
        );
    }

    #[test]
    fn df_block_counts_follow_fsbtoblk() {
        assert_eq!(fsbtoblk(10, 4096, 1024), 40);
        assert_eq!(fsbtoblk(10, 512, 1024), 5);
        assert_eq!(fsbtoblk(-1, 4096, 1024), 0);
    }

    fn source(name: &str, charge: i32, charging: Option<bool>) -> PowerSource {
        PowerSource {
            name: Some(name.into()),
            charge: Some(charge),
            capacity: Some(100),
            is_charging: charging,
            ..PowerSource::default()
        }
    }

    #[test]
    fn battery_reads_the_internal_battery_like_pmset() {
        assert!(
            fixture("pmset.txt").contains("InternalBattery-0 (id=23134307)\t75%; discharging;")
        );
        assert_eq!(
            battery_from_sources(&[source("InternalBattery-0", 75, Some(false))]),
            Some(Battery {
                percent: 75.0,
                charging: false,
                minutes_left: None,
            })
        );
        assert_eq!(
            battery_from_sources(&[source("InternalBattery-0", 84, Some(true))]),
            Some(Battery {
                percent: 84.0,
                charging: true,
                minutes_left: None,
            })
        );
        assert_eq!(battery_from_sources(&[]), None);
        assert_eq!(battery_from_sources(&[source("UPS", 50, Some(true))]), None);
    }

    #[test]
    fn battery_percent_and_state_follow_pmset() {
        let mut odd = source("InternalBattery-0", 2999, Some(true));
        odd.capacity = Some(4000);
        assert_eq!(
            battery_from_sources(&[odd.clone()]).map(|b| b.percent),
            Some(74.0)
        );
        odd.is_finishing_charge = true;
        assert_eq!(
            battery_from_sources(&[odd.clone()]).map(|b| b.charging),
            Some(false)
        );
        odd.is_finishing_charge = false;
        odd.is_charged = true;
        assert_eq!(
            battery_from_sources(&[odd.clone()]).map(|b| b.charging),
            Some(false)
        );
        odd.capacity = Some(0);
        assert_eq!(battery_from_sources(&[odd]), None);
    }

    #[test]
    fn slow_sources_are_read_every_30_seconds() {
        let mut last = None;
        let mut reads = 0;
        for now in [0.0, 2_000.0, 4_000.0, 31_000.0] {
            if slow_sources_due(last, now) {
                reads += 1;
                last = Some(now);
            }
        }
        assert_eq!(reads, 2);
    }

    #[test]
    fn first_sample_diffs_against_construction() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static READS: AtomicU32 = AtomicU32::new(0);
        fn counting_cpus() -> Vec<CpuTicks> {
            let reads = f64::from(READS.fetch_add(1, Ordering::SeqCst));
            vec![cpu(30.0 * reads, 0.0, 70.0 * reads)]
        }
        let mut sampler = SystemSampler::with_cpu_source(counting_cpus);
        assert_eq!(READS.load(Ordering::SeqCst), 1, "baseline read in new()");
        let first = sampler.sample();
        assert_eq!((first.cpu_total, first.cpu_cores), (30.0, vec![30.0]));
    }

    #[test]
    fn sample_has_cores_and_memory() {
        let mut sampler = SystemSampler::new();
        let sample = sampler.sample();
        assert!(!sample.cpu_cores.is_empty());
        assert!(sample.memory.total > 0.0);
        assert!(sample.memory.used > 0.0 && sample.memory.used <= sample.memory.total);
        assert!(sample.uptime > 0.0);
        assert!(sample.disk.size > 0.0);
        assert_eq!(sample.volumes.first(), Some(&sample.disk));
        assert!(
            sample
                .cpu_cores
                .iter()
                .all(|core| (0.0..=100.0).contains(core))
        );
        assert_eq!(sample.net_in, 0.0, "no rate before a second reading");
        let second = sampler.sample();
        assert!(second.net_in >= 0.0 && second.net_out >= 0.0);
    }

    #[test]
    fn the_cpu_model_drops_the_vendor_prefix() {
        assert_eq!(cpu_model("Apple M3 Pro"), "M3 Pro");
        assert_eq!(cpu_model("Apple M4"), "M4");
        assert_eq!(
            cpu_model("  Intel(R) Core(TM) i9-9880H CPU @ 2.30GHz "),
            "Intel(R) Core(TM) i9-9880H CPU @ 2.30GHz"
        );
    }

    #[test]
    fn a_discharging_battery_says_how_long_it_has_left() {
        let mut draining = source("InternalBattery-0", 84, Some(false));
        draining.minutes_to_empty = Some(190);
        let minutes = |source: &PowerSource| {
            battery_from_sources(std::slice::from_ref(source)).and_then(|b| b.minutes_left)
        };
        assert_eq!(minutes(&draining), Some(190.0));
        draining.minutes_to_empty = Some(-1);
        assert_eq!(minutes(&draining), None, "still estimating");
        let mut charging = source("InternalBattery-0", 84, Some(true));
        charging.minutes_to_empty = Some(190);
        assert_eq!(minutes(&charging), None);
    }

    #[test]
    fn the_swap_rate_counts_swapins_and_swapouts_a_second() {
        let before = VmStats {
            swapins: 10,
            swapouts: 4,
            ..VmStats::default()
        };
        let after = VmStats {
            swapins: 20,
            swapouts: 10,
            ..VmStats::default()
        };
        assert_eq!(swap_rate(&before, &after, 2.0), 8.0);
        assert_eq!(swap_rate(&after, &before, 2.0), 0.0);
        assert_eq!(swap_rate(&before, &after, 0.0), 0.0);
    }

    #[test]
    fn a_sample_has_the_load_the_model_and_totals_since_boot() {
        let mut sampler = SystemSampler::new();
        let first = sampler.sample();
        let load = first.load.expect("load averages");
        assert!(load.iter().all(|&value| value >= 0.0));
        assert!(
            first
                .cpu_name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
        );
        assert!(first.net_received >= 0.0 && first.net_sent >= 0.0);
        assert_eq!(first.disk_read, None, "no rate before a second reading");
        if cfg!(target_arch = "aarch64") {
            assert!(first.gpu_cores.is_some_and(|cores| cores > 0));
        }
        let second = sampler.sample();
        assert!(second.disk_read.is_some_and(|rate| rate >= 0.0));
        assert!(second.volumes[0].io.is_some_and(|rate| rate >= 0.0));
        assert_eq!(second.volumes.first(), Some(&second.disk));
        assert!(second.swap_rate >= 0.0);
    }

    #[test]
    fn the_sampler_moves_to_a_collector_thread() {
        fn sendable<T: Send>() {}
        sendable::<SystemSampler>();
    }
}
