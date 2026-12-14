//! Runs a filed job, off the main thread: each says in a few words what it did, or why not.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::clipboard::osc52;
use super::{Job, Request};
use crate::collectors::worktrees::facts::{git_env, git_in, repo_filters};
use crate::core::exec::{ExecError, run_in};
use crate::core::paths::which_on;
use crate::view::agents::runs::home_path;

const QUICK: Duration = Duration::from_secs(10);
/// Removing a worktree deletes its folder, which for a big one takes a while; cut short, git
/// would leave it half deleted.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(600);

/// Linux has no one clipboard program, so copying there asks the terminal (OSC 52).
const COPIES_THROUGH_TERMINAL: bool = cfg!(target_os = "linux");

/// A copy that goes through the terminal, which only the main thread writes to: the escape to
/// write and what to say once it is written. `None` for every other job.
pub fn terminal_copy(job: &Job, home: &str) -> Option<(String, String)> {
    match &job.request {
        Request::Copy { path } if COPIES_THROUGH_TERMINAL => {
            Some((osc52(path), format!("copied {}", home_path(path, home))))
        }
        _ => None,
    }
}

pub fn run_job(job: &Job, vars: &HashMap<String, String>, home: &str) -> Result<String, String> {
    match &job.request {
        Request::Open { path } => open(vars, path, home),
        Request::Copy { path } => copy(path, home),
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

#[cfg(target_os = "linux")]
fn open_args(path: &str) -> Vec<&str> {
    vec![path]
}

#[cfg(target_os = "linux")]
const OPENER: &str = "xdg-open";

fn open(vars: &HashMap<String, String>, path: &str, home: &str) -> Result<String, String> {
    let folder = Path::new(path);
    if !folder.is_absolute() || !folder.is_dir() {
        return Err("the folder is gone".to_string());
    }
    let search = vars.get("PATH").map_or("", String::as_str);
    if cfg!(target_os = "linux") && which_on(search, OPENER).is_none() {
        return Err(format!("{OPENER} isn't installed"));
    }
    run_in(vars, OPENER, &open_args(path), QUICK)
        .map(|_| format!("opened {}", home_path(path, home)))
        .map_err(|_| "couldn't open it".to_string())
}

fn copy(path: &str, home: &str) -> Result<String, String> {
    let copied = Command::new("pbcopy")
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

#[cfg(target_os = "macos")]
fn jump(vars: &HashMap<String, String>, pid: u32) -> Result<String, String> {
    use super::jump::{ancestors, bring_forward, host_of};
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
        let path = dir.join("wt/done");
        add_worktree(&main, &path, "done");
        let said = remove(
            &test_git_env(),
            &main.to_string_lossy(),
            &path.to_string_lossy(),
            &dir.to_string_lossy(),
        );
        assert_eq!(said, Ok("removed ~/wt/done".to_string()));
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

    #[test]
    fn only_linux_copies_through_the_terminal() {
        let job = Job {
            about: crate::state::Selected::Worktree {
                path: "/h/work".into(),
            },
            request: Request::Copy {
                path: "/h/work".into(),
            },
        };
        let copy = terminal_copy(&job, "/h");
        if cfg!(target_os = "linux") {
            assert_eq!(copy, Some((osc52("/h/work"), "copied ~/work".to_string())));
        } else {
            assert_eq!(copy, None);
        }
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
