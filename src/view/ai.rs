//! The AI tab's boxes (`ai.ts`). So far only the daily token chart, which the Overview shares.

use ratatui::layout::Rect;

use crate::core::cost::SummaryFilter;
use crate::core::format::{compact_tokens, money};
use crate::core::time::{day_offset, format_day, local_day};
use crate::core::types::ToolId;
use crate::state::State;
use crate::ui::text::text;
use crate::view::boxes::Surface;
use crate::view::chart::{ChartSpec, Series, draw_chart};
use crate::view::frame::{BoxTitle, draw_box_frame};
use crate::view::hover::TipLine;
use crate::view::palette::{Inks, tool_color};
use crate::view::summaries::{summary_across, summary_of};
use crate::view::widgets::has_usage;

const CHART_DAYS: i64 = 30;

/// `formatDay` without a trailing ` yyyy`.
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

/// The tokens each tool used a day over the last 30 days, titled `name · per day`.
pub fn draw_token_chart(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    name: &str,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    let today = local_day(state.now);
    let days: Vec<String> = (0..CHART_DAYS)
        .map(|index| day_offset(&today, index - (CHART_DAYS - 1)))
        .collect();
    let usage_tools: Vec<ToolId> = tools
        .iter()
        .copied()
        .filter(|&tool| has_usage(tool))
        .collect();
    if usage_tools.is_empty() {
        let title = BoxTitle {
            number: Some(number),
            name,
            ..BoxTitle::default()
        };
        let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
        let note = if state.indexing.is_some() {
            "indexing…"
        } else {
            "no token usage yet"
        };
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, note, &look.faint, Some(inner));
        return;
    }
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
    };
    let chart_name = format!("{name} · per day");
    let title = BoxTitle {
        number: Some(number),
        name: &chart_name,
        ..BoxTitle::default()
    };
    draw_chart(out.buf, out.clicks, out.hover, rect, &title, &spec, look);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_day_drops_the_year() {
        assert_eq!(short_day("2026-12-09"), "9 Dec");
        assert_eq!(short_day("not a day"), format_day("not a day"));
    }
}
