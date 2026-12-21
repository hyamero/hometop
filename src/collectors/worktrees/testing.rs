//! Throwaway repos built with the real `git`, isolated from the user's own git config.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::facts::REPO_OVERRIDES;
use crate::core::test_dir;

/// Runs `git` in `dir` and returns its trimmed stdout; panics on failure.
pub fn git(dir: &Path, args: &[&str]) -> String {
    git_with(dir, args, &[])
}

pub fn git_with(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let output = git_command(dir, args, env).output().expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Runs `git` in `dir` as a plain user would, without hometop's guards; its outcome is ignored.
pub fn unguarded_git(dir: &Path, args: &[&str]) {
    git_command(dir, args, &[]).output().expect("run git");
}

fn git_command(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new("git");
    for key in REPO_OVERRIDES {
        command.env_remove(key);
    }
    command
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(env.iter().copied())
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args);
    command
}

/// The folder as git names it: macOS's temp folder is behind a link.
#[cfg(unix)]
fn as_git_names(dir: PathBuf) -> PathBuf {
    fs::canonicalize(dir).unwrap()
}

/// The folder as git names it: canonicalizing would give a `\\?\` path, which git can't take.
#[cfg(windows)]
fn as_git_names(dir: PathBuf) -> PathBuf {
    dir
}

/// A repo `main` with one commit, inside a fresh test folder that also holds a sibling `wt/`.
pub fn repo(tag: &str) -> (PathBuf, PathBuf) {
    let dir = as_git_names(test_dir(tag));
    let main = dir.join("main");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    fs::write(main.join("readme"), "hello\n").unwrap();
    git(&main, &["add", "readme"]);
    git(&main, &["commit", "-q", "-m", "first"]);
    (dir, main)
}

#[test]
fn the_test_git_ignores_a_repo_named_by_the_environment() {
    let command = git_command(Path::new("/"), &[], &[]);
    let removed: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        assert!(removed.iter().any(|name| name == key), "{key}");
    }
}

pub fn add_worktree(main: &Path, path: &Path, branch: &str) {
    git(
        main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            branch,
            &path.to_string_lossy(),
        ],
    );
}
