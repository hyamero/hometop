//! Throwaway repos built with the real `git`, isolated from the user's own git config.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::test_dir;

/// Runs `git` in `dir` and returns its trimmed stdout; panics on failure.
pub fn git(dir: &Path, args: &[&str]) -> String {
    git_with(dir, args, &[])
}

pub fn git_with(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let output = Command::new("git")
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
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A repo `main` with one commit, inside a fresh test folder that also holds a sibling `wt/`.
pub fn repo(tag: &str) -> (PathBuf, PathBuf) {
    let dir = fs::canonicalize(test_dir(tag)).unwrap();
    let main = dir.join("main");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    fs::write(main.join("readme"), "hello\n").unwrap();
    git(&main, &["add", "readme"]);
    git(&main, &["commit", "-q", "-m", "first"]);
    (dir, main)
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
