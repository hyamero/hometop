//! The AI tab's boxes: limits, the daily token chart (which the Overview shares) and models.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::cost::SummaryFilter;
use crate::core::format::{compact_tokens, money};
use crate::core::num::{js_sort_by, pad_end, pad_start, utf16_len};
use crate::core::time::{day_offset, format_day, local_day};
use crate::core::types::ToolId;
use crate::state::{State, visible_tools};
use crate::ui::layout::{Dir, split};
use crate::ui::text::{text, truncate};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::chart::{ChartSpec, ChartStyle, Series, draw_chart};
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, menu_button};
use crate::view::hover::TipLine;
use crate::view::palette::{Inks, color_ink, tool_color};
use crate::view::summaries::{summary_across, summary_of};
use crate::view::widgets::{has_usage, limits_for, meter_row, tool_heading};

const CHART_DAYS: i64 = 30;
const LIMIT_COLUMN_WIDTH: i32 = 40;
const LIMIT_GAP: i32 = 3;
const FRAME_ROWS: i32 = 2;
const TOOL_WIDTH: i32 = 9;
const MAX_CELL_WIDTH: i32 = 18;
const NO_TOOLS: &str =
    "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).";
const PERIODS: [(&str, i64); 3] = [("today", 1), ("7 days", 7), ("30 days", 30)];

/// `Math.max(0, n)` as a length.
fn width(columns: i32) -> usize {
    columns.max(0) as usize
}

fn limit_lines(tool: ToolId, state: &State) -> i32 {
    match limits_for(tool, state).limits {
        Some(limits) => (limits.windows.len() + limits.notes.len()) as i32,
        None => 1,
    }
}

fn draw_tool_limits(buf: &mut Buffer, rect: Rect, tool: ToolId, state: &State, look: &Inks) {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    tool_heading(buf, x, y, tool, state, look, rect);
    let body = Rect {
        y: rect.y + 1,
        height: rect.height.saturating_sub(1),
        ..rect
    };
    let (body_x, body_y) = (i32::from(body.x), i32::from(body.y));
    let Some(limits) = limits_for(tool, state).limits else {
        let note = if !tool.has_limits() {
            "no plan limits"
        } else if state.limits.contains_key(&tool) {
            "limits unavailable"
        } else {
            "checking limits…"
        };
        if body.height > 0 {
            text(buf, body_x, body_y, note, &look.faint, Some(body));
        }
        return;
    };
    let label_width = limits
        .windows
        .iter()
        .map(|window| utf16_len(&window.label) as i32 + 1)
        .fold(6, i32::max);
    for (index, window) in limits.windows.iter().enumerate() {
        if index < usize::from(body.height) {
            let row = Rect {
                y: body.y + index as u16,
                height: 1,
                ..body
            };
            meter_row(buf, row, window, state.now, look, label_width);
        }
    }
    for (index, note) in limits.notes.iter().enumerate() {
        let y = body_y + (limits.windows.len() + index) as i32;
        if y < body_y + i32::from(body.height) {
            text(buf, body_x, y, note, &look.faint, Some(body));
        }
    }
}

fn limit_groups(tools: &[ToolId], columns: i32) -> Vec<&[ToolId]> {
    let per_row = (columns + LIMIT_GAP)
        .div_euclid(LIMIT_COLUMN_WIDTH + LIMIT_GAP)
        .max(1);
    tools.chunks(per_row as usize).collect()
}

fn group_rows(group: &[ToolId], state: &State) -> i32 {
    let tallest = group
        .iter()
        .map(|&tool| limit_lines(tool, state))
        .fold(1, i32::max);
    1 + tallest
}

fn limits_rows(tools: &[ToolId], state: &State, columns: i32) -> i32 {
    let groups = limit_groups(tools, columns - 4);
    let heights: i32 = groups.iter().map(|group| group_rows(group, state)).sum();
    FRAME_ROWS + heights + (groups.len() as i32 - 1).max(0)
}

fn draw_limits_box(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "limits",
        buttons: vec![menu_button()],
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    if tools.is_empty() {
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, NO_TOOLS, &look.faint, Some(inner));
        return;
    }
    let bottom = i32::from(inner.y) + i32::from(inner.height);
    let mut y = i32::from(inner.y);
    for group in limit_groups(tools, i32::from(inner.width)) {
        let height = group_rows(group, state).min(bottom - y);
        if height <= 0 {
            return;
        }
        let band = Rect {
            y: y as u16,
            height: height as u16,
            ..inner
        };
        let shares = vec![-1; group.len()];
        let slots = split(band, Dir::Columns, &shares, LIMIT_GAP as u16);
        for (&tool, &slot) in group.iter().zip(&slots) {
            draw_tool_limits(out.buf, slot, tool, state, look);
        }
        y += height + 1;
    }
}

struct ModelRow {
    tool: ToolId,
    model: String,
    cells: Vec<Option<(String, String)>>,
}

fn model_rows(state: &State, tools: &[ToolId]) -> Vec<ModelRow> {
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

fn full_cell(cell: &Option<(String, String)>) -> String {
    match cell {
        Some((tokens, cost)) => format!("{tokens} {cost}"),
        None => "—".to_string(),
    }
}

fn draw_models(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    rows: &[ModelRow],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "models",
        right: vec![Segment::muted("tokens and API-equivalent cost")],
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let columns = i32::from(inner.width);
    let cell_width = MAX_CELL_WIDTH.min((columns - TOOL_WIDTH).div_euclid(4));
    let model_width = columns - TOOL_WIDTH - cell_width * PERIODS.len() as i32;
    let full_fits = rows.iter().all(|row| {
        row.cells
            .iter()
            .all(|cell| (utf16_len(&full_cell(cell)) as i32) < cell_width)
    });
    let cell_text = |cell: &Option<(String, String)>| {
        if full_fits {
            full_cell(cell)
        } else {
            cell.as_ref()
                .map_or_else(|| "—".to_string(), |(tokens, _)| tokens.clone())
        }
    };
    let line = |tool: &str, model: &str, cells: &[String]| {
        let model = pad_end(&truncate(model, model_width - 1), width(model_width), " ");
        let cells: String = cells
            .iter()
            .map(|cell| pad_start(cell, width(cell_width), " "))
            .collect();
        pad_end(tool, width(TOOL_WIDTH), " ") + &model + &cells
    };
    let (x, y) = (i32::from(inner.x), i32::from(inner.y));
    let heads: Vec<String> = PERIODS
        .iter()
        .map(|&(label, _)| label.to_string())
        .collect();
    text(
        out.buf,
        x,
        y,
        &line("tool", "model", &heads),
        &look.faint,
        Some(inner),
    );
    if rows.is_empty() {
        let note = if state.indexing.is_some() {
            "indexing…".to_string()
        } else if let Some(error) = state
            .usage_error
            .as_deref()
            .filter(|error| !error.is_empty())
        {
            format!("usage unavailable: {error}")
        } else {
            "no usage in the last 30 days".to_string()
        };
        text(out.buf, x, y + 1, &note, &look.faint, Some(inner));
    }
    let shown = usize::from(inner.height).saturating_sub(1);
    for (index, row) in rows.iter().take(shown).enumerate() {
        let first = index == 0 || rows[index - 1].tool != row.tool;
        let name = row.tool.display_name();
        let cells: Vec<String> = row.cells.iter().map(cell_text).collect();
        let row_y = y + 1 + index as i32;
        let tool = if first { name } else { "" };
        text(
            out.buf,
            x,
            row_y,
            &line(tool, &row.model, &cells),
            &look.plain,
            Some(inner),
        );
        if first {
            let ink = color_ink(tool_color(row.tool));
            text(out.buf, x, row_y, name, &ink, Some(inner));
        }
    }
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

/// The tokens each visible tool used a day over the last 30 days, titled `name · per day`.
pub fn draw_token_chart(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    name: &str,
    state: &State,
    look: &Inks,
    style: ChartStyle,
) {
    let today = local_day(state.now);
    let days: Vec<String> = (0..CHART_DAYS)
        .map(|index| day_offset(&today, index - (CHART_DAYS - 1)))
        .collect();
    let usage_tools: Vec<ToolId> = visible_tools(state)
        .into_iter()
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
        style,
    };
    let chart_name = format!("{name} · per day");
    let title = BoxTitle {
        number: Some(number),
        name: &chart_name,
        ..BoxTitle::default()
    };
    draw_chart(out.buf, out.clicks, out.hover, rect, &title, &spec, look);
}

/// The AI tab's boxes for one frame of `state`.
pub struct Ai<'a> {
    state: &'a State,
    tools: Vec<ToolId>,
    models: Vec<ModelRow>,
    look: &'a Inks,
}

impl<'a> Ai<'a> {
    pub fn new(state: &'a State, look: &'a Inks) -> Ai<'a> {
        let tools = visible_tools(state);
        let models = model_rows(state, &tools);
        Ai {
            state,
            tools,
            models,
            look,
        }
    }
}

impl BoxViews for Ai<'_> {
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize> {
        let size = match id {
            "limits" => BoxSize {
                min_rows: 4,
                min_columns: LIMIT_COLUMN_WIDTH,
                rows: Rows::Fixed(4.max(limits_rows(&self.tools, self.state, columns))),
                max_rows: None,
                weight: Some(3),
            },
            "chart" => BoxSize {
                min_rows: 6,
                min_columns: 30,
                rows: Rows::Grow,
                max_rows: None,
                weight: Some(2),
            },
            "models" => BoxSize {
                min_rows: 4,
                min_columns: 50,
                rows: Rows::Fixed(3 + (self.models.len() as i32).max(1)),
                max_rows: None,
                weight: None,
            },
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        match id {
            "limits" => draw_limits_box(out, rect, number, state, &self.tools, look),
            "chart" => {
                draw_token_chart(out, rect, number, "chart", state, look, ChartStyle::CLASSIC)
            }
            "models" => draw_models(out, rect, number, state, &self.models, look),
            _ => {}
        }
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

    #[test]
    fn limit_columns_wrap_by_width() {
        let tools = [ToolId::Claude, ToolId::Codex, ToolId::Copilot];
        assert_eq!(limit_groups(&tools, 76).len(), 3);
        assert_eq!(limit_groups(&tools, 86).len(), 2);
        assert_eq!(limit_groups(&tools, 129).len(), 1);
        assert_eq!(limit_groups(&tools, -5).len(), 3);
    }
}
