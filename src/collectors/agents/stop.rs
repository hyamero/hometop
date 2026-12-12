use std::collections::HashSet;
use std::path::PathBuf;

use crate::collectors::agents::model::StopTarget;
use crate::collectors::agents::servers::{Own, stop_target};
use crate::core::procinfo::ProcessTable;
use crate::core::signal::{Signal, Signaller, Target};

#[derive(Clone, Debug, PartialEq)]
pub struct StopRequest {
    pub pid: u32,
    pub start_ms: f64,
    pub signal: Signal,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StopOutcome {
    Sent { at: f64, signal: Signal },
    AlreadyStopped,
    Failed(String),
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
    /// named: same pid, same start, same user. Anything else is `AlreadyStopped`.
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
        let target = match stop_target(
            self.procs.as_ref(),
            &list,
            request.pid,
            agent_pids,
            &self.home,
            &self.own,
        ) {
            StopTarget::Job { pgid, .. } => Target::Group(pgid),
            StopTarget::Process { .. } => Target::Pid(request.pid),
            StopTarget::Never => {
                return StopOutcome::Failed("docker servers are stopped in docker".into());
            }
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
    const DOCKER: &str = "/Applications/Docker.app/Contents/MacOS/com.docker.backend";

    impl Signaller for Arc<RecordingSignaller> {
        fn send(&self, target: &Target, signal: Signal) -> Result<(), String> {
            RecordingSignaller::send(self, target, signal)
        }
    }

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
            procs,
            paths: [(400, exe.into())].into(),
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
        stopper.stop(
            &StopRequest {
                pid: 400,
                start_ms,
                signal,
            },
            &HashSet::new(),
            now,
        )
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
        stop(&stopper, STARTED, Signal::Term, 5.0);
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
        stop(&stopper, STARTED + 0.4, Signal::Term, 5.0);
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
}
