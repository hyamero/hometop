//! The pure steps of the Linux process list, kept apart from the `/proc` reads so the Mac test run
//! checks them too.

use std::collections::HashMap;

/// Percent of one CPU a process used between two readings of its `utime + stime` ticks; a counter
/// that went back (a reused pid) reads as none.
pub fn cpu_percent(before: u64, after: u64, ticks_per_second: f64, seconds: f64) -> f64 {
    if seconds <= 0.0 || after < before {
        return 0.0;
    }
    (after - before) as f64 / ticks_per_second / seconds * 100.0
}

/// User names by uid from `/etc/passwd`.
pub fn user_names(passwd: &str) -> HashMap<u32, String> {
    passwd
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let uid = fields.nth(1)?.parse().ok()?;
            Some((uid, name.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_is_cpu_time_over_wall_time() {
        assert_eq!(cpu_percent(150, 250, 100.0, 2.0), 50.0);
        assert_eq!(cpu_percent(250, 150, 100.0, 2.0), 0.0);
        assert_eq!(cpu_percent(150, 250, 100.0, 0.0), 0.0);
    }

    #[test]
    fn passwd_lines_name_their_uids() {
        let passwd = "root:x:0:0::/root:/bin/sh\nme:x:1000:1000::/home/me:/bin/zsh\n#bad\n";
        assert_eq!(
            user_names(passwd),
            HashMap::from([(0, "root".to_string()), (1000, "me".to_string())])
        );
    }
}
