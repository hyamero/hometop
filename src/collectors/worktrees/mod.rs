//! Linked git worktrees: where they are, how big, and whether they are safe to remove.

pub mod discover;
pub mod facts;
pub mod measure;
#[cfg(test)]
mod testing;

use serde::{Deserialize, Serialize};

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
}
