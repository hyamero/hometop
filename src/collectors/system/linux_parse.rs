//! What the Linux readers make of `/proc` text, kept apart from the file reads so the Mac test
//! run checks it too.

use std::collections::HashSet;
use std::path::Path;

use super::{CpuTicks, Swap};
use crate::collectors::disk_io::Counters;
use crate::core::num::js_max;
use crate::state::{Battery, Memory};

const KIB: f64 = 1024.0;

/// A `/proc/meminfo` row in bytes; a row the kernel doesn't have reads as zero.
fn meminfo_bytes(meminfo: &str, key: &str) -> f64 {
    meminfo
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name == key).then(|| value.split_whitespace().next()?.parse::<f64>().ok())?
        })
        .map_or(0.0, |kib| kib * KIB)
}

/// `/proc/meminfo` in the categories the Mac's memory split uses: used is what isn't available,
/// wired is the kernel's own unreclaimable memory, compressed is zswap's pool, and cached is what
/// the kernel can reclaim. Swap is filled in by the caller, as on the Mac.
pub fn memory(meminfo: &str) -> (Memory, Swap) {
    let bytes = |key| meminfo_bytes(meminfo, key);
    let total = bytes("MemTotal");
    let available = bytes("MemAvailable");
    let free = bytes("MemFree");
    let used = js_max(0.0, total - available);
    let wired = bytes("SUnreclaim") + bytes("KernelStack") + bytes("PageTables");
    let compressed = bytes("Zswap");
    let memory = Memory {
        total,
        used,
        app: js_max(0.0, used - wired - compressed),
        wired,
        compressed,
        cached: js_max(0.0, available - free),
        free,
        swap_used: 0.0,
        swap_total: 0.0,
    };
    let swap_total = bytes("SwapTotal");
    let swap = Swap {
        used: js_max(0.0, swap_total - bytes("SwapFree")),
        total: swap_total,
    };
    (memory, swap)
}

/// Pages swapped in and out since boot, from `/proc/vmstat`.
pub fn swap_pages(vmstat: &str) -> u64 {
    vmstat
        .lines()
        .filter_map(|line| {
            let (name, count) = line.split_once(' ')?;
            matches!(name, "pswpin" | "pswpout").then(|| count.trim().parse::<u64>().ok())?
        })
        .sum()
}

/// Each `cpuN` line of `/proc/stat`. Idle counts iowait, and system counts the interrupt and steal
/// time that `os.cpus()` has no column for on macOS.
pub fn cpu_ticks(stat: &str) -> Vec<CpuTicks> {
    stat.lines()
        .filter(|line| {
            line.strip_prefix("cpu")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .map(|line| {
            let counts: Vec<f64> = line
                .split_whitespace()
                .skip(1)
                .map(|count| count.parse().unwrap_or(0.0))
                .collect();
            let count = |index: usize| counts.get(index).copied().unwrap_or(0.0);
            CpuTicks {
                user: count(0),
                nice: count(1),
                sys: count(2) + count(5) + count(6) + count(7),
                idle: count(3) + count(4),
            }
        })
        .collect()
}

/// `/proc/cpuinfo`'s first `model name`; arm kernels usually give none.
pub fn cpu_name(cpuinfo: &str) -> Option<String> {
    cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "model name" && !value.trim().is_empty()).then(|| value.trim().to_string())
    })
}

/// Seconds since boot, the first figure in `/proc/uptime`.
pub fn uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// `/proc/net/dev` rows as (interface, bytes received, bytes sent).
pub fn net_dev(text: &str) -> Vec<(String, u64, u64)> {
    text.lines()
        .filter_map(|line| {
            let (name, counts) = line.split_once(':')?;
            let counts: Vec<u64> = counts
                .split_whitespace()
                .map(|count| count.parse().ok())
                .collect::<Option<_>>()?;
            Some((name.trim().to_string(), *counts.first()?, *counts.get(8)?))
        })
        .collect()
}

/// Interfaces backed by hardware: virtual ones (bridges, veths, tunnels) have no `device` link,
/// and counting them would count the same traffic twice.
pub fn physical_interfaces(sys_class_net: &Path) -> HashSet<String> {
    std::fs::read_dir(sys_class_net)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("device").exists())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// A `/proc/mounts` field with its `\\NNN` octal escapes (space, tab, newline, backslash) decoded.
fn unescape_mount_field(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 4)
            .filter(|_| bytes[index] == b'\\')
            .and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                index += 4;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `/proc/mounts` as (source, mount point) pairs, leaving out squashfs images (snaps, live
/// media), which are read-only and always full.
pub fn mounts(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let source = fields.next()?;
            let mount = fields.next()?;
            let kind = fields.next()?;
            (kind != "squashfs")
                .then(|| (unescape_mount_field(source), unescape_mount_field(mount)))
        })
        .collect()
}

/// The device mounted at `mount`: the last line naming it, as a later mount hides an earlier one.
pub fn source_of<'a>(mounts: &'a [(String, String)], mount: &str) -> Option<&'a str> {
    mounts
        .iter()
        .rev()
        .find(|(_, at)| at == mount)
        .map(|(source, _)| source.as_str())
}

fn is_system_mount(mount: &str) -> bool {
    mount == "/boot" || mount.starts_with("/boot/") || mount == "/efi"
}

/// The mount points worth a row: one per block device, `/` first whatever it is mounted from
/// (a ZFS pool, a container's overlay), leaving out boot partitions. Only the last line at a
/// mount point is what it shows; older kernels list the boot `rootfs` before the root.
pub fn pick_mounts(mounts: &[(String, String)]) -> Vec<String> {
    let real: Vec<&(String, String)> = mounts
        .iter()
        .filter(|(source, mount)| {
            let shown = source_of(mounts, mount) == Some(source.as_str());
            shown && (mount == "/" || source.starts_with("/dev/")) && !is_system_mount(mount)
        })
        .collect();
    let mut seen = HashSet::new();
    let mut picked: Vec<String> = real
        .iter()
        .filter_map(|(source, mount)| {
            let mounts_root = real.iter().any(|(other, at)| other == source && at == "/");
            let chosen = if mounts_root { "/" } else { mount.as_str() };
            seen.insert(source.as_str()).then(|| chosen.to_string())
        })
        .collect();
    picked.sort_by_key(|mount| mount != "/");
    picked
}

/// Bytes read and written since boot, from a `/sys/block/<dev>/stat` line, which counts 512-byte
/// sectors whatever the disk's own sector size.
pub fn disk_stat(text: &str) -> Option<Counters> {
    let fields: Vec<u64> = text
        .split_whitespace()
        .map(|field| field.parse().ok())
        .collect::<Option<_>>()?;
    Some(Counters {
        read: fields.get(2)?.checked_mul(512)?,
        written: fields.get(6)?.checked_mul(512)?,
    })
}

/// One `/sys/class/power_supply` entry, each file optional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerSupply {
    pub kind: String,
    pub scope: Option<String>,
    pub capacity: Option<f64>,
    pub status: Option<String>,
    pub energy_now: Option<f64>,
    pub power_now: Option<f64>,
    pub charge_now: Option<f64>,
    pub current_now: Option<f64>,
    /// Tenths of a degree Celsius.
    pub temp: Option<f64>,
}

pub fn read_power_supplies(dir: &Path) -> Vec<PowerSupply> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    entries
        .iter()
        .map(|supply| {
            let text = |file: &str| {
                std::fs::read_to_string(supply.join(file))
                    .ok()
                    .map(|text| text.trim().to_string())
            };
            let number = |file: &str| text(file)?.parse().ok();
            PowerSupply {
                kind: text("type").unwrap_or_default(),
                scope: text("scope"),
                capacity: number("capacity"),
                status: text("status"),
                energy_now: number("energy_now"),
                power_now: number("power_now"),
                charge_now: number("charge_now"),
                current_now: number("current_now"),
                temp: number("temp"),
            }
        })
        .collect()
}

/// The machine's own battery: peripherals report theirs with `scope=Device`.
pub fn system_battery(supplies: &[PowerSupply]) -> Option<&PowerSupply> {
    supplies
        .iter()
        .find(|supply| supply.kind == "Battery" && supply.scope.as_deref() != Some("Device"))
}

/// Some batteries give energy and power, others charge and current; either pair gives the time
/// left.
pub fn battery_from_supplies(supplies: &[PowerSupply]) -> Option<Battery> {
    system_battery(supplies).and_then(|supply| {
        let percent = supply.capacity?;
        let status = supply.status.as_deref();
        let left = supply
            .energy_now
            .zip(supply.power_now)
            .or(supply.charge_now.zip(supply.current_now));
        let minutes_left = left
            .map(|(stored, rate)| (stored, rate.abs()))
            .filter(|&(_, rate)| rate > 0.0 && status == Some("Discharging"))
            .map(|(stored, rate)| (stored / rate * 60.0).floor());
        Some(Battery {
            percent,
            charging: status == Some("Charging"),
            minutes_left,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_lines_become_ticks_with_iowait_idle_and_interrupts_system() {
        let stat = "cpu  200 10 100 1600 40 6 4 2 0 0\ncpu0 100 5 50 800 20 3 2 1 0 0\ncpu1 100 5 50 800 20 3 2 1 0 0\nintr 1 2 3\nbtime 1765700000\n";
        let ticks = cpu_ticks(stat);
        assert_eq!(ticks.len(), 2);
        assert_eq!(
            ticks[0],
            CpuTicks {
                user: 100.0,
                nice: 5.0,
                sys: 56.0,
                idle: 820.0
            }
        );
    }

    #[test]
    fn a_short_cpu_line_from_an_old_kernel_still_reads() {
        assert_eq!(
            cpu_ticks("cpu0 10 0 5 85\n"),
            [CpuTicks {
                user: 10.0,
                nice: 0.0,
                sys: 5.0,
                idle: 85.0
            }]
        );
    }

    #[test]
    fn the_cpu_name_is_the_model_name_and_arm_kernels_give_none() {
        assert_eq!(
            cpu_name("processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U w/ Radeon 780M Graphics\n")
                .as_deref(),
            Some("AMD Ryzen 7 7840U w/ Radeon 780M Graphics")
        );
        assert_eq!(
            cpu_name("processor\t: 0\nBogoMIPS\t: 48.00\nCPU implementer\t: 0x41\n"),
            None
        );
    }

    #[test]
    fn the_cpu_name_keeps_the_runs_of_spaces_inside_it() {
        assert_eq!(
            cpu_name("model name\t: Intel(R) Xeon(R) CPU           E5645  @ 2.40GHz\n").as_deref(),
            Some("Intel(R) Xeon(R) CPU           E5645  @ 2.40GHz")
        );
    }

    #[test]
    fn uptime_is_the_first_field() {
        assert_eq!(uptime("12345.67 9999.00\n"), Some(12345.67));
        assert_eq!(uptime(""), None);
    }

    #[test]
    fn meminfo_splits_into_the_mac_categories() {
        let text = "MemTotal: 16000000 kB\nMemFree: 2000000 kB\nMemAvailable: 9000000 kB\nBuffers: 1 kB\nSUnreclaim: 300000 kB\nKernelStack: 20000 kB\nPageTables: 80000 kB\nZswap: 100000 kB\nSwapTotal: 4000000 kB\nSwapFree: 3000000 kB\n";
        let k = 1024.0;
        let (memory, swap) = memory(text);
        assert_eq!(memory.total, 16000000.0 * k);
        assert_eq!(memory.used, 7000000.0 * k);
        assert_eq!(memory.wired, 400000.0 * k);
        assert_eq!(memory.compressed, 100000.0 * k);
        assert_eq!(memory.app, 6500000.0 * k);
        assert_eq!(memory.cached, 7000000.0 * k);
        assert_eq!(memory.free, 2000000.0 * k);
        assert_eq!(
            swap,
            Swap {
                used: 1000000.0 * k,
                total: 4000000.0 * k
            }
        );
    }

    #[test]
    fn a_kernel_without_zswap_compresses_nothing_and_app_never_goes_negative() {
        let text = "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 900 kB\nSUnreclaim: 300 kB\nKernelStack: 0 kB\nPageTables: 0 kB\n";
        let (memory, swap) = memory(text);
        assert_eq!(memory.compressed, 0.0);
        assert_eq!(memory.app, 0.0);
        assert_eq!(swap, Swap::default());
    }

    #[test]
    fn swap_pages_add_ins_and_outs() {
        assert_eq!(swap_pages("pgfault 9\npswpin 40\npswpout 2\n"), 42);
        assert_eq!(swap_pages(""), 0);
    }

    #[test]
    fn net_dev_rows_give_received_and_sent_bytes() {
        let text = "Inter-|   Receive\n face |bytes packets\n    lo: 500 5 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n  eth0: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\nwlp1s0:30 1 0 0 0 0 0 0 40 1 0 0 0 0 0 0\n";
        assert_eq!(
            net_dev(text),
            [
                ("lo".to_string(), 500, 500),
                ("eth0".to_string(), 1000, 2000),
                ("wlp1s0".to_string(), 30, 40)
            ]
        );
    }

    #[test]
    fn only_interfaces_with_a_device_count() {
        let net = crate::core::test_dir("net");
        std::fs::create_dir_all(net.join("eth0/device")).unwrap();
        std::fs::create_dir_all(net.join("docker0")).unwrap();
        assert_eq!(
            physical_interfaces(&net),
            HashSet::from(["eth0".to_string()])
        );
    }

    #[test]
    fn mounts_keep_real_disks_once_with_root_first() {
        let text = "/dev/sda1 /media/u/My\\040Disk vfat rw 0 0\n/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/nvme0n1p2 /home ext4 rw 0 0\n/dev/nvme0n1p1 /boot/efi vfat rw 0 0\ntmpfs /run tmpfs rw 0 0\n/dev/loop3 /snap/core/17 squashfs ro 0 0\n";
        assert_eq!(pick_mounts(&mounts(text)), ["/", "/media/u/My Disk"]);
    }

    #[test]
    fn a_root_listed_under_rootfs_first_is_picked_once() {
        let text = "rootfs / rootfs rw 0 0\n/dev/sda1 / ext4 rw 0 0\n/dev/sdb1 /data xfs rw 0 0\n";
        assert_eq!(pick_mounts(&mounts(text)), ["/", "/data"]);
    }

    #[test]
    fn snap_images_and_efi_partitions_are_not_volumes() {
        let text = "/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/nvme0n1p1 /efi vfat rw 0 0\n/dev/loop4 /var/lib/snapd/snap/core22/1380 squashfs ro 0 0\n/dev/sdb1 /data xfs rw 0 0\n";
        assert_eq!(pick_mounts(&mounts(text)), ["/", "/data"]);
    }

    #[test]
    fn a_disk_mounted_over_another_is_the_one_row_at_its_mount_point() {
        let text = "/dev/sda1 /data ext4 rw 0 0\n/dev/sda2 /data ext4 rw 0 0\n";
        assert_eq!(pick_mounts(&mounts(text)), ["/data"]);
    }

    #[test]
    fn mount_escapes_decode_tabs_newlines_and_backslashes() {
        let text = "/dev/sdb1 /mnt/a\\011b\\012c\\134d ext4 rw 0 0\n";
        assert_eq!(
            mounts(text),
            [("/dev/sdb1".to_string(), "/mnt/a\tb\nc\\d".to_string())]
        );
    }

    #[test]
    fn disk_stat_counts_sectors_as_bytes() {
        let text = "  100 0 2048 0 50 0 4096 0 0 0 0 0 0 0 0\n";
        assert_eq!(
            disk_stat(text),
            Some(Counters {
                read: 2048 * 512,
                written: 4096 * 512
            })
        );
        assert_eq!(disk_stat(""), None);
    }

    #[test]
    fn a_sector_count_beyond_u64_bytes_is_no_reading() {
        assert_eq!(disk_stat("0 0 36028797018963968 0 0 0 0"), None);
    }

    fn battery(status: &str) -> PowerSupply {
        PowerSupply {
            kind: "Battery".into(),
            capacity: Some(76.0),
            status: Some(status.into()),
            energy_now: Some(30_000_000.0),
            power_now: Some(10_000_000.0),
            ..Default::default()
        }
    }

    #[test]
    fn a_discharging_battery_reports_minutes_left_from_energy() {
        assert_eq!(
            battery_from_supplies(&[battery("Discharging")]),
            Some(Battery {
                percent: 76.0,
                charging: false,
                minutes_left: Some(180.0)
            })
        );
    }

    #[test]
    fn a_battery_that_reports_its_draw_as_negative_still_has_minutes_left() {
        let supply = PowerSupply {
            power_now: Some(-10_000_000.0),
            ..battery("Discharging")
        };
        let minutes = battery_from_supplies(&[supply]).and_then(|battery| battery.minutes_left);
        assert_eq!(minutes, Some(180.0));
    }

    #[test]
    fn charging_full_and_zero_power_have_no_minutes_left() {
        let charging = battery_from_supplies(&[battery("Charging")]).unwrap();
        assert!(charging.charging);
        assert_eq!(charging.minutes_left, None);
        let full = battery_from_supplies(&[battery("Full")]).unwrap();
        assert!(!full.charging);
        assert_eq!(full.minutes_left, None);
        let idle = PowerSupply {
            power_now: Some(0.0),
            ..battery("Discharging")
        };
        assert_eq!(battery_from_supplies(&[idle]).unwrap().minutes_left, None);
    }

    #[test]
    fn charge_and_current_stand_in_for_energy_and_power() {
        let bat = PowerSupply {
            energy_now: None,
            power_now: None,
            charge_now: Some(2_000_000.0),
            current_now: Some(1_000_000.0),
            ..battery("Discharging")
        };
        assert_eq!(
            battery_from_supplies(&[bat]).unwrap().minutes_left,
            Some(120.0)
        );
    }

    #[test]
    fn a_mouse_battery_and_mains_power_are_not_the_battery() {
        let mouse = PowerSupply {
            kind: "Battery".into(),
            scope: Some("Device".into()),
            capacity: Some(40.0),
            ..Default::default()
        };
        let mains = PowerSupply {
            kind: "Mains".into(),
            ..Default::default()
        };
        assert_eq!(battery_from_supplies(&[mouse, mains]), None);
    }

    #[test]
    fn power_supplies_read_from_a_sysfs_tree() {
        let dir = crate::core::test_dir("power_supply");
        let bat = dir.join("BAT0");
        std::fs::create_dir_all(&bat).unwrap();
        for (file, text) in [
            ("type", "Battery\n"),
            ("capacity", "76\n"),
            ("status", "Discharging\n"),
            ("energy_now", "30000000\n"),
            ("power_now", "10000000\n"),
        ] {
            std::fs::write(bat.join(file), text).unwrap();
        }
        assert_eq!(read_power_supplies(&dir), [battery("Discharging")]);
    }

    #[test]
    fn a_root_from_a_pool_is_the_main_volume() {
        let mounts = [
            ("rpool/ROOT/ubuntu".to_string(), "/".to_string()),
            ("rpool/USERDATA/me".to_string(), "/home/me".to_string()),
            ("/dev/sdb1".to_string(), "/media/usb".to_string()),
        ];
        assert_eq!(pick_mounts(&mounts), ["/", "/media/usb"]);
    }

    #[test]
    fn a_mount_point_is_backed_by_its_latest_source() {
        let mounts = [
            ("/dev/nvme0n1p2".to_string(), "/".to_string()),
            ("/dev/nvme0n1p2".to_string(), "/home".to_string()),
            ("/dev/sdb1".to_string(), "/home".to_string()),
        ];
        assert_eq!(source_of(&mounts, "/"), Some("/dev/nvme0n1p2"));
        assert_eq!(source_of(&mounts, "/home"), Some("/dev/sdb1"));
        assert_eq!(source_of(&mounts, "/srv"), None);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// What the kernel's `mangle` does to a `/proc/mounts` field.
        fn mangle(field: &str) -> String {
            field
                .chars()
                .map(|ch| match ch {
                    ' ' | '\t' | '\n' | '\\' => format!("\\{:03o}", ch as u32),
                    _ => ch.to_string(),
                })
                .collect()
        }

        fn mount_table() -> impl Strategy<Value = Vec<(String, String)>> {
            let source = prop::sample::select(vec![
                "/dev/sda1",
                "/dev/sda2",
                "/dev/nvme0n1p1",
                "rootfs",
                "tmpfs",
                "zroot/ROOT",
                "overlay",
            ]);
            let mount = prop::sample::select(vec![
                "/",
                "/",
                "/home",
                "/boot",
                "/boot/efi",
                "/efi",
                "/data",
                "/media/u/My Disk",
            ]);
            prop::collection::vec((source, mount), 0..8).prop_map(|rows| {
                rows.into_iter()
                    .map(|(source, mount)| (source.to_string(), mount.to_string()))
                    .collect()
            })
        }

        proptest! {
            #[test]
            fn mount_fields_read_back_whatever_they_hold(
                rows in prop::collection::vec(("[a-z/ \t\n\\\\é]{1,8}", "[a-z/ \t\n\\\\é]{1,8}", prop::sample::select(vec!["ext4", "squashfs", "tmpfs"])), 0..5),
            ) {
                let text: String = rows
                    .iter()
                    .map(|(source, mount, kind)| format!("{} {} {kind} rw 0 0\n", mangle(source), mangle(mount)))
                    .collect();
                let want: Vec<(String, String)> = rows
                    .iter()
                    .filter(|(_, _, kind)| *kind != "squashfs")
                    .map(|(source, mount, _)| (source.clone(), mount.clone()))
                    .collect();
                prop_assert_eq!(mounts(&text), want);
            }

            #[test]
            fn picked_mounts_are_one_per_disk_with_root_first_and_no_boot_partition(table in mount_table()) {
                let picked = pick_mounts(&table);
                let unique: HashSet<&String> = picked.iter().collect();
                prop_assert_eq!(unique.len(), picked.len());
                if let Some(at) = picked.iter().position(|mount| mount == "/") {
                    prop_assert_eq!(at, 0);
                }
                prop_assert_eq!(picked.contains(&"/".to_string()), source_of(&table, "/").is_some());
                for mount in &picked {
                    prop_assert!(!mount.starts_with("/boot") && mount != "/efi");
                    prop_assert!(table.iter().any(|(_, at)| at == mount));
                }
                let disks: HashSet<&str> = table
                    .iter()
                    .filter(|(source, mount)| {
                        source_of(&table, mount) == Some(source.as_str())
                            && source.starts_with("/dev/")
                            && !is_system_mount(mount)
                    })
                    .map(|(source, _)| source.as_str())
                    .filter(|source| Some(*source) != source_of(&table, "/"))
                    .collect();
                let root = usize::from(source_of(&table, "/").is_some());
                prop_assert_eq!(picked.len(), disks.len() + root);
            }

            #[test]
            fn a_disk_stat_line_never_panics_and_counts_its_sectors_as_bytes(
                fields in prop::collection::vec(prop_oneof![0u64..1 << 50, 1u64 << 54..u64::MAX], 7..17),
            ) {
                let text: Vec<String> = fields.iter().map(u64::to_string).collect();
                let want = fields[2].checked_mul(512).zip(fields[6].checked_mul(512));
                prop_assert_eq!(
                    disk_stat(&text.join(" ")),
                    want.map(|(read, written)| Counters { read, written })
                );
            }
        }
    }
}
