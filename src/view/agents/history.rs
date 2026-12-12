//! The history box: tokens and cost per model beside the stacked tokens-per-day chart.

use ratatui::layout::Rect;

use crate::core::format::{compact_tokens, money};
use crate::core::time::{day_offset, local_day};
use crate::state::State;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::ai::{ModelRow, PERIODS, plot_token_chart, usage_tools};
use crate::view::boxes::Surface;
use crate::view::chart::ChartStyle;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame};
use crate::view::palette::{BLUE, Inks, color_ink, tool_color};
use crate::view::summaries::summary_across;

const MARK: &str = "● ";
const MARK_WIDTH: i32 = 2;
const GAP: i32 = 2;
const MIN_MODEL_WIDTH: i32 = 8;
/// Narrower than this, the date labels under the chart run into each other.
const MIN_CHART_COLUMNS: i32 = 28;
const NONE: &str = "—";
const MODEL_HEADING: &str = "model";

fn cell_width(cell: &Option<(String, String)>) -> i32 {
    match cell {
        Some((tokens, cost)) => i32::from(width_of(tokens)) + 1 + i32::from(width_of(cost)),
        None => i32::from(width_of(NONE)),
    }
}

fn period_width(models: &[ModelRow], period: usize) -> i32 {
    let label = i32::from(width_of(PERIODS[period].0));
    models
        .iter()
        .filter_map(|row| row.cells.get(period))
        .map(cell_width)
        .fold(label, i32::max)
}

fn longest_model(models: &[ModelRow]) -> i32 {
    models
        .iter()
        .map(|row| i32::from(width_of(&printable(&row.model))))
        .fold(i32::from(width_of(MODEL_HEADING)), i32::max)
}

/// The list's columns: the periods from `first` on, and how wide the model names are.
struct Layout {
    first: usize,
    model: i32,
    periods: Vec<i32>,
}

impl Layout {
    fn cuts_names(&self, models: &[ModelRow]) -> bool {
        self.model < longest_model(models)
    }

    fn width(&self) -> i32 {
        MARK_WIDTH + self.model + self.periods.iter().map(|width| GAP + width).sum::<i32>()
    }
}

/// Drops today, then 7 days, before it cuts model names; the 30-day column always stays.
fn fit(models: &[ModelRow], budget: i32) -> Layout {
    let longest = longest_model(models);
    let layout_from = |first: usize, model: i32| Layout {
        first,
        model,
        periods: (first..PERIODS.len())
            .map(|period| period_width(models, period))
            .collect(),
    };
    for first in 0..PERIODS.len() {
        let layout = layout_from(first, longest);
        if layout.width() <= budget {
            return layout;
        }
    }
    let mut last = layout_from(PERIODS.len() - 1, 0);
    last.model = (budget - last.width()).clamp(MIN_MODEL_WIDTH.min(longest), longest);
    last
}

fn draw_cell(
    out: &mut Surface,
    end: i32,
    y: i32,
    cell: &Option<(String, String)>,
    clip: Rect,
    look: &Inks,
) {
    let Some((tokens, cost)) = cell else {
        let x = end - i32::from(width_of(NONE));
        text(out.buf, x, y, NONE, &look.faint, Some(clip));
        return;
    };
    let x = end - cell_width(cell);
    let x = text(out.buf, x, y, tokens, &look.muted, Some(clip));
    text(out.buf, x, y, &format!(" {cost}"), &look.faint, Some(clip));
}

fn empty_note(state: &State) -> String {
    if state.indexing.is_some() {
        return "indexing…".to_string();
    }
    match state
        .usage_error
        .as_deref()
        .filter(|error| !error.is_empty())
    {
        Some(error) => format!("usage unavailable: {}", printable(error)),
        None => "no usage in the last 30 days".to_string(),
    }
}

fn draw_models(
    out: &mut Surface,
    area: Rect,
    layout: &Layout,
    state: &State,
    models: &[ModelRow],
    look: &Inks,
) {
    let (x, y) = (i32::from(area.x), i32::from(area.y));
    let model_x = x + MARK_WIDTH;
    text(out.buf, model_x, y, MODEL_HEADING, &look.faint, Some(area));
    let mut ends = Vec::new();
    let mut end = model_x + layout.model;
    for (offset, width) in layout.periods.iter().enumerate() {
        end += GAP + width;
        ends.push(end);
        let label = PERIODS[layout.first + offset].0;
        text(
            out.buf,
            end - i32::from(width_of(label)),
            y,
            label,
            &look.faint,
            Some(area),
        );
    }
    if models.is_empty() {
        text(
            out.buf,
            x,
            y + 1,
            &empty_note(state),
            &look.faint,
            Some(area),
        );
        return;
    }
    let shown = usize::from(area.height).saturating_sub(1);
    for (index, row) in models.iter().take(shown).enumerate() {
        let row_y = y + 1 + index as i32;
        text(
            out.buf,
            x,
            row_y,
            MARK,
            &color_ink(tool_color(row.tool)),
            Some(area),
        );
        let model = truncate(&printable(&row.model), layout.model);
        text(out.buf, model_x, row_y, &model, &look.plain, Some(area));
        for (offset, &end) in ends.iter().enumerate() {
            if let Some(cell) = row.cells.get(layout.first + offset) {
                draw_cell(out, end, row_y, cell, area, look);
            }
        }
    }
}

/// The list takes up to half the width, and more before it cuts model names as long as
/// `MIN_CHART_COLUMNS` of chart stay; otherwise it takes the whole width. Returns the list's
/// columns and the chart's width.
fn split_list_and_chart(models: &[ModelRow], width: i32) -> (Layout, i32) {
    for budget in [width / 2, width - GAP - MIN_CHART_COLUMNS] {
        let layout = fit(models, budget);
        let list = if models.is_empty() {
            layout.width().max(budget)
        } else {
            layout.width()
        };
        let chart = width - list - GAP;
        if !layout.cuts_names(models) && chart >= MIN_CHART_COLUMNS {
            return (layout, chart);
        }
    }
    (fit(models, width), 0)
}

fn month_total(state: &State) -> Option<String> {
    let usage = state.usage.as_ref()?;
    let today = local_day(state.now);
    let from = day_offset(&today, -29);
    let total = summary_across(Some(usage), &usage_tools(state), &from, &today);
    Some(format!(
        "{} tokens · {}",
        compact_tokens(total.tokens),
        money(total.cost, total.unpriced)
    ))
}

pub(super) fn draw_history(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    models: &[ModelRow],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "history · 30 days",
        right: month_total(state).map(Segment::muted).into_iter().collect(),
        accent: Some(BLUE),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let width = i32::from(inner.width);
    let (layout, chart_width) = split_list_and_chart(models, width);
    let list = Rect {
        width: (width - chart_width).max(0) as u16,
        ..inner
    };
    draw_models(out, list, &layout, state, models, look);
    if chart_width > 0 {
        let chart = Rect {
            x: inner.x + (width - chart_width) as u16,
            width: chart_width as u16,
            ..inner
        };
        plot_token_chart(out, chart, state, look, ChartStyle::RESTYLED);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::{fixture_state, visible_tools};
    use crate::ui::screen::Screen;
    use crate::view::ai::model_rows;
    use crate::view::clicks::Clicks;
    use crate::view::hover::Hover;
    use crate::view::palette::inks;

    fn screen_at(columns: u16) -> String {
        screen_of(&fixture_state(), columns)
    }

    fn screen_of(state: &State, columns: u16) -> String {
        let models = model_rows(state, &visible_tools(state));
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, 12));
        let (mut clicks, mut hover) = (Clicks::default(), Hover::default());
        let mut out = Surface {
            buf: &mut buf,
            clicks: &mut clicks,
            hover: &mut hover,
            greeted: false,
            proc_offset: None,
        };
        let rect = out.buf.area;
        draw_history(&mut out, rect, 4, state, &models, inks());
        Screen::from_buffer(&buf).text.join("\n")
    }

    fn periods_on(screen: &str) -> Vec<&'static str> {
        ["today", "7 days", "30 days"]
            .into_iter()
            .filter(|label| {
                screen
                    .lines()
                    .nth(1)
                    .is_some_and(|head| head.contains(label))
            })
            .collect()
    }

    #[test]
    fn history_drops_today_then_seven_days_when_narrow() {
        let wide = screen_at(180);
        assert_eq!(periods_on(&wide), ["today", "7 days", "30 days"], "{wide}");
        let middle = screen_at(110);
        assert_eq!(periods_on(&middle), ["7 days", "30 days"], "{middle}");
        let narrow = screen_at(70);
        assert_eq!(periods_on(&narrow), ["30 days"], "{narrow}");
        for screen in [&wide, &middle, &narrow] {
            assert!(screen.contains("⁴history · 30 days"), "{screen}");
            assert!(screen.contains("72.0M tokens · $"), "{screen}");
            assert!(screen.contains("● claude-sonnet-5-5"), "{screen}");
            assert!(screen.contains('⣿'), "{screen}");
        }
        assert!(wide.contains("13.8M $18.75"), "{wide}");
    }

    #[test]
    fn history_without_usage_keeps_its_headings_and_says_why() {
        let mut state = fixture_state();
        state.usage.as_mut().expect("usage").entries.clear();
        let screen = screen_of(&state, 110);
        let head = screen.lines().nth(1).unwrap_or("");
        assert!(
            head.contains("model") && head.contains("30 days"),
            "{screen}"
        );
        assert!(screen.contains("no usage in the last 30 days"), "{screen}");
    }
}
