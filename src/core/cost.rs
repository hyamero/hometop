use crate::core::json::total_tokens;
use crate::core::types::{RollupEntry, TokenCounts, ToolId};
use crate::prices::price_for;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub counts: TokenCounts,
    pub tokens: f64,
    pub cost: f64,
    pub unpriced: bool,
}

/// `from` and `to` are inclusive day keys; an empty `model` filters nothing.
#[derive(Clone, Copy, Debug)]
pub struct SummaryFilter<'a> {
    pub tool: Option<ToolId>,
    pub from: &'a str,
    pub to: &'a str,
    pub model: Option<&'a str>,
}

/// What an entry cost, 0 when its model has no price.
pub fn cost_of(entry: &RollupEntry) -> f64 {
    price_for(&entry.model).map_or(0.0, |price| price.cost(&entry.counts))
}

pub fn summarize(entries: &[RollupEntry], filter: &SummaryFilter) -> Summary {
    let mut summary = Summary::default();
    for entry in entries {
        if entry.day.as_str() < filter.from || entry.day.as_str() > filter.to {
            continue;
        }
        if filter.tool.is_some_and(|tool| tool != entry.tool) {
            continue;
        }
        if filter
            .model
            .is_some_and(|model| !model.is_empty() && model != entry.model)
        {
            continue;
        }
        let counts = &mut summary.counts;
        counts.input += entry.counts.input;
        counts.output += entry.counts.output;
        counts.cache_write += entry.counts.cache_write;
        counts.cache_read += entry.counts.cache_read;
        counts.reasoning += entry.counts.reasoning;
        match price_for(&entry.model) {
            Some(price) => summary.cost += price.cost(&entry.counts),
            None if total_tokens(&entry.counts) > 0.0 => summary.unpriced = true,
            None => {}
        }
    }
    summary.tokens = total_tokens(&summary.counts);
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::{RollupEntry, TokenCounts, ToolId};
    use crate::prices::price_for;

    fn opus() -> crate::prices::Price {
        price_for("claude-opus-5-5").expect("opus is priced")
    }

    fn entry(day: &str, model: &str, input: f64, output: f64) -> RollupEntry {
        RollupEntry {
            day: day.to_string(),
            tool: ToolId::Claude,
            model: model.to_string(),
            counts: TokenCounts {
                input,
                output,
                cache_write: 10.0,
                cache_read: 100.0,
                reasoning: 5.0,
            },
        }
    }

    fn range<'a>(from: &'a str, to: &'a str) -> SummaryFilter<'a> {
        SummaryFilter {
            tool: None,
            from,
            to,
            model: None,
        }
    }

    #[test]
    fn summarize_sums_tokens_and_cost_in_range() {
        let opus = opus();
        let entries = [
            entry("2026-12-08", "claude-opus-5-5", 1000.0, 200.0),
            entry("2026-12-09", "claude-opus-5-5", 3000.0, 400.0),
            entry("2026-12-01", "claude-opus-5-5", 9999.0, 9999.0),
        ];
        let summary = summarize(&entries, &range("2026-12-03", "2026-12-09"));
        assert_eq!(summary.counts.input, 4000.0);
        assert_eq!(summary.counts.output, 600.0);
        assert_eq!(summary.counts.cache_write, 20.0);
        assert_eq!(summary.counts.cache_read, 200.0);
        assert_eq!(summary.counts.reasoning, 10.0);
        assert_eq!(summary.tokens, 4000.0 + 600.0 + 20.0 + 200.0);
        let expected = 4000.0 * opus.input
            + 600.0 * opus.output
            + 20.0 * opus.cache_write
            + 200.0 * opus.cache_read;
        assert!((summary.cost - expected).abs() < 1e-12);
        assert!(!summary.unpriced);
    }

    #[test]
    fn summarize_flags_unknown_models_with_tokens_as_unpriced_and_filters_by_tool_and_model() {
        let mut mystery = entry("2026-12-09", "mystery", 50.0, 0.0);
        mystery.tool = ToolId::Codex;
        let entries = [entry("2026-12-09", "claude-opus-5-5", 1000.0, 0.0), mystery];
        assert!(summarize(&entries, &range("2026-12-09", "2026-12-09")).unpriced);
        let claude = SummaryFilter {
            tool: Some(ToolId::Claude),
            ..range("2026-12-09", "2026-12-09")
        };
        assert!(!summarize(&entries, &claude).unpriced);
        let model = SummaryFilter {
            model: Some("mystery"),
            ..range("2026-12-09", "2026-12-09")
        };
        assert_eq!(summarize(&entries, &model).counts.input, 50.0);
        let mut empty = entry("2026-12-09", "mystery", 0.0, 0.0);
        empty.counts.cache_write = 0.0;
        empty.counts.cache_read = 0.0;
        assert!(!summarize(&[empty], &range("2026-12-09", "2026-12-09")).unpriced);
    }

    #[test]
    fn cost_is_summed_entry_by_entry_in_order() {
        let entries = [
            entry("2026-12-09", "claude-opus-5-5", 0.1, 0.7),
            entry("2026-12-09", "claude-haiku-4-5", 3.0, 0.3),
            entry("2026-12-09", "o3", 1e9, 7.0),
        ];
        let mut want = 0.0;
        for entry in &entries {
            let price = price_for(&entry.model).expect("priced");
            want += entry.counts.input * price.input
                + entry.counts.output * price.output
                + entry.counts.cache_write * price.cache_write
                + entry.counts.cache_read * price.cache_read;
        }
        assert_eq!(
            summarize(&entries, &range("2026-12-09", "2026-12-09"))
                .cost
                .to_bits(),
            want.to_bits()
        );
        assert_eq!(
            cost_of(&entries[0]),
            entries[0].counts.input * opus().input
                + 0.7 * opus().output
                + 10.0 * opus().cache_write
                + 100.0 * opus().cache_read
        );
        assert_eq!(cost_of(&entry("2026-12-09", "mystery", 5.0, 5.0)), 0.0);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn entries() -> impl Strategy<Value = Vec<RollupEntry>> {
            let entry = (
                1u32..10,
                prop::sample::select(ToolId::ALL.to_vec()),
                prop::sample::select(vec!["claude-opus-5-5", "claude-haiku-4-5", "made-up-model"]),
                [0u32..1000, 0u32..1000, 0u32..1000, 0u32..1000, 0u32..1000],
            )
                .prop_map(|(day, tool, model, counts)| RollupEntry {
                    counts: TokenCounts {
                        input: f64::from(counts[0]),
                        output: f64::from(counts[1]),
                        cache_write: f64::from(counts[2]),
                        cache_read: f64::from(counts[3]),
                        reasoning: f64::from(counts[4]),
                    },
                    day: format!("2026-12-0{day}"),
                    tool,
                    model: model.to_string(),
                });
            prop::collection::vec(entry, 0..12)
        }

        fn combined(parts: &[Summary]) -> Summary {
            let mut sum = Summary::default();
            for part in parts {
                sum.counts.input += part.counts.input;
                sum.counts.output += part.counts.output;
                sum.counts.cache_write += part.counts.cache_write;
                sum.counts.cache_read += part.counts.cache_read;
                sum.counts.reasoning += part.counts.reasoning;
                sum.tokens += part.tokens;
                sum.cost += part.cost;
                sum.unpriced |= part.unpriced;
            }
            sum
        }

        fn assert_same(whole: Summary, parts: Summary) -> Result<(), TestCaseError> {
            prop_assert_eq!(whole.counts, parts.counts);
            prop_assert_eq!(whole.tokens, parts.tokens);
            prop_assert_eq!(whole.unpriced, parts.unpriced);
            prop_assert!((whole.cost - parts.cost).abs() <= 1e-12 * whole.cost.max(1.0));
            Ok(())
        }

        proptest! {
            #[test]
            fn a_range_split_at_any_day_sums_to_the_whole_range(entries in entries(), split in 1u32..9) {
                let whole = summarize(&entries, &range("2026-12-01", "2026-12-09"));
                let before = format!("2026-12-0{split}");
                let after = format!("2026-12-0{}", split + 1);
                let parts = [
                    summarize(&entries, &range("2026-12-01", &before)),
                    summarize(&entries, &range(&after, "2026-12-09")),
                ];
                assert_same(whole, combined(&parts))?;
            }

            #[test]
            fn the_tools_or_the_models_one_at_a_time_sum_to_all_of_them(entries in entries()) {
                let whole = summarize(&entries, &range("2026-12-01", "2026-12-09"));
                let by_tool: Vec<Summary> = ToolId::ALL
                    .iter()
                    .map(|tool| summarize(&entries, &SummaryFilter { tool: Some(*tool), ..range("2026-12-01", "2026-12-09") }))
                    .collect();
                assert_same(whole, combined(&by_tool))?;
                let by_model: Vec<Summary> = ["claude-opus-5-5", "claude-haiku-4-5", "made-up-model"]
                    .iter()
                    .map(|model| summarize(&entries, &SummaryFilter { model: Some(model), ..range("2026-12-01", "2026-12-09") }))
                    .collect();
                assert_same(whole, combined(&by_model))?;
                let empty_model = summarize(&entries, &SummaryFilter { model: Some(""), ..range("2026-12-01", "2026-12-09") });
                prop_assert_eq!(empty_model, whole);
                prop_assert_eq!(whole.tokens, total_tokens(&whole.counts));
            }
        }
    }
}
