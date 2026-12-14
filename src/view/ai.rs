//! Token usage the Overview and the Agents tab share: the daily token chart and the per-model rows.

use ratatui::layout::Rect;

use crate::core::cost::SummaryFilter;
use crate::core::format::{compact_tokens, money};
use crate::core::num::js_sort_by;
use crate::core::time::{day_offset, format_day, local_day};
use crate::core::types::ToolId;
use crate::state::{State, visible_tools};
use crate::ui::text::text;
use crate::view::boxes::Surface;
use crate::view::chart::{ChartSpec, ChartStyle, Series, plot_chart};
use crate::view::frame::{BoxTitle, draw_box_frame, legend};
use crate::view::hover::TipLine;
use crate::view::palette::{BLUE, Inks, tool_color};
use crate::view::summaries::{summary_across, summary_of};
use crate::view::widgets::has_usage;

const CHART_DAYS: i64 = 30;
pub(crate) const PERIODS: [(&str, i64); 3] = [("today", 1), ("7 days", 7), ("30 days", 30)];

/// A model's tokens and cost in each of `PERIODS`, `None` where it used none.
pub(crate) struct ModelRow {
    pub(crate) tool: ToolId,
    pub(crate) model: String,
    pub(crate) cells: Vec<Option<(String, String)>>,
}

pub(crate) fn model_rows(state: &State, tools: &[ToolId]) -> Vec<ModelRow> {
    let today = local_day(state.now);
    let usage = state.usage.as_ref();
    let entries = usage.map_or(&[][..], |usage| &usage.entries);
    let month_start = day_offset(&today, -29);
    let mut rows = Vec::new();
    for &tool in tools.iter().filter(|&&tool| has_usage(tool)) {
        let mut models: Vec<&str> = Vec::new();
        for entry in entries
            .iter()
            .filter(|entry| entry.tool == tool && entry.day >= month_start)
        {
            if !models.contains(&entry.model.as_str()) {
                models.push(&entry.model);
            }
        }
        let summarize = |model: &str, from: &str| {
            let filter = SummaryFilter {
                tool: Some(tool),
                model: Some(model),
                from,
                to: &today,
            };
            summary_of(usage, &filter)
        };
        let month = |model: &str| summarize(model, &month_start).tokens;
        js_sort_by(&mut models, |a, b| month(b) - month(a));
        for model in models {
            let cells = PERIODS
                .iter()
                .map(|&(_, days)| {
                    let summary = summarize(model, &day_offset(&today, 1 - days));
                    (summary.tokens > 0.0).then(|| {
                        (
                            compact_tokens(summary.tokens),
                            money(summary.cost, summary.unpriced),
                        )
                    })
                })
                .collect();
            rows.push(ModelRow {
                tool,
                model: model.to_string(),
                cells,
            });
        }
    }
    rows
}

/// `format_day` without a trailing ` yyyy`.
fn short_day(day: &str) -> String {
    let formatted = format_day(day);
    let bytes = formatted.as_bytes();
    let year_at = bytes.len().saturating_sub(5);
    let has_year = bytes.len() >= 5
        && bytes[year_at] == b' '
        && bytes[year_at + 1..].iter().all(u8::is_ascii_digit);
    if has_year {
        formatted[..year_at].to_string()
    } else {
        formatted
    }
}

pub(crate) fn usage_tools(state: &State) -> Vec<ToolId> {
    visible_tools(state)
        .into_iter()
        .filter(|&tool| has_usage(tool))
        .collect()
}

fn no_chart_note(state: &State) -> &'static str {
    if state.indexing.is_some() {
        "indexing…"
    } else {
        "no token usage yet"
    }
}

/// Hands `draw` the tokens each visible tool used a day over the last 30 days; false, without
/// calling it, when no visible tool records usage.
fn with_token_spec(state: &State, style: ChartStyle, draw: impl FnOnce(&ChartSpec)) -> bool {
    let usage_tools = usage_tools(state);
    if usage_tools.is_empty() {
        return false;
    }
    let today = local_day(state.now);
    let days: Vec<String> = (0..CHART_DAYS)
        .map(|index| day_offset(&today, index - (CHART_DAYS - 1)))
        .collect();
    let usage = state.usage.as_ref();
    let day_of = |index: usize| days.get(index).map_or(today.as_str(), String::as_str);
    let series = usage_tools
        .iter()
        .map(|&tool| Series {
            name: tool.display_name().to_string(),
            color: tool_color(tool),
            values: days
                .iter()
                .map(|day| {
                    let filter = SummaryFilter {
                        tool: Some(tool),
                        from: day,
                        to: day,
                        model: None,
                    };
                    summary_of(usage, &filter).tokens
                })
                .collect(),
            legend: None,
        })
        .collect();
    let point_label = |index: usize| format_day(day_of(index));
    let extra = |index: usize| {
        let day = day_of(index);
        let total = summary_across(usage, &usage_tools, day, day);
        let value = format!(
            "{} · {}",
            compact_tokens(total.tokens),
            money(total.cost, total.unpriced)
        );
        vec![TipLine {
            label: "total".to_string(),
            value,
            color: None,
        }]
    };
    let middle = (CHART_DAYS / 2) as usize;
    let spec = ChartSpec {
        series,
        format: &compact_tokens,
        point_label: &point_label,
        axis: vec![
            short_day(day_of(0)),
            short_day(day_of(middle)),
            "today".to_string(),
        ],
        ceiling: None,
        extra: Some(&extra),
        style,
    };
    draw(&spec);
    true
}

/// The tokens each visible tool used a day over the last 30 days, in a box titled `name · per day`.
pub fn draw_token_chart(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    name: &str,
    state: &State,
    look: &Inks,
    style: ChartStyle,
) {
    let chart_name = format!("{name} · per day");
    let drawn = with_token_spec(state, style, |spec| {
        let title = BoxTitle {
            number: Some(number),
            name: &chart_name,
            right: legend(&spec.series),
            accent: Some(BLUE),
            ..BoxTitle::default()
        };
        let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
        plot_chart(out.buf, out.hover, inner, spec, look);
    });
    if drawn {
        return;
    }
    let title = BoxTitle {
        number: Some(number),
        name,
        accent: Some(BLUE),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (x, y) = (i32::from(inner.x), i32::from(inner.y));
    text(
        out.buf,
        x,
        y,
        no_chart_note(state),
        &look.faint,
        Some(inner),
    );
}

/// The same chart as `draw_token_chart`, plotted into `area` without a box of its own.
pub(crate) fn plot_token_chart(
    out: &mut Surface,
    area: Rect,
    state: &State,
    look: &Inks,
    style: ChartStyle,
) {
    let drawn = with_token_spec(state, style, |spec| {
        plot_chart(out.buf, out.hover, area, spec, look);
    });
    if !drawn {
        let (x, y) = (i32::from(area.x), i32::from(area.y));
        text(out.buf, x, y, no_chart_note(state), &look.faint, Some(area));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::{RollupEntry, TokenCounts};
    use crate::state::fixture_state;

    #[test]
    fn a_short_day_drops_the_year() {
        assert_eq!(short_day("2026-12-09"), "9 Dec");
        assert_eq!(short_day("not a day"), format_day("not a day"));
    }

    fn entry(model: &str, input: f64) -> RollupEntry {
        RollupEntry {
            counts: TokenCounts {
                input,
                ..TokenCounts::default()
            },
            day: "2026-12-09".to_string(),
            tool: ToolId::Claude,
            model: model.to_string(),
        }
    }

    #[test]
    fn models_sort_by_month_tokens_and_ties_keep_first_seen_order() {
        let mut state = fixture_state();
        let usage = state.usage.as_mut().expect("usage");
        usage.entries = vec![
            entry("b-model", 10.0),
            entry("a-model", 10.0),
            entry("c-model", 50.0),
            entry("b-model", 0.0),
        ];
        let rows = model_rows(&state, &[ToolId::Claude]);
        let order: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(order, ["c-model", "b-model", "a-model"]);
    }

    #[test]
    fn a_model_older_than_30_days_is_left_out() {
        let mut state = fixture_state();
        let mut old = entry("old-model", 5.0);
        old.day = "2026-10-01".to_string();
        state.usage.as_mut().expect("usage").entries = vec![old];
        assert!(model_rows(&state, &[ToolId::Claude]).is_empty());
    }
}
