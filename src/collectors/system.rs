//! Machine stats for the System tab: what every OS shares, and the sampler that asks the OS's
//! readers (`system/macos.rs`, `system/linux.rs`) for each figure.

use crate::core::num::js_max;
use crate::state::{Battery, GpuLoad, Memory, SystemSample, Volume};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
pub const OS_NAME: &str = "linux";
#[cfg(target_os = "macos")]
pub const OS_NAME: &str = "mac";
#[cfg(windows)]
pub const OS_NAME: &str = "windows";

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod linux_parse;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(any(windows, test))]
pub(crate) mod windows_parse;
#[cfg(windows)]
use windows as platform;

const SLOW_SOURCES_EVERY_MS: f64 = 30_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swap {
    pub used: f64,
    pub total: f64,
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

/// Busy time as a share of all time, held to 0–100: Linux's iowait, which counts as idle, can
/// go back between readings (proc(5)).
fn busy_percent(busy: f64, total: f64) -> f64 {
    if total > 0.0 {
        (busy / total * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    }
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
            busy_percent(busy, total)
        })
        .collect();
    (busy_percent(busy_sum, total_sum), cores)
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

/// Swap, battery and volumes change slowly, so they are read every 30 seconds.
pub fn slow_sources_due(last: Option<f64>, now: f64) -> bool {
    last.is_none_or(|at| now - at >= SLOW_SOURCES_EVERY_MS)
}

#[cfg(unix)]
fn read_load() -> Option<[f64; 3]> {
    let mut load = [0.0; 3];
    // SAFETY: `load` has room for the three averages asked for.
    let filled = unsafe { libc::getloadavg(load.as_mut_ptr(), 3) };
    (filled == 3).then_some(load)
}

#[cfg(windows)]
fn read_load() -> Option<[f64; 3]> {
    None
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_millis() as f64)
}

/// The busiest GPU's load, and each GPU's where the platform names them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuUsage {
    pub busiest: Option<f64>,
    pub each: Vec<GpuLoad>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuReading {
    pub mhz: Option<f64>,
    pub watts: Option<f64>,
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
/// or since the sampler was made for the first one.
pub struct SystemSampler {
    read_cpus: fn() -> Vec<CpuTicks>,
    previous_cpus: Vec<CpuTicks>,
    previous_net: Option<NetReading>,
    slow: Option<SlowSources>,
    readers: platform::Readers,
}

impl Default for SystemSampler {
    fn default() -> Self {
        Self::with_cpu_source(platform::read_cpu_ticks)
    }
}

impl SystemSampler {
    fn with_cpu_source(read_cpus: fn() -> Vec<CpuTicks>) -> Self {
        Self {
            read_cpus,
            previous_cpus: read_cpus(),
            previous_net: None,
            slow: None,
            readers: platform::Readers::new(),
        }
    }

    fn slow_sources(&mut self) -> SlowSources {
        let now = now_ms();
        match &self.slow {
            Some(slow) if !slow_sources_due(Some(slow.at), now) => slow.clone(),
            _ => {
                let slow = SlowSources {
                    swap: platform::read_swap(),
                    battery: platform::read_battery(),
                    disks: platform::read_disks(),
                    at: now_ms(),
                };
                self.slow = Some(slow.clone());
                slow
            }
        }
    }

    pub fn sample(&mut self) -> SystemSample {
        let memory = self.readers.read_memory();
        let (inbound, outbound) = platform::read_net_totals();
        let gpus = self.readers.gpu_usage();
        let pressure = platform::read_pressure();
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
        let (memory, swap_rate) = self.readers.memory(memory, at);
        let gpu_reading = self.readers.gpu_reading(at);
        let Disks { main, user } = slow.disks;
        let mut volumes: Vec<Volume> = main.into_iter().chain(user).collect();
        let mounts: Vec<String> = volumes.iter().map(|volume| volume.mount.clone()).collect();
        let disk_rates = self.readers.disk_io(&mounts, at);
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
                ..memory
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
            gpu: gpus.busiest,
            pressure,
            uptime: platform::read_uptime(),
            cpu_name: self.readers.cpu_name(),
            load: read_load(),
            fans: self.readers.fans(),
            swap_rate,
            gpu_cores: self.readers.gpu_cores(),
            gpu_mhz: gpu_reading.mhz,
            gpu_watts: gpu_reading.watts,
            gpus: gpus.each,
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

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn every_cpu_has_ticks_and_the_machine_has_been_up() {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let ticks = platform::read_cpu_ticks();
        assert!(
            ticks.len() >= cores,
            "{} ticks for {cores} cpus",
            ticks.len()
        );
        assert!(ticks.iter().all(|core| core.user + core.idle > 0.0));
        assert!(platform::read_uptime() > 0.0);
    }

    pub(super) fn fixture(name: &str) -> String {
        let path = format!(
            "{}/tests/fixtures/system/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).expect("fixture")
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

    #[test]
    fn idle_time_that_went_back_never_reads_past_full() {
        let usage = cpu_usage(&[cpu(100.0, 0.0, 1000.0)], &[cpu(150.0, 0.0, 970.0)]);
        assert_eq!(usage, (100.0, vec![100.0]));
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

    #[cfg(target_os = "macos")]
    #[test]
    fn sample_has_cores_and_memory() {
        let mut sampler = SystemSampler::default();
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

    #[cfg(target_os = "macos")]
    #[test]
    fn a_sample_has_the_load_the_model_and_totals_since_boot() {
        let mut sampler = SystemSampler::default();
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
        assert!(first.gpu_cores.is_none_or(|cores| cores > 0));
        let second = sampler.sample();
        assert!(second.disk_read.is_some_and(|rate| rate >= 0.0));
        assert!(second.volumes[0].io.is_none_or(|rate| rate >= 0.0));
        assert_eq!(second.volumes.first(), Some(&second.disk));
        assert!(second.swap_rate >= 0.0);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn ticks() -> impl Strategy<Value = CpuTicks> {
            [0.0..1e9f64, 0.0..1e9f64, 0.0..1e9f64, 0.0..1e9f64].prop_map(
                |[user, nice, sys, idle]| CpuTicks {
                    user,
                    nice,
                    sys,
                    idle,
                },
            )
        }

        fn later(before: &CpuTicks, steps: [f64; 4]) -> CpuTicks {
            CpuTicks {
                user: before.user + steps[0],
                nice: before.nice + steps[1],
                sys: before.sys + steps[2],
                idle: before.idle + steps[3],
            }
        }

        proptest! {
            #[test]
            fn busy_shares_stay_within_0_and_100_whatever_two_readings_say(
                prev in prop::collection::vec(ticks(), 0..6),
                next in prop::collection::vec(ticks(), 0..6),
            ) {
                let (total, cores) = cpu_usage(&prev, &next);
                prop_assert_eq!(cores.len(), next.len());
                for share in cores.iter().chain([&total]) {
                    prop_assert!((0.0..=100.0).contains(share), "{share}");
                }
            }

            #[test]
            fn rising_counters_give_each_core_its_share_and_the_total_their_weighted_mean(
                prev in prop::collection::vec(ticks(), 1..6),
                steps in prop::collection::vec([0.0..1e6f64, 0.0..1e6f64, 0.0..1e6f64, 1.0..1e6f64], 6),
            ) {
                let next: Vec<CpuTicks> = prev.iter().zip(&steps).map(|(before, steps)| later(before, *steps)).collect();
                let (total, cores) = cpu_usage(&prev, &next);
                for ((before, after), share) in prev.iter().zip(&next).zip(&cores) {
                    let (busy_before, all_before) = busy_and_total(before);
                    let (busy_after, all_after) = busy_and_total(after);
                    prop_assert_eq!(*share, (busy_after - busy_before) / (all_after - all_before) * 100.0);
                }
                let low = cores.iter().copied().fold(f64::INFINITY, f64::min);
                let high = cores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                prop_assert!(low - 1e-9 <= total && total <= high + 1e-9, "{total} outside {low}..{high}");
            }

            #[test]
            fn traffic_counts_each_interface_once_and_never_loopback(
                rows in prop::collection::vec((prop::sample::select(vec!["lo", "lo0", "eth0", "wlan0", "en0"]), 0u64..1 << 40, 0u64..1 << 40), 0..8),
            ) {
                let mut seen = HashSet::new();
                let counted: Vec<&(&str, u64, u64)> = rows
                    .iter()
                    .filter(|(name, _, _)| !name.starts_with("lo") && seen.insert(*name))
                    .collect();
                let received: u64 = counted.iter().map(|row| row.1).sum();
                let sent: u64 = counted.iter().map(|row| row.2).sum();
                prop_assert_eq!(net_totals(rows.iter().copied()), (received as f64, sent as f64));
            }
        }
    }
}
