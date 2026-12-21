use std::sync::Mutex;

#[cfg(any(windows, test))]
use crate::core::procinfo::ProcInfo;
#[cfg(any(windows, test))]
use crate::core::procinfo::windows_parse::tree_order;

/// Init, and 0, which would reach a whole group.
#[cfg(any(unix, test))]
const UNIX_REFUSED: &[u32] = &[0, 1];
/// The idle process and the System process.
#[cfg(any(windows, test))]
const WINDOWS_REFUSED: &[u32] = &[0, 4];
#[cfg(unix)]
const REFUSED: &[u32] = UNIX_REFUSED;
#[cfg(windows)]
const REFUSED: &[u32] = WINDOWS_REFUSED;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Term,
    Kill,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Group(u32),
    Pid(u32),
}

pub trait Signaller {
    fn send(&self, target: &Target, signal: Signal) -> Result<(), String>;
}

impl<S: Signaller + ?Sized> Signaller for std::sync::Arc<S> {
    fn send(&self, target: &Target, signal: Signal) -> Result<(), String> {
        (**self).send(target, signal)
    }
}

/// Sends real signals. Refuses ids at or below 1, which would reach every process or init.
pub struct LiveSignaller;

#[cfg(windows)]
impl Signaller for LiveSignaller {
    fn send(&self, target: &Target, _signal: Signal) -> Result<(), String> {
        checked_id(target)?;
        let (Target::Group(id) | Target::Pid(id)) = *target;
        let own = std::process::id();
        match target {
            Target::Pid(_) if id == own => Err(format!("refusing to signal {id}")),
            Target::Pid(_) => terminate(id).map_err(|error| error_text(&error)),
            Target::Group(_) => {
                use crate::core::procinfo::{LiveProcesses, ProcessTable};
                stop_all(&stop_plan(&LiveProcesses.list(), own, id)?)
            }
        }
    }
}

/// Kills `root` and everything below it, ignoring any failure: the caller is already giving up.
#[cfg(windows)]
pub(crate) fn stop_tree(root: u32) {
    use crate::core::procinfo::{LiveProcesses, ProcessTable};
    if let Ok(plan) = stop_plan(&LiveProcesses.list(), std::process::id(), root) {
        let _ = stop_all(&plan);
    }
}

/// The ids to terminate for the group at `root`, children first; the whole stop is refused when it
/// would take `own`, since a job root here can be the terminal hometop runs in.
#[cfg(any(windows, test))]
fn stop_plan(list: &[ProcInfo], own: u32, root: u32) -> Result<Vec<u32>, String> {
    let order = tree_order(list, root);
    if order.contains(&own) {
        Err(format!("refusing to stop {root}: it holds hometop itself"))
    } else {
        Ok(order)
    }
}

/// Terminates every id, skipping one already gone, and reports the first real failure after
/// trying them all.
#[cfg(windows)]
fn stop_all(ids: &[u32]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
    let mut first = None;
    for &id in ids {
        if let Err(error) = terminate(id)
            && error.raw_os_error() != Some(ERROR_INVALID_PARAMETER as i32)
        {
            first.get_or_insert(error);
        }
    }
    first.map_or(Ok(()), |error| Err(error_text(&error)))
}

#[cfg(windows)]
fn terminate(id: u32) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{PROCESS_TERMINATE, TerminateProcess};

    use crate::core::procinfo::windows::open_process;

    let process = open_process(id, PROCESS_TERMINATE).ok_or_else(std::io::Error::last_os_error)?;
    // SAFETY: the handle is open for PROCESS_TERMINATE and lives until the end of this call.
    if unsafe { TerminateProcess(process.as_raw_handle(), 1) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
impl Signaller for LiveSignaller {
    fn send(&self, target: &Target, signal: Signal) -> Result<(), String> {
        let id = checked_id(target)?;
        let sig = match signal {
            Signal::Term => libc::SIGTERM,
            Signal::Kill => libc::SIGKILL,
        };
        // SAFETY: `kill` and `killpg` only read their integer arguments, checked above.
        let status = unsafe {
            match target {
                Target::Group(_) => libc::killpg(id, sig),
                Target::Pid(_) => libc::kill(id, sig),
            }
        };
        if status == 0 {
            Ok(())
        } else {
            Err(last_os_error_text())
        }
    }
}

/// The id as libc takes it. The refused ids and anything that wraps negative would reach a whole
/// group, every process, init, or the system.
fn checked_id(target: &Target) -> Result<i32, String> {
    let (Target::Group(id) | Target::Pid(id)) = *target;
    match i32::try_from(id) {
        Ok(checked) if !REFUSED.contains(&id) => Ok(checked),
        _ => Err(format!("refusing to signal {id}")),
    }
}

#[cfg(unix)]
fn last_os_error_text() -> String {
    error_text(&std::io::Error::last_os_error())
}

#[cfg(any(unix, windows))]
fn error_text(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

#[derive(Default)]
pub struct RecordingSignaller {
    pub sent: Mutex<Vec<(Target, Signal)>>,
    pub fail: Option<String>,
}

impl Signaller for RecordingSignaller {
    fn send(&self, target: &Target, signal: Signal) -> Result<(), String> {
        if let Some(reason) = &self.fail {
            return Err(reason.clone());
        }
        self.sent
            .lock()
            .expect("recorder lock")
            .push((target.clone(), signal));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_that_would_reach_everything_are_refused() {
        let first_allowed = REFUSED.iter().max().copied().unwrap_or(0) + 1;
        for target in [
            Target::Pid(0),
            Target::Group(0),
            Target::Pid(REFUSED[1]),
            Target::Group(REFUSED[1]),
            Target::Pid(u32::MAX),
            Target::Group(1 << 31),
        ] {
            assert!(checked_id(&target).is_err(), "{target:?}");
        }
        assert_eq!(
            checked_id(&Target::Pid(first_allowed)),
            Ok(first_allowed as i32)
        );
        assert_eq!(checked_id(&Target::Group(i32::MAX as u32)), Ok(i32::MAX));
    }

    #[test]
    fn windows_refuses_the_idle_and_system_processes_and_unix_the_init_ids() {
        assert!(WINDOWS_REFUSED.contains(&0) && WINDOWS_REFUSED.contains(&4));
        assert!(!WINDOWS_REFUSED.contains(&1));
        assert!(UNIX_REFUSED.contains(&0) && UNIX_REFUSED.contains(&1));
    }

    fn proc(pid: u32, ppid: u32, start_ms: f64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            pgid: pid,
            uid: 0,
            name: String::new(),
            start_ms,
        }
    }

    #[test]
    fn a_group_stop_plan_is_the_tree_below_the_root() {
        let list = [proc(10, 1, 5.0), proc(11, 10, 6.0), proc(12, 1, 6.0)];
        assert_eq!(stop_plan(&list, 99, 10), Ok(vec![11, 10]));
    }

    #[test]
    fn a_group_holding_hometop_itself_is_refused_whole() {
        let list = [proc(10, 1, 5.0), proc(11, 10, 6.0), proc(99, 11, 7.0)];
        assert!(stop_plan(&list, 99, 10).is_err());
        assert!(stop_plan(&list, 99, 99).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_live_signaller_stops_a_whole_job() {
        use crate::core::procinfo::windows_parse::links_to_parent;
        use crate::core::procinfo::{LiveProcesses, ProcessTable};
        use std::process::{Child, Command, Stdio};
        use std::time::{Duration, Instant};

        struct Spawned(Child);

        impl Drop for Spawned {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let mut shell = Spawned(
            Command::new("cmd")
                .args(["/c", "ping -n 60 127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn cmd"),
        );
        let shell_id = shell.0.id();
        let find_ping = || {
            let list = LiveProcesses.list();
            let shell = list.iter().find(|proc| proc.pid == shell_id)?;
            list.iter()
                .find(|proc| links_to_parent(proc, shell))
                .map(|proc| proc.pid)
        };
        let started = Instant::now();
        let ping_id = loop {
            if let Some(id) = find_ping() {
                break id;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "ping never started"
            );
            std::thread::sleep(Duration::from_millis(50));
        };

        assert_eq!(
            LiveSignaller.send(&Target::Group(shell_id), Signal::Term),
            Ok(())
        );

        let stopped = Instant::now();
        loop {
            let gone = shell.0.try_wait().expect("wait").is_some()
                && !LiveProcesses.list().iter().any(|proc| proc.pid == ping_id);
            if gone {
                break;
            }
            assert!(stopped.elapsed() < Duration::from_secs(2), "still running");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_live_signaller_stops_a_spawned_child() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        use std::process::{Child, Command, Stdio};

        struct Spawned(Child);

        impl Drop for Spawned {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let mut child = Spawned(
            Command::new("sleep")
                .arg("30")
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn sleep"),
        );
        let sent = LiveSignaller.send(&Target::Group(child.0.id()), Signal::Term);
        assert_eq!(sent, Ok(()));
        let status = child.0.wait().expect("wait for sleep");
        assert_eq!(status.signal(), Some(15));
    }
}
