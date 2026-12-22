//! Line-by-line reading of a child's stdout, split like Node's `readline`.

use crate::core::json::parse_json;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// The first two UTF-8 bytes of U+2028 and U+2029. `0xE2` is never a continuation byte, so these bytes
/// followed by `0xA8` or `0xA9` always decode to one of the two separators.
const SEPARATOR_LEAD: [u8; 2] = [0xE2, 0x80];

/// Splits bytes into lines where `readline` does (`\n`, `\r\n`, a lone `\r`, U+2028 and U+2029),
/// decoding each as lossy UTF-8.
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
                0xA8 | 0xA9 if self.pending.ends_with(&SEPARATOR_LEAD) => {
                    self.pending
                        .truncate(self.pending.len() - SEPARATOR_LEAD.len());
                    on_line(self.take());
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
#[cfg(unix)]
fn status_text(status: ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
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

/// Node's `${signal ?? code}` for an exit; Windows exits carry no signal.
#[cfg(windows)]
fn status_text(status: ExitStatus) -> String {
    status
        .code()
        .map_or_else(|| "null".to_string(), |code| code.to_string())
}

/// What the exit thread waits on: the child's pid, which stays the child's until the caller reaps it.
#[cfg(unix)]
fn exit_watch(child: &Child) -> u32 {
    child.id()
}

/// Blocks until `pid` has exited without reaping it, so the caller can still SIGKILL its own child safely.
#[cfg(unix)]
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

/// What the exit thread waits on: a copy of the child's own handle, taken while the caller holds
/// it, so it names that process however long the wait; `None` when it can't be copied.
#[cfg(windows)]
fn exit_watch(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::AsHandle;
    child.as_handle().try_clone_to_owned().ok()
}

/// Blocks until the process has exited; returns at once with no handle to wait on.
#[cfg(windows)]
fn wait_without_reaping(process: Option<std::os::windows::io::OwnedHandle>) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    if let Some(process) = process {
        // SAFETY: `process` is an open handle, owned here until the wait returns.
        unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
    }
}

/// `JSON.parse`s a line and asks `pick` about it.
fn offer<T>(
    line: &str,
    pick: &mut impl FnMut(&Value) -> Result<Option<T>, String>,
) -> Option<Result<T, String>> {
    let message = parse_json(line)?;
    pick(&message).transpose()
}

/// How long lines already written by an exited child may still be read, in case a grandchild holds stdout open.
/// Node rejects on `exit` at once, so this only gives lines racing the exit a chance.
const DRAIN_AFTER_EXIT: Duration = Duration::from_millis(50);

enum Event {
    Line(String),
    End,
    Exited,
}

fn read_lines(mut stdout: impl Read, events: Sender<Event>) {
    let mut splitter = LineSplitter::default();
    let mut chunk = [0u8; 8192];
    let mut send = |line| {
        let _ = events.send(Event::Line(line));
    };
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => splitter.push(&chunk[..read], &mut send),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    splitter.finish(&mut send);
    let _ = events.send(Event::End);
}

/// Spawns the child, writes `stdin_lines`, and returns the first stdout JSON line `pick` accepts. The child is
/// SIGKILLed once there is an answer, an error, or the timeout passes. Like Node, the call never waits on a
/// grandchild that still holds the pipes or on a child that never reads its stdin: those threads are left to
/// finish on their own.
pub fn first_json_reply<T>(
    request: &Request,
    mut pick: impl FnMut(&Value) -> Result<Option<T>, String>,
) -> Result<T, ReplyError> {
    let deadline = Instant::now() + request.timeout;
    let mut command = Command::new(
        crate::core::exec::program(&request.command, request.env.as_ref())
            .map_err(ReplyError::Spawn)?,
    );
    command
        .args(&request.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(env) = &request.env {
        command.env_clear().envs(env);
    }
    let mut child = command.spawn().map_err(ReplyError::Spawn)?;

    // The writer keeps stdin open until `release` is dropped: Node leaves the pipe open, and some probes stop at EOF.
    let (release, released) = mpsc::channel::<()>();
    if let Some(mut stdin) = child.stdin.take() {
        let text: String = request
            .stdin_lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect();
        thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
            let _ = released.recv();
        });
    }
    let (events, received) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let events = events.clone();
        thread::spawn(move || read_lines(stdout, events));
    }
    let watched = exit_watch(&child);
    thread::spawn(move || {
        wait_without_reaping(watched);
        let _ = events.send(Event::Exited);
    });

    let (mut ended, mut exited) = (false, false);
    let mut until = deadline;
    let outcome = loop {
        match received.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Event::Line(line)) => {
                if let Some(outcome) = offer(&line, &mut pick) {
                    break Some(outcome);
                }
            }
            Ok(Event::End) => ended = true,
            Ok(Event::Exited) => {
                exited = true;
                until = until.min(Instant::now() + DRAIN_AFTER_EXIT);
            }
            Err(_) => break None,
        }
        if ended && exited {
            break None;
        }
    };
    #[cfg(windows)]
    if !exited {
        crate::core::signal::stop_tree(child.id());
    }
    let _ = child.kill();
    let status = child.wait();
    drop(release);

    match outcome {
        Some(Ok(value)) => Ok(value),
        Some(Err(message)) => Err(ReplyError::Picked(message)),
        None if exited => Err(ReplyError::Exited {
            command: request.command.clone(),
            status: status.map_or_else(|error| error.to_string(), status_text),
        }),
        None => Err(ReplyError::TimedOut {
            command: request.command.clone(),
            timeout: request.timeout,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    #[cfg(unix)]
    use serde_json::json;

    fn sh(script: &str, stdin_lines: &[&str], timeout: Duration) -> Request {
        Request {
            command: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: None,
            stdin_lines: stdin_lines.iter().map(|line| line.to_string()).collect(),
            timeout,
        }
    }

    fn split(chunks: &[&str]) -> Vec<String> {
        let mut lines = Vec::new();
        let mut splitter = LineSplitter::default();
        for chunk in chunks {
            splitter.push(chunk.as_bytes(), |line| lines.push(line));
        }
        splitter.finish(|line| lines.push(line));
        lines
    }

    #[test]
    fn lone_cr_and_line_and_paragraph_separators_split_lines() {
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

        assert_eq!(
            split(&["a\u{2028}b\u{2029}c\rd\u{85}e\n"]),
            ["a", "b", "c", "d\u{85}e"]
        );
        assert_eq!(
            split(&["a\u{2028}", "\nb\r", "\nc\u{2028}\u{2029}d"]),
            ["a", "", "b", "c", "", "d"]
        );
        let separator = "\u{2028}".as_bytes();
        let mut lines = Vec::new();
        let mut splitter = LineSplitter::default();
        splitter.push(&[b'x', separator[0]], |line| lines.push(line));
        splitter.push(&separator[1..2], |line| lines.push(line));
        splitter.push(&[separator[2], b'y'], |line| lines.push(line));
        splitter.finish(|line| lines.push(line));
        assert_eq!(lines, ["x", "y"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_grandchild_holding_stdout_does_not_outlast_the_timeout() {
        let started = std::time::Instant::now();
        let request = sh("sleep 4 & exec sleep 10", &[], Duration::from_millis(300));
        let error = first_json_reply(&request, |_: &Value| Ok(None::<()>)).expect_err("timed out");
        assert_eq!(error.to_string(), "/bin/sh timed out after 300 ms");
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_exited_child_rejects_even_while_a_grandchild_holds_stdout() {
        let started = std::time::Instant::now();
        let request = sh("sleep 4 & exit 3", &[], Duration::from_secs(5));
        let error = first_json_reply(&request, |_: &Value| Ok(None::<()>)).expect_err("exited");
        assert_eq!(error.to_string(), "/bin/sh exited (3) before answering");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_never_reads_stdin_does_not_block_the_writes() {
        let started = std::time::Instant::now();
        let big = "x".repeat(256 * 1024);
        let request = sh("exec sleep 10", &[&big], Duration::from_millis(300));
        assert!(first_json_reply(&request, |_: &Value| Ok(None::<()>)).is_err());
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn first_json_reply_resolves_with_the_first_picked_message() {
        let script = r#"echo "starting up"; echo '{"method":"x"}'; read line; echo '{"id":2,"ok":true}'; exec sleep 10"#;
        let result = first_json_reply(
            &sh(script, &["hello"], Duration::from_secs(15)),
            |message: &Value| Ok((message["id"] == 2).then(|| message.clone())),
        );
        assert_eq!(result.expect("reply"), json!({ "id": 2, "ok": true }));
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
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

    #[cfg(windows)]
    #[test]
    fn first_json_reply_rejects_with_the_exit_code_when_the_child_exits_before_a_match() {
        let request = Request {
            command: "cmd".to_string(),
            args: vec!["/c".to_string(), "exit 3".to_string()],
            env: None,
            stdin_lines: Vec::new(),
            timeout: Duration::from_secs(15),
        };
        let result = first_json_reply(&request, |_: &Value| Ok(None::<()>));
        assert_eq!(
            result.expect_err("exited").to_string(),
            "cmd exited (3) before answering"
        );
    }

    /// `cmd` answers and then waits on a grandchild, as an npm `.cmd` shim waits on `node`.
    #[cfg(windows)]
    #[test]
    fn an_answer_stops_the_whole_tree_below_the_child() {
        use crate::core::procinfo::windows_parse::links_to_parent;
        use crate::core::procinfo::{LiveProcesses, ProcInfo, ProcessTable};
        use std::time::Instant;

        let grandchild = || {
            let list = LiveProcesses.list();
            let own = list.iter().find(|proc| proc.pid == std::process::id())?;
            list.iter()
                .filter(|shell| links_to_parent(shell, own))
                .find_map(|shell| {
                    list.iter().find(|proc| {
                        links_to_parent(proc, shell) && proc.name.eq_ignore_ascii_case("waitfor")
                    })
                })
                .cloned()
        };
        let request = Request {
            command: "cmd".to_string(),
            args: vec![
                "/c".to_string(),
                "echo 7& waitfor /t 20 HometopLinesProbe".to_string(),
            ],
            env: None,
            stdin_lines: Vec::new(),
            timeout: Duration::from_secs(15),
        };
        let mut waiting: Option<ProcInfo> = None;
        let started = Instant::now();
        let reply = first_json_reply(&request, |value: &Value| {
            while waiting.is_none() && started.elapsed() < Duration::from_secs(5) {
                waiting = grandchild();
            }
            Ok(value.as_i64())
        });
        assert_eq!(reply.ok(), Some(7));
        let waiting = waiting.expect("waitfor started under cmd");
        let alive = || {
            LiveProcesses
                .list()
                .iter()
                .any(|proc| proc.pid == waiting.pid && proc.start_ms == waiting.start_ms)
        };
        let stopped = Instant::now();
        while alive() {
            assert!(
                stopped.elapsed() < Duration::from_secs(2),
                "waitfor outlived the answer"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn first_json_reply_rejects_when_the_command_is_missing() {
        let request = Request {
            command: "hometop-no-such-command".to_string(),
            ..sh("", &[], Duration::from_secs(15))
        };
        assert!(first_json_reply(&request, |_: &Value| Ok(None::<()>)).is_err());
    }

    #[cfg(unix)]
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

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// `readline`'s lines from text already decoded: split at `\r\n`, `\r`, `\n`, U+2028 and
        /// U+2029, without an empty last line.
        fn readline_lines(text: &str) -> Vec<String> {
            let mut lines = Vec::new();
            let mut line = String::new();
            let mut chars = text.chars().peekable();
            while let Some(ch) = chars.next() {
                match ch {
                    '\r' => {
                        chars.next_if_eq(&'\n');
                        lines.push(std::mem::take(&mut line));
                    }
                    '\n' | '\u{2028}' | '\u{2029}' => lines.push(std::mem::take(&mut line)),
                    _ => line.push(ch),
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
            lines
        }

        fn bytes() -> impl Strategy<Value = Vec<u8>> {
            let piece = prop_oneof![
                Just(b"\r".to_vec()),
                Just(b"\n".to_vec()),
                Just("\u{2028}".as_bytes().to_vec()),
                Just("\u{2029}".as_bytes().to_vec()),
                Just("\u{2027}é".as_bytes().to_vec()),
                Just(vec![0xE2]),
                Just(vec![0xE2, 0x80]),
                Just(vec![0x80, 0xA8]),
                Just(vec![0xA9]),
                Just(vec![0xF0, 0x9F]),
                Just(b"ab".to_vec()),
                any::<u8>().prop_map(|byte| vec![byte]),
            ];
            prop::collection::vec(piece, 0..24).prop_map(|pieces| pieces.concat())
        }

        proptest! {
            #[test]
            fn lines_are_readlines_of_the_lossy_text_however_the_bytes_arrive(
                bytes in bytes(),
                cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..6),
            ) {
                let mut cuts: Vec<usize> = cuts.iter().map(|cut| cut.index(bytes.len() + 1)).collect();
                cuts.sort_unstable();
                let mut lines = Vec::new();
                let mut splitter = LineSplitter::default();
                let mut from = 0;
                for cut in cuts.into_iter().chain([bytes.len()]) {
                    splitter.push(&bytes[from..cut], |line| lines.push(line));
                    from = cut;
                }
                splitter.finish(|line| lines.push(line));
                prop_assert_eq!(lines, readline_lines(&String::from_utf8_lossy(&bytes)));
            }
        }
    }
}
