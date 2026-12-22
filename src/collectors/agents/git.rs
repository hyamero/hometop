use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const SHORT_HASH: usize = 7;
const MAX_FILE_BYTES: u64 = 4096;
const FORBIDDEN_IN_REF: &str = "~^:?*[\\";

/// The branch checked out in the repository holding `cwd`, or the short hash of a detached head.
/// A `.git` that is neither a file nor a folder is no repository, so the walk goes on above it.
/// A relative or empty `cwd` would be read from hometop's own folder, so it has no branch.
pub fn branch(cwd: &Path) -> Option<String> {
    let (root, dot_git) = find_repo(cwd)?;
    branch_of(root, &dot_git)
}

pub struct Repo {
    /// The folder holding the repository, which is `cwd` itself when it is the top.
    pub root: PathBuf,
    pub branch: Option<String>,
}

/// The repository holding `cwd`, found by the same walk as `branch`.
pub fn repo(cwd: &Path) -> Option<Repo> {
    let (root, dot_git) = find_repo(cwd)?;
    Some(Repo {
        root: root.to_path_buf(),
        branch: branch_of(root, &dot_git),
    })
}

fn branch_of(root: &Path, dot_git: &Path) -> Option<String> {
    let head = if dot_git.is_dir() {
        dot_git.join("HEAD")
    } else {
        let pointer = read_small(dot_git)?;
        let gitdir = pointer
            .lines()
            .find_map(|line| line.strip_prefix("gitdir:"))?;
        root.join(gitdir.trim()).join("HEAD")
    };
    head_branch(&head)
}

/// The branch a `HEAD` file names, or the short hash of a detached head.
pub(crate) fn head_branch(head: &Path) -> Option<String> {
    let head = read_small(head)?;
    let head = head.trim();
    let shown = match head.strip_prefix("ref: refs/heads/") {
        Some(name) => name,
        None => head
            .get(..SHORT_HASH)
            .filter(|hash| hash.bytes().all(|byte| byte.is_ascii_hexdigit()))?,
    };
    is_showable(shown).then(|| shown.to_string())
}

pub(crate) fn find_repo(cwd: &Path) -> Option<(&Path, PathBuf)> {
    if !cwd.is_absolute() {
        return None;
    }
    cwd.ancestors()
        .map(|dir| (dir, dir.join(".git")))
        .find(|(_, dot_git)| {
            fs::metadata(dot_git).is_ok_and(|meta| meta.is_file() || meta.is_dir())
        })
}

/// A regular file of at most `MAX_FILE_BYTES`; anything else could block or be huge.
pub(crate) fn read_small(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

fn is_showable(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| !c.is_control() && !c.is_whitespace() && !FORBIDDEN_IN_REF.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_dir;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn an_empty_or_relative_folder_has_no_branch() {
        assert_eq!(branch(Path::new("")), None);
        assert_eq!(branch(Path::new("src")), None);
    }

    #[test]
    fn the_branch_comes_from_head_and_worktrees() {
        let repo = test_dir("git-branch");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feat/agents\n").unwrap();
        assert_eq!(branch(&repo).as_deref(), Some("feat/agents"));

        fs::write(repo.join(".git/HEAD"), format!("{HASH}\n")).unwrap();
        assert_eq!(branch(&repo).as_deref(), Some("0123456"));

        let worktree = repo.join("wt");
        let admin = repo.join(".git/worktrees/wt");
        fs::create_dir_all(&worktree).unwrap();
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/fix/linked\n").unwrap();
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .unwrap();
        assert_eq!(branch(&worktree).as_deref(), Some("fix/linked"));

        let relative = repo.join("rel");
        fs::create_dir_all(&relative).unwrap();
        fs::write(relative.join(".git"), "gitdir: ../.git/worktrees/wt\n").unwrap();
        assert_eq!(branch(&relative).as_deref(), Some("fix/linked"));

        let nested = repo.join("src/deep");
        fs::create_dir_all(&nested).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feat/agents\n").unwrap();
        assert_eq!(branch(&nested).as_deref(), Some("feat/agents"));
        let inside_worktree = worktree.join("src");
        fs::create_dir_all(&inside_worktree).unwrap();
        assert_eq!(branch(&inside_worktree).as_deref(), Some("fix/linked"));
        let inside_relative = relative.join("src");
        fs::create_dir_all(&inside_relative).unwrap();
        assert_eq!(branch(&inside_relative).as_deref(), Some("fix/linked"));

        let plain = test_dir("git-none");
        assert_eq!(branch(&plain), None);
    }

    #[cfg(unix)]
    fn make_fifo(path: &Path) {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `name` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_named_git_is_not_a_repository_and_does_not_block() {
        let outer = test_dir("git-fifo");
        fs::create_dir_all(outer.join(".git")).unwrap();
        fs::write(outer.join(".git/HEAD"), "ref: refs/heads/outer\n").unwrap();
        let inner = outer.join("inner");
        fs::create_dir_all(&inner).unwrap();
        make_fifo(&inner.join(".git"));
        assert_eq!(branch(&inner).as_deref(), Some("outer"));

        let fifo_head = test_dir("git-fifo-head");
        fs::create_dir_all(fifo_head.join(".git")).unwrap();
        make_fifo(&fifo_head.join(".git/HEAD"));
        assert_eq!(branch(&fifo_head), None);
    }

    fn root(cwd: &Path) -> Option<PathBuf> {
        repo(cwd).map(|repo| repo.root)
    }

    #[test]
    fn root_finds_the_repo_above_a_subfolder() {
        let repo = test_dir("git-root");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let nested = repo.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(root(&nested), Some(repo.clone()));
        assert_eq!(root(&repo), Some(repo));
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_named_git_is_not_a_repo() {
        let dir = test_dir("git-root-fifo");
        make_fifo(&dir.join(".git"));
        assert_eq!(root(&dir), None);
    }

    #[test]
    fn a_huge_head_is_not_read() {
        let repo = test_dir("git-huge");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let name = "a".repeat(1_000_000);
        fs::write(repo.join(".git/HEAD"), format!("ref: refs/heads/{name}\n")).unwrap();
        assert_eq!(branch(&repo), None);
    }

    #[test]
    fn only_printable_ref_names_are_shown() {
        let repo = test_dir("git-printable");
        fs::create_dir_all(repo.join(".git")).unwrap();
        for bad in [
            "a\u{1b}[31mb",
            "a b",
            "a~b",
            "a^b",
            "a:b",
            "a?b",
            "a*b",
            "a[b",
            "a\\b",
            "",
        ] {
            fs::write(repo.join(".git/HEAD"), format!("ref: refs/heads/{bad}\n")).unwrap();
            assert_eq!(branch(&repo), None, "{bad:?}");
        }
        fs::write(
            repo.join(".git/HEAD"),
            "ref: refs/heads/feat/\u{e9}t\u{e9}\n",
        )
        .unwrap();
        assert_eq!(branch(&repo).as_deref(), Some("feat/\u{e9}t\u{e9}"));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn a_head_shows_only_a_printable_branch_or_a_short_hash(
                head in prop_oneof![
                    "ref: refs/heads/[a-z/é \t\u{1}\u{7f}\u{85}\u{2028}~^:?*\\[\\\\]{0,8}\n?",
                    "[0-9a-fA-Fg \n]{0,12}",
                ],
            ) {
                let dir = test_dir("git-head-prop");
                let path = dir.join("HEAD");
                fs::write(&path, &head).unwrap();
                let shown = head_branch(&path);
                let _ = fs::remove_dir_all(&dir);
                if let Some(shown) = shown {
                    prop_assert!(!shown.is_empty());
                    prop_assert!(shown.chars().all(|c| !c.is_control() && !c.is_whitespace() && !FORBIDDEN_IN_REF.contains(c)), "{shown:?}");
                    let trimmed = head.trim();
                    match trimmed.strip_prefix("ref: refs/heads/") {
                        Some(name) => prop_assert_eq!(shown.as_str(), name),
                        None => {
                            prop_assert_eq!(shown.len(), SHORT_HASH);
                            prop_assert!(trimmed.starts_with(&shown));
                        }
                    }
                }
            }

            #[test]
            fn a_folder_that_is_not_absolute_has_no_branch(folder in "[a-z./]{0,8}") {
                prop_assume!(!Path::new(&folder).is_absolute());
                prop_assert_eq!(branch(Path::new(&folder)), None);
            }
        }
    }
}
