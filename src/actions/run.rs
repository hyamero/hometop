//! Runs a filed job, off the main thread: each says in a few words what it did, or why not.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::clipboard::osc52;
use super::{Job, Request};
use crate::collectors::worktrees::facts::{git_env, git_in, repo_filters};
use crate::core::exec::ExecError;
use crate::core::paths::which_on;
use crate::view::agents::runs::home_path;

const QUICK: Duration = Duration::from_secs(10);
/// Removing a worktree deletes its folder, which for a big one takes a while; cut short, git
/// would leave it half deleted.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(600);

/// Linux has no one clipboard, so a copy also goes through the terminal (OSC 52), which is all
/// there is over SSH and what is left when the session's clipboard program fails.
const COPIES_THROUGH_TERMINAL: bool = cfg!(any(target_os = "linux", windows));

/// Only the Mac can bring an agent's terminal window forward.
pub const JUMPS_TO_TERMINALS: bool = cfg!(target_os = "macos");

/// A copy written by the main thread, the only one that writes to the terminal: the escape, and
/// what to say when that is the whole copy. With no `done`, the worker also runs the session's
/// clipboard program and says how that went.
#[derive(Debug, PartialEq)]
pub struct TerminalCopy {
    pub escape: String,
    pub done: Option<String>,
}

pub fn terminal_copy(
    job: &Job,
    vars: &HashMap<String, String>,
    home: &str,
) -> Option<TerminalCopy> {
    match &job.request {
        Request::Copy { path } if COPIES_THROUGH_TERMINAL => Some(TerminalCopy {
            escape: osc52(path),
            done: clipboard_command(vars)
                .is_none()
                .then(|| sent_to_terminal(path, home)),
        }),
        _ => None,
    }
}

fn sent_to_terminal(path: &str, home: &str) -> String {
    format!("sent {} to the terminal's clipboard", home_path(path, home))
}

#[cfg(target_os = "macos")]
fn clipboard_command(_vars: &HashMap<String, String>) -> Option<Command> {
    Some(Command::new("pbcopy"))
}

#[cfg(windows)]
fn clipboard_command(_vars: &HashMap<String, String>) -> Option<Command> {
    None
}

#[cfg(target_os = "linux")]
fn clipboard_command(vars: &HashMap<String, String>) -> Option<Command> {
    let (name, args) = linux_clipboard(vars)?;
    let mut command = Command::new(crate::core::exec::program(name, Some(vars)).ok()?);
    command.args(args).env_clear().envs(vars);
    Some(command)
}

/// The clipboard program for the session: Wayland's, else X11's; none over SSH or a console.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn linux_clipboard(
    vars: &HashMap<String, String>,
) -> Option<(&'static str, &'static [&'static str])> {
    let set = |key: &str| vars.get(key).is_some_and(|value| !value.is_empty());
    let search = vars.get("PATH").map_or("", String::as_str);
    let wayland: &[(&str, &[&str])] = &[("wl-copy", &[])];
    let x11: &[(&str, &[&str])] = &[
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    let candidates = [(set("WAYLAND_DISPLAY"), wayland), (set("DISPLAY"), x11)];
    candidates
        .into_iter()
        .filter(|(session, _)| *session)
        .flat_map(|(_, programs)| programs.iter().copied())
        .find(|(name, _)| which_on(search, name).is_some())
}

/// What carries out a filed job: the machine's programs, or nothing at all in the demo.
pub trait Runner: Send + Sync {
    /// The copy the main thread writes to the terminal itself, if the job is one.
    fn terminal_copy(&self, job: &Job) -> Option<TerminalCopy>;
    /// Runs on an action thread.
    fn run(&self, job: &Job) -> Result<String, String>;
}

pub struct LiveRunner {
    pub vars: HashMap<String, String>,
    pub home: String,
}

impl Runner for LiveRunner {
    fn terminal_copy(&self, job: &Job) -> Option<TerminalCopy> {
        terminal_copy(job, &self.vars, &self.home)
    }

    fn run(&self, job: &Job) -> Result<String, String> {
        run_job(job, &self.vars, &self.home)
    }
}

pub fn run_job(job: &Job, vars: &HashMap<String, String>, home: &str) -> Result<String, String> {
    match &job.request {
        Request::Open { path } => open(vars, path, home),
        Request::Copy { path } => copy(clipboard_command(vars), path, home),
        Request::Remove { repo_root, path } => remove(&git_env(vars), repo_root, path, home),
        Request::Jump { pid } => jump(vars, *pid),
    }
}

/// Opening a folder named like a bundle (`Foo.app`) would launch it, so one with an extension is
/// only revealed in Finder.
#[cfg(target_os = "macos")]
fn open_args(path: &str) -> Vec<&str> {
    match Path::new(path).extension() {
        Some(_) => vec!["-R", path],
        None => vec![path],
    }
}

#[cfg(target_os = "macos")]
const OPENER: &str = "open";

#[cfg(target_os = "macos")]
fn start_opener(vars: &HashMap<String, String>, path: &str) -> bool {
    use crate::core::exec::run_in;

    run_in(vars, OPENER, &open_args(path), QUICK).is_ok()
}

#[cfg(windows)]
const OPENER: &str = "explorer.exe";

/// Explorer splits its command line on commas and opens `name.{CLSID}` as a shell object, which
/// loads that class's handler; a folder is only opened when neither can happen.
#[cfg(any(windows, test))]
fn explorer_refuses(path: &str) -> Option<&'static str> {
    if path.contains(',') {
        return Some("Explorer can't open a folder with a comma in its name");
    }
    let is_shell_folder = path.split(['\\', '/']).any(|part| {
        part.trim_end_matches(['.', ' '])
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.starts_with('{'))
    });
    is_shell_folder.then_some("Explorer can't open a shell folder")
}

/// By absolute path, so a look-alike `explorer.exe` in the working folder never runs.
#[cfg(any(windows, test))]
fn explorer_program(vars: &HashMap<String, String>) -> std::path::PathBuf {
    let root = crate::core::paths::env_var(vars, "SystemRoot")
        .filter(|root| !root.is_empty())
        .unwrap_or(r"C:\Windows");
    Path::new(root).join("explorer.exe")
}

/// Explorer takes backslashes only.
#[cfg(windows)]
fn open_args(path: &str) -> Vec<String> {
    vec![crate::core::paths::git_path(path).display().to_string()]
}

/// Explorer exits with status 1 even when it opened the folder, so it counts once it has started.
#[cfg(windows)]
fn start_opener(vars: &HashMap<String, String>, path: &str) -> bool {
    let started = Command::new(explorer_program(vars))
        .args(open_args(path))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(child) = started else {
        return false;
    };
    reap(child);
    true
}

/// Waits for `child` on a thread, so it leaves no zombie and the caller does not block.
#[cfg(any(windows, target_os = "linux", all(test, unix)))]
fn reap(mut child: std::process::Child) {
    let _ = std::thread::Builder::new()
        .name("reaper".to_string())
        .spawn(move || child.wait());
}

#[cfg(target_os = "linux")]
const OPENER: &str = "xdg-open";

/// Without a desktop environment xdg-open runs the file manager in the foreground, so it counts
/// as opened once it is still running this long.
#[cfg(target_os = "linux")]
const OPENED_AFTER: Duration = Duration::from_secs(1);

#[cfg(target_os = "linux")]
fn start_opener(vars: &HashMap<String, String>, path: &str) -> bool {
    launch(vars, OPENER, &[path], OPENED_AFTER)
}

/// Starts `command` with no pipes for it or what it leaves running to hold, and says whether it
/// exited well or was still running after `wait`; one still running is reaped by a thread.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn launch(vars: &HashMap<String, String>, command: &str, args: &[&str], wait: Duration) -> bool {
    let Ok(program) = crate::core::exec::program(command, Some(vars)) else {
        return false;
    };
    let started = Command::new(program)
        .args(args)
        .env_clear()
        .envs(vars)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = started else {
        return false;
    };
    let until = std::time::Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if std::time::Instant::now() >= until => {
                reap(child);
                return true;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return false,
        }
    }
}

/// Win32 drops a trailing dot or space, so what is checked is the folder's real name, the one
/// Explorer is then given.
#[cfg(windows)]
fn explorer_folder(folder: &Path) -> Result<String, String> {
    let real = crate::core::paths::canonical(folder)
        .map_err(|_| "the folder is gone".to_string())?
        .to_string_lossy()
        .into_owned();
    match explorer_refuses(&real) {
        Some(reason) => Err(reason.to_string()),
        None => Ok(real),
    }
}

fn open(vars: &HashMap<String, String>, path: &str, home: &str) -> Result<String, String> {
    let folder = Path::new(path);
    if !folder.is_absolute() || !folder.is_dir() {
        return Err("the folder is gone".to_string());
    }
    #[cfg(windows)]
    let path = &explorer_folder(folder)?;
    let search = vars.get("PATH").map_or("", String::as_str);
    if cfg!(target_os = "linux") && which_on(search, OPENER).is_none() {
        return Err(format!("{OPENER} isn't installed"));
    }
    if start_opener(vars, path) {
        Ok(format!("opened {}", home_path(path, home)))
    } else {
        Err("couldn't open it".to_string())
    }
}

fn copy(command: Option<Command>, path: &str, home: &str) -> Result<String, String> {
    let Some(mut command) = command else {
        return Err("couldn't copy it".to_string());
    };
    let copied = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut child| {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(path.as_bytes())?;
            }
            child.wait()
        });
    match copied {
        Ok(status) if status.success() => Ok(format!("copied {}", home_path(path, home))),
        _ if COPIES_THROUGH_TERMINAL => Ok(sent_to_terminal(path, home)),
        _ => Err("couldn't copy it".to_string()),
    }
}

fn remove(
    env: &HashMap<String, String>,
    repo_root: &str,
    path: &str,
    home: &str,
) -> Result<String, String> {
    if Path::new(path).exists() {
        let git = |dir: &str, args: &[&str]| git_in(env, dir, args, QUICK);
        if repo_filters(&git, path) != Some(false) {
            return Err("its repo runs its own filters · remove it with git".to_string());
        }
    }
    match git_in(
        env,
        repo_root,
        &["worktree", "remove", path],
        REMOVE_TIMEOUT,
    ) {
        Ok(_) => Ok(format!("removed {}", home_path(path, home))),
        Err(error) => Err(format!("couldn't remove it: {}", why(&error))),
    }
}

/// git's own reason, without its `fatal:` and its advice on forcing.
fn why(error: &ExecError) -> String {
    let reason = error
        .stderr()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_start_matches("fatal:").trim().to_string());
    match (reason, error) {
        (Some(reason), _) if !reason.is_empty() => reason
            .trim_end_matches(';')
            .trim_end_matches(", use --force to delete it")
            .to_string(),
        (_, ExecError::TimedOut { .. }) => "git took too long".to_string(),
        _ => "git failed".to_string(),
    }
}

#[cfg(target_os = "linux")]
fn jump(_vars: &HashMap<String, String>, _pid: u32) -> Result<String, String> {
    Err("jumping to a terminal isn't available on Linux".to_string())
}

#[cfg(windows)]
fn jump(_vars: &HashMap<String, String>, _pid: u32) -> Result<String, String> {
    Err("jumping to a terminal isn't available on Windows".to_string())
}

#[cfg(target_os = "macos")]
fn jump(vars: &HashMap<String, String>, pid: u32) -> Result<String, String> {
    use super::jump::{ancestors, bring_forward, host_of};
    use crate::core::exec::run_in;
    use crate::core::procinfo::{LiveProcesses, tty_of};

    let chain = ancestors(&LiveProcesses, pid);
    if chain.is_empty() {
        return Err("it has exited".to_string());
    }
    let host = host_of(&chain).ok_or("no terminal found for it")?;
    let run = |program: &str, args: &[&str]| run_in(vars, program, args, QUICK);
    bring_forward(&host, tty_of(pid).as_deref(), &run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::worktrees::testing::{add_worktree, git, repo};
    use std::fs;

    fn test_git_env() -> HashMap<String, String> {
        let mut vars: HashMap<String, String> = std::env::vars().collect();
        vars.insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        vars.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        git_env(&vars)
    }

    #[test]
    fn a_clean_worktree_is_removed() {
        let (dir, main) = repo("action-remove");
        let path = dir.join("wt").join("done");
        add_worktree(&main, &path, "done");
        let said = remove(
            &test_git_env(),
            &main.to_string_lossy(),
            &path.to_string_lossy(),
            &dir.to_string_lossy(),
        );
        let shown = Path::new("~").join("wt").join("done");
        assert_eq!(said, Ok(format!("removed {}", shown.display())));
        assert!(!path.exists());
    }

    #[test]
    fn git_keeps_a_worktree_with_new_files_and_says_why() {
        let (dir, main) = repo("action-remove-dirty");
        let path = dir.join("wt/busy");
        add_worktree(&main, &path, "busy");
        fs::write(path.join("new"), "x").unwrap();
        let said = remove(
            &test_git_env(),
            &main.to_string_lossy(),
            &path.to_string_lossy(),
            "/nowhere",
        );
        let said = said.unwrap_err();
        assert!(said.starts_with("couldn't remove it: "), "{said}");
        assert!(
            said.contains("contains modified or untracked files"),
            "{said}"
        );
        assert!(!said.contains("--force"), "{said}");
        assert!(path.join("new").exists());
    }

    #[test]
    fn a_repo_with_its_own_filter_is_not_removed_and_the_filter_never_runs() {
        let (dir, main) = repo("action-remove-filter");
        let path = dir.join("wt/filtered");
        add_worktree(&main, &path, "filtered");
        let ran = dir.join("ran");
        let filter = format!("touch '{}'; cat", ran.display());
        git(&path, &["config", "filter.x.clean", &filter]);
        fs::write(path.join(".gitattributes"), "* filter=x\n").unwrap();
        let said = remove(
            &test_git_env(),
            &main.to_string_lossy(),
            &path.to_string_lossy(),
            "/nowhere",
        );
        assert_eq!(
            said,
            Err("its repo runs its own filters · remove it with git".to_string())
        );
        assert!(path.exists());
        assert!(!ran.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_named_like_a_bundle_is_revealed_not_opened() {
        assert_eq!(open_args("/Users/u/Foo.app"), ["-R", "/Users/u/Foo.app"]);
        assert_eq!(open_args("/Users/u/work"), ["/Users/u/work"]);
    }

    #[test]
    fn opening_a_folder_that_is_gone_says_so() {
        assert_eq!(
            open(&HashMap::new(), "/nonexistent/hometop-test", "/"),
            Err("the folder is gone".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_launch_counts_once_it_exits_well_or_keeps_running() {
        let quick = Duration::from_millis(300);
        let vars: HashMap<String, String> = std::env::vars().collect();
        assert!(launch(&vars, "true", &[], quick));
        assert!(!launch(&vars, "false", &[], quick));
        assert!(!launch(&vars, "hometop-no-such-program", &[], quick));
        let started = std::time::Instant::now();
        assert!(launch(&vars, "sleep", &["2"], quick));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[cfg(unix)]
    #[test]
    fn a_launch_does_not_wait_for_what_it_left_running() {
        let vars: HashMap<String, String> = std::env::vars().collect();
        let started = std::time::Instant::now();
        assert!(launch(
            &vars,
            "sh",
            &["-c", "sleep 3 & exit 0"],
            Duration::from_secs(2)
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[cfg(unix)]
    fn path_with(programs: &[&str]) -> String {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::core::test_dir("clipboard-path");
        for program in programs {
            let file = dir.join(program);
            fs::write(&file, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        dir.display().to_string()
    }

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn linux_copies_with_the_sessions_clipboard_program() {
        let path = path_with(&["wl-copy", "xclip", "xsel"]);
        let wayland = vars(&[
            ("PATH", &path),
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("DISPLAY", ":0"),
        ]);
        assert_eq!(linux_clipboard(&wayland), Some(("wl-copy", &[][..])));
        let x11 = vars(&[("PATH", &path), ("DISPLAY", ":0")]);
        assert_eq!(
            linux_clipboard(&x11),
            Some(("xclip", &["-selection", "clipboard"][..]))
        );
        let xsel_only = vars(&[("PATH", &path_with(&["xsel"])), ("DISPLAY", ":0")]);
        assert_eq!(
            linux_clipboard(&xsel_only),
            Some(("xsel", &["--clipboard", "--input"][..]))
        );
        let ssh = vars(&[("PATH", &path)]);
        assert_eq!(linux_clipboard(&ssh), None);
    }

    fn copy_job() -> Job {
        Job {
            about: crate::state::Selected::Worktree {
                path: "/h/work".into(),
            },
            request: Request::Copy {
                path: "/h/work".into(),
            },
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_linux_sends_copies_through_the_terminal() {
        let job = copy_job();
        let headless = vars(&[("PATH", "/nowhere")]);
        let copy = terminal_copy(&job, &headless, "/h");
        if cfg!(target_os = "linux") {
            assert_eq!(
                copy,
                Some(TerminalCopy {
                    escape: osc52("/h/work"),
                    done: Some("sent ~/work to the terminal's clipboard".to_string()),
                })
            );
            let desktop = vars(&[("PATH", &path_with(&["xclip"])), ("DISPLAY", ":0")]);
            assert_eq!(
                terminal_copy(&job, &desktop, "/h"),
                Some(TerminalCopy {
                    escape: osc52("/h/work"),
                    done: None,
                })
            );
        } else {
            assert_eq!(copy, None);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_sends_copies_through_the_terminal() {
        let headless = vars(&[("PATH", "/nowhere")]);
        assert_eq!(
            terminal_copy(&copy_job(), &headless, "/h"),
            Some(TerminalCopy {
                escape: osc52("/h/work"),
                done: Some("sent ~/work to the terminal's clipboard".to_string()),
            })
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_failing_clipboard_program_leaves_the_terminals_copy() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::core::test_dir("clipboard-failing");
        let xclip = dir.join("xclip");
        fs::write(&xclip, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&xclip, fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.display().to_string();
        let desktop = vars(&[("PATH", &path), ("DISPLAY", ":0")]);
        assert_eq!(
            run_job(&copy_job(), &desktop, "/h"),
            Ok("sent ~/work to the terminal's clipboard".to_string())
        );
    }

    #[cfg(windows)]
    #[test]
    fn explorer_gets_the_folder_as_one_windows_path() {
        assert_eq!(open_args(r"C:\Users\u\work"), [r"C:\Users\u\work"]);
        assert_eq!(open_args("C:/Users/u/work"), [r"C:\Users\u\work"]);
    }

    #[test]
    fn explorer_is_only_given_plain_folders() {
        let clsid = "{21EC2020-3AEA-1069-A2DD-08002B30309D}";
        assert!(explorer_refuses(r"C:\x\a,b").is_some());
        assert!(explorer_refuses(&format!(r"C:\x\foo.{clsid}")).is_some());
        assert!(explorer_refuses(&format!(r"C:\a.{clsid}\sub")).is_some());
        assert!(explorer_refuses(&format!("C:/a.{clsid}/sub")).is_some());
        for tricked in [
            format!(r"C:\x\a.{clsid}."),
            format!(r"C:\x\a.{clsid} "),
            format!(r"C:\x\a.{clsid}.\sub"),
            format!(r"C:\x\a.{clsid}.."),
        ] {
            assert!(explorer_refuses(&tricked).is_some(), "{tricked}");
        }
        assert_eq!(explorer_refuses(r"C:\code\site.io"), None);
        assert_eq!(explorer_refuses(r"C:\Users\u\work"), None);
    }

    #[test]
    fn explorer_starts_from_the_system_root() {
        assert_eq!(
            explorer_program(&vars(&[("SystemRoot", r"D:\Win")])),
            Path::new(r"D:\Win").join("explorer.exe")
        );
        assert_eq!(
            explorer_program(&vars(&[("SystemRoot", "")])),
            Path::new(r"C:\Windows").join("explorer.exe")
        );
        assert_eq!(
            explorer_program(&HashMap::new()),
            Path::new(r"C:\Windows").join("explorer.exe")
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_shell_folder_is_refused_even_named_with_a_trailing_dot() {
        struct Removed(std::path::PathBuf);
        impl Drop for Removed {
            fn drop(&mut self) {
                let verbatim = format!(r"\\?\{}", self.0.display());
                let _ = fs::remove_dir_all(verbatim);
            }
        }
        let dir = Removed(crate::core::test_dir("explorer-shell-folder"));
        let shell = dir.0.join("t.{21EC2020-3AEA-1069-A2DD-08002B30309D}");
        fs::create_dir(&shell).unwrap();
        let tricked = format!("{}.", shell.display());
        assert_eq!(
            explorer_folder(Path::new(&tricked)),
            Err("Explorer can't open a shell folder".to_string())
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_jumping_is_not_available() {
        assert_eq!(
            jump(&HashMap::new(), std::process::id()),
            Err("jumping to a terminal isn't available on Windows".to_string())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_says_jumping_is_not_available() {
        assert_eq!(
            jump(&HashMap::new(), std::process::id()),
            Err("jumping to a terminal isn't available on Linux".to_string())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn opening_without_xdg_open_says_so() {
        let vars = HashMap::from([("PATH".to_string(), "/nowhere".to_string())]);
        assert_eq!(
            open(&vars, "/", "/"),
            Err("xdg-open isn't installed".to_string())
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_exited_process_has_nothing_to_jump_to() {
        assert_eq!(
            jump(&HashMap::new(), u32::MAX - 1),
            Err("it has exited".to_string())
        );
    }
}
