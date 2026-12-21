//! What the Windows readers make of the numbers Win32 gives, kept apart from the calls so the
//! Unix test runs check it too.

use super::CpuTicks;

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

pub fn cpu_name(raw: &str) -> Option<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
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

    #[test]
    fn the_cpu_name_is_trimmed_and_its_space_runs_collapsed() {
        assert_eq!(
            cpu_name("  Intel(R) Core(TM)   i7-1185G7 @ 3.00GHz ").as_deref(),
            Some("Intel(R) Core(TM) i7-1185G7 @ 3.00GHz")
        );
        assert_eq!(cpu_name("   "), None);
    }
}
