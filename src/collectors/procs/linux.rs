//! The System tab's process list on Linux, from `/proc`.

use std::collections::HashMap;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::time::Instant;

use super::linux_parse::{cpu_percent, user_names};
use crate::core::procinfo::linux::{clock_ticks, pids};
use crate::core::procinfo::linux_parse::{cmdline, stat};
use crate::state::Proc;

fn page_size() -> f64 {
    // SAFETY: sysconf only reads a configuration value.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if size > 0 { size as f64 } else { 4096.0 }
}

/// Lists processes with the CPU each used since the previous list, as `top` counts it.
pub struct ProcessLister {
    previous: HashMap<u32, u64>,
    previous_at: Option<Instant>,
    ticks_per_second: f64,
    page_size: f64,
}

impl Default for ProcessLister {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessLister {
    pub fn new() -> Self {
        Self {
            previous: HashMap::new(),
            previous_at: None,
            ticks_per_second: clock_ticks(),
            page_size: page_size(),
        }
    }

    /// Every process, busiest first; the first list has no CPU figures to compare with, and a
    /// process that exits while the list is read is left out.
    pub fn list(&mut self) -> io::Result<Vec<Proc>> {
        let now = Instant::now();
        let seconds = self
            .previous_at
            .map_or(0.0, |then| now.duration_since(then).as_secs_f64());
        let users = user_names(&std::fs::read_to_string("/etc/passwd").unwrap_or_default());
        let mut pids = pids();
        pids.sort_unstable();
        let mut times = HashMap::with_capacity(pids.len());
        let mut processes: Vec<Proc> = pids
            .into_iter()
            .filter_map(|pid| {
                let dir = format!("/proc/{pid}");
                let stat = stat(&std::fs::read_to_string(format!("{dir}/stat")).ok()?)?;
                let uid = std::fs::metadata(&dir).ok()?.uid();
                let ticks = stat.utime + stat.stime;
                times.insert(pid, ticks);
                let cpu = self.previous.get(&pid).map_or(0.0, |&before| {
                    cpu_percent(before, ticks, self.ticks_per_second, seconds)
                });
                let args = cmdline(&std::fs::read(format!("{dir}/cmdline")).unwrap_or_default());
                let command = if args.is_empty() {
                    format!("[{}]", stat.comm)
                } else {
                    args.join(" ")
                };
                Some(Proc {
                    pid,
                    cpu,
                    rss: stat.rss_pages as f64 * self.page_size,
                    user: users.get(&uid).cloned().unwrap_or_else(|| uid.to_string()),
                    name: stat.comm,
                    command,
                })
            })
            .collect();
        processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        self.previous = times;
        self.previous_at = Some(now);
        Ok(processes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_includes_self() {
        let mut lister = ProcessLister::new();
        let processes = lister.list().expect("proc lists");
        let me = processes
            .iter()
            .find(|proc| proc.pid == std::process::id())
            .expect("own pid listed");
        let binary = std::env::current_exe().unwrap();
        let binary = binary.file_name().unwrap().to_string_lossy();
        assert!(me.rss > 0.0);
        assert!(me.command.contains(&*binary), "{me:?}");
    }
}
