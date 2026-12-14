//! Worktrees found by reading git's own files: no `git` process, so a missing `git` still lists them.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use super::Worktree;
use crate::collectors::agents::git::{find_repo, head_branch, read_small};

/// Enough for the `packed-refs` of any repo a person works in; past it a ref reads as absent.
const MAX_PACKED_REFS_BYTES: u64 = 16 * 1024 * 1024;
const FALLBACK_DEFAULTS: [&str; 2] = ["main", "master"];

pub struct Repo {
    /// The git dir every worktree shares, canonicalized.
    pub common: PathBuf,
    /// The main checkout, or the common dir itself for a bare repo.
    pub root: PathBuf,
}

/// The repository holding `seed`, through whichever of its worktrees `seed` sits in.
pub fn repo_of(seed: &Path) -> Option<Repo> {
    let (top, dot_git) = find_repo(seed)?;
    let common = if dot_git.is_dir() {
        dot_git
    } else {
        let pointer = read_small(&dot_git)?;
        let gitdir = pointer
            .lines()
            .find_map(|line| line.strip_prefix("gitdir:"))?
            .trim();
        common_of(&top.join(gitdir))
    };
    Repo::from_common(&common)
}

impl Repo {
    /// The repo whose shared git dir is `common`, while it exists.
    pub fn from_common(common: &Path) -> Option<Repo> {
        let common = fs::canonicalize(common).ok()?;
        let root = match common.file_name() {
            Some(name) if name == ".git" => common.parent()?.to_path_buf(),
            _ => common.clone(),
        };
        Some(Repo { common, root })
    }
}

/// A worktree's own git dir names the shared one in `commondir`, relative to itself; a git dir
/// without one is the shared one.
fn common_of(admin: &Path) -> PathBuf {
    match read_small(&admin.join("commondir")) {
        Some(text) => admin.join(text.trim()),
        None => admin.to_path_buf(),
    }
}

/// The linked worktrees of `repo`, by path; sizes and git facts are left unknown.
pub fn worktrees_of(repo: &Repo) -> Vec<Worktree> {
    let Ok(entries) = fs::read_dir(repo.common.join("worktrees")) else {
        return Vec::new();
    };
    let name = repo_name(&repo.root);
    let default_branch = default_branch(&repo.common);
    let mut found: Vec<Worktree> = entries
        .flatten()
        .filter_map(|entry| {
            let admin = entry.path();
            let gitdir = read_small(&admin.join("gitdir"))?;
            let gitdir = admin.join(gitdir.trim_end_matches(['\n', '\r']));
            let path = gitdir.parent()?.to_path_buf();
            let missing = !gitdir.exists();
            let real_path = if missing {
                path.clone()
            } else {
                fs::canonicalize(&path).unwrap_or_else(|_| path.clone())
            };
            Some(Worktree {
                path: path.to_string_lossy().into_owned(),
                real_path: real_path.to_string_lossy().into_owned(),
                repo: name.clone(),
                repo_root: repo.root.to_string_lossy().into_owned(),
                admin: admin.to_string_lossy().into_owned(),
                branch: head_branch(&admin.join("HEAD")),
                default_branch: default_branch.clone(),
                locked: admin.join("locked").exists(),
                missing,
                size_bytes: None,
                measured_at: None,
                last_commit: None,
                changes: None,
                merged: None,
                main: false,
            })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The checkout the repo was cloned into, which a bare repo has none of; facts and size unknown.
pub fn main_checkout(repo: &Repo) -> Option<Worktree> {
    if repo.root == repo.common {
        return None;
    }
    let root = repo.root.to_string_lossy().into_owned();
    Some(Worktree {
        path: root.clone(),
        real_path: root.clone(),
        repo: repo_name(&repo.root),
        repo_root: root,
        admin: repo.common.to_string_lossy().into_owned(),
        branch: head_branch(&repo.common.join("HEAD")),
        default_branch: default_branch(&repo.common),
        locked: false,
        missing: !repo.root.exists(),
        size_bytes: None,
        measured_at: None,
        last_commit: None,
        changes: None,
        merged: None,
        main: true,
    })
}

fn repo_name(root: &Path) -> String {
    let name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.strip_suffix(".git") {
        Some(bare) if !bare.is_empty() => bare.to_string(),
        _ => name,
    }
}

/// The branch `origin/HEAD` names, else the first of `main` and `master` that exists.
pub fn default_branch(common: &Path) -> Option<String> {
    let origin = read_small(&common.join("refs/remotes/origin/HEAD"));
    if let Some(name) = origin
        .as_deref()
        .and_then(|head| head.trim().strip_prefix("ref: refs/remotes/origin/"))
    {
        return Some(name.to_string());
    }
    FALLBACK_DEFAULTS
        .into_iter()
        .find(|name| has_ref(common, &format!("refs/heads/{name}")))
        .map(str::to_string)
}

fn has_ref(common: &Path, name: &str) -> bool {
    if common.join(name).is_file() {
        return true;
    }
    let Ok(file) = File::open(common.join("packed-refs")) else {
        return false;
    };
    BufReader::new(file.take(MAX_PACKED_REFS_BYTES))
        .lines()
        .map_while(Result::ok)
        .any(|line| {
            line.split_once(' ')
                .is_some_and(|(_, refname)| refname == name)
        })
}

/// Folders up to `depth` levels below `dir` that hold a `.git`, not looking inside them.
pub fn seeds_under(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..depth {
        let mut next = Vec::new();
        for folder in level {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                if fs::symlink_metadata(path.join(".git")).is_ok() {
                    found.push(path);
                } else {
                    next.push(path);
                }
            }
        }
        level = next;
    }
    found
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::worktrees::testing::{add_worktree, git, repo};
    use std::fs;

    fn real(path: &Path) -> String {
        fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn every_worktree_is_found_from_any_seed() {
        let (dir, main) = repo("wt-find");
        let a = main.join(".claude/worktrees/a");
        let b = dir.join("wt/b");
        add_worktree(&main, &a, "feat/a");
        add_worktree(&main, &b, "feat/b");
        fs::create_dir_all(b.join("src")).unwrap();

        let from_main = repo_of(&main).unwrap();
        for seed in [a.clone(), b.join("src")] {
            assert_eq!(repo_of(&seed).unwrap().common, from_main.common);
        }
        assert_eq!(from_main.root, main);
        let found = worktrees_of(&from_main);
        let paths: Vec<&str> = found.iter().map(|w| w.real_path.as_str()).collect();
        assert_eq!(paths, [real(&a), real(&b)]);
        assert_eq!(found[0].branch.as_deref(), Some("feat/a"));
        assert_eq!(found[0].repo, "main");
        assert_eq!(found[0].repo_root, main.to_string_lossy());
        assert_eq!(found[0].default_branch.as_deref(), Some("main"));
        assert!(!found[0].locked && !found[0].missing);
        assert_eq!(found[0].size_bytes, None);
    }

    #[test]
    fn the_main_checkout_is_not_listed() {
        let (dir, main) = repo("wt-main");
        fs::create_dir_all(main.join("src")).unwrap();
        add_worktree(&main, &dir.join("wt/x"), "x");
        let found = worktrees_of(&repo_of(&main.join("src")).unwrap());
        assert_eq!(found.len(), 1);
        assert!(found.iter().all(|w| w.real_path != real(&main)));
    }

    #[test]
    fn a_detached_worktree_shows_its_short_hash() {
        let (dir, main) = repo("wt-detached");
        let path = dir.join("wt/d");
        git(
            &main,
            &["worktree", "add", "-q", "--detach", &path.to_string_lossy()],
        );
        let found = worktrees_of(&repo_of(&main).unwrap());
        let head = git(&main, &["rev-parse", "--short=7", "HEAD"]);
        assert_eq!(found[0].branch.as_deref(), Some(head.as_str()));
    }

    #[test]
    fn a_locked_worktree_is_marked() {
        let (dir, main) = repo("wt-locked");
        let path = dir.join("wt/l");
        add_worktree(&main, &path, "l");
        git(&main, &["worktree", "lock", &path.to_string_lossy()]);
        assert!(worktrees_of(&repo_of(&main).unwrap())[0].locked);
    }

    #[test]
    fn a_deleted_folder_is_missing() {
        let (dir, main) = repo("wt-missing");
        let path = dir.join("wt/gone");
        add_worktree(&main, &path, "gone");
        fs::remove_dir_all(&path).unwrap();
        let found = worktrees_of(&repo_of(&main).unwrap());
        assert!(found[0].missing);
        assert_eq!(found[0].real_path, found[0].path);
        assert_eq!(found[0].path, path.to_string_lossy());
    }

    #[test]
    fn a_relative_commondir_is_followed() {
        let (dir, main) = repo("wt-commondir");
        let path = dir.join("wt/r");
        add_worktree(&main, &path, "r");
        let admin = main.join(".git/worktrees/r");
        assert_eq!(
            fs::read_to_string(admin.join("commondir")).unwrap().trim(),
            "../.."
        );
        assert_eq!(
            repo_of(&path).unwrap().common,
            fs::canonicalize(main.join(".git")).unwrap()
        );
    }

    #[test]
    fn a_path_with_spaces_is_found() {
        let (dir, main) = repo("wt-spaces");
        let path = dir.join("wt/with space");
        add_worktree(&main, &path, "spaced");
        let found = worktrees_of(&repo_of(&path).unwrap());
        assert_eq!(found[0].path, path.to_string_lossy());
    }

    #[test]
    fn default_branch_reads_origin_head() {
        let (_, main) = repo("wt-default");
        let common = main.join(".git");
        assert_eq!(default_branch(&common).as_deref(), Some("main"));

        fs::create_dir_all(common.join("refs/remotes/origin")).unwrap();
        fs::write(
            common.join("refs/remotes/origin/HEAD"),
            "ref: refs/remotes/origin/trunk\n",
        )
        .unwrap();
        fs::write(
            common.join("packed-refs"),
            "# pack-refs with: peeled\n0123456789abcdef0123456789abcdef01234567 refs/remotes/origin/trunk\n",
        )
        .unwrap();
        assert_eq!(default_branch(&common).as_deref(), Some("trunk"));
        fs::remove_file(common.join("refs/remotes/origin/HEAD")).unwrap();

        git(&main, &["branch", "-m", "main", "master"]);
        assert_eq!(default_branch(&common).as_deref(), Some("master"));
        git(&main, &["branch", "-m", "master", "dev"]);
        assert_eq!(default_branch(&common), None);

        git(&main, &["branch", "main"]);
        git(&main, &["pack-refs", "--all"]);
        assert!(!common.join("refs/heads/main").exists());
        assert_eq!(default_branch(&common).as_deref(), Some("main"));
    }

    #[test]
    fn seeds_under_stops_at_a_repo() {
        let dir = crate::core::test_dir("wt-seeds");
        let one = dir.join("hometop/feat-rust");
        let deep = dir.join("x/feat/y");
        for repo in [&one, &deep] {
            fs::create_dir_all(repo).unwrap();
            fs::write(repo.join(".git"), "gitdir: /nowhere\n").unwrap();
        }
        fs::create_dir_all(one.join("vendor/inner/.git")).unwrap();
        fs::create_dir_all(dir.join("a/b/c/d/.git")).unwrap();
        let mut seeds = seeds_under(&dir, 3);
        seeds.sort();
        assert_eq!(seeds, [one, deep]);
    }
}
