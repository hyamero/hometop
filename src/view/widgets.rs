//! The pieces the tabs share: meters, a tool's limits and usage, and the contribution grid.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::cost::{Summary, SummaryFilter};
use crate::core::format::{compact_tokens, meter_tone, money};
use crate::core::num::{js_max, js_min, js_number_string, js_round, pad_start};
use crate::core::time::{
    day_offset, day_parts, format_day, local, local_date, local_day, month_of_day, weekday_name,
};
use crate::core::types::{LimitWindow, Limits, ToolId};
use crate::state::{Calendar, State};
use crate::ui::draw::Ink;
use crate::ui::text::text;
use crate::view::braille::heat_color;
use crate::view::hover::{Hover, Tip, TipLine};
use crate::view::palette::{CONTRIBUTION_GREENS, Inks, METER_EMPTY, PANEL, heat, ink, tone_color};
use crate::view::summaries::summary_of;

pub fn tone_ink(used_percent: f64, background: u32) -> Ink {
    ink(
        tone_color(meter_tone(used_percent)),
        background,
        false,
        false,
    )
}

/// Only the middle two of braille's four dot rows, so a meter reads as a thin dotted line rather than a block.
const DOT_METER_CELL: &str = "⠶";
/// A rect from cell numbers that may reach left of or above the screen; the part past the origin is cut.
fn cells(x: i32, y: i32, columns: i32, rows: i32) -> Rect {
    let (left, top) = (x.max(0), y.max(0));
    let width = (x + columns - left).clamp(0, i32::from(u16::MAX));
    let height = (y + rows - top).clamp(0, i32::from(u16::MAX));
    let cell = |value: i32| value.min(i32::from(u16::MAX)) as u16;
    Rect::new(cell(left), cell(top), cell(width), cell(height))
}

pub const METER_CELL: &str = "■";

/// A square meter: each filled cell is coloured by `heat` at its centre, so a full meter runs green to red.
pub fn meter(buf: &mut Buffer, rect: Rect, share: f64, background: u32) {
    let columns = f64::from(rect.width);
    let filled = js_round(js_max(0.0, js_min(1.0, share)) * columns);
    for cell in 0..i32::from(rect.width) {
        let color = if f64::from(cell) < filled {
            heat((f64::from(cell) + 0.5) / columns)
        } else {
            METER_EMPTY
        };
        text(
            buf,
            i32::from(rect.x) + cell,
            i32::from(rect.y),
            METER_CELL,
            &ink(color, background, false, false),
            None,
        );
    }
}

/// A dotted meter: each filled cell takes its colour from where it sits, so a full meter runs green to red.
pub fn dot_meter(buf: &mut Buffer, rect: Rect, share: f64, look: &Inks) {
    let columns = f64::from(rect.width);
    let filled = js_round(js_max(0.0, js_min(1.0, share)) * columns);
    for cell in 0..i32::from(rect.width) {
        let style = if f64::from(cell) < filled {
            let at = if columns > 1.0 {
                f64::from(cell) / (columns - 1.0)
            } else {
                0.0
            };
            ink(heat_color(at), PANEL, false, false)
        } else {
            look.track
        };
        text(
            buf,
            i32::from(rect.x) + cell,
            i32::from(rect.y),
            DOT_METER_CELL,
            &style,
            None,
        );
    }
}

const PERCENT_WIDTH: i32 = 4;
/// The window has reset since its percentage was read, so that percentage is out of date.
pub fn has_reset(window: &LimitWindow, now: f64) -> bool {
    window.resets_at.is_some_and(|at| at <= now)
}

pub fn percent_text(window: &LimitWindow, now: f64) -> String {
    let shown = if has_reset(window, now) {
        "—".to_string()
    } else {
        format!("{}%", js_number_string(js_round(window.used_percent)))
    };
    pad_start(&shown, PERCENT_WIDTH as usize, " ")
}

/// Where a tool's limits came from.
#[derive(Clone, Copy, Debug)]
pub struct ResolvedLimits<'a> {
    pub limits: Option<&'a Limits>,
    pub from_logs: bool,
    pub stale: bool,
    pub error: Option<&'a str>,
}

pub fn limits_for(tool: ToolId, state: &State) -> ResolvedLimits<'_> {
    let probed = state.limits.get(&tool);
    let error = probed.and_then(|probed| probed.error.as_deref());
    if let Some(limits) = probed.and_then(|probed| probed.value.as_ref()) {
        return ResolvedLimits {
            limits: Some(limits),
            from_logs: false,
            stale: error.is_some(),
            error,
        };
    }
    let logged = if tool == ToolId::Codex {
        state
            .usage
            .as_ref()
            .and_then(|usage| usage.codex_limits.as_ref())
    } else {
        None
    };
    match logged {
        Some(logged) => ResolvedLimits {
            limits: Some(&logged.limits),
            from_logs: true,
            stale: false,
            error,
        },
        None => ResolvedLimits {
            limits: None,
            from_logs: false,
            stale: false,
            error,
        },
    }
}

pub fn overview_windows(limits: &Limits) -> Vec<&LimitWindow> {
    let timed: Vec<&LimitWindow> = limits
        .windows
        .iter()
        .filter(|window| window.id == "5h" || window.id == "week")
        .collect();
    if !timed.is_empty() {
        return timed;
    }
    let first = limits
        .windows
        .iter()
        .find(|window| window.id == "premium")
        .or_else(|| limits.windows.first());
    first.into_iter().collect()
}

pub fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn card_title(tool: ToolId, resolved: &ResolvedLimits) -> String {
    let mut parts = vec![tool.display_name().to_string()];
    if let Some(plan) = resolved
        .limits
        .and_then(|limits| limits.plan.as_deref())
        .filter(|plan| !plan.is_empty())
    {
        parts.push(capitalize(plan));
    }
    if resolved.from_logs {
        parts.push("from logs".to_string());
    }
    if resolved.stale {
        parts.push("stale".to_string());
    }
    parts.join(" · ")
}

pub fn has_usage(tool: ToolId) -> bool {
    tool.has_usage()
}

pub fn tool_summary(state: &State, tool: ToolId, days: i64) -> Summary {
    let today = local_day(state.now);
    let from = day_offset(&today, 1 - days);
    summary_of(
        state.usage.as_ref(),
        &SummaryFilter {
            tool: Some(tool),
            from: &from,
            to: &today,
            model: None,
        },
    )
}

pub fn usage_text(summary: &Summary) -> String {
    let tokens = pad_start(&compact_tokens(summary.tokens), 6, " ");
    format!("{tokens} tok  {}", money(summary.cost, summary.unpriced))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekStyle {
    pub width: i32,
    pub glyph: &'static str,
}

const WEEK_STYLE: WeekStyle = WeekStyle {
    width: 2,
    glyph: "■",
};
const MONTH_COLUMNS: i32 = 3;

/// The extra blank column that sets a month's weeks apart from the month before.
const MONTH_GAP: i32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridLayout {
    pub leading: i32,
    pub week_count: i32,
    pub shown: i32,
    pub week: WeekStyle,
    /// Each shown week's column, counted from the grid's left edge.
    pub starts: Vec<i32>,
    pub width: i32,
}

fn day_start(date: &str) -> f64 {
    let (year, month, day) = day_parts(date);
    local_date(year, month.unwrap_or(1.0) - 1.0, day.unwrap_or(1.0))
}

fn weekday_of(date: &str) -> i32 {
    local(day_start(date)).map_or(0, |at| at.weekday as i32)
}

fn week_month(calendar: &Calendar, leading: i32, week: i32) -> Option<&'static str> {
    let slot = (week * 7 - leading).max(0) as usize;
    calendar
        .days
        .get(slot)
        .and_then(|day| month_of_day(&day.date))
}

fn week_starts(calendar: &Calendar, leading: i32, first: i32, shown: i32) -> Vec<i32> {
    let mut starts = Vec::with_capacity(shown.max(0) as usize);
    let mut x = 0;
    for week in first..first + shown {
        if week > first {
            x += WEEK_STYLE.width;
            if week_month(calendar, leading, week) != week_month(calendar, leading, week - 1) {
                x += MONTH_GAP;
            }
        }
        starts.push(x);
    }
    starts
}

/// The newest weeks that fit in `columns`, each month's weeks set apart from the month before.
pub fn grid_layout(calendar: &Calendar, columns: i32) -> GridLayout {
    let leading = calendar
        .days
        .first()
        .map_or(0, |first| weekday_of(&first.date));
    let week_count = (leading + calendar.days.len() as i32 + 6) / 7;
    let mut shown = week_count.min(columns / WEEK_STYLE.width).max(0);
    loop {
        let starts = week_starts(calendar, leading, week_count - shown, shown);
        let width = starts.last().map_or(0, |last| last + WEEK_STYLE.width - 1);
        if width <= columns || shown == 0 {
            return GridLayout {
                leading,
                week_count,
                shown,
                week: WEEK_STYLE,
                starts,
                width,
            };
        }
        shown -= 1;
    }
}

/// Each month's short name and the column it starts at, counted from the grid's left edge: over
/// the first shown week that starts in it, when it clears the name before it. The first week's
/// month gives way when it would crowd out the next.
pub fn month_marks(calendar: &Calendar, layout: &GridLayout) -> Vec<(i32, &'static str)> {
    let first_shown = layout.week_count - layout.shown;
    let mut marks: Vec<(i32, &'static str)> = Vec::new();
    let mut last: Option<&str> = None;
    for (week, &start) in layout.starts.iter().enumerate() {
        let Some(month) = week_month(calendar, layout.leading, first_shown + week as i32) else {
            continue;
        };
        if last != Some(month) {
            marks.push((start, month));
            last = Some(month);
        }
    }
    if marks.get(1).is_some_and(|next| next.0 <= MONTH_COLUMNS) {
        marks.remove(0);
    }
    let mut kept: Vec<(i32, &'static str)> = Vec::new();
    for mark in marks {
        let clears = kept
            .last()
            .is_none_or(|last| mark.0 > last.0 + MONTH_COLUMNS);
        if clears && mark.0 + MONTH_COLUMNS <= layout.width {
            kept.push(mark);
        }
    }
    kept
}

/// The squares of `layout` (from `grid_layout`), against the right edge of `rect`. Each of
/// `marks`, a day and a glyph, is drawn in the column after that day's square.
pub fn contribution_grid(
    buf: &mut Buffer,
    hover: &mut Hover,
    rect: Rect,
    calendar: &Calendar,
    layout: &GridLayout,
    marks: &[(&str, &str, Ink)],
    look: &Inks,
) {
    let right_aligned_x = i32::from(rect.x) + i32::from(rect.width) - layout.width;
    let first_shown = layout.week_count - layout.shown;
    let styles = CONTRIBUTION_GREENS.map(|color| ink(color, PANEL, false, false));
    for (index, entry) in calendar.days.iter().enumerate() {
        let slot = layout.leading + index as i32;
        let week = slot / 7 - first_shown;
        let weekday_row = slot % 7;
        if week < 0 || weekday_row >= i32::from(rect.height) {
            continue;
        }
        let Some(&start) = layout.starts.get(week as usize) else {
            continue;
        };
        let x = right_aligned_x + start;
        let y = i32::from(rect.y) + weekday_row;
        let style = styles.get(usize::from(entry.level)).unwrap_or(&look.faint);
        text(buf, x, y, layout.week.glyph, style, None);
        for (_, glyph, mark) in marks.iter().filter(|(day, ..)| *day == entry.date) {
            text(buf, x + 1, y, glyph, mark, None);
        }
        if hover
            .pointer_in(cells(x, y, layout.week.width - 1, 1))
            .is_some()
        {
            let label = if entry.count == 1.0 {
                "contribution"
            } else {
                "contributions"
            };
            hover.show(Tip {
                title: format!(
                    "{} {}",
                    weekday_name(day_start(&entry.date)),
                    format_day(&entry.date)
                ),
                lines: vec![TipLine {
                    label: label.to_string(),
                    value: js_number_string(entry.count),
                    color: CONTRIBUTION_GREENS.get(usize::from(entry.level)).copied(),
                }],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use serde_json::Value;

    use super::*;
    use crate::core::types::{LimitWindow, ToolId};
    use crate::state::fixture_state;
    use crate::ui::draw::rgb_of;
    use crate::ui::screen::Screen;
    use crate::view::expected::assert_scene;
    use crate::view::hover::Hover;
    use crate::view::palette::{AMBER, GREEN, RED, inks};

    const WIDGETS: &str = include_str!("../../tests/golden/widgets.json");

    fn goldens() -> Value {
        serde_json::from_str(WIDGETS).expect("widgets.json")
    }

    fn rect(x: u16, y: u16, columns: u16) -> Rect {
        Rect::new(x, y, columns, 1)
    }

    fn scene(
        columns: u16,
        rows: u16,
        pointer: Option<(u16, u16)>,
        draw: impl FnOnce(&mut Buffer, &mut Hover),
    ) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, rows));
        let mut hover = Hover::default();
        hover.begin(pointer);
        draw(&mut buf, &mut hover);
        hover.draw_tip(&mut buf, inks());
        buf
    }

    fn window(label: &str, used: f64, resets_at: Option<f64>) -> LimitWindow {
        LimitWindow {
            id: "x".to_string(),
            label: label.to_string(),
            used_percent: used,
            resets_at,
        }
    }

    #[test]
    fn a_dot_meter_runs_green_to_red_across_its_filled_cells() {
        let look = inks();
        let buf = scene(24, 3, None, |buf, _| {
            for (row, share) in [0.0, 0.37, 1.0].into_iter().enumerate() {
                dot_meter(buf, rect(2, row as u16, 20), share, look);
            }
        });
        assert_scene(&buf, "widgets", "dots");
    }

    #[test]
    fn meter_grades_filled_cells_by_their_centre() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        meter(&mut buf, Rect::new(0, 0, 10, 1), 0.5, PANEL);
        assert_eq!(Screen::from_buffer(&buf).text[0], "■".repeat(10));
        assert_eq!(rgb_of(buf[(0, 0)].fg), Some(heat(0.05)));
        assert_eq!(rgb_of(buf[(4, 0)].fg), Some(heat(0.45)));
        assert_eq!(rgb_of(buf[(5, 0)].fg), Some(METER_EMPTY));
    }

    #[test]
    fn a_nan_meter_is_all_empty() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        meter(&mut buf, Rect::new(0, 0, 4, 1), f64::NAN, PANEL);
        for x in 0..4 {
            assert_eq!(rgb_of(buf[(x, 0)].fg), Some(METER_EMPTY));
        }
    }

    #[test]
    fn a_dot_meter_with_a_nan_share_stays_empty() {
        let buf = scene(6, 1, None, |buf, _| {
            dot_meter(buf, rect(0, 0, 6), f64::NAN, inks())
        });
        assert_eq!(buf[(0, 0)].fg, ratatui::style::Color::Rgb(0x26, 0x26, 0x26));
    }

    fn grid_scene(
        columns: u16,
        rows: u16,
        area: Rect,
        pointer: Option<(u16, u16)>,
    ) -> (Buffer, GridLayout) {
        let calendar = fixture_state().github.calendar.expect("a calendar");
        let layout = grid_layout(&calendar, i32::from(area.width));
        let buf = scene(columns, rows, pointer, |buf, hover| {
            contribution_grid(buf, hover, area, &calendar, &layout, &[], inks());
        });
        (buf, layout)
    }

    #[test]
    fn the_contribution_grid_right_aligns_whole_weeks() {
        let (buf, layout) = grid_scene(40, 9, Rect::new(2, 1, 30, 7), None);
        assert_scene(&buf, "widgets", "grid");
        assert_eq!(
            (
                layout.leading,
                layout.week_count,
                layout.shown,
                layout.width
            ),
            (0, 53, 14, 30)
        );
    }

    #[test]
    fn a_narrow_grid_shows_only_the_newest_weeks() {
        let (buf, layout) = grid_scene(20, 9, Rect::new(0, 0, 11, 3), None);
        assert_scene(&buf, "widgets", "grid_narrow");
        assert_eq!((layout.shown, layout.width), (5, 10));
    }

    #[test]
    fn a_week_that_starts_a_month_sits_one_column_further_from_the_week_before() {
        let calendar = fixture_state().github.calendar.expect("a calendar");
        let layout = grid_layout(&calendar, 200);
        let first_shown = layout.week_count - layout.shown;
        let month = |week: i32| {
            let slot = ((first_shown + week) * 7 - layout.leading).max(0) as usize;
            month_of_day(&calendar.days[slot].date)
        };
        for week in 1..layout.shown {
            let step = layout.starts[week as usize] - layout.starts[week as usize - 1];
            let want = if month(week) == month(week - 1) { 2 } else { 3 };
            assert_eq!(step, want, "week {week}");
        }
        assert_eq!(layout.width, layout.starts.last().copied().unwrap_or(0) + 1);
    }

    #[test]
    fn the_grid_marks_a_day_in_the_column_after_its_square() {
        let calendar = fixture_state().github.calendar.expect("a calendar");
        let area = Rect::new(0, 0, 30, 7);
        let layout = grid_layout(&calendar, i32::from(area.width) - 1);
        let star = inks().amber;
        let buf = scene(31, 7, None, |buf, hover| {
            let marks = [("2026-12-09", "◂", star)];
            contribution_grid(buf, hover, area, &calendar, &layout, &marks, inks());
        });
        let lines = Screen::from_buffer(&buf).text;
        assert!(lines[3].ends_with("■◂"), "a Wednesday: {:?}", lines[3]);
    }

    #[test]
    fn hovering_a_day_shows_its_date_and_contributions() {
        let (buf, _) = grid_scene(40, 9, Rect::new(2, 1, 30, 7), Some((28, 3)));
        assert_scene(&buf, "widgets", "grid_hover");
    }

    #[test]
    fn usage_text_pads_tokens_and_prices_the_cost() {
        let summary = Summary {
            tokens: 1_234_567.0,
            cost: 12.345,
            ..Summary::default()
        };
        assert_eq!(
            usage_text(&summary),
            goldens()["usage"].as_str().expect("usage")
        );
    }

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .expect("an array")
            .iter()
            .map(|item| item.as_str().expect("text").to_string())
            .collect()
    }

    #[test]
    fn card_titles_name_the_plan_and_where_the_limits_came_from() {
        let state = fixture_state();
        let want = strings(&goldens()["cardTitles"]);
        let got: Vec<String> = ToolId::ALL
            .into_iter()
            .map(|tool| card_title(tool, &limits_for(tool, &state)))
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn codex_limits_fall_back_to_the_logs() {
        let mut state = fixture_state();
        state.limits.clear();
        let limits = Limits {
            plan: Some("pro".to_string()),
            ..Limits::default()
        };
        state.usage.as_mut().expect("usage").codex_limits =
            Some(crate::state::LogLimits { at: 0.0, limits });
        let resolved = limits_for(ToolId::Codex, &state);
        assert!(resolved.from_logs && !resolved.stale);
        assert_eq!(
            card_title(ToolId::Codex, &resolved),
            "Codex · Pro · from logs"
        );
        assert!(limits_for(ToolId::Claude, &state).limits.is_none());
    }

    #[test]
    fn a_failed_probe_marks_its_limits_stale() {
        let mut state = fixture_state();
        state
            .limits
            .get_mut(&ToolId::Claude)
            .expect("claude limits")
            .error = Some("offline".to_string());
        let resolved = limits_for(ToolId::Claude, &state);
        assert!(resolved.stale);
        assert_eq!(
            card_title(ToolId::Claude, &resolved),
            "Claude · Max · stale"
        );
    }

    #[test]
    fn the_overview_shows_the_timed_windows_or_the_first_one() {
        let timed = Limits {
            windows: vec![
                window("a", 1.0, None),
                LimitWindow {
                    id: "week".to_string(),
                    ..window("w", 2.0, None)
                },
            ],
            ..Limits::default()
        };
        assert_eq!(overview_windows(&timed).len(), 1);
        let premium = Limits {
            windows: vec![
                window("a", 1.0, None),
                LimitWindow {
                    id: "premium".to_string(),
                    ..window("p", 2.0, None)
                },
            ],
            ..Limits::default()
        };
        assert_eq!(overview_windows(&premium)[0].label, "p");
        let plain = Limits {
            windows: vec![window("a", 1.0, None), window("b", 1.0, None)],
            ..Limits::default()
        };
        assert_eq!(overview_windows(&plain)[0].label, "a");
        assert!(overview_windows(&Limits::default()).is_empty());
    }

    #[test]
    fn capitalize_raises_the_first_letter() {
        assert_eq!(capitalize("max"), "Max");
        assert_eq!(capitalize(""), "");
    }

    #[test]
    fn only_tools_with_a_usage_source_have_usage() {
        assert!(has_usage(ToolId::Gemini));
        assert!(!has_usage(ToolId::Copilot));
    }

    #[test]
    fn a_tools_summary_covers_the_days_up_to_today() {
        let state = fixture_state();
        assert_eq!(tool_summary(&state, ToolId::Claude, 1).tokens, 1_680_000.0);
        assert_eq!(tool_summary(&state, ToolId::Claude, 7).tokens, 15_240_000.0);
    }

    #[test]
    fn tone_ink_follows_the_meter_tone() {
        assert_eq!(tone_ink(95.0, PANEL).fg, Some(RED));
        assert_eq!(tone_ink(75.0, PANEL).fg, Some(AMBER));
        assert_eq!(tone_ink(5.0, PANEL).fg, Some(GREEN));
    }
}
