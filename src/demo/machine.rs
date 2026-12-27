//! A busy laptop: CPU, GPU, memory, disks, network, temperatures and the process list, each a
//! function of the second `k` since the demo started.

use super::noise::Channel;
use crate::state::{Battery, CpuTemps, Memory, Pressure, Proc, SystemSample, Temps, Volume};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MB: f64 = 1024.0 * 1024.0;
const CORES: usize = 12;
const UPTIME_S: f64 = 4.0 * 86_400.0 + 7.0 * 3_600.0 + 23.0 * 60.0;

const CPU: Channel = Channel(1);
const GPU: Channel = Channel(2);
const MEM: Channel = Channel(3);
const NET_IN: Channel = Channel(4);
const NET_OUT: Channel = Channel(5);
const DISK: Channel = Channel(6);
const PROCS: Channel = Channel(7);

/// The CPU's busy share at `t`, which the cores, temperatures and fans follow.
fn cpu_load(t: f64) -> f64 {
    let base = 14.0 + 38.0 * CPU.wave(t, 24.0);
    let burst = (CPU.nth(9).smooth(t / 9.0) - 0.72).max(0.0) * 140.0;
    (base + burst).min(97.0)
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

pub fn system(origin: f64, k: i64) -> SystemSample {
    let t = k as f64;
    let cpu = cpu_load(t);
    let cpu_cores = (0..CORES)
        .map(|core| {
            let lean = 1.5 - core as f64 * 0.09;
            let jitter = 0.6 + 0.8 * CPU.nth(core).wave(t, 6.0);
            (cpu * lean * jitter).clamp(1.0, 100.0).round()
        })
        .collect();
    let total = 36.0 * GIB;
    let used = (20.5 + 3.5 * MEM.wave(t, 60.0)) * GIB;
    let cached = (8.0 - 1.5 * MEM.nth(1).wave(t, 45.0)) * GIB;
    let memory = Memory {
        total,
        used,
        app: used * 0.52,
        wired: used * 0.21,
        compressed: used * 0.27,
        cached,
        free: (total - used - cached).max(0.0),
        swap_used: 1.25 * GIB,
        swap_total: 4.0 * GIB,
    };
    let disk_io = 2.0 * MB + 46.0 * MB * DISK.wave(t, 14.0).powi(3);
    let data = Volume {
        mount: "/System/Volumes/Data".to_string(),
        used: 612.0e9 + t * 2.0e5,
        size: 994.7e9,
        io: Some(disk_io),
    };
    let archive = Volume {
        mount: "/Volumes/Archive".to_string(),
        used: 1.38e12,
        size: 2.0e12,
        io: Some(0.4 * MB * DISK.nth(1).wave(t, 30.0)),
    };
    let net_in = 0.2 * MB + 6.5 * MB * NET_IN.wave(t, 18.0).powi(4);
    let net_out = 0.05 * MB + 1.4 * MB * NET_OUT.wave(t, 26.0).powi(4);
    let gpu = (8.0 + 70.0 * GPU.wave(t, 30.0)).round();
    SystemSample {
        at: origin + t * 1000.0,
        cpu_total: cpu.round(),
        cpu_cores,
        memory,
        disk: Volume {
            io: None,
            ..data.clone()
        },
        volumes: vec![data, archive],
        net_in,
        net_out,
        battery: Some(Battery {
            percent: (78.0 + t / 90.0).clamp(0.0, 100.0).round(),
            charging: true,
            minutes_left: None,
        }),
        gpu: Some(gpu),
        pressure: Some(Pressure::Normal),
        uptime: UPTIME_S + t,
        cpu_name: None,
        load: Some([
            round1(2.0 + cpu / 12.0),
            round1(2.4 + cpu / 20.0),
            round1(2.6 + CPU.nth(11).wave(t, 300.0)),
        ]),
        fans: vec![(1500.0 + 28.0 * cpu).round()],
        swap_rate: 0.0,
        gpu_cores: Some(20),
        gpu_mhz: Some((390.0 + 13.0 * gpu).round()),
        gpu_watts: Some(round1(1.5 + gpu / 6.0)),
        gpus: Vec::new(),
        disk_read: Some(disk_io * 0.7),
        disk_write: Some(disk_io * 0.3),
        net_received: 48.3e9 + t * 1.6 * MB,
        net_sent: 9.1e9 + t * 0.4 * MB,
    }
}

pub fn temps(k: i64) -> Temps {
    let mean = round1(41.0 + cpu_load(k as f64) * 0.32);
    Temps {
        cpu: Some(CpuTemps {
            mean,
            max: round1(mean + 7.5),
        }),
        ssd: Some(38.0),
        battery: Some(31.0),
    }
}

/// pid, user, name, command, typical CPU %, resident MB.
const PROCESSES: [(u32, &str, &str, &str, f64, f64); 24] = [
    (
        411,
        "_windowserver",
        "WindowServer",
        "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer -daemon",
        14.0,
        420.0,
    ),
    (0, "root", "kernel_task", "kernel_task", 9.0, 180.0),
    (
        48211,
        "octo",
        "rustc",
        "rustc --crate-name lumen_api --edition=2024 src/main.rs",
        88.0,
        1_240.0,
    ),
    (48190, "octo", "cargo", "cargo build --release", 6.0, 160.0),
    (
        30311,
        "octo",
        "node",
        "node server.js --port 3000",
        12.0,
        310.0,
    ),
    (
        30520,
        "octo",
        "node",
        "node dev-server.mjs --port 5173",
        7.0,
        260.0,
    ),
    (39001, "octo", "claude", "claude --continue", 11.0, 380.0),
    (39114, "octo", "claude", "claude", 6.0, 330.0),
    (39340, "octo", "claude", "claude", 4.0, 300.0),
    (40021, "octo", "codex", "codex", 9.0, 210.0),
    (40188, "octo", "codex", "codex resume", 3.0, 190.0),
    (41075, "octo", "opencode", "opencode", 5.0, 240.0),
    (41390, "octo", "gemini", "gemini", 2.0, 220.0),
    (
        22610,
        "octo",
        "postgres",
        "postgres -D /usr/local/var/postgres",
        2.5,
        96.0,
    ),
    (
        22644,
        "octo",
        "redis-server",
        "redis-server 127.0.0.1:6379",
        1.0,
        24.0,
    ),
    (
        31877,
        "octo",
        "python3",
        "python3 -m http.server 8080",
        0.3,
        28.0,
    ),
    (
        48302,
        "octo",
        "node",
        "node --test test/*.test.mjs",
        24.0,
        180.0,
    ),
    (
        412,
        "root",
        "mds_stores",
        "/System/Library/Frameworks/CoreServices.framework/mds_stores",
        3.0,
        110.0,
    ),
    (1, "root", "launchd", "/sbin/launchd", 0.4, 24.0),
    (
        388,
        "_coreaudiod",
        "coreaudiod",
        "/usr/sbin/coreaudiod",
        0.8,
        18.0,
    ),
    (12044, "octo", "zsh", "-zsh", 0.1, 6.0),
    (
        48250,
        "octo",
        "rust-analyzer",
        "rust-analyzer",
        5.0,
        2_100.0,
    ),
    (26003, "octo", "git", "git fsmonitor--daemon run", 0.2, 14.0),
    (
        27719,
        "octo",
        "ssh-agent",
        "/usr/bin/ssh-agent -l",
        0.0,
        4.0,
    ),
];

pub fn processes(k: i64) -> Vec<Proc> {
    let t = k as f64;
    PROCESSES
        .iter()
        .enumerate()
        .map(|(index, &(pid, user, name, command, cpu, mb))| {
            let swing = 0.25 + 1.5 * PROCS.nth(index).wave(t, 10.0 + index as f64);
            Proc {
                pid,
                cpu: round1(cpu * swing),
                rss: (mb * (0.9 + 0.2 * PROCS.nth(index + 40).smooth(t / 60.0)) * MB).round(),
                user: user.to_string(),
                name: name.to_string(),
                command: command.to_string(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_second_reads_the_same() {
        assert_eq!(system(0.0, 42), system(0.0, 42));
        assert_eq!(processes(42), processes(42));
    }

    #[test]
    fn figures_stay_in_range_and_move() {
        let samples: Vec<SystemSample> = (0..200).map(|k| system(0.0, k)).collect();
        for sample in &samples {
            assert!((0.0..=100.0).contains(&sample.cpu_total));
            assert!(
                sample
                    .cpu_cores
                    .iter()
                    .all(|core| (0.0..=100.0).contains(core))
            );
            assert!(sample.memory.used + sample.memory.free <= sample.memory.total);
        }
        let first = samples[0].cpu_total;
        assert!(
            samples
                .iter()
                .any(|sample| (sample.cpu_total - first).abs() > 5.0)
        );
    }
}
