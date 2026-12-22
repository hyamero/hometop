//! What the Windows process table makes of Win32's answers, kept apart from the calls so the Unix
//! test runs check it too.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::net::IpAddr;
use std::path::PathBuf;

use super::{Bind, Listener, ProcInfo, collapse};
use crate::core::platform::program_name_on;

const FNV_OFFSET_BASIS: u32 = 0x811c_9dc5;
const FNV_PRIME: u32 = 0x0100_0193;
const BACKSLASH: u16 = b'\\' as u16;
const COLON: u16 = b':' as u16;

pub use crate::core::time::filetime_ms;

/// Toolhelp's image file name without `.exe`, whatever its case.
pub fn process_name(exe_file: &str) -> String {
    program_name_on(true, exe_file).to_string()
}

/// One row of the extended TCP table, as Win32 gives it.
pub struct TcpRow {
    pub pid: u32,
    pub addr: IpAddr,
    /// `dwLocalPort`: the port in network byte order, in the low 16 bits.
    pub port_be: u32,
}

/// The pid's listening sockets, one per port with the widest bind.
pub fn listeners(rows: &[TcpRow], pid: u32) -> Vec<Listener> {
    collapse(
        rows.iter()
            .filter(|row| row.pid == pid)
            .map(|row| Listener {
                port: (row.port_be as u16).swap_bytes(),
                bind: Bind::of(row.addr),
            }),
    )
}

fn is_known_start(proc: &ProcInfo) -> bool {
    proc.start_ms > 0.0
}

/// Whether `parent` really is `child`'s parent rather than a later process that reused the pid:
/// it must have started at or before the child, and an unknown start proves neither.
pub(crate) fn links_to_parent(child: &ProcInfo, parent: &ProcInfo) -> bool {
    child.ppid == parent.pid
        && child.pid != parent.pid
        && is_known_start(child)
        && is_known_start(parent)
        && parent.start_ms <= child.start_ms
}

/// Sets each `pgid` to the process's job root, Windows' stand-in for a process group: the topmost
/// ancestor still below a shell or terminal host, reached through real parents only.
pub fn job_roots(list: &mut [ProcInfo], is_shell_or_host: impl Fn(&str) -> bool) {
    let roots: Vec<u32> = {
        let by_pid: HashMap<u32, &ProcInfo> = list.iter().map(|proc| (proc.pid, proc)).collect();
        list.iter()
            .map(|proc| job_root(&by_pid, proc, &is_shell_or_host))
            .collect()
    };
    for (proc, root) in list.iter_mut().zip(roots) {
        proc.pgid = root;
    }
}

fn job_root(
    by_pid: &HashMap<u32, &ProcInfo>,
    proc: &ProcInfo,
    is_shell_or_host: &impl Fn(&str) -> bool,
) -> u32 {
    let mut root = proc;
    let mut seen = HashSet::from([proc.pid]);
    while let Some(&parent) = by_pid.get(&root.ppid) {
        if !links_to_parent(root, parent)
            || is_shell_or_host(&parent.name)
            || !seen.insert(parent.pid)
        {
            break;
        }
        root = parent;
    }
    root.pid
}

/// `root` and everything below it through real parents, each before its own parent, so `root` is
/// last. A process is listed once even if the parent links loop.
pub fn tree_order(list: &[ProcInfo], root: u32) -> Vec<u32> {
    let mut order = Vec::new();
    let mut seen = HashSet::from([root]);
    push_subtree(list, root, &mut seen, &mut order);
    order
}

fn push_subtree(list: &[ProcInfo], pid: u32, seen: &mut HashSet<u32>, order: &mut Vec<u32>) {
    if let Some(parent) = list.iter().find(|proc| proc.pid == pid) {
        for child in list.iter().filter(|child| links_to_parent(child, parent)) {
            if seen.insert(child.pid) {
                push_subtree(list, child.pid, seen, order);
            }
        }
    }
    order.push(pid);
}

/// A stand-in for a uid: FNV-1a 32 over the SID's bytes, equal for equal SIDs.
pub fn uid_of_sid(sid: &[u8]) -> u32 {
    sid.iter().fold(FNV_OFFSET_BASIS, |hash, &byte| {
        (hash ^ u32::from(byte)).wrapping_mul(FNV_PRIME)
    })
}

/// The uid of a listed process whose user can't be read (another user's, a protected one).
const UNKNOWN_USER: u32 = u32::MAX;
/// hometop's own uid when its user can't be read: no listed process has it.
const UNKNOWN_OWN_USER: u32 = u32::MAX - 1;

/// A listed process's uid: its user's, else `UNKNOWN_USER`; never `UNKNOWN_OWN_USER`.
pub fn listed_uid(user: Option<u32>) -> u32 {
    user.filter(|&uid| uid != UNKNOWN_OWN_USER)
        .unwrap_or(UNKNOWN_USER)
}

/// hometop's own uid: its user's, else one no listed process has, so none passes for its own.
pub fn own_uid(user: Option<u32>) -> u32 {
    user.filter(|&uid| uid != UNKNOWN_USER)
        .unwrap_or(UNKNOWN_OWN_USER)
}

/// What a call that fills a buffer of UTF-16 units answered.
pub enum Filled {
    Units(usize),
    TooSmall,
    Failed,
}

/// The units `fill` writes into a buffer of `first` units that doubles, up to `max`, while
/// `fill` finds it too small.
pub fn read_growing(
    first: usize,
    max: usize,
    mut fill: impl FnMut(&mut [u16]) -> Filled,
) -> Option<Vec<u16>> {
    let mut len = first.min(max);
    loop {
        let mut units = vec![0u16; len];
        match fill(&mut units) {
            Filled::Units(count) if count <= len => {
                units.truncate(count);
                return Some(units);
            }
            Filled::TooSmall if len < max => len = (len * 2).min(max),
            _ => return None,
        }
    }
}

/// A path from UTF-16 units, without a trailing `\` unless it is a root such as `C:\`.
pub fn utf16_path(units: &[u16]) -> PathBuf {
    let units = match units {
        [.., COLON, BACKSLASH] | [BACKSLASH] => units,
        [inside @ .., BACKSLASH] => inside,
        _ => units,
    };
    PathBuf::from(wide_os_string(units))
}

#[cfg(windows)]
fn wide_os_string(units: &[u16]) -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(units)
}

#[cfg(not(windows))]
fn wide_os_string(units: &[u16]) -> OsString {
    String::from_utf16_lossy(units).into()
}

fn is_blank(ch: char) -> bool {
    ch == ' ' || ch == '\t'
}

fn skip_blanks(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while chars.next_if(|&ch| is_blank(ch)).is_some() {}
}

/// A command line split by `CommandLineToArgvW`'s rules, which differ from the C runtime's.
/// - The program name ends at the next quote when it opens with one, else at the first blank,
///   with any quotes in it kept.
/// - After it, `2n` backslashes before a quote give `n` and the quote toggles quoting; `2n + 1`
///   give `n` and a literal quote. Other backslashes are literal.
/// - A run of quotes is counted with the open quote, if any: each third gives a literal quote and
///   the count starts again, and a count left at two closes quoting, so `"a""b c" d` splits into
///   `a"b` and `c d`.
pub fn split_command_line(line: &str) -> Vec<String> {
    let mut chars = line.chars().peekable();
    if chars.peek().is_none() {
        return Vec::new();
    }
    let mut program = String::new();
    if chars.next_if_eq(&'"').is_some() {
        program.extend(chars.by_ref().take_while(|&ch| ch != '"'));
    } else {
        while let Some(ch) = chars.next_if(|&ch| !is_blank(ch)) {
            program.push(ch);
        }
    }
    let mut args = vec![program];
    skip_blanks(&mut chars);
    if chars.peek().is_none() {
        return args;
    }

    let mut arg = String::new();
    let mut quotes = 0;
    let mut backslashes = 0;
    while let Some(ch) = chars.next() {
        match ch {
            ch if is_blank(ch) && quotes == 0 => {
                args.push(std::mem::take(&mut arg));
                skip_blanks(&mut chars);
                if chars.peek().is_none() {
                    return args;
                }
                backslashes = 0;
            }
            '\\' => {
                arg.push(ch);
                backslashes += 1;
            }
            '"' => {
                if backslashes % 2 == 0 {
                    arg.truncate(arg.len() - backslashes / 2);
                    quotes += 1;
                } else {
                    arg.truncate(arg.len() - backslashes / 2 - 1);
                    arg.push('"');
                }
                backslashes = 0;
                while chars.next_if_eq(&'"').is_some() {
                    quotes += 1;
                    if quotes == 3 {
                        arg.push('"');
                        quotes = 0;
                    }
                }
                if quotes == 2 {
                    quotes = 0;
                }
            }
            _ => {
                arg.push(ch);
                backslashes = 0;
            }
        }
    }
    args.push(arg);
    args
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::platform::is_terminal_name_on;
    use crate::core::time::js_date_parse;

    const SAMPLES: &str = include_str!("../../../tests/fixtures/proc/windows/samples.txt");

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    fn position(order: &[u32], pid: u32) -> usize {
        order.iter().position(|&id| id == pid).expect("listed")
    }

    #[test]
    fn a_tree_lists_children_before_their_parents_and_the_root_last() {
        let list = [
            proc(1, 0, "root", 10.0),
            proc(2, 1, "child", 20.0),
            proc(3, 2, "grandchild", 30.0),
            proc(4, 1, "other", 25.0),
            proc(5, 9, "stranger", 12.0),
        ];
        let order = tree_order(&list, 1);
        assert_eq!(order.len(), 4);
        assert_eq!(order.last(), Some(&1));
        assert!(position(&order, 3) < position(&order, 2));
        assert!(position(&order, 2) < position(&order, 1));
        assert!(position(&order, 4) < position(&order, 1));
        assert!(!order.contains(&5));
    }

    #[test]
    fn a_tree_skips_a_process_whose_parent_started_after_it() {
        let list = [
            proc(1, 0, "root", 50.0),
            proc(2, 1, "reused", 20.0),
            proc(3, 2, "below", 60.0),
        ];
        assert_eq!(tree_order(&list, 1), [1]);
    }

    #[test]
    fn a_tree_ends_on_a_loop_of_parents() {
        let list = [proc(1, 2, "a", 10.0), proc(2, 1, "b", 10.0)];
        let order = tree_order(&list, 1);
        assert_eq!(order.len(), 2);
        assert_eq!(order.last(), Some(&1));
    }

    #[test]
    fn a_tree_of_a_missing_root_is_the_root_alone() {
        assert_eq!(tree_order(&[], 7), [7]);
    }

    fn proc(pid: u32, ppid: u32, name: &str, start_ms: f64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            pgid: pid,
            uid: 0,
            name: name.into(),
            start_ms,
        }
    }

    fn roots(mut list: Vec<ProcInfo>) -> Vec<(u32, u32)> {
        job_roots(&mut list, |name| is_terminal_name_on(true, name));
        list.iter().map(|proc| (proc.pid, proc.pgid)).collect()
    }

    /// `key=value` from a sampled `pid=… ppid=… name=… start=…` line.
    fn field<'a>(line: &'a str, key: &str) -> &'a str {
        line.split(' ')
            .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("{key} in {line}"))
    }

    /// `name.exe(pid)` or `name.exe(pid start=…)` from a sampled chain.
    fn chain_link(link: &str) -> (&str, u32, Option<&str>) {
        let (name, inside) = link.split_once('(').expect("link name");
        let inside = inside.strip_suffix(')').expect("link close");
        let (pid, start) = match inside.split_once(" start=") {
            Some((pid, start)) => (pid, Some(start)),
            None => (inside, None),
        };
        (name, pid.parse().expect("link pid"), start)
    }

    /// The sampled processes and every parent their chains name, with each start the samples give.
    fn sample_processes() -> Vec<ProcInfo> {
        let mut by_pid: BTreeMap<u32, ProcInfo> = BTreeMap::new();
        for line in SAMPLES.lines() {
            let line = line.trim_start();
            if let Some(chain) = line.strip_prefix("chain=") {
                let links: Vec<_> = chain.split(" <- ").map(chain_link).collect();
                for (at, &(name, pid, start)) in links.iter().enumerate() {
                    let proc = by_pid
                        .entry(pid)
                        .or_insert_with(|| proc(pid, 0, &process_name(name), 0.0));
                    if let Some(&(_, ppid, _)) = links.get(at + 1) {
                        proc.ppid = ppid;
                    }
                    if let Some(start) = start {
                        proc.start_ms = js_date_parse(start);
                    }
                }
            }
        }
        for line in SAMPLES.lines().filter(|line| line.starts_with("pid=")) {
            let pid: u32 = field(line, "pid").parse().expect("pid");
            by_pid.get_mut(&pid).expect("chained").start_ms = js_date_parse(field(line, "start"));
        }
        by_pid.into_values().collect()
    }

    #[test]
    fn a_job_root_is_the_topmost_process_below_a_shell() {
        let list = vec![
            proc(1, 0, "explorer", 10.0),
            proc(2, 1, "pwsh", 20.0),
            proc(3, 2, "node", 30.0),
            proc(4, 3, "node", 40.0),
        ];
        assert_eq!(roots(list), [(1, 1), (2, 2), (3, 3), (4, 3)]);
    }

    #[test]
    fn a_parent_that_started_after_its_child_is_a_reused_pid() {
        let list = vec![
            proc(7, 0, "service", 50.0),
            proc(3, 7, "node", 30.0),
            proc(4, 3, "node", 40.0),
        ];
        assert_eq!(roots(list), [(7, 7), (3, 3), (4, 3)]);
    }

    #[test]
    fn a_parent_that_started_with_its_child_is_its_parent() {
        let list = vec![proc(3, 0, "node", 30.0), proc(4, 3, "node", 30.0)];
        assert_eq!(roots(list), [(3, 3), (4, 3)]);
    }

    #[test]
    fn a_missing_parent_leaves_a_process_its_own_root() {
        assert_eq!(roots(vec![proc(5, 99, "node", 30.0)]), [(5, 5)]);
    }

    #[test]
    fn an_unknown_start_never_links() {
        let unknown_parent = vec![proc(3, 0, "node", 0.0), proc(4, 3, "node", 40.0)];
        assert_eq!(roots(unknown_parent), [(3, 3), (4, 4)]);
        let unknown_child = vec![proc(3, 0, "node", 30.0), proc(4, 3, "node", 0.0)];
        assert_eq!(roots(unknown_child), [(3, 3), (4, 4)]);
    }

    #[test]
    fn a_process_named_as_its_own_parent_is_its_own_root() {
        assert_eq!(roots(vec![proc(0, 0, "[System Process]", 10.0)]), [(0, 0)]);
    }

    #[test]
    fn sampled_agents_under_rex_and_powershell_lead_their_own_jobs() {
        let roots: BTreeMap<u32, u32> = roots(sample_processes()).into_iter().collect();
        assert_eq!(roots[&22676], 22676, "claude <- rex");
        assert_eq!(roots[&13636], 22676, "claude <- claude <- rex");
        assert_eq!(roots[&29024], 29024, "claude <- powershell <- rex");
        assert_eq!(roots[&23884], 29024, "claude <- claude <- powershell");
        assert_eq!(roots[&47952], 47952, "powershell <- rex");
        assert_eq!(roots[&43840], 14224, "node <- Raycast");
    }

    #[test]
    fn a_sampled_claude_proc_start_is_its_process_start() {
        let session = SAMPLES
            .lines()
            .find(|line| line.starts_with("22676.json:"))
            .expect("session sample");
        let proc_start: u64 = field(session, "procStart").parse().expect("procStart");
        let process = SAMPLES
            .lines()
            .find(|line| line.starts_with("pid=22676 "))
            .expect("process sample");
        let start = js_date_parse(field(process, "start"));
        assert!(
            (filetime_ms(proc_start) - start).abs() < 1.0,
            "{} vs {start}",
            filetime_ms(proc_start)
        );
    }

    #[test]
    fn a_filetime_counts_from_1601_and_one_before_1970_is_unknown() {
        assert_eq!(filetime_ms(116_444_736_000_000_000 + 25_000), 2.5);
        assert_eq!(filetime_ms(1_000), 0.0);
    }

    #[test]
    fn a_process_name_drops_its_exe_extension_only() {
        assert_eq!(process_name("claude.exe"), "claude");
        assert_eq!(process_name("WindowsTerminal.EXE"), "WindowsTerminal");
        assert_eq!(process_name("System"), "System");
        assert_eq!(process_name("[System Process]"), "[System Process]");
        assert_eq!(process_name("exe"), "exe");
        assert_eq!(process_name("node.exe.bak"), "node.exe.bak");
    }

    #[test]
    fn a_sid_hashes_to_a_stable_id() {
        let sid = [1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 7, 0, 0, 0];
        let mut other = sid;
        other[15] = 8;
        assert_eq!(uid_of_sid(&sid), uid_of_sid(&sid.clone()));
        assert_ne!(uid_of_sid(&sid), uid_of_sid(&other));
        assert_eq!(uid_of_sid(b"a"), 0xe40c_292c, "FNV-1a 32 of \"a\"");
    }

    #[test]
    fn no_process_is_hometops_own_when_its_own_user_is_unreadable() {
        let mine = uid_of_sid(b"me");
        assert_eq!(listed_uid(Some(mine)), own_uid(Some(mine)));
        assert_ne!(listed_uid(None), own_uid(Some(mine)));
        for own in [None, Some(UNKNOWN_USER)] {
            for user in [None, Some(mine), Some(UNKNOWN_USER), Some(UNKNOWN_OWN_USER)] {
                assert_ne!(listed_uid(user), own_uid(own), "{own:?} {user:?}");
            }
        }
    }

    #[test]
    fn a_buffer_doubles_until_the_units_fit_or_it_reaches_its_cap() {
        let fill = |needed: usize, sizes: &mut Vec<usize>| {
            read_growing(261, 32_768, |units| {
                sizes.push(units.len());
                if units.len() < needed {
                    return Filled::TooSmall;
                }
                units[..needed].fill(u16::from(b'x'));
                Filled::Units(needed)
            })
        };
        let mut sizes = Vec::new();
        assert_eq!(fill(40, &mut sizes), Some(vec![u16::from(b'x'); 40]));
        assert_eq!(sizes, [261]);

        sizes.clear();
        assert_eq!(fill(600, &mut sizes).map(|units| units.len()), Some(600));
        assert_eq!(sizes, [261, 522, 1044]);

        sizes.clear();
        assert_eq!(fill(40_000, &mut sizes), None);
        assert_eq!(sizes, [261, 522, 1044, 2088, 4176, 8352, 16_704, 32_768]);

        sizes.clear();
        let failed = read_growing(261, 32_768, |units| {
            sizes.push(units.len());
            Filled::Failed
        });
        assert_eq!((failed, sizes), (None, vec![261]));
    }

    #[test]
    fn a_wide_path_keeps_non_ascii_and_loses_its_trailing_backslash() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(
            utf16_path(&wide(r"C:\Users\José Müller\proj\")),
            PathBuf::from(r"C:\Users\José Müller\proj")
        );
        assert_eq!(
            utf16_path(&wide(r"C:\Users\José Müller\proj")),
            PathBuf::from(r"C:\Users\José Müller\proj")
        );
        assert_eq!(utf16_path(&wide(r"C:\")), PathBuf::from(r"C:\"));
    }

    /// Command lines and what the real `CommandLineToArgvW` gives for them on Windows 11.
    fn argv_cases() -> Vec<(&'static str, Vec<&'static str>)> {
        vec![
            (
                r#""C:\Program Files\nodejs\node.exe" "a b" c\\\"d"#,
                vec![r"C:\Program Files\nodejs\node.exe", "a b", r#"c\"d"#],
            ),
            (
                r#"C:\x\prog.exe a\\b "c d\\" e\\\\"f g" "" h"#,
                vec![r"C:\x\prog.exe", r"a\\b", r"c d\", r"e\\f g", "", "h"],
            ),
            ("prog \"a\"\"b\"\tc  ", vec!["prog", "a\"b\tc  "]),
            (r#""C:\odd\"name.exe x"#, vec![r"C:\odd\", "name.exe", "x"]),
            (
                r#""C:\x\app.exe"--flag y"#,
                vec![r"C:\x\app.exe", "--flag", "y"],
            ),
            (
                r#"C:\Program" "Files\x.exe a"#,
                vec![r#"C:\Program""#, r"Files\x.exe a"],
            ),
            (r#"prog "a""b c" d"#, vec!["prog", "a\"b", "c d"]),
            ("prog \"\"", vec!["prog", ""]),
            ("prog a  ", vec!["prog", "a"]),
            ("prog", vec!["prog"]),
        ]
    }

    #[test]
    fn listeners_are_the_pids_rows_collapsed_by_port() {
        let row = |pid, addr: &str, port_be| TcpRow {
            pid,
            addr: addr.parse().unwrap(),
            port_be,
        };
        let rows = [
            row(7, "0.0.0.0", 0x901F),
            row(7, "::1", 0x901F),
            row(8, "127.0.0.1", 0x0BB8_u32.swap_bytes() >> 16),
        ];
        let on = |port, bind| vec![Listener { port, bind }];
        assert_eq!(listeners(&rows, 7), on(8080, Bind::All));
        assert_eq!(listeners(&rows, 8), on(3000, Bind::Loopback));
        assert_eq!(listeners(&rows, 9), vec![]);
    }

    #[test]
    fn a_command_line_splits_as_command_line_to_argv_w_does() {
        for (line, argv) in argv_cases() {
            assert_eq!(split_command_line(line), strings(&argv), "{line:?}");
        }
        assert_eq!(split_command_line(""), Vec::<String>::new());
    }

    #[cfg(windows)]
    #[test]
    fn the_cases_are_what_windows_own_command_line_to_argv_w_gives() {
        for (line, argv) in argv_cases() {
            assert_eq!(windows_argv(line), strings(&argv), "{line:?}");
        }
        for line in sample_command_lines() {
            assert_eq!(split_command_line(line), windows_argv(line), "{line:?}");
        }
    }

    fn sample_command_lines() -> impl Iterator<Item = &'static str> {
        SAMPLES
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("cmd="))
    }

    #[cfg(windows)]
    fn windows_argv(line: &str) -> Vec<String> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
        let wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let mut count = 0;
        // SAFETY: `wide` is NUL-terminated; the answer is checked, read within `count` and freed.
        unsafe {
            let argv = CommandLineToArgvW(wide.as_ptr(), &mut count);
            assert!(!argv.is_null(), "CommandLineToArgvW({line:?}) failed");
            let args = (0..count as usize)
                .map(|at| {
                    let arg = *argv.add(at);
                    let len = (0..).take_while(|&unit| *arg.add(unit) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(arg, len))
                })
                .collect();
            LocalFree(argv.cast());
            args
        }
    }

    #[test]
    fn the_sampled_command_lines_split_as_their_processes_show_them() {
        let raycast = r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\backend";
        let claude = r"C:\Users\me\.local\bin\claude.exe";
        let split: Vec<Vec<String>> = sample_command_lines().map(split_command_line).collect();
        assert_eq!(
            split,
            [
                strings(&[claude, "--", "<prompt>"]),
                strings(&["rg", "--ant-search-server"]),
                strings(&[claude]),
                strings(&["rg", "--ant-search-server"]),
                strings(&[
                    &format!(r"{raycast}\node.exe"),
                    "--enable-etw-stack-walking",
                    "--disable-sigusr1",
                    "--use-system-ca",
                    "--max-semi-space-size=4",
                    &format!(r"{raycast}\index.mjs"),
                ]),
            ]
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// An argument written so that `CommandLineToArgvW` reads it back: plain when it has no
        /// blank or quote, else quoted with the backslashes before each quote doubled.
        fn quote(arg: &str) -> String {
            if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
                return arg.to_string();
            }
            let mut quoted = String::from("\"");
            let mut backslashes = 0;
            for ch in arg.chars() {
                match ch {
                    '\\' => backslashes += 1,
                    '"' => {
                        quoted.push_str(&"\\".repeat(2 * backslashes + 1));
                        quoted.push('"');
                        backslashes = 0;
                    }
                    _ => {
                        quoted.push_str(&"\\".repeat(backslashes));
                        quoted.push(ch);
                        backslashes = 0;
                    }
                }
            }
            quoted.push_str(&"\\".repeat(2 * backslashes));
            quoted.push('"');
            quoted
        }

        fn command_line(program: &str, args: &[String]) -> String {
            let program = if program.is_empty() || program.contains([' ', '\t']) {
                format!("\"{program}\"")
            } else {
                program.to_string()
            };
            std::iter::once(program)
                .chain(args.iter().map(|arg| quote(arg)))
                .collect::<Vec<_>>()
                .join(" ")
        }

        fn procs() -> impl Strategy<Value = Vec<ProcInfo>> {
            prop::collection::vec(
                (
                    0u32..12,
                    prop_oneof![Just(0.0), (1u32..6).prop_map(f64::from)],
                ),
                0..12,
            )
            .prop_map(|rows| {
                rows.into_iter()
                    .enumerate()
                    .map(|(pid, (ppid, start_ms))| ProcInfo {
                        pid: pid as u32,
                        ppid,
                        pgid: 0,
                        uid: 0,
                        name: if ppid % 5 == 0 {
                            "pwsh".into()
                        } else {
                            "node".into()
                        },
                        start_ms,
                    })
                    .collect()
            })
        }

        proptest! {
            #[test]
            fn quoted_arguments_split_back_into_themselves(
                program in "[a-z:\\\\ é]{0,8}",
                args in prop::collection::vec("[a \t\"\\\\é]{0,8}", 0..5),
            ) {
                let line = command_line(&program, &args);
                let mut want = vec![program];
                want.extend(args);
                prop_assert_eq!(split_command_line(&line), want, "{:?}", line);
            }

            #[test]
            fn a_tree_lists_each_descendant_once_below_its_parent_with_the_root_last(
                list in procs(),
                root in 0u32..12,
            ) {
                let order = tree_order(&list, root);
                prop_assert_eq!(order.last(), Some(&root));
                let listed: HashSet<u32> = order.iter().copied().collect();
                prop_assert_eq!(listed.len(), order.len());
                let at = |pid: u32| order.iter().position(|&id| id == pid);
                for (index, &pid) in order[..order.len() - 1].iter().enumerate() {
                    let proc = list.iter().find(|proc| proc.pid == pid).expect("listed procs exist");
                    let parent = list.iter().find(|parent| parent.pid == proc.ppid).expect("a parent");
                    prop_assert!(links_to_parent(proc, parent));
                    prop_assert!(at(parent.pid).is_some_and(|parent_at| parent_at > index));
                }
                if list.iter().any(|proc| proc.pid == root) {
                    for proc in &list {
                        let parent_listed = list
                            .iter()
                            .any(|parent| listed.contains(&parent.pid) && links_to_parent(proc, parent));
                        prop_assert!(!parent_listed || listed.contains(&proc.pid), "{} left out", proc.pid);
                    }
                }
            }

            #[test]
            fn a_job_root_is_reached_through_real_parents_and_stops_below_a_shell(list in procs()) {
                let mut rooted = list.clone();
                job_roots(&mut rooted, |name| name == "pwsh");
                let by_pid: HashMap<u32, &ProcInfo> = list.iter().map(|proc| (proc.pid, proc)).collect();
                for proc in &rooted {
                    let mut at = by_pid[&proc.pid];
                    let mut seen = HashSet::from([at.pid]);
                    while at.pid != proc.pgid {
                        let parent = by_pid.get(&at.ppid).copied();
                        prop_assert!(parent.is_some_and(|parent| links_to_parent(at, parent) && parent.name != "pwsh"));
                        at = parent.unwrap();
                        prop_assert!(seen.insert(at.pid), "the walk to {} loops", proc.pgid);
                    }
                    let root = by_pid[&proc.pgid];
                    if let Some(parent) = by_pid.get(&root.ppid) {
                        prop_assert!(!links_to_parent(root, parent) || parent.name == "pwsh" || seen.contains(&parent.pid));
                    }
                }
            }

            #[test]
            fn a_listed_process_matches_hometops_own_user_only_when_both_are_read_and_equal(
                user in prop::option::of(prop_oneof![any::<u32>(), u32::MAX - 2..=u32::MAX]),
                own in prop::option::of(prop_oneof![any::<u32>(), u32::MAX - 2..=u32::MAX]),
            ) {
                let readable = user.is_some_and(|uid| uid < UNKNOWN_OWN_USER);
                prop_assert_eq!(listed_uid(user) == own_uid(own), readable && user == own);
            }

            #[test]
            fn a_buffer_doubles_from_its_first_size_to_its_cap_until_the_units_fit(
                first in 1usize..300,
                extra in 0usize..5000,
                needed in 0usize..6000,
            ) {
                let max = first + extra;
                let mut sizes = Vec::new();
                let read = read_growing(first, max, |units| {
                    sizes.push(units.len());
                    if units.len() < needed {
                        Filled::TooSmall
                    } else {
                        Filled::Units(needed)
                    }
                });
                prop_assert_eq!(sizes[0], first);
                prop_assert!(sizes.windows(2).all(|pair| pair[1] == (pair[0] * 2).min(max)));
                prop_assert_eq!(read.map(|units| units.len()), (needed <= max).then_some(needed));
                prop_assert!(sizes.iter().rev().skip(1).all(|&size| size < needed));
            }

            #[test]
            fn a_wide_path_loses_one_trailing_backslash_unless_it_is_a_root(path in "[a-zC:\\\\é]{0,8}") {
                let units: Vec<u16> = path.encode_utf16().collect();
                let is_root = path == "\\" || path.ends_with(":\\");
                let want = match path.strip_suffix('\\') {
                    Some(inside) if !is_root => inside,
                    _ => &path,
                };
                prop_assert_eq!(utf16_path(&units).into_os_string(), OsString::from(want));
            }
        }

        #[cfg(windows)]
        proptest! {
            #![proptest_config(ProptestConfig::with_cases(2048))]

            #[test]
            fn any_command_line_splits_as_windows_own_splitter_does(line in "[a \t\"\\\\]{1,16}") {
                prop_assert_eq!(split_command_line(&line), windows_argv(&line), "{:?}", line);
            }
        }
    }
}
