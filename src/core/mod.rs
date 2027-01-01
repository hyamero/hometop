pub mod color;
pub mod cost;
pub mod exec;
pub mod format;
pub mod greeting;
pub mod jsmath;
pub mod json;
pub mod jssort;
pub mod lines;
pub mod num;
pub mod paths;
pub mod platform;
pub mod png;
pub mod procinfo;
pub mod sha256;
pub mod signal;
pub mod time;

pub mod types {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum ToolId {
        Claude,
        Codex,
        Opencode,
        Gemini,
        Copilot,
    }

    impl ToolId {
        pub const ALL: [ToolId; 5] = [
            ToolId::Claude,
            ToolId::Codex,
            ToolId::Opencode,
            ToolId::Gemini,
            ToolId::Copilot,
        ];

        pub fn as_str(self) -> &'static str {
            match self {
                ToolId::Claude => "claude",
                ToolId::Codex => "codex",
                ToolId::Opencode => "opencode",
                ToolId::Gemini => "gemini",
                ToolId::Copilot => "copilot",
            }
        }

        /// What the options menu calls the tool.
        pub fn display_name(self) -> &'static str {
            match self {
                ToolId::Claude => "Claude",
                ToolId::Codex => "Codex",
                ToolId::Opencode => "OpenCode",
                ToolId::Gemini => "Gemini",
                ToolId::Copilot => "Copilot",
            }
        }

        /// Whether the tool has a limits probe (`provider.limits`).
        pub fn has_limits(self) -> bool {
            matches!(self, ToolId::Claude | ToolId::Codex | ToolId::Copilot)
        }

        /// Whether the tool has a usage source (`provider.usage`).
        pub fn has_usage(self) -> bool {
            !matches!(self, ToolId::Copilot)
        }

        pub fn from_name(name: &str) -> Option<ToolId> {
            ToolId::ALL.into_iter().find(|tool| tool.as_str() == name)
        }
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct TokenCounts {
        pub input: f64,
        pub output: f64,
        pub cache_write: f64,
        pub cache_read: f64,
        pub reasoning: f64,
    }

    /// `time` is epoch ms as JS holds it: NaN when the log's timestamp would not parse.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct UsageRecord {
        #[serde(flatten)]
        pub counts: TokenCounts,
        pub tool: ToolId,
        pub model: String,
        pub time: f64,
        pub dedup_key: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LimitWindow {
        pub id: String,
        pub label: String,
        pub used_percent: f64,
        pub resets_at: Option<f64>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Limits {
        pub plan: Option<String>,
        pub windows: Vec<LimitWindow>,
        pub notes: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct RollupEntry {
        #[serde(flatten)]
        pub counts: TokenCounts,
        pub day: String,
        pub tool: ToolId,
        pub model: String,
    }
}

#[cfg(test)]
pub(crate) fn test_dir(tag: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "hometop-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test dir");
    dir
}

/// Writes an executable script from a child `sh`, so the open write handle never sits in this
/// process: a test thread forking meanwhile would inherit it and make running the script fail with
/// ETXTBSY until that child execs.
#[cfg(all(test, unix))]
pub(crate) fn write_executable(path: &std::path::Path, script: &str) {
    use std::io::Write;
    let mut sh = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sh");
    sh.stdin
        .take()
        .expect("sh stdin")
        .write_all(script.as_bytes())
        .expect("write script");
    assert!(sh.wait().expect("wait for sh").success(), "write {path:?}");
}

/// Git for Windows runs a script by its `#!` line, so no mode is needed.
#[cfg(all(test, windows))]
pub(crate) fn write_executable(path: &std::path::Path, script: &str) {
    std::fs::write(path, script).expect("write script");
}

/// The names of the `.tmp` files a save left in `dir`.
#[cfg(test)]
pub(crate) fn leftover_temporaries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("read test dir")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".tmp"))
        .collect()
}
