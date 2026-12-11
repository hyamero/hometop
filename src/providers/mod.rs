//! The AI tools hometop reports on: how each is spotted, how its CLI is asked for usage limits, and how its
//! local logs are read. Probes ask the signed-in CLIs; nothing here reads a credential.

pub mod claude;
pub mod codex;
pub mod copilot;
pub mod gemini;
pub mod opencode;

use crate::core::paths::Env;
use crate::core::types::{Limits, ToolId, UsageRecord};
use crate::state::LogLimits;
use opencode::ReadOnlyDb;
use std::path::PathBuf;
use std::time::Duration;

/// How long a probe's CLI gets to answer before it is SIGKILLed (0.1.0's `firstJsonReply` and `runCommand`).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// What a log parser keeps between the lines of one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileState {
    pub path: String,
    pub model: Option<String>,
}

impl FileState {
    pub fn new(path: impl Into<String>) -> FileState {
        FileState {
            path: path.into(),
            model: None,
        }
    }
}

/// The records a database read found, and the `time_updated` cursor for the next read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SqliteRead {
    pub records: Vec<UsageRecord>,
    pub next: f64,
}

#[derive(Clone, Copy, Debug)]
pub enum UsageSource {
    /// One record per line; lines without `prefilter` in them are skipped unparsed.
    Jsonl {
        roots: fn(&Env) -> Vec<PathBuf>,
        matches: fn(&str) -> bool,
        prefilter: &'static str,
        parse_line: fn(&str, &mut FileState) -> Option<UsageRecord>,
        limits_from_line: Option<fn(&str) -> Option<LogLimits>>,
    },
    /// One JSON document per file.
    Json {
        roots: fn(&Env) -> Vec<PathBuf>,
        matches: fn(&str) -> bool,
        parse_document: fn(&str, &FileState) -> Vec<UsageRecord>,
    },
    /// A database opened with [`opencode::open_read_only`] and read from `since`.
    Sqlite {
        path: fn(&Env) -> PathBuf,
        read: fn(&ReadOnlyDb, f64) -> SqliteRead,
    },
}

impl UsageSource {
    pub fn kind(&self) -> &'static str {
        match self {
            UsageSource::Jsonl { .. } => "jsonl",
            UsageSource::Json { .. } => "json",
            UsageSource::Sqlite { .. } => "sqlite",
        }
    }
}

/// When a limits probe runs again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// Sooner while the tool's logs show activity since the last probe, slower when idle.
    Activity,
    Every(Duration),
}

#[derive(Clone, Copy, Debug)]
pub struct LimitsSpec {
    /// Blocks for up to [`PROBE_TIMEOUT`] while the CLI answers.
    pub probe: fn(&Env) -> Result<Limits, String>,
    pub pace: Pace,
}

#[derive(Clone, Copy, Debug)]
pub struct Provider {
    pub id: ToolId,
    pub name: &'static str,
    pub detect: fn(&Env) -> bool,
    pub limits: Option<LimitsSpec>,
    pub usage: Option<UsageSource>,
}

pub static PROVIDERS: [Provider; 5] = [
    claude::PROVIDER,
    codex::PROVIDER,
    opencode::PROVIDER,
    gemini::PROVIDER,
    copilot::PROVIDER,
];

pub fn provider_for(tool: ToolId) -> &'static Provider {
    match tool {
        ToolId::Claude => &claude::PROVIDER,
        ToolId::Codex => &codex::PROVIDER,
        ToolId::Opencode => &opencode::PROVIDER,
        ToolId::Gemini => &gemini::PROVIDER,
        ToolId::Copilot => &copilot::PROVIDER,
    }
}

/// Every log source, the providers' own and then Gemini's older one-document chats.
pub fn usage_sources() -> Vec<(ToolId, UsageSource)> {
    PROVIDERS
        .iter()
        .filter_map(|provider| provider.usage.map(|source| (provider.id, source)))
        .chain([(ToolId::Gemini, gemini::LEGACY)])
        .collect()
}

pub fn detect_tools(env: &Env) -> Vec<ToolId> {
    PROVIDERS
        .iter()
        .filter(|provider| (provider.detect)(env))
        .map(|provider| provider.id)
        .collect()
}

/// A JS string's truthiness: present and not empty.
fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

#[cfg(test)]
pub(crate) mod fake {
    use crate::core::paths::Env;
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    /// An executable `name` running `script` under `/bin/sh`, alone on the returned environment's `PATH`.
    pub fn tool(name: &str, script: &str) -> (Env, PathBuf) {
        let dir = crate::core::test_dir(&format!("fake-{name}"));
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\nhere=${{0%/*}}\n{script}\n"))
            .expect("write tool");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let search = dir.display().to_string();
        let env = Env {
            home: dir.join("home"),
            path: search.clone(),
            cache_home: dir.join("home/.cache"),
            data_home: dir.join("home/.local/share"),
            vars: HashMap::from([("PATH".to_string(), search)]),
        };
        (env, dir)
    }

    /// Lines that record the arguments one per line in brackets, so empty ones show.
    pub const RECORD_ARGS: &str =
        r#"for arg in "$@"; do printf '[%s]\n' "$arg"; done > "$here/args""#;

    /// The environment the fake recorded with `/usr/bin/env > "$here/env"`, sorted, without what `sh` adds.
    pub fn child_env(dir: &std::path::Path) -> Vec<String> {
        let mut vars: Vec<String> = read(dir, "env")
            .lines()
            .filter(|line| {
                !["PWD=", "OLDPWD=", "SHLVL=", "_="]
                    .iter()
                    .any(|own| line.starts_with(own))
            })
            .map(str::to_string)
            .collect();
        vars.sort();
        vars
    }

    pub fn read(dir: &std::path::Path, name: &str) -> String {
        std::fs::read_to_string(dir.join(name)).unwrap_or_else(|_| panic!("read {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_env() -> Env {
        let home = crate::core::test_dir("providers-home");
        Env {
            path: String::new(),
            cache_home: home.join(".cache"),
            data_home: home.join(".local").join("share"),
            vars: HashMap::new(),
            home,
        }
    }

    #[test]
    fn detect_tools_finds_tools_by_their_data_directories() {
        let env = temp_env();
        std::fs::create_dir_all(env.home.join(".codex").join("sessions")).expect("mkdir");
        assert_eq!(detect_tools(&env), [ToolId::Codex]);
        std::fs::create_dir_all(env.data_home.join("opencode")).expect("mkdir");
        std::fs::write(env.data_home.join("opencode").join("opencode.db"), "").expect("write");
        assert_eq!(detect_tools(&env), [ToolId::Codex, ToolId::Opencode]);
    }

    #[test]
    fn detect_tools_finds_tools_on_the_path() {
        let (mut env, _) = fake::tool("gh", "exit 0");
        assert_eq!(detect_tools(&env), [ToolId::Copilot]);
        env.path = String::new();
        assert!(detect_tools(&env).is_empty());
    }

    #[test]
    fn usage_sources_lists_every_log_source() {
        let sources: Vec<String> = usage_sources()
            .iter()
            .map(|(tool, source)| format!("{}:{}", tool.as_str(), source.kind()))
            .collect();
        assert_eq!(
            sources,
            [
                "claude:jsonl",
                "codex:jsonl",
                "opencode:sqlite",
                "gemini:jsonl",
                "gemini:json"
            ]
        );
    }

    #[test]
    fn providers_are_in_0_1_0_order_with_their_names() {
        let names: Vec<(ToolId, &str)> = PROVIDERS
            .iter()
            .map(|provider| (provider.id, provider.name))
            .collect();
        assert_eq!(
            names,
            [
                (ToolId::Claude, "Claude"),
                (ToolId::Codex, "Codex"),
                (ToolId::Opencode, "OpenCode"),
                (ToolId::Gemini, "Gemini"),
                (ToolId::Copilot, "Copilot"),
            ]
        );
    }

    #[test]
    fn tool_ids_agree_with_the_registry() {
        for tool in ToolId::ALL {
            let provider = provider_for(tool);
            assert_eq!(provider.id, tool);
            assert_eq!(tool.has_limits(), provider.limits.is_some(), "{tool:?}");
            assert_eq!(tool.has_usage(), provider.usage.is_some(), "{tool:?}");
            assert_eq!(tool.display_name(), provider.name, "{tool:?}");
        }
    }

    #[test]
    fn paces_match_0_1_0() {
        let pace = |tool| provider_for(tool).limits.map(|limits| limits.pace);
        assert_eq!(pace(ToolId::Claude), Some(Pace::Activity));
        assert_eq!(
            pace(ToolId::Codex),
            Some(Pace::Every(Duration::from_millis(60_000)))
        );
        assert_eq!(
            pace(ToolId::Copilot),
            Some(Pace::Every(Duration::from_millis(600_000)))
        );
        assert_eq!(pace(ToolId::Opencode), None);
        assert_eq!(pace(ToolId::Gemini), None);
    }
}
