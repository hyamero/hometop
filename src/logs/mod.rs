//! Reading the AI tools' usage logs into per-day totals, on a background thread.

pub mod cache;
pub mod rollup;
pub mod scan;
pub mod worker;

/// The scan tests' fixture home, the same tree the logs golden was recorded from.
#[cfg(test)]
pub(crate) mod testing {
    use crate::core::paths::Env;
    use crate::core::types::{RollupEntry, ToolId};
    use std::collections::{BTreeMap, HashMap};
    use std::io::Write;
    use std::path::{Path, PathBuf};

    pub fn fixture(path: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path)
    }

    fn place(target: &Path, source: Result<&Path, &str>) {
        std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
        match source {
            Ok(path) => {
                std::fs::copy(path, target).expect("copy fixture");
            }
            Err(text) => std::fs::write(target, text).expect("write fixture"),
        }
    }

    pub fn claude_file(env: &Env) -> PathBuf {
        env.home
            .join(".claude")
            .join("projects")
            .join("p1")
            .join("a.jsonl")
    }

    pub fn fixture_home() -> Env {
        let home = crate::core::test_dir("scan-home");
        let env = Env {
            path: String::new(),
            cache_home: home.join(".cache"),
            data_home: home.join(".local/share"),
            vars: HashMap::new(),
            home: home.clone(),
        };
        let session = fixture("claude/session.jsonl");
        place(&claude_file(&env), Ok(&session));
        let text = std::fs::read_to_string(&session).expect("session");
        let first_line = text.split('\n').next().expect("first line");
        place(
            &home.join(".claude/projects/p2/b.jsonl"),
            Err(&format!("{first_line}\n")),
        );
        place(
            &home.join(".codex/sessions/2026/12/03/rollout-2026-12-03T03-14-10-abc.jsonl"),
            Ok(&fixture("codex/rollout-2026-12-03T03-14-10-abc.jsonl")),
        );
        place(
            &home.join(".gemini/tmp/h/chats/session-1.jsonl"),
            Ok(&fixture("gemini/session-new.jsonl")),
        );
        place(
            &home.join(".gemini/tmp/h/chats/session-0.json"),
            Ok(&fixture("gemini/session-old.json")),
        );
        env
    }

    pub fn append(path: &Path, bytes: &[u8]) {
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .expect("open for append")
            .write_all(bytes)
            .expect("append");
    }

    /// input, output, cache write, cache read.
    pub type Totals = [f64; 4];

    pub fn totals_by_tool(entries: &[RollupEntry]) -> BTreeMap<ToolId, Totals> {
        let mut totals = BTreeMap::new();
        for entry in entries {
            let sum: &mut Totals = totals.entry(entry.tool).or_default();
            sum[0] += entry.counts.input;
            sum[1] += entry.counts.output;
            sum[2] += entry.counts.cache_write;
            sum[3] += entry.counts.cache_read;
        }
        totals
    }

    pub fn fixture_totals() -> BTreeMap<ToolId, Totals> {
        BTreeMap::from([
            (
                ToolId::Claude,
                [2.0 + 10.0, 482.0 + 20.0, 27527.0, 21759.0 + 100.0],
            ),
            (ToolId::Codex, [16493.0, 142.0, 0.0, 7040.0]),
            (ToolId::Gemini, [4050.0, 420.0, 0.0, 8000.0]),
        ])
    }

    /// `extraClaudeLine`, byte for byte as `JSON.stringify` writes it.
    pub fn extra_claude_line(id: &str, input: u64, request_id: Option<&str>) -> String {
        let request_id = request_id.map_or_else(|| format!("req_{id}"), str::to_string);
        format!(
            r#"{{"type":"assistant","timestamp":"2026-12-07T05:00:00.000Z","requestId":"{request_id}","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":{input},"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}}"#
        ) + "\n"
    }
}
