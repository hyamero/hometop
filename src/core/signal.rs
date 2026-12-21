use std::sync::Mutex;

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
        Err("stopping isn't available on Windows yet".to_string())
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

/// The id as libc takes it. 0, 1 and anything that wraps negative would reach a whole group,
/// every process, or init.
fn checked_id(target: &Target) -> Result<i32, String> {
    let (Target::Group(id) | Target::Pid(id)) = *target;
    match i32::try_from(id) {
        Ok(checked) if checked > 1 => Ok(checked),
        _ => Err(format!("refusing to signal {id}")),
    }
}

#[cfg(unix)]
fn last_os_error_text() -> String {
    let text = std::io::Error::last_os_error().to_string();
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
        for target in [
            Target::Pid(0),
            Target::Group(0),
            Target::Pid(1),
            Target::Group(1),
            Target::Pid(u32::MAX),
            Target::Group(1 << 31),
        ] {
            assert!(checked_id(&target).is_err(), "{target:?}");
        }
        assert_eq!(checked_id(&Target::Pid(2)), Ok(2));
        assert_eq!(checked_id(&Target::Group(i32::MAX as u32)), Ok(i32::MAX));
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
