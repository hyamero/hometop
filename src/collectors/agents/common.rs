use super::model::{Outcome, TIMELINE_KEPT, ToolCall};
use crate::core::procinfo::{ProcInfo, children};
use crate::core::time::js_date_parse;
use crate::core::types::TokenCounts;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::path::{Path, PathBuf};

const FRESH_CHILD_SLACK_MS: f64 = 500.0;
const TITLE_CHARS: usize = 40;

/// When the earliest child started for a call made at `called_at` began. Children from before
/// the call, such as MCP servers, don't count.
pub fn fresh_child_since(list: &[ProcInfo], pid: u32, called_at: f64) -> Option<f64> {
    children(list, pid)
        .map(|child| child.start_ms)
        .filter(|&start| start >= called_at - FRESH_CHILD_SLACK_MS)
        .reduce(f64::min)
}

pub fn project_name(cwd: &str) -> String {
    Path::new(cwd).file_name().map_or_else(
        || cwd.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The processes running an agent, without those that started a child in the same folder: a
/// launcher that relaunches itself leaves the session to the child.
pub fn innermost(running: Vec<(&ProcInfo, PathBuf)>) -> Vec<(&ProcInfo, PathBuf)> {
    running
        .iter()
        .filter(|(proc, cwd)| {
            !running
                .iter()
                .any(|(other, other_cwd)| other.ppid == proc.pid && other_cwd == cwd)
        })
        .cloned()
        .collect()
}

pub fn title(text: &str) -> Option<String> {
    let line = text.trim().lines().next()?.trim();
    (!line.is_empty()).then(|| line.chars().take(TITLE_CHARS).collect())
}

pub fn finite_time(timestamp: Option<&str>) -> Option<f64> {
    timestamp.map(js_date_parse).filter(|time| time.is_finite())
}

pub fn add(total: &mut TokenCounts, counts: &TokenCounts) {
    total.input += counts.input;
    total.output += counts.output;
    total.cache_write += counts.cache_write;
    total.cache_read += counts.cache_read;
    total.reasoning += counts.reasoning;
}

pub fn done(called_at: f64, finished_at: f64) -> Outcome {
    let took = finished_at - called_at;
    Outcome::Done {
        took_ms: took.is_finite().then_some(took),
    }
}

/// A field whose shape varies: anything that doesn't fit `T` is skipped, not an error. `T` is read
/// from the field's text borrowed from the line, never from a copy of the value, so a large
/// field costs nothing; that needs `serde_json::from_str`, outside any untagged enum.
pub struct Lenient<T>(Option<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Lenient<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Lenient<T>, D::Error> {
        let raw = <&'de RawValue>::deserialize(deserializer)?;
        Ok(Lenient(serde_json::from_str(raw.get()).ok()))
    }
}

impl<T> Lenient<T> {
    pub fn value(self) -> Option<T> {
        self.0
    }
}

/// A session's last `TIMELINE_KEPT` tool calls, keyed by the agent's call id.
#[derive(Default)]
pub struct Calls {
    calls: Vec<(String, ToolCall)>,
}

impl Calls {
    pub fn start(&mut self, id: String, call: ToolCall) {
        if self.calls.iter().any(|(known, _)| *known == id) {
            return;
        }
        self.calls.push((id, call));
        let overflow = self.calls.len().saturating_sub(TIMELINE_KEPT);
        self.calls.drain(..overflow);
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ToolCall> {
        self.calls
            .iter_mut()
            .find(|(known, _)| known == id)
            .map(|(_, call)| call)
    }

    pub fn pending(&self) -> Option<&ToolCall> {
        self.calls
            .iter()
            .rev()
            .map(|(_, call)| call)
            .find(|call| call.outcome == Outcome::Pending)
    }

    pub fn settle_pending(&mut self, outcome: &Outcome) {
        for (_, call) in &mut self.calls {
            if call.outcome == Outcome::Pending {
                call.outcome = outcome.clone();
            }
        }
    }

    pub fn timeline(&self) -> Vec<ToolCall> {
        self.calls.iter().map(|(_, call)| call.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Shapes {
        name: Option<Lenient<String>>,
        sizes: Option<Lenient<Vec<Lenient<u32>>>>,
    }

    #[test]
    fn a_lenient_field_skips_what_does_not_fit() {
        let shapes: Shapes =
            serde_json::from_str(r#"{"name":{"nested":[1,2]},"sizes":[1,"two",{"x":3},4]}"#)
                .unwrap();
        assert_eq!(shapes.name.and_then(Lenient::value), None);
        let sizes: Vec<u32> = shapes
            .sizes
            .and_then(Lenient::value)
            .unwrap()
            .into_iter()
            .filter_map(Lenient::value)
            .collect();
        assert_eq!(sizes, [1, 4]);
    }
}
