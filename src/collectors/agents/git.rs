use std::fs;
use std::path::Path;

const SHORT_HASH: usize = 7;

/// The branch checked out in the repository holding `cwd`, or the short hash of a detached head. Reads files only.
pub fn branch(cwd: &Path) -> Option<String> {
    let (root, dot_git) = cwd
        .ancestors()
        .map(|dir| (dir, dir.join(".git")))
        .find(|(_, dot_git)| dot_git.exists())?;
    let head = if dot_git.is_dir() {
        dot_git.join("HEAD")
    } else {
        let pointer = fs::read_to_string(&dot_git).ok()?;
        let gitdir = pointer
            .lines()
            .find_map(|line| line.strip_prefix("gitdir:"))?;
        root.join(gitdir.trim()).join("HEAD")
    };
    let head = fs::read_to_string(head).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(name) => Some(name.to_string()),
        None => head
            .get(..SHORT_HASH)
            .filter(|hash| hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_dir;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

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
}
