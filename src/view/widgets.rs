//! The pieces the tabs share: meters and bars, a tool's limits and usage, and the
//! contribution grid.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::cost::{Summary, SummaryFilter};
use crate::core::format::{compact_tokens, meter_tone, money};
use crate::core::num::{js_max, js_min, js_number_string, js_round, js_trim, pad_end, pad_start};
use crate::core::time::{
    day_offset, day_parts, format_day, format_reset, local, local_date, local_day, weekday_name,
};
use crate::core::types::{LimitWindow, Limits, ToolId};
use crate::state::{Calendar, State};
use crate::ui::draw::Ink;
use crate::ui::text::{printable, text, truncate};
use crate::view::braille::heat_color;
use crate::view::hover::{Hover, Tip, TipLine};
use crate::view::palette::{
    AMBER, BLUE, CONTRIBUTION_GREENS, Inks, METER_EMPTY, PANEL, RED, heat, ink, tone_color,
    tool_color,
};
use crate::view::summaries::summary_of;

pub const METER_LABEL_WIDTH: i32 = 6;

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
const TEMPERATURE_STOPS: [(f64, u32); 3] = [(40.0, BLUE), (70.0, AMBER), (90.0, RED)];

/// A rect from cell numbers that may reach left of or above the screen; the part past the origin is cut.
fn cells(x: i32, y: i32, columns: i32, rows: i32) -> Rect {
    let (left, top) = (x.max(0), y.max(0));
    let width = (x + columns - left).clamp(0, i32::from(u16::MAX));
    let height = (y + rows - top).clamp(0, i32::from(u16::MAX));
    let cell = |value: i32| value.min(i32::from(u16::MAX)) as u16;
    Rect::new(cell(left), cell(top), cell(width), cell(height))
}

/// A count a JS `repeat` or loop bound takes: NaN is none.
fn count(value: f64) -> usize {
    if value.is_nan() || value < 0.0 {
        0
    } else {
        value as usize
    }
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

pub fn temp_color(celsius: f64) -> u32 {
    let (first_at, first_color) = TEMPERATURE_STOPS[0];
    if celsius <= first_at {
        return first_color;
    }
    for pair in TEMPERATURE_STOPS.windows(2) {
        let ((from_at, from), (to_at, to)) = (pair[0], pair[1]);
        if celsius <= to_at {
            return mix(from, to, (celsius - from_at) / (to_at - from_at));
        }
    }
    RED
}

pub fn thin_bar(buf: &mut Buffer, rect: Rect, share: f64, fill: &Ink, track: &Ink) {
    let columns = f64::from(rect.width);
    let halves = js_round(js_max(0.0, js_min(1.0, share)) * columns * 2.0);
    let full = (halves / 2.0).floor();
    let half = if halves % 2.0 == 1.0 { "╸" } else { "" };
    let filled = format!("{}{half}", "━".repeat(count(full)));
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let x = text(buf, x, y, &filled, fill, None);
    let rest = js_max(0.0, columns - full - half.chars().count() as f64);
    text(buf, x, y, &"─".repeat(count(rest)), track, None);
}

const PERCENT_WIDTH: i32 = 4;
const RESET_WIDTH: i32 = 8;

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

pub fn meter_row(
    buf: &mut Buffer,
    rect: Rect,
    window: &LimitWindow,
    now: f64,
    look: &Inks,
    label_width: i32,
) {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let end = x + i32::from(rect.width);
    text(
        buf,
        x,
        y,
        &truncate(&printable(&window.label), label_width - 1),
        &look.muted,
        None,
    );
    let meter_x = x + label_width;
    let meter_width = (end - meter_x - PERCENT_WIDTH - RESET_WIDTH - 3).max(0);
    let reset = has_reset(window, now);
    let tone = if reset {
        look.faint
    } else {
        tone_ink(window.used_percent, PANEL)
    };
    let share = if reset {
        0.0
    } else {
        window.used_percent / 100.0
    };
    thin_bar(
        buf,
        cells(meter_x, y, meter_width, 1),
        share,
        &tone,
        &look.track,
    );
    text(
        buf,
        meter_x + meter_width + 1,
        y,
        &percent_text(window, now),
        &tone,
        None,
    );
    let reset_text = format_reset(now, window.resets_at);
    if !reset_text.is_empty() {
        text(
            buf,
            end - RESET_WIDTH,
            y,
            &format!("↻ {reset_text}"),
            &look.faint,
            None,
        );
    }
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

#[derive(Clone, Debug, PartialEq)]
pub enum CardRow<'a> {
    Window(&'a LimitWindow),
    Usage {
        label: &'static str,
        summary: Summary,
    },
    Note(String),
}

fn indexing_note(state: &State) -> Option<String> {
    let indexing = state.indexing?;
    let share = if indexing.total > 0 {
        indexing.done as f64 / indexing.total as f64
    } else {
        0.0
    };
    Some(format!(
        "indexing… {}%",
        js_number_string((share * 100.0).floor())
    ))
}

pub fn card_rows(tool: ToolId, state: &State) -> Vec<CardRow<'_>> {
    let mut rows = Vec::new();
    let resolved = limits_for(tool, state);
    if let Some(limits) = resolved.limits {
        rows.extend(overview_windows(limits).into_iter().map(CardRow::Window));
    } else if tool.has_limits() {
        let note = if state.limits.contains_key(&tool) {
            "limits unavailable"
        } else {
            "checking limits…"
        };
        rows.push(CardRow::Note(note.to_string()));
    }
    if !has_usage(tool) {
        return rows;
    }
    let has_entries = state
        .usage
        .as_ref()
        .is_some_and(|usage| usage.entries.iter().any(|entry| entry.tool == tool));
    let indexing = indexing_note(state);
    if let (false, Some(note)) = (has_entries, indexing) {
        rows.push(CardRow::Note(note));
    } else if !has_entries
        && state
            .usage_error
            .as_ref()
            .is_some_and(|error| !error.is_empty())
    {
        rows.push(CardRow::Note("usage unavailable".to_string()));
    } else if state.usage.is_some() {
        rows.push(CardRow::Usage {
            label: "today",
            summary: tool_summary(state, tool, 1),
        });
        rows.push(CardRow::Usage {
            label: "week",
            summary: tool_summary(state, tool, 7),
        });
    }
    rows
}

pub fn usage_text(summary: &Summary) -> String {
    let tokens = pad_start(&compact_tokens(summary.tokens), 6, " ");
    format!("{tokens} tok  {}", money(summary.cost, summary.unpriced))
}

pub fn tool_heading(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    tool: ToolId,
    state: &State,
    look: &Inks,
    clip: Rect,
) {
    let resolved = limits_for(tool, state);
    let name = tool.display_name();
    let next = text(
        buf,
        x,
        y,
        name,
        &ink(tool_color(tool), PANEL, true, false),
        Some(clip),
    );
    let title = card_title(tool, &resolved);
    let extra = printable(&title[name.len()..]);
    if !extra.is_empty() {
        text(buf, next, y, &extra, &look.muted, Some(clip));
    }
}

pub fn tool_section(buf: &mut Buffer, rect: Rect, tool: ToolId, state: &State, look: &Inks) {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    tool_heading(buf, x, y, tool, state, look, rect);
    for (index, row) in card_rows(tool, state).iter().enumerate() {
        let index = index as i32;
        if index + 1 >= i32::from(rect.height) {
            continue;
        }
        let line = Rect {
            y: rect.y + 1 + index as u16,
            height: 1,
            ..rect
        };
        let line_y = i32::from(line.y);
        match row {
            CardRow::Window(window) => {
                meter_row(buf, line, window, state.now, look, METER_LABEL_WIDTH)
            }
            CardRow::Usage { label, summary } => {
                text(buf, x, line_y, label, &look.muted, None);
                let room = (i32::from(line.width) - 6).max(0);
                text(
                    buf,
                    x + 6,
                    line_y,
                    &truncate(&usage_text(summary), room),
                    &look.plain,
                    None,
                );
            }
            CardRow::Note(note) => {
                text(
                    buf,
                    x,
                    line_y,
                    &truncate(note, i32::from(line.width)),
                    &look.faint,
                    None,
                );
            }
        }
    }
}

fn tightest_window(limits: Option<&Limits>) -> Option<&LimitWindow> {
    limits?
        .windows
        .iter()
        .fold(None, |top: Option<&LimitWindow>, window| match top {
            Some(top) if window.used_percent > top.used_percent => Some(window),
            Some(top) => Some(top),
            None => Some(window),
        })
}

pub fn tool_line(buf: &mut Buffer, rect: Rect, tool: ToolId, state: &State, look: &Inks) {
    let clip = Some(rect);
    let y = i32::from(rect.y);
    let name = pad_end(tool.display_name(), 10, " ");
    let mut x = text(
        buf,
        i32::from(rect.x),
        y,
        &name,
        &ink(tool_color(tool), PANEL, true, false),
        clip,
    );
    if let Some(tightest) = tightest_window(limits_for(tool, state).limits) {
        x = text(
            buf,
            x,
            y,
            &format!("{} ", tightest.label),
            &look.muted,
            clip,
        );
        let tone = if has_reset(tightest, state.now) {
            look.faint
        } else {
            tone_ink(tightest.used_percent, PANEL)
        };
        x = text(buf, x, y, &percent_text(tightest, state.now), &tone, clip);
        let reset = format_reset(state.now, tightest.resets_at);
        if !reset.is_empty() {
            x = text(buf, x + 2, y, &format!("↻ {reset}"), &look.faint, clip);
        }
    }
    if has_usage(tool) && state.usage.is_some() {
        x = text(buf, x + 3, y, "today ", &look.muted, clip);
        let usage = usage_text(&tool_summary(state, tool, 1));
        text(buf, x, y, js_trim(&usage), &look.plain, clip);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekStyle {
    pub width: i32,
    pub glyph: &'static str,
}

/// The top half of a cell is about as wide as it is tall, so the bottom half and the next column are the gaps.
const WEEK_STYLE: WeekStyle = WeekStyle {
    width: 2,
    glyph: "▀",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridLayout {
    pub leading: i32,
    pub week_count: i32,
    pub shown: i32,
    pub week: WeekStyle,
    pub width: i32,
}

fn day_start(date: &str) -> f64 {
    let (year, month, day) = day_parts(date);
    local_date(year, month.unwrap_or(1.0) - 1.0, day.unwrap_or(1.0))
}

fn weekday_of(date: &str) -> i32 {
    local(day_start(date)).map_or(0, |at| at.weekday as i32)
}

pub fn grid_layout(calendar: &Calendar, columns: i32) -> GridLayout {
    let leading = calendar
        .days
        .first()
        .map_or(0, |first| weekday_of(&first.date));
    let week_count = (leading + calendar.days.len() as i32 + 6) / 7;
    let shown = week_count.min(columns / WEEK_STYLE.width);
    GridLayout {
        leading,
        week_count,
        shown,
        week: WEEK_STYLE,
        width: shown * WEEK_STYLE.width - 1,
    }
}

pub fn contribution_grid(
    buf: &mut Buffer,
    hover: &mut Hover,
    rect: Rect,
    calendar: &Calendar,
    look: &Inks,
) -> GridLayout {
    let layout = grid_layout(calendar, i32::from(rect.width));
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
        let x = right_aligned_x + week * layout.week.width;
        let y = i32::from(rect.y) + weekday_row;
        let style = styles.get(usize::from(entry.level)).unwrap_or(&look.faint);
        text(buf, x, y, layout.week.glyph, style, None);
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
    layout
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use serde_json::Value;

    use super::*;
    use crate::core::types::{LimitWindow, ToolId};
    use crate::state::{State, fixture_state};
    use crate::ui::draw::rgb_of;
    use crate::ui::screen::Screen;
    use crate::view::expected::assert_scene;
    use crate::view::hover::Hover;
    use crate::view::palette::{GREEN, inks};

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

    fn meters(now: f64) -> [LimitWindow; 4] {
        [
            window("5h", 42.0, Some(now + 5_400_000.0)),
            window("week", 95.0, Some(now + 3.0 * 86_400_000.0)),
            window("week Sonnet", 12.5, Some(now - 1.0)),
            window("5h", 70.0, None),
        ]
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

    #[test]
    fn a_thin_bar_fills_in_halves() {
        let look = inks();
        let buf = scene(24, 4, None, |buf, _| {
            for (row, share) in [0.0, 0.5, 0.55, 1.0].into_iter().enumerate() {
                thin_bar(
                    buf,
                    rect(2, row as u16, 10),
                    share,
                    &look.green,
                    &look.track,
                );
            }
        });
        assert_scene(&buf, "widgets", "thin");
    }

    #[test]
    fn a_nan_thin_bar_draws_nothing() {
        let look = inks();
        let buf = scene(12, 1, None, |buf, _| {
            thin_bar(buf, rect(0, 0, 10), f64::NAN, &look.green, &look.track)
        });
        assert_eq!(Screen::from_buffer(&buf).text, [""]);
    }

    #[test]
    fn meter_rows_show_label_bar_percent_and_reset() {
        let state = fixture_state();
        let look = inks();
        let rows = meters(state.now);
        let buf = scene(50, 4, None, |buf, _| {
            for (row, window) in rows.iter().enumerate() {
                meter_row(buf, rect(1, row as u16, 46), window, state.now, look, 6);
            }
        });
        assert_scene(&buf, "widgets", "meters");
    }

    #[test]
    fn a_narrow_label_column_truncates_the_label() {
        let state = fixture_state();
        let rows = meters(state.now);
        let buf = scene(30, 1, None, |buf, _| {
            meter_row(buf, rect(0, 0, 30), &rows[1], state.now, inks(), 4)
        });
        assert_scene(&buf, "widgets", "meters_narrow");
    }

    fn tool_scene(
        columns: u16,
        rows: u16,
        state: &State,
        draw: impl Fn(&mut Buffer, usize, ToolId, &State),
    ) -> Buffer {
        scene(columns, rows, None, |buf, _| {
            for (index, tool) in ToolId::ALL.into_iter().enumerate() {
                draw(buf, index, tool, state);
            }
        })
    }

    #[test]
    fn a_tool_section_heads_its_limit_windows_and_usage() {
        let look = inks();
        let buf = tool_scene(50, 18, &fixture_state(), |buf, index, tool, state| {
            let area = Rect::new(1, index as u16 * 3, 46, 3);
            tool_section(buf, area, tool, state, look);
        });
        assert_scene(&buf, "widgets", "sections");
    }

    #[test]
    fn a_tool_section_draws_plan_names_and_window_labels_without_control_characters() {
        let mut state = fixture_state();
        let claude = state.limits.get_mut(&ToolId::Claude).expect("claude");
        let limits = claude.value.as_mut().expect("limits");
        limits.plan = Some("max\u{1b}[2J".to_string());
        limits.windows[0].label = "5h\u{202e}\u{7}".to_string();
        let mut buf = Buffer::empty(Rect::new(0, 0, 50, 3));
        tool_section(
            &mut buf,
            Rect::new(1, 0, 46, 3),
            ToolId::Claude,
            &state,
            inks(),
        );
        let screen = Screen::from_buffer(&buf).text.join("\n");
        assert!(
            screen.contains("Max[2J") && screen.contains("5h"),
            "{screen}"
        );
        assert!(!screen.contains(['␛', '␇', '\u{202e}']), "{screen}");
    }

    #[test]
    fn a_tool_line_summarises_the_tightest_window_and_todays_usage() {
        let look = inks();
        let buf = tool_scene(80, 5, &fixture_state(), |buf, index, tool, state| {
            tool_line(buf, Rect::new(1, index as u16, 78, 1), tool, state, look);
        });
        assert_scene(&buf, "widgets", "lines");
    }

    #[test]
    fn a_tool_line_stops_at_its_rect() {
        let buf = tool_scene(30, 2, &fixture_state(), |buf, index, tool, state| {
            if index == 0 {
                tool_line(buf, Rect::new(1, 0, 20, 1), tool, state, inks());
            }
        });
        assert_scene(&buf, "widgets", "lines_clip");
    }

    fn grid_scene(
        columns: u16,
        rows: u16,
        area: Rect,
        pointer: Option<(u16, u16)>,
    ) -> (Buffer, GridLayout) {
        let calendar = fixture_state().github.calendar.expect("a calendar");
        let mut layout = None;
        let buf = scene(columns, rows, pointer, |buf, hover| {
            layout = Some(contribution_grid(buf, hover, area, &calendar, inks()));
        });
        (buf, layout.expect("a layout"))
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
            (0, 53, 15, 29)
        );
    }

    #[test]
    fn a_narrow_grid_shows_only_the_newest_weeks() {
        let (buf, layout) = grid_scene(20, 9, Rect::new(0, 0, 11, 3), None);
        assert_scene(&buf, "widgets", "grid_narrow");
        assert_eq!((layout.shown, layout.width), (5, 9));
    }

    #[test]
    fn hovering_a_day_shows_its_date_and_contributions() {
        let (buf, _) = grid_scene(40, 9, Rect::new(2, 1, 30, 7), Some((29, 3)));
        assert_scene(&buf, "widgets", "grid_hover");
    }

    #[test]
    fn temperatures_blend_from_blue_through_amber_to_red() {
        let want = [
            0x7aa2f7, 0x7aa2f7, 0xb0b1b9, 0xe5c07b, 0xea9e7b, 0xef7b7b, 0xef7b7b, 0xef7b7b,
        ];
        let got: Vec<u32> = [10.0, 40.0, 55.0, 70.0, 80.0, 90.0, 100.0, f64::NAN]
            .into_iter()
            .map(temp_color)
            .collect();
        assert_eq!(got, want);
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

    fn row_labels(rows: &[CardRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                CardRow::Window(window) => window.label.clone(),
                CardRow::Usage { label, .. } => (*label).to_string(),
                CardRow::Note(text) => text.clone(),
            })
            .collect()
    }

    #[test]
    fn card_rows_list_windows_then_usage_or_a_note() {
        let state = fixture_state();
        for (index, tool) in ToolId::ALL.into_iter().enumerate() {
            let want = strings(&goldens()["cardRows"][index]);
            assert_eq!(row_labels(&card_rows(tool, &state)), want, "{tool:?}");
        }
    }

    #[test]
    fn card_rows_say_when_usage_is_still_indexing() {
        let mut state = fixture_state();
        state.usage = None;
        state.indexing = Some(crate::state::Indexing { done: 3, total: 7 });
        state.limits.clear();
        for (index, tool) in ToolId::ALL.into_iter().enumerate() {
            let want = strings(&goldens()["cardRowsIndexing"][index]);
            assert_eq!(row_labels(&card_rows(tool, &state)), want, "{tool:?}");
        }
    }

    #[test]
    fn card_rows_report_unavailable_usage_and_limits() {
        let mut state = fixture_state();
        state.usage = None;
        state.usage_error = Some("boom".to_string());
        state.limits.clear();
        assert_eq!(
            row_labels(&card_rows(ToolId::Opencode, &state)),
            ["usage unavailable"]
        );
        assert_eq!(
            row_labels(&card_rows(ToolId::Copilot, &state)),
            ["checking limits…"]
        );
        state.limits.insert(
            ToolId::Copilot,
            crate::state::LimitsState {
                value: None,
                error: Some("x".to_string()),
                at: 0.0,
            },
        );
        assert_eq!(
            row_labels(&card_rows(ToolId::Copilot, &state)),
            ["limits unavailable"]
        );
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

    #[test]
    fn the_tightest_window_is_the_first_with_the_highest_usage() {
        let limits = Limits {
            windows: vec![
                window("a", 10.0, None),
                window("b", 30.0, None),
                window("c", 30.0, None),
            ],
            ..Limits::default()
        };
        assert_eq!(
            tightest_window(Some(&limits)).map(|top| top.label.as_str()),
            Some("b")
        );
        assert!(tightest_window(None).is_none());
    }
}
