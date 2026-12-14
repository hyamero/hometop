//! Brings forward the terminal a process runs in, found from its ancestors: its tmux pane, its
//! Rex pane, or its Terminal or iTerm2 tab by tty. Any other app it runs under is only brought
//! to the front. Nothing here reads a process's environment, which may hold an agent's keys.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::core::exec::ExecError;
use crate::core::procinfo::ProcessTable;

/// How far up the tree to look; a cycle or a deep chain of shells stops here.
const MAX_ANCESTORS: usize = 64;
const APP_SUFFIX: &str = ".app";
const REX_SERVER_BUNDLE: &str = "Rex Server.app";
const REX_APP_ID: &str = "com.superlogical.rex";
const FOUND: &str = "found";

#[derive(Clone, Debug, PartialEq)]
pub struct Ancestor {
    pub pid: u32,
    pub name: String,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Host {
    Tmux,
    /// `child` is the process the Rex pane started: the ancestor just under Rex's server.
    Rex {
        child: u32,
    },
    Terminal,
    ITerm,
    App {
        bundle: PathBuf,
        name: String,
    },
}

/// The process and its parents, nearest first.
pub fn ancestors(table: &dyn ProcessTable, pid: u32) -> Vec<Ancestor> {
    let parents: HashMap<u32, (u32, String)> = table
        .list()
        .into_iter()
        .map(|proc| (proc.pid, (proc.ppid, proc.name)))
        .collect();
    let mut chain = Vec::new();
    let mut at = pid;
    while let Some((ppid, name)) = parents.get(&at) {
        chain.push(Ancestor {
            pid: at,
            name: name.clone(),
            path: table.path(at),
        });
        if *ppid <= 1 || chain.len() >= MAX_ANCESTORS || chain.iter().any(|seen| seen.pid == *ppid)
        {
            break;
        }
        at = *ppid;
    }
    chain
}

/// The outermost app bundle in `path`, as a helper process sits inside its app's bundle.
fn bundle_of(path: &Path) -> Option<PathBuf> {
    let mut bundle = PathBuf::new();
    for part in path.components() {
        bundle.push(part);
        if part.as_os_str().to_string_lossy().ends_with(APP_SUFFIX) {
            return Some(bundle);
        }
    }
    None
}

/// The nearest ancestor that hosts a terminal, past the process itself.
pub fn host_of(chain: &[Ancestor]) -> Option<Host> {
    for (at, ancestor) in chain.iter().enumerate().skip(1) {
        if ancestor.name == "tmux" {
            return Some(Host::Tmux);
        }
        let Some(bundle) = ancestor.path.as_deref().and_then(bundle_of) else {
            continue;
        };
        let file = bundle
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Some(match file.as_str() {
            REX_SERVER_BUNDLE => Host::Rex {
                child: chain[at - 1].pid,
            },
            "Terminal.app" => Host::Terminal,
            "iTerm.app" | "iTerm2.app" => Host::ITerm,
            _ => Host::App {
                name: file.trim_end_matches(APP_SUFFIX).to_string(),
                bundle,
            },
        });
    }
    None
}

/// Only a plain device path goes into a script.
fn is_tty_path(tty: &str) -> bool {
    tty.strip_prefix("/dev/tty").is_some_and(|rest| {
        !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn terminal_script(tty: &str) -> String {
    format!(
        r#"tell application "Terminal"
  repeat with w in windows
    repeat with t in tabs of w
      if tty of t is "{tty}" then
        set selected of t to true
        set index of w to 1
        activate
        return "{FOUND}"
      end if
    end repeat
  end repeat
end tell"#
    )
}

fn iterm_script(tty: &str) -> String {
    format!(
        r#"tell application "iTerm2"
  repeat with w in windows
    repeat with t in tabs of w
      repeat with s in sessions of t
        if tty of s is "{tty}" then
          select w
          select t
          select s
          activate
          return "{FOUND}"
        end if
      end repeat
    end repeat
  end repeat
end tell"#
    )
}

/// The pane id and session of the tmux pane on `tty`, from `list-panes -a` with
/// `#{pane_tty}\t#{pane_id}\t#{session_name}`.
fn tmux_pane<'a>(listing: &'a str, tty: &str) -> Option<(&'a str, &'a str)> {
    listing.lines().find_map(|line| {
        let mut fields = line.split('\t');
        let (pane_tty, pane, session) = (fields.next()?, fields.next()?, fields.next()?);
        (pane_tty == tty).then_some((pane, session))
    })
}

fn child_pid(process: &str) -> Option<u32> {
    let value: Value = serde_json::from_str(process).ok()?;
    let pid = value.get("child")?.get("pid")?.as_u64()?;
    u32::try_from(pid).ok()
}

fn session_and_window(inspect: &str) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(inspect).ok()?;
    let session = value.get("session_id")?.as_str()?;
    let window = value.get("block")?.get("window_id")?.as_str()?;
    Some((session.to_string(), window.to_string()))
}

fn app_clients(listing: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(listing) else {
        return Vec::new();
    };
    let clients = value.get("clients").and_then(Value::as_array);
    clients
        .into_iter()
        .flatten()
        .filter(|client| {
            client.pointer("/info/kind").and_then(Value::as_str) == Some("app")
                && client.get("connection_state").and_then(Value::as_str) == Some("connected")
        })
        .filter_map(|client| client.get("client_id")?.as_str().map(str::to_string))
        .collect()
}

pub type Runner<'a> = &'a dyn Fn(&str, &[&str]) -> Result<String, ExecError>;

/// Brings forward `host`'s pane or tab for a process on `tty`; what it did, or why it could not.
pub fn bring_forward(host: &Host, tty: Option<&str>, run: Runner) -> Result<String, String> {
    let tty = tty.filter(|tty| is_tty_path(tty));
    match host {
        Host::Tmux => {
            let tty = tty.ok_or("its tmux pane has no terminal")?;
            let format = "#{pane_tty}\t#{pane_id}\t#{session_name}";
            let listing = run("tmux", &["list-panes", "-a", "-F", format])
                .map_err(|_| "couldn't ask tmux for its panes".to_string())?;
            let (pane, session) = tmux_pane(&listing, tty).ok_or("no tmux pane on its terminal")?;
            for verb in ["switch-client", "select-window", "select-pane"] {
                let _ = run("tmux", &[verb, "-t", pane]);
            }
            Ok(format!("picked its pane in tmux session {session}"))
        }
        Host::Rex { child } => rex_forward(*child, run),
        Host::Terminal | Host::ITerm => {
            let (app, script) = match host {
                Host::Terminal => ("Terminal", tty.map(terminal_script)),
                _ => ("iTerm2", tty.map(iterm_script)),
            };
            let found = script
                .and_then(|script| run("osascript", &["-e", &script]).ok())
                .is_some_and(|out| out.trim() == FOUND);
            if found {
                return Ok(format!("brought its {app} tab forward"));
            }
            run("open", &["-a", app]).map_err(|_| format!("couldn't bring {app} forward"))?;
            Ok(format!("brought {app} forward · its tab wasn't found"))
        }
        Host::App { bundle, name } => {
            let bundle = bundle.to_string_lossy();
            run("open", &["-a", &bundle]).map_err(|_| format!("couldn't bring {name} forward"))?;
            Ok(format!("brought {name} forward"))
        }
    }
}

fn rex_forward(child: u32, run: Runner) -> Result<String, String> {
    let blocks = run("rex", &["block", "ls", "-A", "-q", "--short=false"])
        .map_err(|_| "couldn't ask Rex for its panes".to_string())?;
    let block = blocks
        .lines()
        .map(str::trim)
        .filter(|block| !block.is_empty())
        .find(|block| {
            run("rex", &["block", "call", "-b", block, "process"])
                .ok()
                .and_then(|out| child_pid(&out))
                == Some(child)
        })
        .ok_or("no Rex pane runs it")?;
    run("rex", &["focus", "-s", block, block]).map_err(|_| "couldn't focus its Rex pane")?;
    let place = run("rex", &["block", "inspect", block, "--json"])
        .ok()
        .and_then(|out| session_and_window(&out));
    if let Some((session, window)) = place {
        let listing = run("rex", &["client", "ls", "-s", &session, "--json"]).unwrap_or_default();
        let session_arg = format!("session_id={session}");
        let window_arg = format!("window_id={window}");
        for client in app_clients(&listing) {
            let _ = run(
                "rex",
                &[
                    "-C",
                    &client,
                    "do",
                    "session.select",
                    &session_arg,
                    &window_arg,
                ],
            );
        }
    }
    let _ = run("open", &["-b", REX_APP_ID]);
    Ok("picked its Rex pane".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::procinfo::{FakeProcesses, ProcInfo};
    use std::cell::RefCell;

    fn ancestor(pid: u32, name: &str, path: Option<&str>) -> Ancestor {
        Ancestor {
            pid,
            name: name.into(),
            path: path.map(PathBuf::from),
        }
    }

    const REX_SERVER: &str = "/Users/u/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex";

    #[test]
    fn the_chain_runs_from_the_process_up_to_launchd() {
        let proc = |pid, ppid, name: &str| ProcInfo {
            pid,
            ppid,
            name: name.into(),
            ..ProcInfo::default()
        };
        let table = FakeProcesses {
            procs: vec![
                proc(1, 0, "launchd"),
                proc(10, 1, "Terminal"),
                proc(20, 10, "zsh"),
                proc(30, 20, "claude"),
            ],
            paths: HashMap::from([(
                10,
                PathBuf::from(
                    "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
                ),
            )]),
            ..FakeProcesses::default()
        };
        let chain = ancestors(&table, 30);
        let pids: Vec<u32> = chain.iter().map(|ancestor| ancestor.pid).collect();
        assert_eq!(pids, [30, 20, 10]);
        assert_eq!(host_of(&chain), Some(Host::Terminal));
    }

    #[test]
    fn a_parent_loop_ends_the_chain() {
        let proc = |pid, ppid| ProcInfo {
            pid,
            ppid,
            ..ProcInfo::default()
        };
        let table = FakeProcesses {
            procs: vec![proc(5, 6), proc(6, 5)],
            ..FakeProcesses::default()
        };
        assert_eq!(ancestors(&table, 5).len(), 2);
    }

    #[test]
    fn tmux_wins_over_the_app_that_started_its_server() {
        let chain = [
            ancestor(30, "claude", None),
            ancestor(20, "zsh", None),
            ancestor(10, "tmux", Some("/opt/homebrew/bin/tmux")),
        ];
        assert_eq!(host_of(&chain), Some(Host::Tmux));
    }

    #[test]
    fn a_rex_pane_is_found_by_the_process_rex_started() {
        let chain = [
            ancestor(30, "claude", None),
            ancestor(20, "zsh", None),
            ancestor(10, "rex", Some(REX_SERVER)),
        ];
        assert_eq!(host_of(&chain), Some(Host::Rex { child: 20 }));
    }

    #[test]
    fn a_helper_counts_as_the_app_it_ships_in() {
        let helper = "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper.app/Contents/MacOS/Code Helper";
        let chain = [
            ancestor(30, "claude", None),
            ancestor(10, "Code Helper", Some(helper)),
        ];
        assert_eq!(
            host_of(&chain),
            Some(Host::App {
                bundle: PathBuf::from("/Applications/Visual Studio Code.app"),
                name: "Visual Studio Code".into(),
            })
        );
    }

    #[test]
    fn the_process_itself_is_not_its_own_host() {
        let chain = [ancestor(10, "tmux", None)];
        assert_eq!(host_of(&chain), None);
    }

    #[test]
    fn only_a_plain_device_path_reaches_a_script() {
        assert!(is_tty_path("/dev/ttys023"));
        assert!(!is_tty_path("/dev/ttys0\" & do shell script \"x"));
        assert!(!is_tty_path("/dev/tty"));
        assert!(!is_tty_path("ttys023"));
    }

    fn recording<'a>(
        calls: &'a RefCell<Vec<String>>,
        answer: impl Fn(&[&str]) -> Result<String, ExecError> + 'a,
    ) -> impl Fn(&str, &[&str]) -> Result<String, ExecError> + 'a {
        move |program, args| {
            calls
                .borrow_mut()
                .push(format!("{program} {}", args.join(" ")));
            answer(args)
        }
    }

    #[test]
    fn tmux_picks_the_pane_on_the_same_tty() {
        let calls = RefCell::new(Vec::new());
        let run = recording(&calls, |args| match args[0] {
            "list-panes" => Ok("/dev/ttys001\t%1\twork\n/dev/ttys009\t%7\tapi\n".into()),
            _ => Ok(String::new()),
        });
        let said = bring_forward(&Host::Tmux, Some("/dev/ttys009"), &run);
        assert_eq!(said, Ok("picked its pane in tmux session api".into()));
        assert!(
            calls
                .borrow()
                .contains(&"tmux select-pane -t %7".to_string())
        );
    }

    #[test]
    fn a_terminal_tab_not_found_still_brings_the_app_forward() {
        let calls = RefCell::new(Vec::new());
        let run = recording(&calls, |_| Ok(String::new()));
        let said = bring_forward(&Host::Terminal, Some("/dev/ttys004"), &run);
        assert_eq!(
            said,
            Ok("brought Terminal forward · its tab wasn't found".into())
        );
        assert_eq!(calls.borrow().last().unwrap(), "open -a Terminal");
    }

    #[test]
    fn rex_focuses_the_pane_whose_child_matches() {
        let calls = RefCell::new(Vec::new());
        let run = recording(&calls, |args| {
            match args {
            ["block", "ls", ..] => Ok("block:a\nblock:b\n".into()),
            ["block", "call", "-b", "block:a", _] => Ok(r#"{"child":{"pid":11}}"#.into()),
            ["block", "call", "-b", "block:b", _] => Ok(r#"{"child":{"pid":20}}"#.into()),
            ["block", "inspect", ..] => {
                Ok(r#"{"session_id":"session:s","block":{"window_id":"window:w"}}"#.into())
            }
            ["client", ..] => Ok(r#"{"clients":[{"client_id":"client:c","info":{"kind":"app"},"connection_state":"connected"},{"client_id":"client:cli","info":{"kind":"cli"},"connection_state":"connected"}]}"#.into()),
            _ => Ok(String::new()),
        }
        });
        let said = bring_forward(&Host::Rex { child: 20 }, None, &run);
        assert_eq!(said, Ok("picked its Rex pane".into()));
        let calls = calls.borrow();
        assert!(calls.contains(&"rex focus -s block:b block:b".to_string()));
        assert!(
            calls.contains(
                &"rex -C client:c do session.select session_id=session:s window_id=window:w"
                    .to_string()
            )
        );
        assert!(!calls.iter().any(|call| call.contains("client:cli do")));
    }

    #[test]
    fn rex_says_so_when_no_pane_runs_it() {
        let run = |_: &str, args: &[&str]| match args {
            ["block", "ls", ..] => Ok("block:a\n".to_string()),
            _ => Ok(r#"{"child":{"pid":11}}"#.to_string()),
        };
        assert_eq!(
            bring_forward(&Host::Rex { child: 20 }, None, &run),
            Err("no Rex pane runs it".into())
        );
    }
}
