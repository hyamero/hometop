//! What the Windows readers make of the numbers Win32 gives, kept apart from the calls so the
//! Unix test runs check it too.

use std::collections::HashMap;

use super::{CpuTicks, Disks, GpuUsage, Swap, net_totals};
use crate::state::{Battery, GpuLoad, Memory, Volume};

/// One logical processor's times in 100 ns units, as `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION`
/// reports them.
pub struct PerfRow {
    pub idle: i64,
    pub kernel: i64,
    pub user: i64,
}

/// Windows counts idle time inside kernel time, so system is what kernel has beyond idle.
pub fn cpu_ticks(rows: &[PerfRow]) -> Vec<CpuTicks> {
    rows.iter()
        .map(|row| CpuTicks {
            user: row.user as f64,
            nice: 0.0,
            sys: (row.kernel - row.idle).max(0) as f64,
            idle: row.idle as f64,
        })
        .collect()
}

/// `GetPerformanceInfo`'s counts, which are in pages.
pub struct PerfInfo {
    pub page_size: u64,
    pub physical_total: u64,
    pub physical_available: u64,
    pub system_cache: u64,
    pub kernel_nonpaged: u64,
    pub commit_total: u64,
    pub commit_limit: u64,
}

/// Windows has no wired or compressed split to read, so kernel non-paged memory stands for wired
/// and the system cache, clamped to what is available, for cached.
pub fn memory(info: &PerfInfo) -> (Memory, Swap) {
    let bytes = |pages: u64| pages.saturating_mul(info.page_size);
    let total = bytes(info.physical_total);
    let available = bytes(info.physical_available).min(total);
    let used = total - available;
    let wired = bytes(info.kernel_nonpaged);
    let cached = bytes(info.system_cache).min(available);
    let memory = Memory {
        total: total as f64,
        used: used as f64,
        app: used.saturating_sub(wired) as f64,
        wired: wired as f64,
        compressed: 0.0,
        cached: cached as f64,
        free: (total - used).saturating_sub(cached) as f64,
        swap_used: 0.0,
        swap_total: 0.0,
    };
    let swap_total = bytes(info.commit_limit.saturating_sub(info.physical_total));
    let swap_used = bytes(info.commit_total.saturating_sub(info.physical_total)).min(swap_total);
    let swap = Swap {
        used: swap_used as f64,
        total: swap_total as f64,
    };
    let memory = Memory {
        swap_used: swap.used,
        swap_total: swap.total,
        ..memory
    };
    (memory, swap)
}

/// One row of `GetIfTable2`.
pub struct IfRow {
    pub luid: u64,
    pub hardware: bool,
    pub up: bool,
    pub received: u64,
    pub sent: u64,
}

/// Only physical adapters that are connected count, so virtual switches, WSL and VPN adapters
/// don't add the traffic that already crosses a physical one.
pub fn net_rows(rows: &[IfRow]) -> (f64, f64) {
    let keyed: Vec<_> = rows
        .iter()
        .filter(|row| row.hardware && row.up)
        .map(|row| (row.luid.to_string(), row.received, row.sent))
        .collect();
    net_totals(
        keyed
            .iter()
            .map(|(key, received, sent)| (key.as_str(), *received, *sent)),
    )
}

pub fn cpu_name(raw: &str) -> Option<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Other,
}

/// A logical drive, with its size and free bytes when it has media to ask.
pub struct Drive {
    pub root: String,
    pub kind: DriveKind,
    pub space: Option<(u64, u64)>,
}

/// The system drive is the main disk; other fixed and removable drives with media are user
/// volumes, in the order given.
pub fn pick_drives(drives: &[Drive], system: &str) -> Disks {
    let volume = |drive: &Drive| {
        let (size, free) = drive.space?;
        (drive.kind != DriveKind::Other).then(|| Volume {
            mount: drive.root.clone(),
            used: size.saturating_sub(free) as f64,
            size: size as f64,
            io: None,
        })
    };
    let (system_drives, others): (Vec<_>, Vec<_>) = drives
        .iter()
        .partition(|drive| drive.root.eq_ignore_ascii_case(system));
    Disks {
        main: system_drives.into_iter().find_map(volume),
        user: others.into_iter().filter_map(volume).collect(),
    }
}

/// A display adapter Windows names, with the LUID its `GPU Engine` counter instances carry.
pub struct Adapter {
    pub luid: u64,
    pub name: String,
}

/// `GPU Engine` counter instances, named like
/// `pid_1234_luid_0x00000000_0x0000D1A2_phys_0_eng_3_engtype_3D`, with their utilization. Each
/// instance is one process's share of one engine, so a GPU's load is its busiest engine summed over
/// that engine's processes: Task Manager's figure. The machine's load is its busiest GPU's, and each
/// named adapter that has engines gets its own load, in the order given.
pub fn gpu_usage(instances: &[(String, f64)], adapters: &[Adapter]) -> GpuUsage {
    let mut engines: HashMap<&str, (u64, f64)> = HashMap::new();
    for (name, percent) in instances {
        let Some((_, engine)) = name.split_once("_luid_") else {
            continue;
        };
        let Some(luid) = engine_luid(engine) else {
            continue;
        };
        let share = if percent.is_finite() {
            percent.max(0.0)
        } else {
            0.0
        };
        engines.entry(engine).or_insert((luid, 0.0)).1 += share;
    }
    let mut loads: HashMap<u64, f64> = HashMap::new();
    for (luid, load) in engines.into_values() {
        let busiest = loads.entry(luid).or_default();
        *busiest = busiest.max(load.min(100.0));
    }
    GpuUsage {
        busiest: loads.values().copied().reduce(f64::max),
        each: adapters
            .iter()
            .filter_map(|adapter| {
                loads.get(&adapter.luid).map(|&load| GpuLoad {
                    name: short_gpu_name(&adapter.name),
                    load,
                })
            })
            .collect(),
    }
}

/// The LUID at the start of an instance name's `0x<high>_0x<low>_phys_...` tail.
fn engine_luid(engine: &str) -> Option<u64> {
    let mut parts = engine.split('_');
    let mut half = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    let (high, low) = (half()?, half()?);
    Some(u64::from(high) << 32 | u64::from(low))
}

const GPU_NAME_NOISE: [&str; 4] = ["NVIDIA", "AMD", "Intel", "GeForce"];

/// An adapter's name without trademark marks or the vendor words every model repeats, so
/// "NVIDIA GeForce RTX 5060 Ti" reads "RTX 5060 Ti".
pub fn short_gpu_name(name: &str) -> String {
    let unmarked = ["(TM)", "(tm)", "(R)", "(r)", "™", "®"]
        .iter()
        .fold(name.to_string(), |text, mark| text.replace(mark, " "));
    let words: Vec<&str> = unmarked.split_whitespace().collect();
    let kept: Vec<&str> = words
        .iter()
        .copied()
        .filter(|word| !GPU_NAME_NOISE.contains(word))
        .collect();
    if kept.is_empty() { words } else { kept }.join(" ")
}

/// `SYSTEM_POWER_STATUS` flag bit for a charging battery.
const BATTERY_CHARGING: u8 = 8;
const BATTERY_ABSENT: u8 = 128;
const UNKNOWN: u8 = 255;

/// The fields of `SYSTEM_POWER_STATUS`; 255 and `u32::MAX` mean unknown.
pub fn battery(ac_line: u8, flag: u8, percent: u8, seconds: u32) -> Option<Battery> {
    if flag == UNKNOWN || flag & BATTERY_ABSENT != 0 || percent > 100 {
        return None;
    }
    let charging = flag & BATTERY_CHARGING != 0;
    let on_ac = ac_line == 1;
    let minutes_left =
        (!charging && !on_ac && seconds != u32::MAX).then(|| (f64::from(seconds) / 60.0).floor());
    Some(Battery {
        percent: f64::from(percent),
        charging,
        minutes_left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_time_is_kernel_time_beyond_idle() {
        let rows = [PerfRow {
            idle: 300,
            kernel: 500,
            user: 100,
        }];
        assert_eq!(
            cpu_ticks(&rows),
            vec![CpuTicks {
                user: 100.0,
                nice: 0.0,
                sys: 200.0,
                idle: 300.0
            }]
        );
    }

    #[test]
    fn kernel_time_below_idle_leaves_no_system_time() {
        let rows = [PerfRow {
            idle: 500,
            kernel: 300,
            user: 100,
        }];
        assert_eq!(cpu_ticks(&rows)[0].sys, 0.0);
    }

    fn if_row(luid: u64, hardware: bool, up: bool, received: u64, sent: u64) -> IfRow {
        IfRow {
            luid,
            hardware,
            up,
            received,
            sent,
        }
    }

    #[test]
    fn network_counts_only_connected_physical_adapters() {
        let rows = [
            if_row(1, true, true, 100, 10),
            if_row(2, true, false, 5, 5),
            if_row(3, false, true, 1000, 1000),
        ];
        assert_eq!(net_rows(&rows), (100.0, 10.0));
    }

    #[test]
    fn network_counts_a_repeated_luid_once() {
        let rows = [
            if_row(1, true, true, 100, 10),
            if_row(1, true, true, 100, 10),
        ];
        assert_eq!(net_rows(&rows), (100.0, 10.0));
    }

    fn info(commit_total: u64, system_cache: u64) -> PerfInfo {
        PerfInfo {
            page_size: 4096,
            physical_total: 1000,
            physical_available: 400,
            system_cache,
            kernel_nonpaged: 50,
            commit_total,
            commit_limit: 1500,
        }
    }

    #[test]
    fn memory_splits_into_the_views_categories() {
        let (memory, swap) = memory(&info(1200, 300));
        assert_eq!(
            memory,
            Memory {
                total: 4_096_000.0,
                used: 2_457_600.0,
                app: 2_252_800.0,
                wired: 204_800.0,
                compressed: 0.0,
                cached: 1_228_800.0,
                free: 409_600.0,
                swap_used: 819_200.0,
                swap_total: 2_048_000.0,
            }
        );
        assert_eq!(
            swap,
            Swap {
                used: 819_200.0,
                total: 2_048_000.0
            }
        );
    }

    #[test]
    fn a_commit_below_physical_uses_no_page_file_and_the_cache_stays_within_available() {
        let (memory, swap) = memory(&info(800, 900));
        assert_eq!(swap.used, 0.0);
        assert_eq!(memory.cached, 1_638_400.0);
        assert_eq!(memory.free, 0.0);
    }

    #[test]
    fn the_cpu_name_is_trimmed_and_its_space_runs_collapsed() {
        assert_eq!(
            cpu_name("  Intel(R) Core(TM)   i7-1185G7 @ 3.00GHz ").as_deref(),
            Some("Intel(R) Core(TM) i7-1185G7 @ 3.00GHz")
        );
        assert_eq!(cpu_name("   "), None);
    }

    fn drive(root: &str, kind: DriveKind, space: Option<(u64, u64)>) -> Drive {
        Drive {
            root: root.to_string(),
            kind,
            space,
        }
    }

    #[test]
    fn the_system_drive_is_main_and_other_drives_with_media_are_user_volumes() {
        let drives = [
            drive("C:", DriveKind::Fixed, Some((100, 40))),
            drive("D:", DriveKind::Fixed, Some((50, 50))),
            drive("E:", DriveKind::Removable, None),
            drive("Z:", DriveKind::Other, Some((10, 5))),
        ];
        let disks = pick_drives(&drives, "c:");
        let volume = |mount: &str, used, size| Volume {
            mount: mount.to_string(),
            used,
            size,
            io: None,
        };
        assert_eq!(disks.main, Some(volume("C:", 60.0, 100.0)));
        assert_eq!(disks.user, vec![volume("D:", 0.0, 50.0)]);
    }

    #[test]
    fn no_battery_or_an_unknown_reading_is_none() {
        assert_eq!(battery(1, 128, 100, u32::MAX), None);
        assert_eq!(battery(0, 255, 80, 5400), None);
        assert_eq!(battery(0, 1, 255, 5400), None);
    }

    #[test]
    fn a_discharging_battery_reports_minutes_left() {
        assert_eq!(
            battery(0, 1, 80, 5400),
            Some(Battery {
                percent: 80.0,
                charging: false,
                minutes_left: Some(90.0)
            })
        );
        assert_eq!(
            battery(0, 1, 80, 5376).and_then(|battery| battery.minutes_left),
            Some(89.0)
        );
    }

    #[test]
    fn a_charging_battery_has_no_minutes_left() {
        assert_eq!(
            battery(1, 8, 50, u32::MAX),
            Some(Battery {
                percent: 50.0,
                charging: true,
                minutes_left: None
            })
        );
    }

    #[test]
    fn a_full_battery_on_ac_is_not_charging() {
        assert_eq!(
            battery(1, 0, 100, u32::MAX),
            Some(Battery {
                percent: 100.0,
                charging: false,
                minutes_left: None
            })
        );
    }

    /// Every `SYSTEM_POWER_STATUS` the three byte fields can hold, with the seconds left at each
    /// boundary that matters: none, under a minute, a whole minute, and unknown.
    #[test]
    fn every_power_status_reads_as_its_flags_say() {
        let seconds = [0, 59, 60, 3599, u32::MAX - 1, u32::MAX];
        std::thread::scope(|scope| {
            for ac_line in 0..=u8::MAX {
                scope.spawn(move || {
                    for flag in 0..=u8::MAX {
                        for percent in 0..=u8::MAX {
                            for seconds in seconds {
                                let read = battery(ac_line, flag, percent, seconds);
                                let known = flag != 255 && flag & 128 == 0 && percent <= 100;
                                assert_eq!(read.is_some(), known, "{ac_line} {flag} {percent}");
                                let Some(read) = read else { continue };
                                let charging = flag & 8 != 0;
                                let draining = !charging && ac_line != 1 && seconds != u32::MAX;
                                assert_eq!(read.percent, f64::from(percent));
                                assert_eq!(read.charging, charging);
                                assert_eq!(
                                    read.minutes_left,
                                    draining.then_some(f64::from(seconds / 60))
                                );
                            }
                        }
                    }
                });
            }
        });
    }

    const RADEON: u64 = 0xD1A2;
    const GEFORCE: u64 = 0x1_0000_E3F4;

    fn engine(pid: u32, luid: u64, eng: u32, kind: &str, percent: f64) -> (String, f64) {
        let (high, low) = (luid >> 32, luid & 0xFFFF_FFFF);
        (
            format!("pid_{pid}_luid_0x{high:08X}_0x{low:08x}_phys_0_eng_{eng}_engtype_{kind}"),
            percent,
        )
    }

    fn adapters() -> Vec<Adapter> {
        vec![
            Adapter {
                luid: RADEON,
                name: "AMD Radeon(TM) Graphics".to_string(),
            },
            Adapter {
                luid: 0x77,
                name: "Meta Virtual Monitor".to_string(),
            },
            Adapter {
                luid: GEFORCE,
                name: "NVIDIA GeForce RTX 5060 Ti".to_string(),
            },
        ]
    }

    fn gpu(name: &str, load: f64) -> GpuLoad {
        GpuLoad {
            name: name.to_string(),
            load,
        }
    }

    #[test]
    fn each_gpu_is_its_busiest_engine_summed_over_its_processes() {
        let engines = [
            engine(10, RADEON, 0, "3D", 12.0),
            engine(11, RADEON, 0, "3D", 9.0),
            engine(10, RADEON, 3, "VideoDecode", 15.0),
            engine(12, GEFORCE, 0, "3D", 18.0),
            engine(12, GEFORCE, 1, "Copy", 4.0),
        ];
        let usage = gpu_usage(&engines, &adapters());
        assert_eq!(usage.busiest, Some(21.0));
        assert_eq!(
            usage.each,
            [gpu("Radeon Graphics", 21.0), gpu("RTX 5060 Ti", 18.0)]
        );
    }

    #[test]
    fn an_adapter_windows_does_not_name_still_counts_toward_the_busiest() {
        let engines = [
            engine(1, RADEON, 0, "3D", 5.0),
            engine(2, 0x99, 0, "3D", 40.0),
        ];
        let usage = gpu_usage(&engines, &adapters());
        assert_eq!(usage.busiest, Some(40.0));
        assert_eq!(usage.each, [gpu("Radeon Graphics", 5.0)]);
        assert!(gpu_usage(&engines, &[]).each.is_empty());
    }

    #[test]
    fn gpu_usage_is_none_without_engines_and_zero_when_they_idle() {
        assert_eq!(gpu_usage(&[], &adapters()), GpuUsage::default());
        let odd = [
            ("_Total".to_string(), 50.0),
            ("pid_1_luid_zz_0x1_phys_0".to_string(), 50.0),
        ];
        assert_eq!(gpu_usage(&odd, &adapters()), GpuUsage::default());
        let idle = [engine(4, RADEON, 0, "3D", 0.0)];
        assert_eq!(gpu_usage(&idle, &[]).busiest, Some(0.0));
    }

    #[test]
    fn gpu_usage_stays_within_a_percentage() {
        let over = [
            engine(1, RADEON, 0, "3D", 70.0),
            engine(2, RADEON, 0, "3D", 45.0),
        ];
        assert_eq!(gpu_usage(&over, &[]).busiest, Some(100.0));
        let odd = [
            engine(1, RADEON, 0, "3D", -3.0),
            engine(2, RADEON, 1, "3D", f64::NAN),
        ];
        assert_eq!(gpu_usage(&odd, &[]).busiest, Some(0.0));
    }

    #[test]
    fn gpu_names_drop_trademarks_and_vendor_words() {
        for (raw, short) in [
            ("NVIDIA GeForce RTX 5060 Ti", "RTX 5060 Ti"),
            ("AMD Radeon(TM) Graphics", "Radeon Graphics"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770 Graphics"),
            ("Intel(R) UHD Graphics 770", "UHD Graphics 770"),
            ("NVIDIA", "NVIDIA"),
            (
                "  Microsoft   Basic Render Driver ",
                "Microsoft Basic Render Driver",
            ),
        ] {
            assert_eq!(short_gpu_name(raw), short, "{raw}");
        }
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn page_counts(
            pages: impl Strategy<Value = u64> + Clone,
        ) -> impl Strategy<Value = (u64, [u64; 6])> {
            (
                prop::sample::select(vec![4096u64, 16_384, 65_536]),
                [
                    pages.clone(),
                    pages.clone(),
                    pages.clone(),
                    pages.clone(),
                    pages.clone(),
                    pages,
                ],
            )
        }

        fn perf_info((page_size, pages): (u64, [u64; 6])) -> PerfInfo {
            let [
                physical_total,
                physical_available,
                system_cache,
                kernel_nonpaged,
                commit_total,
                commit_limit,
            ] = pages;
            PerfInfo {
                page_size,
                physical_total,
                physical_available,
                system_cache,
                kernel_nonpaged,
                commit_total,
                commit_limit,
            }
        }

        proptest! {
            #[test]
            fn memory_splits_into_used_cached_and_free_and_swap_never_exceeds_its_total(
                counts in page_counts(0u64..1 << 36),
            ) {
                let (memory, swap) = memory(&perf_info(counts));
                prop_assert_eq!(memory.used + memory.cached + memory.free, memory.total);
                prop_assert!(memory.app <= memory.used && memory.used <= memory.total);
                prop_assert!(swap.used <= swap.total);
                prop_assert_eq!((memory.swap_used, memory.swap_total), (swap.used, swap.total));
            }

            #[test]
            fn memory_never_overflows_whatever_windows_answers(counts in page_counts(any::<u64>())) {
                let (memory, swap) = memory(&perf_info(counts));
                prop_assert!(memory.used <= memory.total && swap.used <= swap.total);
            }

            #[test]
            fn the_system_drive_is_the_main_volume_and_the_rest_keep_their_order(
                drives in prop::collection::vec(
                    (
                        prop::sample::select(vec!["C:\\", "c:\\", "D:\\", "E:\\"]),
                        prop::sample::select(vec![DriveKind::Fixed, DriveKind::Removable, DriveKind::Other]),
                        prop::option::of((0u64..1000, 0u64..1000)),
                    ),
                    0..6,
                ),
            ) {
                let drives: Vec<Drive> = drives
                    .into_iter()
                    .map(|(root, kind, space)| Drive { root: root.to_string(), kind, space })
                    .collect();
                let disks = pick_drives(&drives, "C:\\");
                let counted = |drive: &&Drive| drive.space.is_some() && drive.kind != DriveKind::Other;
                let is_system = |drive: &&Drive| drive.root.eq_ignore_ascii_case("C:\\");
                let main = drives.iter().filter(is_system).find(counted);
                prop_assert_eq!(disks.main.as_ref().map(|volume| &volume.mount), main.map(|drive| &drive.root));
                let user: Vec<&String> = drives.iter().filter(|drive| !is_system(drive)).filter(counted).map(|drive| &drive.root).collect();
                prop_assert_eq!(disks.user.iter().map(|volume| &volume.mount).collect::<Vec<_>>(), user);
                for volume in disks.main.iter().chain(&disks.user) {
                    prop_assert!(volume.used <= volume.size);
                }
            }

            #[test]
            fn gpu_usage_is_a_percentage_no_lower_than_any_one_share(
                shares in prop::collection::vec((0u64..3, 0u8..4, any::<f64>()), 0..12),
            ) {
                let instances: Vec<(String, f64)> = shares
                    .iter()
                    .enumerate()
                    .map(|(pid, (luid, eng, percent))| engine(pid as u32, *luid, u32::from(*eng), "3D", *percent))
                    .collect();
                let named: Vec<Adapter> = (0..3)
                    .map(|luid| Adapter { luid, name: format!("GPU {luid}") })
                    .collect();
                let usage = gpu_usage(&instances, &named);
                prop_assert_eq!(usage.busiest.is_some(), !instances.is_empty());
                let busiest = usage.busiest.unwrap_or(0.0);
                prop_assert!((0.0..=100.0).contains(&busiest), "{}", busiest);
                for (_, _, percent) in &shares {
                    if percent.is_finite() {
                        prop_assert!(busiest >= percent.clamp(0.0, 100.0));
                    }
                }
                prop_assert!(usage.each.iter().all(|gpu| gpu.load <= busiest));
                prop_assert!(usage.each.iter().any(|gpu| gpu.load == busiest) || instances.is_empty());
            }
        }
    }
}
