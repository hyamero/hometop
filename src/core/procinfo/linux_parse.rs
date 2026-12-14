//! What the Linux process table makes of `/proc` text, kept apart from the file reads so the
//! Mac test run checks it too.

/// The `/proc/<pid>/stat` fields the process views use.
#[derive(Clone, Debug, PartialEq)]
pub struct PidStat {
    pub comm: String,
    pub ppid: u32,
    pub pgrp: u32,
    pub tty_nr: u32,
    pub utime: u64,
    pub stime: u64,
    /// Clock ticks after boot.
    pub start_ticks: u64,
    pub rss_pages: u64,
}

/// `/proc/<pid>/stat`. The name sits in parentheses and may hold spaces and parentheses itself,
/// so the fields after it start at the last `)`.
pub fn stat(text: &str) -> Option<PidStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_string();
    let fields: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // Numbered as in proc(5) from `state`, field 3.
    let field = |number: usize| fields.get(number - 3)?.parse::<u64>().ok();
    Some(PidStat {
        comm,
        ppid: field(4)? as u32,
        pgrp: field(5)? as u32,
        tty_nr: field(7)? as u32,
        utime: field(14)?,
        stime: field(15)?,
        start_ticks: field(22)?,
        rss_pages: field(24)?,
    })
}

/// `/proc/<pid>/cmdline`: NUL-terminated arguments, empty ones kept.
pub fn cmdline(bytes: &[u8]) -> Vec<String> {
    let bytes = bytes.strip_suffix(b"\0").unwrap_or(bytes);
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes
        .split(|&byte| byte == 0)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

/// Seconds since the epoch at boot, from `/proc/stat`'s `btime`.
pub fn boot_time(stat: &str) -> Option<f64> {
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_parses_names_with_spaces_and_parentheses() {
        let text = "4242 (tmux: (a) b) S 1 4242 4242 34816 4242 4194560 1 0 0 0 150 30 0 0 20 0 1 0 98765 1000000 2500 18446744073709551615";
        let stat = stat(text).unwrap();
        assert_eq!(
            (stat.comm.as_str(), stat.ppid, stat.pgrp, stat.tty_nr),
            ("tmux: (a) b", 1, 4242, 34816)
        );
        assert_eq!(
            (stat.utime, stat.stime, stat.start_ticks, stat.rss_pages),
            (150, 30, 98765, 2500)
        );
    }

    #[test]
    fn a_truncated_stat_is_none() {
        assert!(stat("4242 (sh) S 1 4242").is_none());
        assert!(stat("").is_none());
    }

    #[test]
    fn cmdline_splits_on_nul_and_keeps_empty_arguments() {
        assert_eq!(
            cmdline(b"node\0/x/y.js\0--port\0\0"),
            ["node", "/x/y.js", "--port", ""]
        );
        assert_eq!(cmdline(b""), Vec::<String>::new());
    }

    #[test]
    fn boot_time_is_the_btime_line() {
        let text = "cpu  1 2 3 4\nintr 1 2 3\nbtime 1765700000\nprocesses 99\n";
        assert_eq!(boot_time(text), Some(1765700000.0));
        assert_eq!(boot_time("cpu  1 2 3 4\n"), None);
    }
}
