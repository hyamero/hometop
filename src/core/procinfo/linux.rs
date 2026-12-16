//! The Linux process table, from `/proc`.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use std::collections::HashSet;

use super::linux_parse::{
    boot_time, cmdline, exe_path, socket_inode, stat, status_uid, tcp_listeners,
};
use super::{Listener, LiveProcesses, ProcInfo, ProcessTable, collapse};

/// A `/proc` file as text; a process name is any bytes, cut at 15 even inside a character.
pub(crate) fn read_text(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// The process's real uid; the `/proc/<pid>` folder is root's for one that made itself
/// undumpable (ssh-agent, setuid programs).
pub(crate) fn owner(dir: &Path) -> Option<u32> {
    read_text(dir.join("status"))
        .and_then(|status| status_uid(&status))
        .or_else(|| std::fs::metadata(dir).ok().map(|meta| meta.uid()))
}

fn proc_path(pid: u32, entry: &str) -> PathBuf {
    Path::new("/proc").join(pid.to_string()).join(entry)
}

/// Clock ticks a second, the unit of `/proc/<pid>/stat`'s times.
pub(crate) fn clock_ticks() -> f64 {
    // SAFETY: sysconf only reads a configuration value.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks > 0 { ticks as f64 } else { 100.0 }
}

/// The pids in `/proc`, which lists each process (not each thread) as a numbered directory.
pub(crate) fn pids() -> Vec<u32> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}

impl ProcessTable for LiveProcesses {
    /// Processes that exit while the list is read are left out.
    fn list(&self) -> Vec<ProcInfo> {
        let boot = boot_time(&std::fs::read_to_string("/proc/stat").unwrap_or_default());
        let ticks = clock_ticks();
        pids()
            .into_iter()
            .filter_map(|pid| {
                let stat = stat(&read_text(proc_path(pid, "stat"))?)?;
                let uid = owner(&proc_path(pid, ""))?;
                let start_ms = boot.map_or(0.0, |boot| {
                    (boot + stat.start_ticks as f64 / ticks) * 1000.0
                });
                Some(ProcInfo {
                    pid,
                    ppid: stat.ppid,
                    pgid: stat.pgrp,
                    uid,
                    name: stat.comm,
                    start_ms,
                })
            })
            .collect()
    }

    fn path(&self, pid: u32) -> Option<PathBuf> {
        std::fs::read_link(proc_path(pid, "exe")).ok().map(exe_path)
    }

    fn args(&self, pid: u32) -> Vec<String> {
        std::fs::read(proc_path(pid, "cmdline"))
            .map(|bytes| cmdline(&bytes))
            .unwrap_or_default()
    }

    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        std::fs::read_link(proc_path(pid, "cwd")).ok()
    }

    /// Files by path: sockets, pipes and anonymous inodes link to `socket:[…]` and the like, and
    /// a removed file's link ends ` (deleted)`.
    fn open_files(&self, pid: u32) -> Vec<PathBuf> {
        std::fs::read_dir(proc_path(pid, "fd"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|fd| std::fs::read_link(fd.path()).ok())
            .filter(|target| {
                target.is_absolute() && !target.to_string_lossy().ends_with(" (deleted)")
            })
            .collect()
    }

    /// The pid's sockets matched by inode against its own network namespace's TCP tables.
    fn listening(&self, pid: u32) -> Vec<Listener> {
        let sockets: HashSet<u64> = std::fs::read_dir(proc_path(pid, "fd"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|fd| socket_inode(std::fs::read_link(fd.path()).ok()?.to_str()?))
            .collect();
        if sockets.is_empty() {
            return Vec::new();
        }
        let table = |name: &str, v6: bool| {
            let text = std::fs::read_to_string(proc_path(pid, name)).unwrap_or_default();
            tcp_listeners(&text, v6)
        };
        collapse(
            table("net/tcp", false)
                .into_iter()
                .chain(table("net/tcp6", true))
                .filter(|(inode, _)| sockets.contains(inode))
                .map(|(_, listener)| listener),
        )
    }
}
