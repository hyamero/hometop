//! Usage summaries as the views ask for them, worked out once per snapshot.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use crate::core::cost::{Summary, SummaryFilter, summarize};
use crate::core::types::ToolId;
use crate::state::UsageSnapshot;

/// The summaries already worked out from one snapshot's entries. Usage only changes when the
/// worker sends a new snapshot, but the dashboard redraws on every sample, key and mouse move.
/// A copy of a snapshot starts with none and works its own out.
#[derive(Default)]
pub struct SummaryCache(RefCell<HashMap<String, Summary>>);

impl Clone for SummaryCache {
    fn clone(&self) -> SummaryCache {
        SummaryCache::default()
    }
}

/// A cache never makes two snapshots differ.
impl PartialEq for SummaryCache {
    fn eq(&self, _: &SummaryCache) -> bool {
        true
    }
}

impl fmt::Debug for SummaryCache {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "SummaryCache({})", self.0.borrow().len())
    }
}

fn key_of(filter: &SummaryFilter) -> String {
    let tool = filter.tool.map_or("", ToolId::as_str);
    let model = filter.model.unwrap_or("");
    format!("{tool}|{model}|{}|{}", filter.from, filter.to)
}

pub fn summary_of(usage: Option<&UsageSnapshot>, filter: &SummaryFilter) -> Summary {
    let Some(usage) = usage else {
        return summarize(&[], filter);
    };
    let key = key_of(filter);
    if let Some(summary) = usage.summaries().0.borrow().get(&key) {
        return *summary;
    }
    let summary = summarize(&usage.entries, filter);
    usage.summaries().0.borrow_mut().insert(key, summary);
    summary
}

/// Sums each tool's summary in `tools` order, the order the golden totals were added in: float
/// sums depend on it.
pub fn summary_across(
    usage: Option<&UsageSnapshot>,
    tools: &[ToolId],
    from: &str,
    to: &str,
) -> Summary {
    let mut total = Summary::default();
    for &tool in tools {
        let filter = SummaryFilter {
            tool: Some(tool),
            from,
            to,
            model: None,
        };
        let part = summary_of(usage, &filter);
        total.counts.input += part.counts.input;
        total.counts.output += part.counts.output;
        total.counts.cache_write += part.counts.cache_write;
        total.counts.cache_read += part.counts.cache_read;
        total.counts.reasoning += part.counts.reasoning;
        total.tokens += part.tokens;
        total.cost += part.cost;
        total.unpriced = total.unpriced || part.unpriced;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;

    fn day(tool: ToolId, day: &str) -> SummaryFilter<'_> {
        SummaryFilter {
            tool: Some(tool),
            from: day,
            to: day,
            model: None,
        }
    }

    #[test]
    fn a_summary_matches_summarize_and_is_kept_for_the_snapshot() {
        let mut state = fixture_state();
        let filter = day(ToolId::Claude, "2026-12-09");
        let usage = state.usage.as_ref().expect("usage");
        let fresh = summarize(&usage.entries, &filter);
        assert!(fresh.tokens > 0.0);
        assert_eq!(summary_of(Some(usage), &filter), fresh);
        let usage = state.usage.as_mut().expect("usage");
        usage.entries.clear();
        assert_eq!(summary_of(Some(usage), &filter), fresh);
        let copy = usage.clone();
        assert_eq!(summary_of(Some(&copy), &filter).tokens, 0.0);
    }

    #[test]
    fn no_snapshot_has_no_usage() {
        let summary = summary_of(None, &day(ToolId::Claude, "2026-12-09"));
        assert_eq!(summary, Summary::default());
    }

    #[test]
    fn the_cache_key_tells_models_and_days_apart() {
        let state = fixture_state();
        let usage = state.usage.as_ref();
        let opus = SummaryFilter {
            model: Some("claude-opus-5-5"),
            ..day(ToolId::Claude, "2026-12-09")
        };
        let all = summary_of(usage, &day(ToolId::Claude, "2026-12-09"));
        let one = summary_of(usage, &opus);
        assert!(one.tokens > 0.0 && one.tokens < all.tokens);
        assert_eq!(
            key_of(&opus),
            "claude|claude-opus-5-5|2026-12-09|2026-12-09"
        );
        let any = SummaryFilter { tool: None, ..opus };
        assert_eq!(key_of(&any), "|claude-opus-5-5|2026-12-09|2026-12-09");
    }

    #[test]
    fn a_summary_across_tools_adds_each_tools_summary() {
        let state = fixture_state();
        let usage = state.usage.as_ref();
        let tools = [ToolId::Claude, ToolId::Codex];
        let total = summary_across(usage, &tools, "2026-12-09", "2026-12-09");
        let claude = summary_of(usage, &day(ToolId::Claude, "2026-12-09"));
        let codex = summary_of(usage, &day(ToolId::Codex, "2026-12-09"));
        assert_eq!(total.tokens, claude.tokens + codex.tokens);
        assert_eq!(total.cost, claude.cost + codex.cost);
        assert_eq!(
            total.counts.cache_read,
            claude.counts.cache_read + codex.counts.cache_read
        );
        assert_eq!(
            summary_across(usage, &[], "2026-12-09", "2026-12-09"),
            Summary::default()
        );
    }
}
