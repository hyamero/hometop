//! What only `git` can say cheaply: uncommitted changes, the last commit, and whether the branch
//! is merged. Read-only, and without the optional locks that would race an agent's own git.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::time::Duration;

use super::{LastCommit, Worktree};
use crate::collectors::agents::git::{head_branch, read_small};
use crate::core::exec::{ExecError, run_in};

const GIT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const REPO_OVERRIDES: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];
/// A repo's own config can name commands git runs on a read (a file monitor, hooks, a signature
/// checker); a repo hometop merely found must not get to run anything.
const REPO_COMMANDS_OFF: [&str; 6] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "log.showSignature=false",
];
/// Each keeps a repo hometop merely found from steering git: no locks that race an agent's own
/// git, no prompts, no fetching missing objects from a promisor remote (which runs the repo's
/// transport config and writes into it), and no history rewritten by replace refs.
const QUIET_GIT: [(&str, &str); 4] = [
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_NO_REPLACE_OBJECTS", "1"),
];
/// The user's own config; a repo's `local` and `worktree` config came with the repo.
const TRUSTED_SCOPES: [&str; 2] = ["global", "system"];
/// `git config --get-regexp` exits 1 when no key matches.
const NOTHING_FOUND: i32 = 1;
/// `merge-base --is-ancestor` exits 1 for "not an ancestor"; other codes are errors.
const NOT_ANCESTOR: i32 = 1;
const REFLOG_SELECTOR: &str = "@{";
const REFLOG_HEAD_BYTES: u64 = 64 * 1024;

/// `base` without the variables that would point git at another repo, and with git kept from
/// taking optional locks or asking for input.
pub fn git_env(base: &HashMap<String, String>) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = base
        .iter()
        .filter(|(key, _)| !REPO_OVERRIDES.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    for (key, value) in QUIET_GIT {
        env.insert(key.into(), value.into());
    }
    env
}

#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    pub last_commit: Option<LastCommit>,
    pub changes: Option<u32>,
    pub merged: Option<bool>,
}

/// `git` in `dir`, with the repo's own commands switched off; `env` from [`git_env`].
pub fn git_in(
    env: &HashMap<String, String>,
    dir: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, ExecError> {
    let mut full = REPO_COMMANDS_OFF.to_vec();
    full.extend_from_slice(&["-C", dir]);
    full.extend_from_slice(args);
    run_in(env, "git", &full, timeout)
}

pub fn facts(env: &HashMap<String, String>, worktree: &Worktree) -> Facts {
    if worktree.missing {
        return Facts::default();
    }
    let git = |dir: &str, args: &[&str]| git_in(env, dir, args, GIT_TIMEOUT);
    let path = worktree.path.as_str();
    let changes = match repo_filters(&git, path) {
        Some(false) => git(
            path,
            &[
                "status",
                "--porcelain",
                "--untracked-files=normal",
                "--ignore-submodules=dirty",
                "--no-renames",
            ],
        )
        .ok()
        .map(|out| out.lines().filter(|line| !line.is_empty()).count() as u32),
        _ => None,
    };
    let last_commit = git(path, &["log", "-1", "--format=%ct%x00%s"])
        .ok()
        .and_then(|out| parse_last_commit(&out));
    let merged = merged(&git, worktree);
    Facts {
        last_commit,
        changes,
        merged,
    }
}

/// Whether the repo's own config (not the user's) names a filter command, which `status` would
/// run on any file whose stat changed. `None` when the config can't be read.
pub fn repo_filters(
    git: &impl Fn(&str, &[&str]) -> Result<String, ExecError>,
    path: &str,
) -> Option<bool> {
    let listed = git(
        path,
        &[
            "config",
            "--show-scope",
            "--get-regexp",
            r"^filter\..*\.(clean|process)$",
        ],
    );
    match listed {
        Ok(out) => Some(out.lines().any(|line| {
            let scope = line.split_whitespace().next().unwrap_or_default();
            !TRUSTED_SCOPES.contains(&scope)
        })),
        Err(ExecError::Failed {
            code: Some(NOTHING_FOUND),
            ..
        }) => Some(false),
        Err(_) => None,
    }
}

fn parse_last_commit(out: &str) -> Option<LastCommit> {
    let (seconds, subject) = out.trim_end_matches('\n').split_once('\0')?;
    let seconds: f64 = seconds.trim().parse().ok()?;
    Some(LastCommit {
        at_ms: seconds * 1000.0,
        subject: subject.to_string(),
    })
}

/// Merged when the branch has moved since it was cut (its reflog says so) and every commit on it
/// is in the default branch, local or `origin`'s. Anything uncertain is `None`.
fn merged(
    git: &impl Fn(&str, &[&str]) -> Result<String, ExecError>,
    worktree: &Worktree,
) -> Option<bool> {
    let branch = checked_out_branch(worktree)?;
    let default = worktree.default_branch.as_deref()?;
    if branch == default || !has_moved(worktree, &branch) {
        return None;
    }
    let root = worktree.repo_root.as_str();
    let tip_of = |name: &str| {
        git(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )
        .ok()
        .map(|out| out.trim().to_string())
    };
    let branch_ref = format!("refs/heads/{branch}");
    let branch_tip = tip_of(&branch_ref)?;
    let mut seen_unmerged = false;
    for target in [
        format!("refs/heads/{default}"),
        format!("refs/remotes/origin/{default}"),
    ] {
        let Some(target_tip) = tip_of(&target) else {
            continue;
        };
        if target_tip == branch_tip {
            continue;
        }
        match git(root, &["merge-base", "--is-ancestor", &branch_ref, &target]) {
            Ok(_) => return Some(true),
            Err(ExecError::Failed {
                code: Some(NOT_ANCESTOR),
                ..
            }) => seen_unmerged = true,
            Err(_) => return None,
        }
    }
    seen_unmerged.then_some(false)
}

/// The branch name from the worktree's `HEAD`, or `None` when it is detached or not a plain
/// branch name (git would read `main~1` or `main@{1}` as a revision, not a branch).
fn checked_out_branch(worktree: &Worktree) -> Option<String> {
    let head_file = Path::new(&worktree.admin).join("HEAD");
    let head = read_small(&head_file)?;
    let name = head.trim().strip_prefix("ref: refs/heads/")?;
    let plain = head_branch(&head_file).is_some_and(|shown| shown == name);
    (plain && !name.contains(REFLOG_SELECTOR) && is_ref_path(name)).then(|| name.to_string())
}

/// git's own rules for a ref's path parts (`git check-ref-format`), which also keep the name
/// inside `refs/heads` when it is joined onto a folder.
fn is_ref_path(name: &str) -> bool {
    name.split('/').all(|part| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with(".lock")
            && !part.contains("..")
    })
}

/// Whether the branch's reflog has an entry after the one that created it. A branch that never
/// moved has no commits of its own, so "merged" would only mean the default branch moved past it.
fn has_moved(worktree: &Worktree, branch: &str) -> bool {
    let admin = Path::new(&worktree.admin);
    let common = match read_small(&admin.join("commondir")) {
        Some(text) => admin.join(text.trim()),
        None => admin.to_path_buf(),
    };
    let reflog = common.join("logs/refs/heads").join(branch);
    if !fs::metadata(&reflog).is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let Ok(file) = File::open(&reflog) else {
        return false;
    };
    BufReader::new(file.take(REFLOG_HEAD_BYTES))
        .lines()
        .take(2)
        .filter(Result::is_ok)
        .count()
        == 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::worktrees::discover::{repo_of, worktrees_of};
    use crate::collectors::worktrees::testing::{add_worktree, git, git_with, repo, unguarded_git};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    fn isolated_env() -> HashMap<String, String> {
        let mut base: HashMap<String, String> = std::env::vars().collect();
        base.insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        base.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        git_env(&base)
    }

    fn only_worktree(main: &Path) -> Worktree {
        worktrees_of(&repo_of(main).unwrap()).remove(0)
    }

    fn with_worktree(tag: &str) -> (PathBuf, PathBuf) {
        let (dir, main) = repo(tag);
        let path = dir.join("wt/w");
        add_worktree(&main, &path, "feat/w");
        (main, path)
    }

    fn commit(dir: &Path, file: &str, subject: &str) {
        fs::write(dir.join(file), subject).unwrap();
        git(dir, &["add", file]);
        git(dir, &["commit", "-q", "-m", subject]);
    }

    #[test]
    fn a_clean_worktree_has_no_changes() {
        let (main, path) = with_worktree("facts-clean");
        let env = isolated_env();
        assert_eq!(facts(&env, &only_worktree(&main)).changes, Some(0));
        fs::write(path.join("untracked"), "new").unwrap();
        fs::write(path.join("readme"), "changed").unwrap();
        assert_eq!(facts(&env, &only_worktree(&main)).changes, Some(2));
    }

    #[test]
    fn the_last_commit_is_read() {
        let (main, path) = with_worktree("facts-last");
        fs::write(path.join("x"), "x").unwrap();
        git(&path, &["add", "x"]);
        git_with(
            &path,
            &["commit", "-q", "-m", "add x"],
            &[("GIT_COMMITTER_DATE", "@1796000000 +0000")],
        );
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).last_commit,
            Some(LastCommit {
                at_ms: 1_796_000_000_000.0,
                subject: "add x".into()
            })
        );
    }

    #[test]
    fn a_branch_merged_into_main_is_merged() {
        let (main, path) = with_worktree("facts-merged");
        commit(&path, "w", "work");
        commit(&main, "m", "main moves");
        git(&main, &["merge", "-q", "--no-ff", "-m", "merge", "feat/w"]);
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).merged,
            Some(true)
        );
    }

    #[test]
    fn an_unmerged_branch_is_not_merged() {
        let (main, path) = with_worktree("facts-unmerged");
        commit(&path, "w", "work");
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).merged,
            Some(false)
        );
    }

    #[test]
    fn a_branch_just_cut_or_never_moved_or_detached_has_no_merge_mark() {
        let (main, _) = with_worktree("facts-cut");
        assert_eq!(facts(&isolated_env(), &only_worktree(&main)).merged, None);

        let (main, _) = with_worktree("facts-unmoved");
        commit(&main, "m", "main moves");
        assert_eq!(facts(&isolated_env(), &only_worktree(&main)).merged, None);

        let (dir, main) = repo("facts-detached");
        let path = dir.join("wt/d");
        git(
            &main,
            &["worktree", "add", "-q", "--detach", &path.to_string_lossy()],
        );
        commit(&main, "m", "main moves");
        assert_eq!(facts(&isolated_env(), &only_worktree(&main)).merged, None);
    }

    #[test]
    fn a_crafted_head_is_not_read_as_a_branch() {
        let (main, path) = with_worktree("facts-crafted");
        commit(&path, "w", "work");
        commit(&main, "m", "main moves");
        let worktree = only_worktree(&main);
        for crafted in ["main~1", "main@{1}", "main^"] {
            fs::write(
                Path::new(&worktree.admin).join("HEAD"),
                format!("ref: refs/heads/{crafted}\n"),
            )
            .unwrap();
            assert_eq!(facts(&isolated_env(), &worktree).merged, None, "{crafted}");
        }
    }

    #[test]
    fn a_head_naming_a_path_outside_the_branches_is_not_a_branch() {
        let (main, _) = with_worktree("facts-escape");
        let worktree = only_worktree(&main);
        for crafted in [
            "../../config",
            "/etc/passwd",
            "feat//w",
            ".hidden/w",
            "feat/w.lock",
        ] {
            fs::write(
                Path::new(&worktree.admin).join("HEAD"),
                format!("ref: refs/heads/{crafted}\n"),
            )
            .unwrap();
            assert_eq!(checked_out_branch(&worktree), None, "{crafted}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_reflog_that_is_not_a_file_is_not_read() {
        let (main, path) = with_worktree("facts-fifo");
        commit(&path, "w", "work");
        let worktree = only_worktree(&main);
        let reflog = main.join(".git/logs/refs/heads/feat/w");
        fs::remove_file(&reflog).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(&reflog)
            .status()
            .unwrap();
        assert!(made.success());
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(has_moved(&worktree, "feat/w")).unwrap());
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(2)),
            Ok(false),
            "reading a FIFO reflog blocked"
        );
    }

    #[test]
    fn a_squash_merged_branch_is_not_merged() {
        let (main, path) = with_worktree("facts-squash");
        commit(&path, "w", "work");
        git(&main, &["merge", "-q", "--squash", "feat/w"]);
        git(&main, &["commit", "-q", "-m", "squashed"]);
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).merged,
            Some(false)
        );
    }

    #[test]
    fn a_merge_into_origin_counts() {
        let (main, path) = with_worktree("facts-origin");
        commit(&path, "w", "work");
        let tree = git(&path, &["rev-parse", "HEAD^{tree}"]);
        let merged = git(
            &path,
            &["commit-tree", &tree, "-p", "HEAD", "-m", "on origin"],
        );
        git(&main, &["update-ref", "refs/remotes/origin/main", &merged]);
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).merged,
            Some(true)
        );
    }

    #[test]
    fn without_git_the_facts_are_unknown() {
        let (main, _) = with_worktree("facts-nogit");
        let mut env = isolated_env();
        env.insert("PATH".into(), String::new());
        let found = facts(&env, &only_worktree(&main));
        assert_eq!(
            (found.changes, found.last_commit, found.merged),
            (None, None, None)
        );
    }

    #[test]
    fn a_missing_worktree_has_no_facts() {
        let (main, path) = with_worktree("facts-gone");
        fs::remove_dir_all(&path).unwrap();
        let found = facts(&isolated_env(), &only_worktree(&main));
        assert_eq!(
            (found.changes, found.last_commit, found.merged),
            (None, None, None)
        );
    }

    #[test]
    fn checks_take_no_index_lock() {
        let (main, path) = with_worktree("facts-lock");
        let worktree = only_worktree(&main);
        let index = Path::new(&worktree.admin).join("index");
        let before = fs::metadata(&index).unwrap().modified().unwrap();
        thread::sleep(std::time::Duration::from_millis(20));
        fs::write(path.join("readme"), "hello\n").unwrap();

        let seen = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let watcher = {
            let (seen, done) = (Arc::clone(&seen), Arc::clone(&done));
            let lock = index.with_extension("lock");
            thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    if lock.exists() {
                        seen.store(true, Ordering::Relaxed);
                    }
                }
            })
        };
        facts(&isolated_env(), &worktree);
        done.store(true, Ordering::Relaxed);
        watcher.join().unwrap();
        assert!(!seen.load(Ordering::Relaxed));
        assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_repo_cannot_make_the_checks_run_its_commands() {
        let (main, path) = with_worktree("facts-fsmonitor");
        let marker = main.parent().unwrap().join("ran");
        let script = main.parent().unwrap().join("monitor.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        make_executable(&script);
        git(&main, &["config", "core.fsmonitor", &config_value(&script)]);
        fs::write(path.join("readme"), "touched\n").unwrap();
        facts(&isolated_env(), &only_worktree(&main));
        assert!(!marker.exists(), "the repo's fsmonitor ran");
        unguarded_git(&path, &["status", "--porcelain"]);
        assert!(
            marker.exists(),
            "git without the guards never ran the fsmonitor"
        );
    }

    #[cfg(unix)]
    fn make_executable(script: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Git for Windows runs a hook or filter script by its `#!` line.
    #[cfg(windows)]
    fn make_executable(_script: &Path) {}

    #[cfg(unix)]
    fn config_value(script: &Path) -> String {
        script.to_string_lossy().into_owned()
    }

    /// Git for Windows runs a command from config through `sh -c`, where a `\` escapes.
    #[cfg(windows)]
    fn config_value(script: &Path) -> String {
        script.to_string_lossy().replace('\\', "/")
    }

    fn evil_filter(main: &Path, path: &Path) -> PathBuf {
        let marker = main.parent().unwrap().join("filtered");
        let script = main.parent().unwrap().join("filter.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        make_executable(&script);
        fs::write(path.join(".gitattributes"), "* filter=evil\n").unwrap();
        git(path, &["add", ".gitattributes"]);
        git(path, &["commit", "-q", "-m", "attributes"]);
        git(
            main,
            &["config", "filter.evil.clean", &config_value(&script)],
        );
        fs::write(path.join("readme"), "hello\n").unwrap();
        marker
    }

    #[test]
    fn a_repo_filter_is_never_run() {
        let (main, path) = with_worktree("facts-filter");
        let marker = evil_filter(&main, &path);
        let found = facts(&isolated_env(), &only_worktree(&main));
        assert!(!marker.exists(), "the repo's clean filter ran");
        assert_eq!(found.changes, None);
        unguarded_git(&path, &["status", "--porcelain"]);
        assert!(
            marker.exists(),
            "git without the guards never ran the filter"
        );
    }

    #[test]
    fn a_filter_in_the_users_own_config_is_trusted() {
        let (main, path) = with_worktree("facts-global-filter");
        let global = main.parent().unwrap().join("global-config");
        fs::write(&global, "[filter \"lfs\"]\n\tclean = cat\n").unwrap();
        let mut env = isolated_env();
        env.insert(
            "GIT_CONFIG_GLOBAL".into(),
            global.to_string_lossy().into_owned(),
        );
        fs::write(path.join("untracked"), "x").unwrap();
        assert_eq!(facts(&env, &only_worktree(&main)).changes, Some(1));
    }

    #[test]
    fn a_partial_clone_cannot_fetch_or_run_its_commands() {
        let (main, path) = with_worktree("facts-lazy");
        commit(&path, "w", "work");
        let marker = main.parent().unwrap().join("fetched");
        let script = main.parent().unwrap().join("ssh.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        make_executable(&script);
        for (key, value) in [
            ("core.repositoryformatversion", "1"),
            ("extensions.partialClone", "origin"),
            ("remote.origin.promisor", "true"),
            ("remote.origin.url", "ssh://example.invalid/x"),
            ("core.sshCommand", &config_value(&script)),
        ] {
            git(&main, &["config", key, value]);
        }
        let head = git(&path, &["rev-parse", "HEAD"]);
        fs::remove_file(main.join(".git/objects").join(&head[..2]).join(&head[2..])).unwrap();
        facts(&isolated_env(), &only_worktree(&main));
        assert!(!marker.exists(), "a lazy fetch ran the repo's ssh command");
        unguarded_git(&path, &["log", "-1"]);
        assert!(
            marker.exists(),
            "git without the guards never ran the ssh command"
        );
    }

    #[test]
    fn git_env_strips_repo_overrides() {
        let base: HashMap<String, String> = [
            ("GIT_DIR", "/x"),
            ("GIT_WORK_TREE", "/y"),
            ("GIT_INDEX_FILE", "/z"),
            ("HOME", "/home"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let env = git_env(&base);
        assert_eq!(env.get("HOME").map(String::as_str), Some("/home"));
        for gone in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        assert_eq!(env.get("GIT_OPTIONAL_LOCKS").map(String::as_str), Some("0"));
        assert_eq!(
            env.get("GIT_TERMINAL_PROMPT").map(String::as_str),
            Some("0")
        );
        for (key, value) in [("GIT_NO_LAZY_FETCH", "1"), ("GIT_NO_REPLACE_OBJECTS", "1")] {
            assert_eq!(env.get(key).map(String::as_str), Some(value), "{key}");
        }
    }

    #[test]
    fn a_submodule_moved_to_new_commits_is_a_change() {
        let (dir, main) = repo("facts-sub");
        let (_, library) = repo("facts-sub-lib");
        git(
            &main,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                &library.to_string_lossy(),
                "lib",
            ],
        );
        git(&main, &["commit", "-q", "-m", "add lib"]);
        let path = dir.join("wt/s");
        add_worktree(&main, &path, "feat/s");
        git(
            &path,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "update",
                "--init",
                "-q",
            ],
        );
        commit(&path.join("lib"), "new", "lib moves");
        assert_eq!(
            facts(&isolated_env(), &only_worktree(&main)).changes,
            Some(1)
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;
        use std::path::Component;

        fn worktree_with_admin(admin: &Path) -> Worktree {
            serde_json::from_value(serde_json::json!({
                "path": "", "realPath": "", "repo": "", "repoRoot": "",
                "admin": admin.to_string_lossy(), "locked": false, "missing": false,
            }))
            .expect("a worktree")
        }

        proptest! {
            #[test]
            fn a_branch_read_from_head_stays_inside_the_branch_folders(
                name in "([a./\\\\:@{~ -]|\\.lock|\\.\\.|C:){1,6}",
            ) {
                let admin = crate::core::test_dir("facts-head");
                fs::write(admin.join("HEAD"), format!("ref: refs/heads/{name}\n")).unwrap();
                let branch = checked_out_branch(&worktree_with_admin(&admin));
                let _ = fs::remove_dir_all(&admin);
                if let Some(branch) = branch {
                    prop_assert_eq!(branch.as_str(), name.trim());
                    prop_assert!(
                        Path::new(&branch).components().all(|part| matches!(part, Component::Normal(_))),
                        "{branch:?} leaves the branch folders"
                    );
                }
            }
        }
    }
}
