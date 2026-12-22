//! Usage records summed per local day, tool and model.

use crate::core::json::total_tokens;
use crate::core::num::{js_max, js_sort_by};
use crate::core::time::local_day;
use crate::core::types::{RollupEntry, TokenCounts, ToolId, UsageRecord};
use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use indexmap::{IndexMap, IndexSet};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

/// `localeCompare` is ICU's root collation (case second to letters, `_` before `-` before `.`), not byte order.
static COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    Collator::try_new(CollatorPreferences::default(), CollatorOptions::default())
        .expect("the root collation is compiled in")
});

fn locale_compare(a: &str, b: &str) -> f64 {
    match COLLATOR.compare(a, b) {
        Ordering::Less => -1.0,
        Ordering::Equal => 0.0,
        Ordering::Greater => 1.0,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BucketKey {
    day: String,
    tool: ToolId,
    model: String,
}

/// The running totals. Sets and maps keep insertion order, as JS's do, because the saved index and the sort's ties
/// follow it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rollup {
    seen: IndexSet<String>,
    buckets: IndexMap<BucketKey, TokenCounts>,
    /// Each tool's latest record time. `None` is a `null` read back from the index (a NaN time is saved as `null`),
    /// which counts as 0 again; NaN itself stays NaN.
    latest: IndexMap<ToolId, Option<f64>>,
}

impl Rollup {
    /// `Rollup.from`: a later entry for the same bucket replaces an earlier one in its place.
    pub fn restore(
        seen: Vec<String>,
        entries: Vec<RollupEntry>,
        last_activity: Vec<(ToolId, Option<f64>)>,
    ) -> Rollup {
        Rollup {
            seen: seen.into_iter().collect(),
            buckets: entries
                .into_iter()
                .map(|entry| {
                    let key = BucketKey {
                        day: entry.day,
                        tool: entry.tool,
                        model: entry.model,
                    };
                    (key, entry.counts)
                })
                .collect(),
            latest: last_activity.into_iter().collect(),
        }
    }

    /// Counts the record unless it has no tokens or its `dedup_key` was seen before.
    pub fn add(&mut self, record: UsageRecord) -> bool {
        if total_tokens(&record.counts) == 0.0 {
            return false;
        }
        if let Some(key) = record.dedup_key
            && !self.seen.insert(key)
        {
            return false;
        }
        let key = BucketKey {
            day: local_day(record.time),
            tool: record.tool,
            model: record.model,
        };
        let bucket = self.buckets.entry(key).or_default();
        bucket.input += record.counts.input;
        bucket.output += record.counts.output;
        bucket.cache_write += record.counts.cache_write;
        bucket.cache_read += record.counts.cache_read;
        bucket.reasoning += record.counts.reasoning;
        let latest = self.latest.entry(record.tool).or_insert(None);
        *latest = Some(js_max(latest.unwrap_or(0.0), record.time));
        true
    }

    /// Sorted by day, tool and model with `localeCompare`.
    pub fn entries(&self) -> Vec<RollupEntry> {
        let mut entries: Vec<RollupEntry> = self
            .buckets
            .iter()
            .map(|(key, counts)| RollupEntry {
                counts: *counts,
                day: key.day.clone(),
                tool: key.tool,
                model: key.model.clone(),
            })
            .collect();
        js_sort_by(&mut entries, |a, b| {
            [
                (a.day.as_str(), b.day.as_str()),
                (a.tool.as_str(), b.tool.as_str()),
                (a.model.as_str(), b.model.as_str()),
            ]
            .into_iter()
            .map(|(a, b)| locale_compare(a, b))
            .find(|order| *order != 0.0)
            .unwrap_or(0.0)
        });
        entries
    }

    /// What the dashboard reads: a `null` from the index reads like no activity at all.
    pub fn last_activity(&self) -> HashMap<ToolId, f64> {
        self.latest
            .iter()
            .filter_map(|(tool, at)| at.map(|at| (*tool, at)))
            .collect()
    }

    pub fn seen(&self) -> impl Iterator<Item = &str> {
        self.seen.iter().map(String::as_str)
    }

    /// What the index saves, in insertion order.
    pub fn saved_activity(&self) -> impl Iterator<Item = (ToolId, Option<f64>)> + '_ {
        self.latest.iter().map(|(tool, at)| (*tool, *at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::time::local_time;

    fn at(day: f64, hour: f64) -> f64 {
        local_time(2026.0, 11.0, day, hour, 0.0, 0.0, 0.0)
    }

    fn record(tool: ToolId, model: &str, time: f64, dedup_key: Option<&str>) -> UsageRecord {
        UsageRecord {
            counts: TokenCounts {
                input: 10.0,
                output: 5.0,
                cache_write: 0.0,
                cache_read: 100.0,
                reasoning: 1.0,
            },
            tool,
            model: model.to_string(),
            time,
            dedup_key: dedup_key.map(str::to_string),
        }
    }

    fn claude(time: f64, dedup_key: Option<&str>) -> UsageRecord {
        record(ToolId::Claude, "claude-opus-5-5", time, dedup_key)
    }

    fn entry(day: &str, tool: ToolId, model: &str) -> RollupEntry {
        RollupEntry {
            counts: TokenCounts::default(),
            day: day.to_string(),
            tool,
            model: model.to_string(),
        }
    }

    #[test]
    fn duplicate_keys_count_once_null_keys_always_count() {
        let mut rollup = Rollup::default();
        assert!(rollup.add(claude(at(9.0, 10.0), Some("a"))));
        assert!(!rollup.add(claude(at(9.0, 10.0), Some("a"))));
        assert!(rollup.add(claude(at(9.0, 10.0), None)));
        assert!(rollup.add(claude(at(9.0, 10.0), None)));
        assert_eq!(
            rollup.entries(),
            [RollupEntry {
                counts: TokenCounts {
                    input: 30.0,
                    output: 15.0,
                    cache_write: 0.0,
                    cache_read: 300.0,
                    reasoning: 3.0,
                },
                day: "2026-12-09".to_string(),
                tool: ToolId::Claude,
                model: "claude-opus-5-5".to_string(),
            }]
        );
    }

    #[test]
    fn records_bucket_by_local_day_tool_and_model() {
        let mut rollup = Rollup::default();
        rollup.add(claude(at(9.0, 23.0), None));
        rollup.add(claude(at(10.0, 0.0), None));
        rollup.add(record(ToolId::Codex, "gpt-6.2-sol", at(10.0, 1.0), None));
        let mut empty = claude(at(10.0, 2.0), None);
        empty.counts = TokenCounts::default();
        assert!(!rollup.add(empty));
        let rows: Vec<String> = rollup
            .entries()
            .iter()
            .map(|entry| {
                format!(
                    "{} {} {} {}",
                    entry.day,
                    entry.tool.as_str(),
                    entry.model,
                    entry.counts.input
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                "2026-12-09 claude claude-opus-5-5 10",
                "2026-12-10 claude claude-opus-5-5 10",
                "2026-12-10 codex gpt-6.2-sol 10"
            ]
        );
        assert_eq!(
            rollup.last_activity(),
            HashMap::from([
                (ToolId::Claude, at(10.0, 0.0)),
                (ToolId::Codex, at(10.0, 1.0))
            ])
        );
    }

    #[test]
    fn a_rollup_restores_from_a_cache_snapshot() {
        let mut rollup = Rollup::default();
        rollup.add(claude(at(9.0, 10.0), Some("a")));
        let mut restored = Rollup::restore(
            rollup.seen().map(str::to_string).collect(),
            rollup.entries(),
            rollup.saved_activity().collect(),
        );
        assert!(!restored.add(claude(at(9.0, 10.0), Some("a"))));
        assert_eq!(restored.entries(), rollup.entries());
        assert_eq!(restored.last_activity(), rollup.last_activity());
    }

    #[test]
    fn unparseable_date_files_under_nan_day() {
        let mut rollup = Rollup::default();
        rollup.add(claude(at(9.0, 10.0), None));
        assert!(rollup.add(claude(f64::NAN, None)));
        rollup.add(claude(at(10.0, 10.0), None));
        let days: Vec<String> = rollup.entries().into_iter().map(|e| e.day).collect();
        assert_eq!(days, ["2026-12-09", "2026-12-10", "NaN-NaN-NaN"]);
        assert!(rollup.last_activity()[&ToolId::Claude].is_nan());
        let saved: Vec<_> = rollup.saved_activity().collect();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].1.is_some_and(f64::is_nan));
    }

    #[test]
    fn a_null_activity_reads_as_none_and_counts_as_zero() {
        let mut rollup = Rollup::restore(Vec::new(), Vec::new(), vec![(ToolId::Claude, None)]);
        assert!(rollup.last_activity().is_empty());
        assert_eq!(
            rollup.saved_activity().collect::<Vec<_>>(),
            [(ToolId::Claude, None)]
        );
        rollup.add(claude(-5.0, None));
        assert_eq!(rollup.last_activity()[&ToolId::Claude], 0.0);
    }

    #[test]
    fn restoring_keeps_the_first_place_and_the_last_value_of_a_bucket() {
        let mut later = entry("2026-12-09", ToolId::Claude, "m");
        later.counts.input = 7.0;
        let rollup = Rollup::restore(
            Vec::new(),
            vec![
                entry("2026-12-09", ToolId::Claude, "m"),
                entry("2026-12-08", ToolId::Claude, "m"),
                later,
            ],
            Vec::new(),
        );
        let entries = rollup.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].counts.input, 7.0);
    }

    /// Node 24's `localeCompare` order (ICU root collation) for these strings, recorded with `[...].sort((a, b) =>
    /// a.localeCompare(b))`.
    #[test]
    fn rollup_sorts_like_locale_compare() {
        let node_order = [
            "_x",
            "-x",
            ".x",
            "10",
            "2026-12-09",
            "9",
            "a b",
            "a-b",
            "ab",
            "aB",
            "Ab",
            "claude",
            "claude-opus-5-5",
            "Claude-x",
            "e",
            "é",
            "f",
            "GPT-4",
            "gpt-4o",
            "gpt-5",
            "gpt-5_x",
            "gpt-5-mini",
            "gpt-5.1",
            "NaN-NaN-NaN",
            "z",
            "Z",
        ];
        let mut rollup = Rollup::default();
        for (index, model) in node_order.iter().rev().enumerate() {
            rollup.add(record(
                ToolId::Claude,
                model,
                at(9.0, 10.0),
                Some(&index.to_string()),
            ));
        }
        let models: Vec<String> = rollup.entries().into_iter().map(|e| e.model).collect();
        assert_eq!(models, node_order);
        let mut days = Rollup::restore(
            Vec::new(),
            node_order
                .iter()
                .rev()
                .map(|day| entry(day, ToolId::Codex, "m"))
                .collect(),
            Vec::new(),
        );
        days.add(record(ToolId::Claude, "m", at(9.0, 10.0), None));
        let order: Vec<String> = days
            .entries()
            .into_iter()
            .map(|e| format!("{} {}", e.day, e.tool.as_str()))
            .collect();
        assert_eq!(order[4..6], ["2026-12-09 claude", "2026-12-09 codex"]);
        assert_eq!(order[0], "_x codex");
        assert_eq!(order[26], "Z codex");
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        const DAY: f64 = 86_400_000.0;

        fn records() -> impl Strategy<Value = Vec<UsageRecord>> {
            let record = (
                prop::sample::select(ToolId::ALL.to_vec()),
                prop::sample::select(vec!["a", "B", "b", "a-b", "a_b", "a.b", "é"]),
                (0..4 * 24i32).prop_map(|hour| 1_796_774_400_000.0 + f64::from(hour) * DAY / 24.0),
                prop::option::of(prop::sample::select(vec!["k1", "k2", "k3"])),
                [0u32..3, 0u32..3, 0u32..3, 0u32..3, 0u32..3],
            )
                .prop_map(|(tool, model, time, dedup_key, counts)| UsageRecord {
                    counts: TokenCounts {
                        input: f64::from(counts[0]),
                        output: f64::from(counts[1]),
                        cache_write: f64::from(counts[2]),
                        cache_read: f64::from(counts[3]),
                        reasoning: f64::from(counts[4]),
                    },
                    tool,
                    model: model.to_string(),
                    time,
                    dedup_key: dedup_key.map(str::to_string),
                });
            prop::collection::vec(record, 0..24)
        }

        proptest! {
            #[test]
            fn a_rollup_counts_each_kept_record_once_in_one_sorted_bucket(records in records()) {
                let mut rollup = Rollup::default();
                let mut seen = std::collections::HashSet::new();
                let mut kept = TokenCounts::default();
                let mut latest: HashMap<ToolId, f64> = HashMap::new();
                for record in &records {
                    let expected = total_tokens(&record.counts) > 0.0
                        && record.dedup_key.as_ref().is_none_or(|key| seen.insert(key.clone()));
                    prop_assert_eq!(rollup.add(record.clone()), expected);
                    if expected {
                        kept.input += record.counts.input;
                        kept.output += record.counts.output;
                        kept.cache_write += record.counts.cache_write;
                        kept.cache_read += record.counts.cache_read;
                        kept.reasoning += record.counts.reasoning;
                        let at = latest.entry(record.tool).or_insert(0.0);
                        *at = at.max(record.time);
                    }
                }
                let entries = rollup.entries();
                let mut summed = TokenCounts::default();
                for entry in &entries {
                    summed.input += entry.counts.input;
                    summed.output += entry.counts.output;
                    summed.cache_write += entry.counts.cache_write;
                    summed.cache_read += entry.counts.cache_read;
                    summed.reasoning += entry.counts.reasoning;
                }
                prop_assert_eq!(summed, kept);
                prop_assert_eq!(rollup.last_activity(), latest);
                for pair in entries.windows(2) {
                    let keys = |entry: &RollupEntry| [entry.day.clone(), entry.tool.as_str().to_string(), entry.model.clone()];
                    prop_assert_ne!(keys(&pair[0]), keys(&pair[1]));
                    let first_difference = keys(&pair[0])
                        .iter()
                        .zip(keys(&pair[1]).iter())
                        .map(|(a, b)| locale_compare(a, b))
                        .find(|order| *order != 0.0)
                        .unwrap_or(0.0);
                    prop_assert!(first_difference <= 0.0);
                }
            }

            #[test]
            fn a_rollup_restored_from_what_it_saves_is_the_same_rollup(records in records()) {
                let mut rollup = Rollup::default();
                for record in records {
                    rollup.add(record);
                }
                let restored = Rollup::restore(
                    rollup.seen().map(str::to_string).collect(),
                    rollup.entries(),
                    rollup.saved_activity().collect(),
                );
                prop_assert_eq!(restored, rollup);
            }
        }
    }
}
