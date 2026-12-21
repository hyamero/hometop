//! The System tab's process list on Windows, from a Toolhelp snapshot and each process's own times,
//! memory and token.

use std::collections::HashMap;
use std::io;
use std::mem::size_of;
use std::os::windows::io::AsRawHandle;
use std::time::Instant;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{LookupAccountSidW, SID_NAME_USE};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

use super::windows_parse::cpu_percent;
use crate::core::procinfo::windows::{
    command_line_text, entry_name, open_process, process_times, snapshot, user_sid,
};
use crate::state::Proc;

/// The longest account or domain name `LookupAccountSidW` can give, plus its terminator.
const MAX_ACCOUNT_NAME: usize = 257;
const TICKS_PER_NANOSECOND: u128 = 100;

/// Lists processes with the CPU each used since the previous list, as `top` counts it.
#[derive(Default)]
pub struct ProcessLister {
    previous: HashMap<(u32, u64), u64>,
    previous_at: Option<Instant>,
    user_names: HashMap<Vec<u8>, String>,
}

impl ProcessLister {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every process, busiest first; the first list has no CPU figures to compare with. One that
    /// can't be opened is listed by name with no CPU, memory or user.
    pub fn list(&mut self) -> io::Result<Vec<Proc>> {
        let now = Instant::now();
        let wall_100ns = self.previous_at.map_or(0, |then| {
            u64::try_from(now.duration_since(then).as_nanos() / TICKS_PER_NANOSECOND)
                .unwrap_or(u64::MAX)
        });
        let mut times = HashMap::new();
        let mut processes: Vec<Proc> = snapshot()
            .iter()
            .map(|entry| {
                let pid = entry.th32ProcessID;
                let name = entry_name(entry);
                let Some(process) = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
                    return Proc {
                        pid,
                        cpu: 0.0,
                        rss: 0.0,
                        user: String::new(),
                        command: name.clone(),
                        name,
                    };
                };
                let handle = process.as_raw_handle();
                let cpu = process_times(handle).map_or(0.0, |read| {
                    times.insert((pid, read.start), read.cpu);
                    self.previous
                        .get(&(pid, read.start))
                        .map_or(0.0, |&before| cpu_percent(before, read.cpu, wall_100ns))
                });
                let command = command_line_text(pid)
                    .filter(|line| !line.is_empty())
                    .unwrap_or_else(|| name.clone());
                Proc {
                    pid,
                    cpu,
                    rss: working_set(handle),
                    user: self.user_name(handle),
                    name,
                    command,
                }
            })
            .collect();
        processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        self.previous = times;
        self.previous_at = Some(now);
        Ok(processes)
    }

    /// The account of the process's token, looked up once per SID; blank when unknown.
    fn user_name(&mut self, process: HANDLE) -> String {
        let Some(sid) = user_sid(process) else {
            return String::new();
        };
        self.user_names
            .entry(sid)
            .or_insert_with_key(|sid| account_name(sid))
            .clone()
    }
}

/// The working set in bytes; 0 when it can't be read.
fn working_set(process: HANDLE) -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS with `cb` set to its size.
    let read = unsafe { K32GetProcessMemoryInfo(process, &mut counters, counters.cb) };
    if read == 0 {
        0.0
    } else {
        counters.WorkingSetSize as f64
    }
}

/// The account name a SID belongs to; blank when the lookup fails.
fn account_name(sid: &[u8]) -> String {
    let mut name = [0u16; MAX_ACCOUNT_NAME];
    let mut domain = [0u16; MAX_ACCOUNT_NAME];
    let (mut name_len, mut domain_len) = (MAX_ACCOUNT_NAME as u32, MAX_ACCOUNT_NAME as u32);
    let mut kind: SID_NAME_USE = 0;
    // SAFETY: `sid` is a whole SID, and both buffers have the capacities passed beside them.
    let found = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid.as_ptr().cast_mut().cast(),
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    if found == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&name[..name_len as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_includes_self() {
        let mut lister = ProcessLister::new();
        let processes = lister.list().expect("processes list");
        let me = processes
            .iter()
            .find(|proc| proc.pid == std::process::id())
            .expect("own pid listed");
        assert!(!me.name.is_empty(), "{me:?}");
        assert!(me.rss > 0.0, "{me:?}");
        assert!(
            me.command.to_lowercase().contains(&me.name.to_lowercase()),
            "{me:?}"
        );
        assert!(!me.user.is_empty(), "{me:?}");
    }
}
