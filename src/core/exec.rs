//! Commands run with Node `execFile`'s contract: stdout on a zero exit, an error otherwise.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Node's `maxBuffer`, applied to stdout and stderr each.
const MAX_BUFFER: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum ExecError {
    NotFound,
    Spawn(std::io::Error),
    Failed {
        code: Option<i32>,
        signal: Option<i32>,
        stderr: String,
    },
    TimedOut {
        stderr: String,
    },
    TooLarge {
        stderr: String,
    },
}

impl ExecError {
    pub fn stderr(&self) -> &str {
        match self {
            ExecError::NotFound | ExecError::Spawn(_) => "",
            ExecError::Failed { stderr, .. }
            | ExecError::TimedOut { stderr }
            | ExecError::TooLarge { stderr } => stderr,
        }
    }
}

enum Event {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Overflow,
}

fn drain(mut stream: impl Read, limit: usize, sender: Sender<Event>, done: fn(Vec<u8>) -> Event) {
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                data.extend_from_slice(&chunk[..read]);
                if data.len() > limit {
                    let _ = sender.send(Event::Overflow);
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = sender.send(done(data));
}

fn stop(child: &mut Child) {
    #[cfg(windows)]
    crate::core::signal::stop_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn exit_signal(status: ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(windows)]
fn exit_signal(_status: ExitStatus) -> Option<i32> {
    None
}

fn text(bytes: Option<Vec<u8>>) -> String {
    bytes
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// Runs `command` to completion within `timeout`, SIGKILLing it at the deadline.
pub fn run(command: &str, args: &[&str], timeout: Duration) -> Result<String, ExecError> {
    run_with_limit(command, args, None, timeout, MAX_BUFFER)
}

/// [`run`] with `env` as the child's whole environment; `command` is looked up on its `PATH`.
pub fn run_in(
    env: &HashMap<String, String>,
    command: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, ExecError> {
    run_with_limit(command, args, Some(env), timeout, MAX_BUFFER)
}

/// `command` as the child runs it. A bare name looked up on a child's own `PATH` makes std fork rather than
/// posix_spawn, and macOS libmalloc then writes a warning from the fork to our terminal before stderr is redirected.
#[cfg(unix)]
pub(crate) fn program(
    command: &str,
    env: Option<&HashMap<String, String>>,
) -> std::io::Result<PathBuf> {
    Ok(env
        .and_then(|env| env.get("PATH"))
        .filter(|_| !command.chars().any(std::path::is_separator))
        .and_then(|search| crate::core::paths::which_on(search, command))
        .unwrap_or_else(|| PathBuf::from(command)))
}

/// `command` as the child runs it: a bare name given a child environment is looked up on that
/// environment's `PATH` alone, as Windows would also look in our own `PATH` and its own folders.
#[cfg(windows)]
pub(crate) fn program(
    command: &str,
    env: Option<&HashMap<String, String>>,
) -> std::io::Result<PathBuf> {
    use crate::core::paths::{env_var, which_in};
    match env {
        Some(env) if !command.chars().any(std::path::is_separator) => which_in(
            env_var(env, "PATH").unwrap_or_default(),
            command,
            env_var(env, "PATHEXT"),
        )
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound)),
        _ => Ok(PathBuf::from(command)),
    }
}

fn spawn_error(error: std::io::Error) -> ExecError {
    if error.kind() == std::io::ErrorKind::NotFound {
        ExecError::NotFound
    } else {
        ExecError::Spawn(error)
    }
}

fn run_with_limit(
    command: &str,
    args: &[&str],
    env: Option<&HashMap<String, String>>,
    timeout: Duration,
    limit: usize,
) -> Result<String, ExecError> {
    let deadline = Instant::now() + timeout;
    let mut command_line = Command::new(program(command, env).map_err(spawn_error)?);
    command_line
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(env) = env {
        command_line.env_clear().envs(env);
    }
    let mut child = command_line.spawn().map_err(spawn_error)?;
    // execFile leaves the child's stdin an open pipe; a command that reads it waits rather than seeing EOF.
    let stdin = child.stdin.take();
    let (sender, receiver) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let sender = sender.clone();
        thread::spawn(move || drain(stdout, limit, sender, Event::Stdout));
    }
    if let Some(stderr) = child.stderr.take() {
        let sender = sender.clone();
        thread::spawn(move || drain(stderr, limit, sender, Event::Stderr));
    }
    drop(sender);

    let (mut stdout, mut stderr) = (None, None);
    while stdout.is_none() || stderr.is_none() {
        match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Event::Stdout(data)) => stdout = Some(data),
            Ok(Event::Stderr(data)) => stderr = Some(data),
            Ok(Event::Overflow) => {
                stop(&mut child);
                return Err(ExecError::TooLarge {
                    stderr: text(stderr),
                });
            }
            Err(RecvTimeoutError::Timeout) => {
                stop(&mut child);
                return Err(ExecError::TimedOut {
                    stderr: text(stderr),
                });
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            Ok(None) => {
                stop(&mut child);
                return Err(ExecError::TimedOut {
                    stderr: text(stderr),
                });
            }
            Err(error) => return Err(ExecError::Spawn(error)),
        }
    };
    drop(stdin);
    if status.success() {
        Ok(text(stdout))
    } else {
        Err(ExecError::Failed {
            code: status.code(),
            signal: exit_signal(status),
            stderr: text(stderr),
        })
    }
}

/// stdout, or `""` when the command fails in any way, partial output included.
pub fn output_or_empty(command: &str, args: &[&str], timeout: Duration) -> String {
    run(command, args, timeout).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::path::Path;
    use std::time::Instant;

    const SECOND: Duration = Duration::from_secs(1);

    #[cfg(unix)]
    #[test]
    fn a_child_environment_names_the_program_by_its_path_on_that_path() {
        let (env, dir) = crate::providers::fake::tool("probe", "true");
        let program = |command, env| program(command, env).expect("a program");
        assert_eq!(program("probe", Some(&env.vars)), dir.join("probe"));
        assert_eq!(
            program("/bin/echo", Some(&env.vars)),
            Path::new("/bin/echo")
        );
        assert_eq!(program("missing", Some(&env.vars)), Path::new("missing"));
        assert_eq!(program("probe", None), Path::new("probe"));
    }

    #[cfg(windows)]
    #[test]
    fn a_child_environment_alone_chooses_the_program() {
        let dir = crate::core::test_dir("exec-program");
        std::fs::write(dir.join("probe.cmd"), "@exit /b 0\r\n").expect("write probe");
        let env = HashMap::from([("Path".to_string(), dir.display().to_string())]);
        assert_eq!(
            program("probe", Some(&env)).expect("probe"),
            dir.join("probe.CMD")
        );
        assert_eq!(
            program("cmd", Some(&env)).map_err(|error| error.kind()),
            Err(std::io::ErrorKind::NotFound)
        );
        assert!(matches!(
            run_in(&env, "cmd", &["/c", "exit"], SECOND * 5),
            Err(ExecError::NotFound)
        ));
        assert_eq!(program("cmd", None).expect("cmd"), PathBuf::from("cmd"));
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_exit_gives_empty() {
        assert_eq!(
            output_or_empty("/bin/sh", &["-c", "echo partial; exit 3"], SECOND * 5),
            ""
        );
        match run(
            "/bin/sh",
            &["-c", "echo partial; echo 'gh auth login' >&2; exit 3"],
            SECOND * 5,
        ) {
            Err(ExecError::Failed {
                code: Some(3),
                signal: None,
                stderr,
            }) => assert_eq!(stderr, "gh auth login\n"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_missing_command_is_not_found() {
        assert!(matches!(
            run("hometop-no-such-command", &[], SECOND),
            Err(ExecError::NotFound)
        ));
        assert_eq!(output_or_empty("hometop-no-such-command", &[], SECOND), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_command_is_killed_at_the_timeout() {
        let started = Instant::now();
        let result = run(
            "/bin/sh",
            &["-c", "echo early; exec sleep 5"],
            Duration::from_millis(200),
        );
        assert!(
            matches!(result, Err(ExecError::TimedOut { .. })),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(windows)]
    #[test]
    fn a_slow_command_is_killed_at_the_timeout() {
        let started = Instant::now();
        let result = run(
            "cmd",
            &["/c", "ping", "-n", "30", "127.0.0.1"],
            Duration::from_millis(200),
        );
        assert!(
            matches!(result, Err(ExecError::TimedOut { .. })),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn run_in_gives_the_child_only_the_given_environment() {
        let env = HashMap::from([
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOMETOP_PROBE".to_string(), "yes".to_string()),
        ]);
        assert_eq!(
            run_in(
                &env,
                "sh",
                &["-c", "printf '%s|%s' \"$HOMETOP_PROBE\" \"${HOME-unset}\""],
                SECOND * 5
            )
            .expect("run"),
            "yes|unset"
        );
    }

    #[cfg(unix)]
    #[test]
    fn invalid_utf8_is_replaced() {
        assert_eq!(
            run("/bin/sh", &["-c", "printf 'a\\377b'"], SECOND * 5).expect("run"),
            "a\u{FFFD}b"
        );
    }

    #[cfg(unix)]
    #[test]
    fn output_over_the_buffer_limit_gives_empty() {
        let result = run_with_limit(
            "/bin/sh",
            &["-c", "printf '0123456789'"],
            None,
            SECOND * 5,
            4,
        );
        assert!(
            matches!(result, Err(ExecError::TooLarge { .. })),
            "{result:?}"
        );
        assert_eq!(
            run_with_limit("/bin/sh", &["-c", "printf '0123'"], None, SECOND * 5, 4).expect("run"),
            "0123"
        );
    }
}
