use std::collections::HashSet;
use std::path::PathBuf;

use crate::collectors::agents::model::{LaunchedBy, StopTarget};
use crate::collectors::agents::servers::{Own, forwarder, stop_target};
use crate::core::procinfo::ProcessTable;
use crate::core::signal::{Signal, Signaller, Target};

#[derive(Clone, Debug, PartialEq)]
pub struct StopRequest {
    pub pid: u32,
    pub start_ms: f64,
    pub signal: Signal,
    /// What the user saw armed; the stop may narrow it but never widen it.
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StopOutcome {
    Sent { at: f64, signal: Signal },
    AlreadyStopped,
    Failed(String),
}

/// What a stop armed against `armed` may signal now that the process list shows `fresh`: the same
/// group only while it is still the server's job, else just the server. `None` for Docker.
pub fn narrowed(armed: &Target, fresh: &StopTarget, pid: u32) -> Option<Target> {
    match (armed, fresh) {
        (_, StopTarget::Never) => None,
        (Target::Group(group), StopTarget::Job { pgid, .. }) if group == pgid => {
            Some(Target::Group(*pgid))
        }
        _ => Some(Target::Pid(pid)),
    }
}

pub struct Stopper {
    procs: Box<dyn ProcessTable + Send>,
    signaller: Box<dyn Signaller + Send>,
    home: PathBuf,
    own: Own,
}

impl Stopper {
    pub fn new(
        procs: Box<dyn ProcessTable + Send>,
        signaller: Box<dyn Signaller + Send>,
        home: PathBuf,
        own: Own,
    ) -> Stopper {
        Stopper {
            procs,
            signaller,
            home,
            own,
        }
    }

    /// Signals only what a fresh read of the process list still shows as the server the request
    /// named: same pid, same start, same user. Anything else is `AlreadyStopped`. The target is
    /// the armed one, narrowed to the pid when the fresh read no longer shows it as that job.
    pub fn stop(&self, request: &StopRequest, agent_pids: &HashSet<u32>, now: f64) -> StopOutcome {
        let list = self.procs.list();
        let still_there = list.iter().any(|proc| {
            proc.pid == request.pid
                && (proc.start_ms - request.start_ms).abs() < 1.0
                && proc.uid == self.own.uid
        });
        if !still_there {
            return StopOutcome::AlreadyStopped;
        }
        let fresh = stop_target(
            self.procs.as_ref(),
            &list,
            request.pid,
            agent_pids,
            &self.home,
            &self.own,
        );
        let Some(target) = narrowed(&request.target, &fresh, request.pid) else {
            let runner = self
                .procs
                .path(request.pid)
                .and_then(|exe| forwarder(&exe))
                .map_or(LaunchedBy::Docker, |(runner, _)| runner);
            return StopOutcome::Failed(runner.stopped_elsewhere().into());
        };
        match self.signaller.send(&target, request.signal) {
            Ok(()) => StopOutcome::Sent {
                at: now,
                signal: request.signal,
            },
            Err(reason) => StopOutcome::Failed(reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::procinfo::{FakeProcesses, ProcInfo};
    use crate::core::signal::RecordingSignaller;
    use std::sync::Arc;

    const OWN: Own = Own {
        pid: 9000,
        pgid: 9000,
        uid: 501,
    };
    const STARTED: f64 = 1_700_000_000_000.0;
    #[cfg(target_os = "macos")]
    const DOCKER: &str = "/Applications/Docker.app/Contents/MacOS/com.docker.backend";
    #[cfg(target_os = "linux")]
    const DOCKER: &str = "/opt/docker-desktop/bin/com.docker.backend";
    #[cfg(windows)]
    const DOCKER: &str = r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe";

    fn server(pid: u32, pgid: u32) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            pgid,
            uid: 501,
            name: "node".into(),
            start_ms: STARTED,
        }
    }

    fn stopper_with(
        procs: Vec<ProcInfo>,
        exe: &str,
        recorder: &Arc<RecordingSignaller>,
    ) -> Stopper {
        let fake = FakeProcesses {
            paths: procs.iter().map(|proc| (proc.pid, exe.into())).collect(),
            procs,
            ..FakeProcesses::default()
        };
        Stopper::new(
            Box::new(fake),
            Box::new(Arc::clone(recorder)),
            PathBuf::from("/Users/me"),
            OWN,
        )
    }

    fn stopper(procs: Vec<ProcInfo>, recorder: &Arc<RecordingSignaller>) -> Stopper {
        stopper_with(procs, "/usr/local/bin/node", recorder)
    }

    fn stop(stopper: &Stopper, start_ms: f64, signal: Signal, now: f64) -> StopOutcome {
        stop_armed(stopper, start_ms, signal, now, Target::Group(400))
    }

    fn stop_armed(
        stopper: &Stopper,
        start_ms: f64,
        signal: Signal,
        now: f64,
        target: Target,
    ) -> StopOutcome {
        stopper.stop(
            &StopRequest {
                pid: 400,
                start_ms,
                signal,
                target,
            },
            &HashSet::new(),
            now,
        )
    }

    fn term_armed(stopper: &Stopper, target: Target) -> StopOutcome {
        stop_armed(stopper, STARTED, Signal::Term, 5.0, target)
    }

    fn sent(recorder: &RecordingSignaller) -> Vec<(Target, Signal)> {
        recorder.sent.lock().unwrap().clone()
    }

    #[test]
    fn a_job_is_sent_to_its_group() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 400)], &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::Sent {
                at: 5.0,
                signal: Signal::Term
            }
        );
        assert_eq!(sent(&recorder), vec![(Target::Group(400), Signal::Term)]);
    }

    #[test]
    fn a_lone_process_is_sent_to_its_pid() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 1)], &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::Sent {
                at: 5.0,
                signal: Signal::Term
            }
        );
        assert_eq!(sent(&recorder), vec![(Target::Pid(400), Signal::Term)]);
    }

    #[test]
    fn a_reused_pid_is_not_signalled() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 400)], &recorder);
        assert_eq!(
            stop(&stopper, STARTED + 60_000.0, Signal::Term, 5.0),
            StopOutcome::AlreadyStopped
        );
        assert!(sent(&recorder).is_empty());
    }

    #[test]
    fn a_start_time_within_a_millisecond_is_the_same_process() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 400)], &recorder);
        assert_eq!(
            stop(&stopper, STARTED + 0.4, Signal::Term, 5.0),
            StopOutcome::Sent {
                at: 5.0,
                signal: Signal::Term
            }
        );
        assert_eq!(sent(&recorder), vec![(Target::Group(400), Signal::Term)]);
        assert_eq!(
            stop(&stopper, STARTED + 1.5, Signal::Term, 6.0),
            StopOutcome::AlreadyStopped
        );
        assert_eq!(sent(&recorder).len(), 1);
    }

    #[test]
    fn a_pid_of_another_user_is_not_signalled() {
        let recorder = Arc::new(RecordingSignaller::default());
        let mut other = server(400, 400);
        other.uid = 0;
        let stopper = stopper(vec![other], &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::AlreadyStopped
        );
        assert!(sent(&recorder).is_empty());
    }

    #[test]
    fn a_gone_pid_is_already_stopped() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![], &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::AlreadyStopped
        );
        assert!(sent(&recorder).is_empty());
    }

    #[test]
    fn a_docker_server_is_never_signalled() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper_with(vec![server(400, 400)], DOCKER, &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::Failed("docker servers are stopped in docker".into())
        );
        assert!(sent(&recorder).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_wsl_server_is_never_signalled() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper_with(
            vec![server(400, 400)],
            r"C:\Program Files\WSL\wslrelay.exe",
            &recorder,
        );
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::Failed("WSL servers are stopped in WSL".into())
        );
        assert!(sent(&recorder).is_empty());
    }

    #[test]
    fn a_failed_send_is_reported() {
        let recorder = Arc::new(RecordingSignaller {
            fail: Some("Operation not permitted".into()),
            ..RecordingSignaller::default()
        });
        let stopper = stopper(vec![server(400, 400)], &recorder);
        assert_eq!(
            stop(&stopper, STARTED, Signal::Term, 5.0),
            StopOutcome::Failed("Operation not permitted".into())
        );
    }

    #[test]
    fn kill_follows_term_to_the_same_target() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 400)], &recorder);
        stop(&stopper, STARTED, Signal::Term, 5.0);
        stop(&stopper, STARTED, Signal::Kill, 9.0);
        assert_eq!(
            sent(&recorder),
            vec![
                (Target::Group(400), Signal::Term),
                (Target::Group(400), Signal::Kill)
            ]
        );
    }

    #[test]
    fn an_armed_process_is_never_widened_to_its_job() {
        let recorder = Arc::new(RecordingSignaller::default());
        let stopper = stopper(vec![server(400, 400)], &recorder);
        term_armed(&stopper, Target::Pid(400));
        assert_eq!(sent(&recorder), vec![(Target::Pid(400), Signal::Term)]);
    }

    #[test]
    fn an_armed_job_narrows_when_a_veto_appears() {
        let recorder = Arc::new(RecordingSignaller::default());
        let shell = ProcInfo {
            pid: 401,
            name: "zsh".into(),
            ..server(401, 400)
        };
        let stopper = stopper(vec![server(400, 400), shell], &recorder);
        term_armed(&stopper, Target::Group(400));
        assert_eq!(sent(&recorder), vec![(Target::Pid(400), Signal::Term)]);
    }

    #[test]
    fn an_armed_job_with_a_new_pgid_falls_back_to_the_pid() {
        let recorder = Arc::new(RecordingSignaller::default());
        let leader = ProcInfo {
            pid: 401,
            ..server(401, 401)
        };
        let moved = ProcInfo {
            ppid: 401,
            ..server(400, 401)
        };
        let stopper = stopper(vec![leader, moved], &recorder);
        term_armed(&stopper, Target::Group(400));
        assert_eq!(sent(&recorder), vec![(Target::Pid(400), Signal::Term)]);
    }

    #[test]
    fn narrowing_keeps_only_the_same_job() {
        let job = |pgid| StopTarget::Job {
            pgid,
            names: Vec::new(),
        };
        let alone = StopTarget::Process {
            reason: "alone".into(),
        };
        let group = Target::Group(400);
        assert_eq!(narrowed(&group, &job(400), 7), Some(group.clone()));
        assert_eq!(narrowed(&group, &job(401), 7), Some(Target::Pid(7)));
        assert_eq!(narrowed(&group, &alone, 7), Some(Target::Pid(7)));
        assert_eq!(
            narrowed(&Target::Pid(7), &job(400), 7),
            Some(Target::Pid(7))
        );
        assert_eq!(narrowed(&group, &StopTarget::Never, 7), None);
    }
}
