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
#[cfg(any(windows, test))]
const STILL_ACTIVE: u32 = 259;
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

/// Sends real signals. Refuses the ids in `REFUSED` (0 and init on Unix, 0 and System on Windows),
/// and on Windows hometop's own pid and any group that holds it.
pub struct LiveSignaller;

#[cfg(windows)]
impl Signaller for LiveSignaller {
    fn send(&self, target: &Target, _signal: Signal) -> Result<(), String> {
        checked_id(target)?;
        let (Target::Group(id) | Target::Pid(id)) = *target;
        let own = std::process::id();
        match target {
            Target::Pid(_) if id == own => Err(format!("refusing to signal {id}")),
            Target::Pid(_) => terminate(id, 0.0).map_err(|error| error_text(&error)),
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

/// A process to terminate and when it started in the snapshot, 0 when that was unknown.
#[cfg(any(windows, test))]
type Planned = (u32, f64);

/// What to terminate for the group at `root`, children first. The whole stop is refused when it
/// would take `own`, or when `root` is one of `own`'s ancestors by raw parent ids: a job root here
/// can be the terminal hometop runs in, and a broken start-time link must not hide that.
#[cfg(any(windows, test))]
fn stop_plan(list: &[ProcInfo], own: u32, root: u32) -> Result<Vec<Planned>, String> {
    let order = tree_order(list, root);
    if order.contains(&own) || is_ancestor_of(list, root, own) {
        return Err(format!("refusing to stop {root}: it holds hometop itself"));
    }
    Ok(order
        .into_iter()
        .map(|pid| {
            let start_ms = list
                .iter()
                .find(|proc| proc.pid == pid)
                .map_or(0.0, |proc| proc.start_ms);
            (pid, start_ms)
        })
        .collect())
}

#[cfg(any(windows, test))]
fn is_ancestor_of(list: &[ProcInfo], ancestor: u32, pid: u32) -> bool {
    let mut seen = std::collections::HashSet::from([pid]);
    let mut at = pid;
    while let Some(proc) = list.iter().find(|proc| proc.pid == at) {
        if proc.ppid == ancestor {
            return true;
        }
        at = proc.ppid;
        if !seen.insert(at) {
            break;
        }
    }
    false
}

/// Whether the process now open under a planned id is the one that was listed: a reused id has a
/// different start. An unknown start on either side can't tell, so it passes.
#[cfg(any(windows, test))]
fn is_planned_process(planned_start_ms: f64, open_start_ms: f64) -> bool {
    planned_start_ms <= 0.0
        || open_start_ms <= 0.0
        || (planned_start_ms - open_start_ms).abs() < 1.0
}

/// A failed `TerminateProcess` on a process that has exited, which is access denied through a
/// handle that is still open.
#[cfg(any(windows, test))]
fn has_exited(exit_code: u32) -> bool {
    exit_code != STILL_ACTIVE
}

/// Terminates every id, skipping one already gone, and reports the first real failure after
/// trying them all.
#[cfg(windows)]
fn stop_all(plan: &[Planned]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
    let mut first = None;
    for &(id, start_ms) in plan {
        if let Err(error) = terminate(id, start_ms)
            && error.raw_os_error() != Some(ERROR_INVALID_PARAMETER as i32)
        {
            first.get_or_insert(error);
        }
    }
    first.map_or(Ok(()), |error| Err(error_text(&error)))
}

/// Terminates `id`. One that is no longer the listed process, or exited before the call, is done.
#[cfg(windows)]
fn terminate(id: u32, start_ms: f64) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
    };

    use crate::core::procinfo::windows::{open_process, process_times};
    use crate::core::procinfo::windows_parse::filetime_ms;

    let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
    let process = open_process(id, access).ok_or_else(std::io::Error::last_os_error)?;
    let handle = process.as_raw_handle();
    let open_start_ms = process_times(handle).map_or(0.0, |times| filetime_ms(times.start));
    if !is_planned_process(start_ms, open_start_ms) {
        return Ok(());
    }
    // SAFETY: the handle is open for PROCESS_TERMINATE and lives until the end of this call.
    if unsafe { TerminateProcess(handle, 1) } != 0 {
        return Ok(());
    }
    let denied = std::io::Error::last_os_error();
    let mut exit_code = 0;
    // SAFETY: a valid handle and a u32 to fill.
    let read = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    if read != 0 && has_exited(exit_code) {
        Ok(())
    } else {
        Err(denied)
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
        assert_eq!(stop_plan(&list, 99, 10), Ok(vec![(11, 6.0), (10, 5.0)]));
    }

    #[test]
    fn a_group_holding_hometop_itself_is_refused_whole() {
        let list = [proc(10, 1, 5.0), proc(11, 10, 6.0), proc(99, 11, 7.0)];
        assert!(stop_plan(&list, 99, 10).is_err());
        assert!(stop_plan(&list, 99, 99).is_err());
    }

    #[test]
    fn a_group_whose_root_is_an_ancestor_of_hometop_is_refused_despite_a_broken_link() {
        let list = [proc(10, 1, 50.0), proc(11, 10, 5.0), proc(99, 11, 7.0)];
        assert!(tree_order(&list, 10).iter().all(|&pid| pid != 99));
        assert!(stop_plan(&list, 99, 10).is_err());
        assert!(stop_plan(&list, 99, 11).is_err());
        assert!(stop_plan(&list, 99, 99).is_err());
    }

    #[test]
    fn a_cycle_of_parents_does_not_hang_the_ancestor_walk() {
        let list = [proc(1, 2, 5.0), proc(2, 1, 5.0), proc(99, 1, 6.0)];
        assert!(stop_plan(&list, 99, 5).is_ok());
    }

    #[test]
    fn a_reused_id_is_not_the_planned_process() {
        assert!(is_planned_process(100.0, 100.0));
        assert!(!is_planned_process(100.0, 5000.0));
        assert!(is_planned_process(0.0, 5000.0));
        assert!(is_planned_process(100.0, 0.0));
    }

    #[test]
    fn only_a_still_active_exit_code_is_a_running_process() {
        assert!(!has_exited(STILL_ACTIVE));
        assert!(has_exited(0));
        assert!(has_exited(1));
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
                .find(|proc| links_to_parent(proc, shell) && proc.name.eq_ignore_ascii_case("ping"))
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

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn procs() -> impl Strategy<Value = Vec<ProcInfo>> {
            prop::collection::vec(
                (
                    0u32..10,
                    prop_oneof![Just(0.0), (1u32..5).prop_map(f64::from)],
                ),
                0..10,
            )
            .prop_map(|rows| {
                rows.into_iter()
                    .enumerate()
                    .map(|(pid, (ppid, start_ms))| proc(pid as u32, ppid, start_ms))
                    .collect()
            })
        }

        /// Every id `pid`'s raw parent links reach, without the start-time checks.
        fn raw_ancestors(list: &[ProcInfo], pid: u32) -> Vec<u32> {
            let mut ancestors = Vec::new();
            let mut at = pid;
            while let Some(proc) = list.iter().find(|proc| proc.pid == at) {
                if ancestors.contains(&proc.ppid) || proc.ppid == pid {
                    break;
                }
                ancestors.push(proc.ppid);
                at = proc.ppid;
            }
            ancestors
        }

        proptest! {
            #[test]
            fn an_id_is_signalled_only_when_it_is_positive_as_an_i32_and_not_refused(
                id in prop_oneof![any::<u32>(), 0u32..8, (1u32 << 31) - 4..(1u32 << 31) + 4, u32::MAX - 4..=u32::MAX],
                group in any::<bool>(),
            ) {
                let target = if group { Target::Group(id) } else { Target::Pid(id) };
                let allowed = (id as i32) > 0 && !REFUSED.contains(&id);
                prop_assert_eq!(checked_id(&target), if allowed { Ok(id as i32) } else { Err(format!("refusing to signal {id}")) });
            }

            #[test]
            fn a_stop_plan_never_takes_hometop_or_a_process_above_it(
                list in procs(),
                own in 0u32..10,
                root in 0u32..10,
            ) {
                if let Ok(plan) = stop_plan(&list, own, root) {
                    prop_assert!(plan.iter().all(|&(pid, _)| pid != own));
                    prop_assert!(!raw_ancestors(&list, own).contains(&root));
                    let ids: Vec<u32> = plan.iter().map(|&(pid, _)| pid).collect();
                    prop_assert_eq!(ids, tree_order(&list, root));
                } else {
                    prop_assert!(tree_order(&list, root).contains(&own) || raw_ancestors(&list, own).contains(&root));
                }
            }
        }
    }
}
