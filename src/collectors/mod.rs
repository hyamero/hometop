//! What the app samples and fetches in the background (`collectors/`).

pub mod agents;
pub mod disk_io;
pub mod github;
#[cfg(target_os = "macos")]
pub mod gpu;
pub mod procs;
#[cfg(target_os = "macos")]
pub mod registry;
#[cfg(target_os = "macos")]
pub mod smc;
pub mod system;
pub mod temps;
pub mod worktrees;
