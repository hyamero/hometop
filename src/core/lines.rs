//! Line-by-line reading of a child's stdout, split like Node's `readline`.

use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// Splits bytes into lines at `\n`, `\r\n` and a lone `\r`, decoding each as lossy UTF-8.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
    after_cr: bool,
}

impl LineSplitter {
    pub fn push(&mut self, bytes: &[u8], mut on_line: impl FnMut(String)) {
        for &byte in bytes {
            if std::mem::take(&mut self.after_cr) && byte == b'\n' {
                continue;
            }
            match byte {
                b'\n' => on_line(self.take()),
                b'\r' => {
                    on_line(self.take());
                    self.after_cr = true;
                }
                _ => self.pending.push(byte),
            }
        }
    }

    /// The unterminated last line, if it has anything in it.
    pub fn finish(mut self, mut on_line: impl FnMut(String)) {
        if !self.pending.is_empty() {
            on_line(self.take());
        }
    }

    fn take(&mut self) -> String {
        let line = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        line
    }
}

/// A child that answers JSON lines on stdout to requests written to its stdin.
#[derive(Clone, Debug)]
pub struct Request {
    pub command: String,
    pub args: Vec<String>,
    /// The whole environment for the child; `None` inherits ours.
    pub env: Option<HashMap<String, String>>,
    pub stdin_lines: Vec<String>,
    pub timeout: Duration,
}

#[derive(Debug)]
pub enum ReplyError {
    Spawn(std::io::Error),
    TimedOut { command: String, timeout: Duration },
    Exited { command: String, status: String },
    Picked(String),
}

impl fmt::Display for ReplyError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ReplyError::Spawn(error) => write!(f, "{error}"),
            ReplyError::TimedOut { command, timeout } => {
                write!(f, "{command} timed out after {} ms", timeout.as_millis())
            }
            ReplyError::Exited { command, status } => {
                write!(f, "{command} exited ({status}) before answering")
            }
            ReplyError::Picked(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReplyError {}

/// Node's `${signal ?? code}` for an exit.
fn status_text(status: ExitStatus) -> String {
    const NAMES: [(i32, &str); 8] = [
        (libc::SIGHUP, "SIGHUP"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGABRT, "SIGABRT"),
        (libc::SIGKILL, "SIGKILL"),
        (libc::SIGSEGV, "SIGSEGV"),
        (libc::SIGPIPE, "SIGPIPE"),
        (libc::SIGTERM, "SIGTERM"),
        (libc::SIGBUS, "SIGBUS"),
    ];
    match (status.signal(), status.code()) {
        (Some(signal), _) => NAMES
            .iter()
            .find(|(number, _)| *number == signal)
            .map_or_else(|| signal.to_string(), |(_, name)| name.to_string()),
        (None, Some(code)) => code.to_string(),
        (None, None) => "null".to_string(),
    }
}

/// Blocks until `pid` has exited without reaping it, so its pid cannot be reused while a watchdog may still signal it.
fn wait_without_reaping(pid: u32) {
    loop {
        // SAFETY: `info` is plain data for `waitid` to fill in.
        let result = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if result == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
        {
            return;
        }
    }
}

/// `JSON.parse`s a line and asks `pick` about it, until something has been picked or has failed.
fn offer<T>(
    line: &str,
    outcome: &mut Option<Result<T, String>>,
    pick: &mut impl FnMut(&Value) -> Result<Option<T>, String>,
) {
    if outcome.is_some() {
        return;
    }
    if let Ok(message) = serde_json::from_str::<Value>(line) {
        *outcome = pick(&message).transpose();
    }
}

/// Spawns the child, writes `stdin_lines`, and returns the first stdout JSON line `pick` accepts. The child is
/// SIGKILLed once there is an answer, an error, or the timeout passes.
pub fn first_json_reply<T>(
    request: &Request,
    mut pick: impl FnMut(&Value) -> Result<Option<T>, String>,
) -> Result<T, ReplyError> {
    let mut command = Command::new(&request.command);
    command
        .args(&request.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(env) = &request.env {
        command.env_clear().envs(env);
    }
    let mut child = command.spawn().map_err(ReplyError::Spawn)?;
    let mut stdin = child.stdin.take();
    if let Some(pipe) = stdin.as_mut() {
        for line in &request.stdin_lines {
            if pipe.write_all(format!("{line}\n").as_bytes()).is_err() {
                break;
            }
        }
    }

    let pid = child.id();
    let timeout = request.timeout;
    let (finished, done) = mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let fired = matches!(done.recv_timeout(timeout), Err(RecvTimeoutError::Timeout));
        if fired {
            // SAFETY: the child is not reaped until this thread has been joined, so `pid` is still ours.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        }
        fired
    });

    let mut outcome: Option<Result<T, String>> = None;
    let mut splitter = LineSplitter::default();
    if let Some(mut stdout) = child.stdout.take() {
        let mut chunk = [0u8; 8192];
        while outcome.is_none() {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    splitter.push(&chunk[..read], |line| offer(&line, &mut outcome, &mut pick))
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    }
    if outcome.is_none() {
        splitter.finish(|line| offer(&line, &mut outcome, &mut pick));
    }
    if outcome.is_none() {
        wait_without_reaping(pid);
    }
    let _ = finished.send(());
    let timed_out = watchdog.join().unwrap_or(false);
    let _ = child.kill();
    let status = child.wait();
    drop(stdin);

    match outcome {
        Some(Ok(value)) => Ok(value),
        Some(Err(message)) => Err(ReplyError::Picked(message)),
        None if timed_out => Err(ReplyError::TimedOut {
            command: request.command.clone(),
            timeout,
        }),
        None => Err(ReplyError::Exited {
            command: request.command.clone(),
            status: status.map_or_else(|error| error.to_string(), status_text),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn sh(script: &str, stdin_lines: &[&str], timeout: Duration) -> Request {
        Request {
            command: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: None,
            stdin_lines: stdin_lines.iter().map(|line| line.to_string()).collect(),
            timeout,
        }
    }

    #[test]
    fn lone_cr_splits_lines() {
        let mut lines = Vec::new();
        let mut splitter = LineSplitter::default();
        for chunk in [&b"a\rb\r"[..], b"\nc\n\nd\r\ne", b"\xffz"] {
            splitter.push(chunk, |line| lines.push(line));
        }
        splitter.finish(|line| lines.push(line));
        assert_eq!(lines, ["a", "b", "c", "", "d", "e\u{FFFD}z"]);
        let mut tail = Vec::new();
        let mut splitter = LineSplitter::default();
        splitter.push(b"x\n", |line| tail.push(line));
        splitter.finish(|line| tail.push(line));
        assert_eq!(tail, ["x"]);
    }

    #[test]
    fn first_json_reply_resolves_with_the_first_picked_message() {
        let script = r#"echo "starting up"; echo '{"method":"x"}'; read line; echo '{"id":2,"ok":true}'; exec sleep 10"#;
        let result = first_json_reply(
            &sh(script, &["hello"], Duration::from_secs(15)),
            |message: &Value| Ok((message["id"] == 2).then(|| message.clone())),
        );
        assert_eq!(result.expect("reply"), json!({ "id": 2, "ok": true }));
    }

    #[test]
    fn first_json_reply_rejects_on_timeout_and_kills_the_child() {
        let pid_file = crate::core::test_dir("lines").join("pid");
        let script = format!("echo $$ > '{}'; exec sleep 10", pid_file.display());
        let result = first_json_reply(
            &sh(&script, &[], Duration::from_millis(300)),
            |_: &Value| Ok(None::<()>),
        );
        let error = result.expect_err("timed out");
        assert_eq!(error.to_string(), "/bin/sh timed out after 300 ms");
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .expect("pid")
            .trim()
            .parse()
            .expect("pid number");
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0);
    }

    #[test]
    fn first_json_reply_rejects_when_the_child_exits_before_a_match() {
        let result = first_json_reply(&sh("exit 1", &[], Duration::from_secs(15)), |_: &Value| {
            Ok(None::<()>)
        });
        assert_eq!(
            result.expect_err("exited").to_string(),
            "/bin/sh exited (1) before answering"
        );
    }

    #[test]
    fn first_json_reply_rejects_when_the_command_is_missing() {
        let request = Request {
            command: "hometop-no-such-command".to_string(),
            ..sh("", &[], Duration::from_secs(15))
        };
        assert!(first_json_reply(&request, |_: &Value| Ok(None::<()>)).is_err());
    }

    #[test]
    fn a_pick_error_rejects() {
        let result = first_json_reply(
            &sh(
                r#"echo '{"id":2}'; exec sleep 10"#,
                &[],
                Duration::from_secs(15),
            ),
            |_: &Value| Err::<Option<()>, String>("codex: bad".to_string()),
        );
        assert_eq!(result.expect_err("picked error").to_string(), "codex: bad");
    }
}
