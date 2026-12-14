//! Linked git worktrees: where they are, how big, and whether they are safe to remove.

pub mod cache;
pub mod discover;
pub mod facts;
pub mod measure;
#[cfg(test)]
pub(crate) mod testing;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::paths::{Env, cache_dir};
use cache::{Cache, Measured, load_cache, save_cache};
use discover::{Repo, main_checkout, repo_of, seeds_under, worktrees_of};
use facts::{facts, git_env};
use measure::{Budget, WALK_ENTRIES, WALK_TIME, disk_usage};

pub const REMEASURE_MS: f64 = 1_800_000.0;
/// `~/.worktrees/<repo>/<branch>`, with room for a branch name holding one `/`.
const WORKTREE_HOME_DEPTH: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastCommit {
    pub at_ms: f64,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    /// As git recorded it.
    pub path: String,
    /// `path` with symlinks resolved, or `path` itself when the folder is gone.
    pub real_path: String,
    pub repo: String,
    /// The main checkout.
    pub repo_root: String,
    /// Git's folder for this worktree, `<common git dir>/worktrees/<name>`.
    pub admin: String,
    pub branch: Option<String>,
    pub default_branch: Option<String>,
    pub locked: bool,
    pub missing: bool,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub measured_at: Option<f64>,
    #[serde(default)]
    pub last_commit: Option<LastCommit>,
    #[serde(default)]
    pub changes: Option<u32>,
    #[serde(default)]
    pub merged: Option<bool>,
    /// The repo's main checkout, listed while a session or server works in it. Git cannot
    /// remove it as a worktree.
    #[serde(default)]
    pub main: bool,
}

/// The worktree to measure next: one never measured, else the largest whose measure is older
/// than `REMEASURE_MS` or whose index changed since. A missing one never, nor one whose walk ran
/// out within `REMEASURE_MS`, so a tree too big to walk cannot hold the others back.
pub fn next_to_measure(
    list: &[Worktree],
    cache: &Cache,
    index_mtimes: &[Option<f64>],
    now: f64,
) -> Option<usize> {
    let sizes = &cache.sizes;
    let due = |row: &usize| {
        let worktree = &list[*row];
        !worktree.missing
            && cache
                .failed
                .get(&worktree.path)
                .is_none_or(|at| now - at > REMEASURE_MS)
            && sizes.get(&worktree.path).is_none_or(|measured| {
                now - measured.at > REMEASURE_MS
                    || measured.index_mtime != index_mtimes.get(*row).copied().flatten()
            })
    };
    let never = (0..list.len()).find(|row| due(row) && !sizes.contains_key(&list[*row].path));
    never.or_else(|| {
        (0..list.len())
            .filter(due)
            .max_by_key(|row| (sizes[&list[*row].path].bytes, std::cmp::Reverse(*row)))
    })
}

fn index_mtime(worktree: &Worktree) -> Option<f64> {
    let modified = fs::metadata(Path::new(&worktree.admin).join("index"))
        .ok()?
        .modified()
        .ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
}

/// Whether a seed sits in `repo`'s main checkout and not in one of its linked worktrees, which
/// may live inside the checkout's folder.
fn works_in_main(seeds: &[PathBuf], repo: &Repo, linked: &[Worktree]) -> bool {
    let root = repo.root.to_string_lossy();
    let in_linked = |seed: &Path| {
        linked
            .iter()
            .filter(|worktree| worktree.repo_root == root)
            .any(|worktree| seed.starts_with(&worktree.real_path))
    };
    seeds
        .iter()
        .any(|seed| seed.starts_with(&repo.root) && !in_linked(seed))
}

pub struct WorktreesCollector {
    env: Env,
    git_env: HashMap<String, String>,
    cache: Cache,
}

impl WorktreesCollector {
    pub fn new(env: Env) -> WorktreesCollector {
        let cache = load_cache(&cache_dir(&env));
        let git_env = git_env(&env.vars);
        WorktreesCollector {
            env,
            git_env,
            cache,
        }
    }

    /// The worktrees of the remembered repos with their saved sizes, read without running `git`.
    pub fn cached(&self) -> Vec<Worktree> {
        let repos: Vec<Repo> = self
            .cache
            .repos
            .iter()
            .filter_map(|common| Repo::from_common(Path::new(common)))
            .collect();
        let mut list: Vec<Worktree> = repos.iter().flat_map(worktrees_of).collect();
        self.fill_sizes(&mut list);
        list
    }

    /// Finds the worktrees of every repo the seeds, `~/.worktrees` and the cache lead to, reads
    /// their git facts, and measures at most one of them.
    pub fn run(&mut self, seeds: &[PathBuf], now: f64, cancel: &AtomicBool) -> Vec<Worktree> {
        let repos = self.repos(seeds);
        self.cache.repos = repos
            .iter()
            .map(|repo| repo.common.to_string_lossy().into_owned())
            .collect();
        let mut list: Vec<Worktree> = repos.iter().flat_map(worktrees_of).collect();
        let seeds: Vec<PathBuf> = seeds
            .iter()
            .filter_map(|seed| fs::canonicalize(seed).ok())
            .collect();
        let worked_in = repos
            .iter()
            .filter(|repo| works_in_main(&seeds, repo, &list))
            .filter_map(main_checkout);
        list.extend(worked_in.collect::<Vec<_>>());
        for worktree in &mut list {
            let found = facts(&self.git_env, worktree);
            worktree.last_commit = found.last_commit;
            worktree.changes = found.changes;
            worktree.merged = found.merged;
        }
        let index_mtimes: Vec<Option<f64>> = list.iter().map(index_mtime).collect();
        if let Some(row) = next_to_measure(&list, &self.cache, &index_mtimes, now) {
            let budget = Budget {
                deadline: Instant::now() + WALK_TIME,
                max_entries: WALK_ENTRIES,
                cancel,
            };
            let path = list[row].path.clone();
            match disk_usage(Path::new(&list[row].real_path), &budget) {
                None if cancel.load(Ordering::Relaxed) => {}
                None => {
                    self.cache.failed.insert(path, now);
                }
                Some(bytes) => {
                    self.cache.failed.remove(&path);
                    self.cache.sizes.insert(
                        path,
                        Measured {
                            bytes,
                            at: now,
                            index_mtime: index_mtimes[row],
                        },
                    );
                }
            }
        }
        let listed: HashSet<&str> = list.iter().map(|worktree| worktree.path.as_str()).collect();
        self.cache
            .sizes
            .retain(|path, _| listed.contains(path.as_str()));
        self.cache
            .failed
            .retain(|path, _| listed.contains(path.as_str()));
        self.fill_sizes(&mut list);
        let _ = save_cache(&cache_dir(&self.env), &self.cache);
        list
    }

    fn repos(&self, seeds: &[PathBuf]) -> Vec<Repo> {
        let home_seeds = seeds_under(&self.env.home.join(".worktrees"), WORKTREE_HOME_DEPTH);
        let mut repos: Vec<Repo> = seeds
            .iter()
            .chain(&home_seeds)
            .filter_map(|seed| repo_of(seed))
            .chain(
                self.cache
                    .repos
                    .iter()
                    .filter_map(|common| Repo::from_common(Path::new(common))),
            )
            .collect();
        let mut seen = HashSet::new();
        repos.retain(|repo| seen.insert(repo.common.clone()));
        repos
    }

    fn fill_sizes(&self, list: &mut [Worktree]) {
        for worktree in list {
            if let Some(measured) = self.cache.sizes.get(&worktree.path) {
                worktree.size_bytes = Some(measured.bytes);
                worktree.measured_at = Some(measured.at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::worktrees::testing::{add_worktree, repo};
    use crate::core::test_dir;
    use std::collections::{BTreeMap, HashMap};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    const NOW: f64 = 1_800_000_000_000.0;

    fn listed(path: &str, missing: bool) -> Worktree {
        Worktree {
            path: path.into(),
            real_path: path.into(),
            repo: "r".into(),
            repo_root: "/r".into(),
            admin: "/r/.git/worktrees/x".into(),
            branch: None,
            default_branch: None,
            locked: false,
            missing,
            size_bytes: None,
            measured_at: None,
            last_commit: None,
            changes: None,
            merged: None,
            main: false,
        }
    }

    fn sized(sizes: BTreeMap<String, Measured>) -> Cache {
        Cache {
            sizes,
            ..Cache::default()
        }
    }

    #[test]
    fn a_walk_that_ran_out_waits_and_the_next_goes_first() {
        let list = [listed("/huge", false), listed("/b", false)];
        let failed_at = |at: f64| Cache {
            failed: BTreeMap::from([("/huge".to_string(), at)]),
            ..Cache::default()
        };
        assert_eq!(
            next_to_measure(&list, &failed_at(NOW - 1.0), &[None, None], NOW),
            Some(1)
        );
        assert_eq!(
            next_to_measure(
                &list,
                &failed_at(NOW - REMEASURE_MS - 1.0),
                &[None, None],
                NOW
            ),
            Some(0)
        );
    }

    fn measured(bytes: u64, at: f64, index_mtime: Option<f64>) -> Measured {
        Measured {
            bytes,
            at,
            index_mtime,
        }
    }

    #[test]
    fn never_measured_comes_first() {
        let list = [listed("/a", false), listed("/b", false)];
        let sizes = BTreeMap::from([("/a".to_string(), measured(9, NOW - 1.0, None))]);
        assert_eq!(
            next_to_measure(&list, &sized(sizes.clone()), &[None, None], NOW),
            Some(1)
        );
    }

    #[test]
    fn a_stale_measure_is_redone_after_thirty_minutes() {
        let list = [listed("/a", false)];
        let at = |age: f64| BTreeMap::from([("/a".to_string(), measured(9, NOW - age, None))]);
        assert_eq!(
            next_to_measure(&list, &sized(at(1_800_001.0)), &[None], NOW),
            Some(0)
        );
        assert_eq!(
            next_to_measure(&list, &sized(at(1_799_999.0)), &[None], NOW),
            None
        );
    }

    #[test]
    fn a_changed_index_is_remeasured() {
        let list = [listed("/a", false)];
        let sizes = BTreeMap::from([("/a".to_string(), measured(9, NOW - 1.0, Some(5.0)))]);
        assert_eq!(
            next_to_measure(&list, &sized(sizes.clone()), &[Some(5.0)], NOW),
            None
        );
        assert_eq!(
            next_to_measure(&list, &sized(sizes.clone()), &[Some(6.0)], NOW),
            Some(0)
        );
    }

    #[test]
    fn the_largest_stale_goes_first() {
        let list = [
            listed("/a", false),
            listed("/b", false),
            listed("/c", false),
        ];
        let old = NOW - REMEASURE_MS - 1.0;
        let sizes = BTreeMap::from([
            ("/a".to_string(), measured(5, old, None)),
            ("/b".to_string(), measured(50, old, None)),
            ("/c".to_string(), measured(500, NOW, None)),
        ]);
        assert_eq!(
            next_to_measure(&list, &sized(sizes.clone()), &[None, None, None], NOW),
            Some(1)
        );
    }

    #[test]
    fn a_missing_worktree_is_never_measured() {
        let list = [listed("/gone", true)];
        assert_eq!(
            next_to_measure(&list, &sized(BTreeMap::new()), &[None], NOW),
            None
        );
    }

    fn test_env(home: &Path) -> Env {
        let mut vars: HashMap<String, String> = std::env::vars().collect();
        vars.insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        vars.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        Env {
            home: home.to_path_buf(),
            path: vars.get("PATH").cloned().unwrap_or_default(),
            cache_home: home.join(".cache"),
            data_home: home.join(".local/share"),
            vars,
        }
    }

    fn two_worktrees(tag: &str) -> (PathBuf, PathBuf) {
        let (dir, main) = repo(tag);
        add_worktree(&main, &dir.join("wt/a"), "a");
        add_worktree(&main, &dir.join("wt/b"), "b");
        (dir, main)
    }

    #[test]
    fn a_run_lists_and_measures_one_worktree() {
        let (dir, _) = two_worktrees("wt-run");
        let mut collector = WorktreesCollector::new(test_env(&test_dir("wt-run-home")));
        let cancel = AtomicBool::new(false);
        let first = collector.run(&[dir.join("wt/a")], NOW, &cancel);
        assert_eq!(first.len(), 2);
        assert_eq!(first.iter().filter(|w| w.size_bytes.is_some()).count(), 1);
        assert_eq!(first[0].changes, Some(0));
        let second = collector.run(&[], NOW + 1.0, &cancel);
        assert!(second.iter().all(|w| w.size_bytes.is_some()));
        assert_eq!(second[0].measured_at, Some(NOW));
        drop(dir);
    }

    #[test]
    fn a_walk_cut_short_by_hiding_the_tab_is_not_a_failure() {
        let (dir, _) = two_worktrees("wt-cancel");
        let mut collector = WorktreesCollector::new(test_env(&test_dir("wt-cancel-home")));
        collector.run(&[dir.join("wt/a")], NOW, &AtomicBool::new(true));
        assert!(collector.cache.failed.is_empty());
        assert!(collector.cache.sizes.is_empty());
        drop(dir);
    }

    #[test]
    fn a_repo_seen_once_is_remembered() {
        let (dir, _) = two_worktrees("wt-remember");
        let env = test_env(&test_dir("wt-remember-home"));
        let cancel = AtomicBool::new(false);
        WorktreesCollector::new(env.clone()).run(&[dir.join("wt/a")], NOW, &cancel);

        let mut later = WorktreesCollector::new(env.clone());
        assert_eq!(later.cached().len(), 2);
        assert!(later.cached().iter().any(|w| w.size_bytes.is_some()));
        assert_eq!(later.run(&[], NOW, &cancel).len(), 2);

        fs::remove_dir_all(&dir).unwrap();
        assert!(later.run(&[], NOW, &cancel).is_empty());
        assert!(load_cache(&cache_dir(&env)).repos.is_empty());
    }

    #[test]
    fn worktrees_under_the_home_folder_are_found() {
        let home = fs::canonicalize(test_dir("wt-home")).unwrap();
        let (_, main) = repo("wt-home-repo");
        add_worktree(&main, &home.join(".worktrees/proj/feat-x"), "feat-x");
        let cancel = AtomicBool::new(false);
        let found = WorktreesCollector::new(test_env(&home)).run(&[], NOW, &cancel);
        assert_eq!(found.len(), 1);
        assert!(found[0].path.ends_with("proj/feat-x"));
    }

    #[test]
    fn a_main_checkout_a_session_works_in_is_listed_with_its_facts() {
        let (dir, main) = two_worktrees("wt-main-seed");
        fs::create_dir_all(main.join("src")).unwrap();
        fs::write(main.join("readme"), "changed\n").unwrap();
        let mut collector = WorktreesCollector::new(test_env(&test_dir("wt-main-seed-home")));
        let cancel = AtomicBool::new(false);
        let found = collector.run(&[main.join("src")], NOW, &cancel);
        assert_eq!(found.len(), 3, "{found:#?}");
        let checkout = found
            .iter()
            .find(|worktree| worktree.main)
            .expect("the main checkout");
        assert_eq!(Path::new(&checkout.path), main);
        assert_eq!(checkout.branch.as_deref(), Some("main"));
        assert_eq!(checkout.changes, Some(1));
        assert_eq!(
            checkout
                .last_commit
                .as_ref()
                .map(|commit| commit.subject.as_str()),
            Some("first")
        );
        assert_eq!(checkout.merged, None);
        assert!(
            found
                .iter()
                .filter(|worktree| !worktree.main)
                .all(|w| !w.missing)
        );
        drop(dir);
    }

    #[test]
    fn a_main_checkout_no_one_works_in_is_left_out() {
        let (dir, _) = two_worktrees("wt-main-unseeded");
        let mut collector = WorktreesCollector::new(test_env(&test_dir("wt-main-unseeded-home")));
        let found = collector.run(&[dir.join("wt/a")], NOW, &AtomicBool::new(false));
        assert!(found.iter().all(|worktree| !worktree.main), "{found:#?}");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_worktree_inside_the_main_checkout_does_not_list_the_checkout() {
        let (dir, main) = repo("wt-main-nested");
        let nested = main.join(".claude/worktrees/x");
        add_worktree(&main, &nested, "x");
        let mut collector = WorktreesCollector::new(test_env(&test_dir("wt-main-nested-home")));
        let found = collector.run(&[nested], NOW, &AtomicBool::new(false));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(!found[0].main);
        drop(dir);
    }
}
