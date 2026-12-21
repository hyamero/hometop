//! The process list from `/bin/ps`.

use crate::core::exec;
use crate::core::num::{is_js_space, js_to_number};
use crate::state::Proc;
use std::collections::HashMap;
use std::io;
use std::thread;
use std::time::Duration;

const PS: &str = "/bin/ps";
const PS_TIMEOUT: Duration = Duration::from_secs(5);

/// Lines as a multiline JavaScript regex sees them: `^` and `$` also stop at `\r`, U+2028 and U+2029.
fn js_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// A non-empty run of `wanted` characters that whitespace follows, and what comes after it.
fn field(text: &str, wanted: impl Fn(char) -> bool) -> Option<(&str, &str)> {
    let end = text.find(|c: char| !wanted(c)).unwrap_or(text.len());
    let rest = &text[end..];
    (end > 0 && rest.starts_with(is_js_space)).then_some((&text[..end], rest))
}

/// `\s+(.+)$`: what follows the whitespace, or the last whitespace character when nothing else does.
fn tail(rest: &str) -> Option<&str> {
    let trimmed = rest.trim_start_matches(is_js_space);
    if !trimmed.is_empty() {
        return Some(trimmed);
    }
    let last = rest.char_indices().last()?.0;
    (last > 0).then(|| &rest[last..])
}

fn ps_row(line: &str) -> Option<Proc> {
    let line = line.trim_start_matches(is_js_space);
    let (pid, rest) = field(line, |c| c.is_ascii_digit())?;
    let (cpu, rest) = field(rest.trim_start_matches(is_js_space), |c| {
        c.is_ascii_digit() || c == '.'
    })?;
    let (rss, rest) = field(rest.trim_start_matches(is_js_space), |c| c.is_ascii_digit())?;
    let (user, rest) = field(rest.trim_start_matches(is_js_space), |c| !is_js_space(c))?;
    let name = tail(rest)?;
    Some(Proc {
        pid: pid.parse().ok()?,
        cpu: js_to_number(cpu),
        rss: js_to_number(rss) * 1024.0,
        user: user.to_string(),
        name: name.to_string(),
        command: name.to_string(),
    })
}

/// Rows of `ps -Aceo pid,pcpu,rss,user,comm`, whose last column can hold spaces.
pub fn parse_ps(text: &str) -> Vec<Proc> {
    js_lines(text).filter_map(ps_row).collect()
}

/// `ps -o args` prints the whole command line, which can hold spaces anywhere, so it comes from a call of its own.
pub fn with_commands(processes: Vec<Proc>, args: &str) -> Vec<Proc> {
    let mut commands = HashMap::new();
    for line in js_lines(args) {
        let line = line.trim_start_matches(is_js_space);
        let Some((pid, rest)) = field(line, |c| c.is_ascii_digit()) else {
            continue;
        };
        if let (Ok(pid), Some(command)) = (pid.parse::<u32>(), tail(rest)) {
            commands.insert(pid, command);
        }
    }
    processes
        .into_iter()
        .map(|proc| match commands.get(&proc.pid) {
            Some(command) => Proc {
                command: command.to_string(),
                ..proc
            },
            None => proc,
        })
        .collect()
}

/// Every process, busiest first, with its command line. A failed `ps` shows as an empty list, so a
/// caller records `unwrap_or_default()`; the error says why for logging.
pub fn processes() -> io::Result<Vec<Proc>> {
    let (list, args) = thread::scope(|scope| {
        let args = scope.spawn(|| exec::run(PS, &["-Aeo", "pid,args"], PS_TIMEOUT));
        let list = exec::run(PS, &["-Aceo", "pid,pcpu,rss,user,comm", "-r"], PS_TIMEOUT);
        (list, args.join())
    });
    let list = list.map_err(|error| io::Error::other(format!("ps failed: {error:?}")))?;
    let args = args.ok().and_then(Result::ok).unwrap_or_default();
    Ok(with_commands(parse_ps(&list), &args))
}

/// Lists processes for the System tab's proc box, keeping what the OS's reader needs from one
/// list to the next.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct ProcessLister;

#[cfg(target_os = "macos")]
impl ProcessLister {
    pub fn new() -> Self {
        Self
    }

    pub fn list(&mut self) -> io::Result<Vec<Proc>> {
        processes()
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod linux_parse;
#[cfg(target_os = "linux")]
pub use linux::ProcessLister;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
mod windows_parse;
#[cfg(windows)]
pub use windows::ProcessLister;

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = include_str!("../../tests/fixtures/system/ps.txt");

    fn proc(pid: u32, cpu: f64, rss: f64, user: &str, name: &str, command: &str) -> Proc {
        Proc {
            pid,
            cpu,
            rss,
            user: user.into(),
            name: name.into(),
            command: command.into(),
        }
    }

    #[test]
    fn parse_ps_reads_processes_with_their_user_and_spaces_in_their_names() {
        let processes = parse_ps(PS);
        assert_eq!(
            processes[0],
            proc(
                409,
                45.7,
                72000.0 * 1024.0,
                "_windowserver",
                "WindowServer",
                "WindowServer"
            )
        );
        assert_eq!(processes.len(), 14);
        assert_eq!(
            parse_ps("  PID  %CPU    RSS USER COMM\n  12   1.5   2048 octo Google Chrome Helper\n"),
            vec![proc(
                12,
                1.5,
                2048.0 * 1024.0,
                "octo",
                "Google Chrome Helper",
                "Google Chrome Helper"
            )]
        );
    }

    #[test]
    fn parse_ps_keeps_a_malformed_cpu_as_nan() {
        let processes = parse_ps("  7 1.2.3 10 root launchd\n");
        assert_eq!(processes.len(), 1);
        assert!(processes[0].cpu.is_nan());
    }

    #[test]
    fn parse_ps_splits_lines_where_javascript_does() {
        let names: Vec<String> = parse_ps("1 0.0 1 a one\r2 0.0 1 b two\u{2028}3 0.0 1 c three")
            .into_iter()
            .map(|proc| proc.name)
            .collect();
        assert_eq!(names, ["one", "two", "three"]);
    }

    #[test]
    fn with_commands_gives_each_process_its_full_command_line_from_a_second_ps() {
        let processes = parse_ps(
            "  PID  %CPU    RSS USER COMM\n  12   1.5   2048 octo node\n  13   0.0   10 root launchd\n",
        );
        let args = "  PID ARGS\n   12 node src/main.ts --flag\n";
        let commands: Vec<String> = with_commands(processes, args)
            .into_iter()
            .map(|proc| proc.command)
            .collect();
        assert_eq!(commands, ["node src/main.ts --flag", "launchd"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn processes_include_self() {
        let processes = processes().expect("ps runs");
        let me = std::process::id();
        let mine = processes
            .iter()
            .find(|proc| proc.pid == me)
            .expect("own pid listed");
        assert!(mine.rss > 0.0);
        assert!(mine.command.len() >= mine.name.len());
    }
}
