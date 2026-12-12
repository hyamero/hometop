use super::model::{Outcome, TIMELINE_KEPT, ToolCall};
use crate::core::procinfo::{ProcInfo, children};
use crate::core::time::js_date_parse;
use crate::core::types::TokenCounts;
use serde::Deserialize;
use serde::de::IgnoredAny;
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

/// The first line of a prompt, cut to `TITLE_CHARS`.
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

/// A field whose shape varies: anything that doesn't fit `T` is skipped, not an error.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Lenient<T> {
    Value(T),
    Other(IgnoredAny),
}

impl<T> Lenient<T> {
    pub fn value(self) -> Option<T> {
        match self {
            Lenient::Value(value) => Some(value),
            Lenient::Other(_) => None,
        }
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
