//! The pure step of the Windows process list, kept apart from the Win32 reads so the Unix test run
//! checks it too.

/// Percent of one CPU a process used between two readings of its kernel plus user time (in 100 ns
/// units) over `wall_100ns` of wall time; a counter that went back (a reused pid) reads as none.
pub fn cpu_percent(before: u64, after: u64, wall_100ns: u64) -> f64 {
    if wall_100ns == 0 || after < before {
        return 0.0;
    }
    (after - before) as f64 / wall_100ns as f64 * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_is_cpu_time_over_wall_time() {
        assert_eq!(cpu_percent(0, 5_000_000, 10_000_000), 50.0);
        assert_eq!(cpu_percent(5_000_000, 1_000_000, 10_000_000), 0.0);
        assert_eq!(cpu_percent(0, 5_000_000, 0), 0.0);
    }
}
