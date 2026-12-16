//! The history box: tokens and cost per model beside the stacked tokens-per-day chart.

use ratatui::layout::Rect;

use crate::core::format::{compact_tokens, money};
use crate::core::time::{day_offset, local_day};
use crate::state::State;
use crate::ui::draw::Ink;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::ai::{ModelRow, PERIODS, plot_token_chart, usage_tools};
use crate::view::boxes::Surface;
use crate::view::chart::ChartStyle;
use crate::view::frame::{BoxTitle, Segment};
use crate::view::palette::{BLUE, Inks, METER_EMPTY, PANEL, color_ink, ink, tool_color};
use crate::view::summaries::summary_across;

const MARK: &str = "● ";
const MARK_WIDTH: i32 = 2;
const GAP: i32 = 2;
const MIN_MODEL_WIDTH: i32 = 8;
/// Narrower than this, the date labels under the chart run into each other.
const MIN_CHART_COLUMNS: i32 = 28;
const NONE: &str = "—";
const WEEK: usize = 1;
const MONTH: usize = 2;
/// A space, the rule between the table and the chart, and a space.
const SPLIT_COLUMNS: i32 = 3;
const BORDER_ROWS: i32 = 2;
const HEAD_ROWS: i32 = 1;

fn tokens_of(row: &ModelRow, period: usize) -> String {
    row.cells
        .get(period)
        .and_then(Option::as_ref)
        .map_or_else(|| NONE.to_string(), |(tokens, _)| tokens.clone())
}

fn cost_of(row: &ModelRow) -> String {
    row.cells
        .get(MONTH)
        .and_then(Option::as_ref)
        .map_or_else(String::new, |(_, cost)| cost.clone())
}

fn widest(models: &[ModelRow], label: &str, cell: impl Fn(&ModelRow) -> String) -> i32 {
    models
        .iter()
        .map(|row| i32::from(width_of(&cell(row))))
        .fold(i32::from(width_of(label)), i32::max)
}

fn longest_model(models: &[ModelRow]) -> i32 {
    widest(models, "", |row| printable(&row.model).into_owned())
}

/// The model column's width, and the 7-day, 30-day and cost columns'; no 7 days when narrow.
struct Layout {
    model: i32,
    week: Option<i32>,
    month: i32,
    cost: i32,
}

impl Layout {
    fn cuts_names(&self, models: &[ModelRow]) -> bool {
        self.model < longest_model(models)
    }

    fn width(&self) -> i32 {
        let week = self.week.map_or(0, |week| GAP + week);
        MARK_WIDTH + self.model + week + GAP + self.month + 1 + self.cost
    }
}

/// Drops 7 days before it cuts model names; the 30-day tokens and cost always stay.
fn fit(models: &[ModelRow], budget: i32) -> Layout {
    let longest = longest_model(models);
    let week = widest(models, PERIODS[WEEK].0, |row| tokens_of(row, WEEK));
    let month = widest(models, PERIODS[MONTH].0, |row| tokens_of(row, MONTH));
    let cost = widest(models, "", cost_of);
    let with_week = Layout {
        model: longest,
        week: Some(week),
        month,
        cost,
    };
    if with_week.width() <= budget {
        return with_week;
    }
    let mut without = Layout {
        week: None,
        ..with_week
    };
    let rest = without.width() - without.model;
    without.model = (budget - rest).clamp(MIN_MODEL_WIDTH.min(longest), longest);
    without
}

/// The box's height for `models` rows under the column heads; the chart beside them needs no more.
pub(super) fn history_rows(models: usize) -> i32 {
    BORDER_ROWS + HEAD_ROWS + models.max(1) as i32
}

fn right_aligned(out: &mut Surface, end: i32, y: i32, value: &str, ink: &Ink, clip: Rect) {
    let x = end - i32::from(width_of(value));
    text(out.buf, x, y, value, ink, Some(clip));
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
    let week_end = layout.week.map(|week| model_x + layout.model + GAP + week);
    let month_end = week_end.unwrap_or(model_x + layout.model) + GAP + layout.month;
    let cost_end = month_end + 1 + layout.cost;
    if let Some(end) = week_end {
        right_aligned(out, end, y, PERIODS[WEEK].0, &look.faint, area);
    }
    right_aligned(out, month_end, y, PERIODS[MONTH].0, &look.faint, area);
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
        if let Some(end) = week_end {
            let week = tokens_of(row, WEEK);
            let ink = if week == NONE {
                &look.faint
            } else {
                &look.muted
            };
            right_aligned(out, end, row_y, &week, ink, area);
        }
        let month = tokens_of(row, MONTH);
        right_aligned(out, month_end, row_y, &month, &look.plain, area);
        right_aligned(out, cost_end, row_y, &cost_of(row), &look.faint, area);
    }
}

/// The list gets half the width; past that, the chart gives up columns before a model name is cut,
/// down to `MIN_CHART_COLUMNS`, and then gives way to the list altogether.
fn split_list_and_chart(models: &[ModelRow], width: i32) -> (Layout, i32) {
    for budget in [width / 2, width - SPLIT_COLUMNS - MIN_CHART_COLUMNS] {
        let layout = fit(models, budget);
        let list = if models.is_empty() {
            layout.width().max(budget)
        } else {
            layout.width()
        };
        let chart = width - list - SPLIT_COLUMNS;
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
    let inner = out.frame(rect, &title, look).rect;
    let width = i32::from(inner.width);
    let (layout, chart_width) = split_list_and_chart(models, width);
    let list = Rect {
        width: (width - chart_width).max(0) as u16,
        ..inner
    };
    draw_models(out, list, &layout, state, models, look);
    if chart_width > 0 {
        let rule_x = i32::from(inner.x) + width - chart_width - SPLIT_COLUMNS + 1;
        let rule = ink(METER_EMPTY, PANEL, false, false);
        for y in i32::from(inner.y)..i32::from(inner.bottom()) {
            text(out.buf, rule_x, y, "│", &rule, Some(inner));
        }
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
            window: None,
            title_gap: false,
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
    fn history_shows_seven_and_thirty_day_tokens_and_drops_seven_when_narrow() {
        let wide = screen_at(118);
        assert_eq!(periods_on(&wide), ["7 days", "30 days"], "{wide}");
        let narrow = screen_at(70);
        assert_eq!(periods_on(&narrow), ["30 days"], "{narrow}");
        for screen in [&wide, &narrow] {
            assert!(screen.contains("⁴history · 30 days"), "{screen}");
            assert!(screen.contains("72.0M tokens · $"), "{screen}");
            assert!(screen.contains("● claude-sonnet-5-5"), "{screen}");
            assert!(screen.contains('⣿'), "{screen}");
            assert!(screen.contains("│ "), "{screen}");
        }
        let row = wide
            .lines()
            .find(|line| line.contains("claude-opus-5-5"))
            .expect("the opus row");
        let words: Vec<&str> = row.split_whitespace().collect();
        assert_eq!(
            &words[2..6],
            ["claude-opus-5-5", "13.8M", "61.8M", "$83.95"],
            "{row}"
        );
    }

    #[test]
    fn history_without_usage_keeps_its_headings_and_says_why() {
        let mut state = fixture_state();
        state.usage.as_mut().expect("usage").entries.clear();
        let screen = screen_of(&state, 110);
        let head = screen.lines().nth(1).unwrap_or("");
        assert!(head.contains("30 days"), "{screen}");
        assert!(screen.contains("no usage in the last 30 days"), "{screen}");
    }
}
