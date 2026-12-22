//! The limits box: one row per plan window, under each tool's plan name.

use std::borrow::Cow;

use ratatui::layout::Rect;

use crate::core::time::format_reset;
use crate::core::types::{LimitWindow, ToolId};
use crate::state::State;
use crate::ui::text::{printable, text, truncate, width_of, wrap};
use crate::view::boxes::Surface;
use crate::view::frame::BoxTitle;
use crate::view::palette::{AMBER, FAINT, Inks, PANEL, TEXT, alert_or, color_ink, ink, tool_color};
use crate::view::widgets::{card_title, has_reset, limits_for, meter, percent_text};

const NO_TOOLS: &str =
    "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).";
const FRAME_ROWS: i32 = 2;
/// A border and a space of padding on each side.
const FRAME_COLUMNS: i32 = 4;
pub(super) const MIN_ROWS: i32 = 4;
const PERCENT_WIDTH: i32 = 4;
/// A gap of two, then the longest reset `format_reset` gives (`23h59m`, `12 Dec`).
const RESET_WIDTH: i32 = 8;
const MIN_METER: i32 = 4;
const READABLE_METER: i32 = 8;
const MAX_METER: i32 = 12;
const MARK: &str = "● ";

enum Line<'a> {
    Heading(ToolId),
    Window(ToolId, &'a LimitWindow),
    /// A plan's note, such as `2 banked resets`.
    Note(Cow<'a, str>),
    /// Why a tool shows no windows, or that no tool was found.
    Message(Cow<'a, str>),
    Gap,
}

fn tool_lines(tool: ToolId, state: &State) -> Vec<Line<'_>> {
    let mut lines = vec![Line::Heading(tool)];
    let Some(limits) = limits_for(tool, state).limits else {
        let message = if !tool.has_limits() {
            "no plan limits"
        } else if state.limits.contains_key(&tool) {
            "limits unavailable"
        } else {
            "checking limits…"
        };
        lines.push(Line::Message(Cow::Borrowed(message)));
        return lines;
    };
    lines.extend(
        limits
            .windows
            .iter()
            .map(|window| Line::Window(tool, window)),
    );
    lines.extend(limits.notes.iter().map(|note| Line::Note(printable(note))));
    lines
}

fn box_lines<'a>(state: &'a State, tools: &[ToolId], columns: i32) -> Vec<Line<'a>> {
    if tools.is_empty() {
        return wrap(NO_TOOLS, columns)
            .into_iter()
            .map(|line| Line::Message(Cow::Owned(line)))
            .collect();
    }
    let mut lines = Vec::new();
    for (index, &tool) in tools.iter().enumerate() {
        if index > 0 {
            lines.push(Line::Gap);
        }
        lines.extend(tool_lines(tool, state));
    }
    lines
}

pub(super) fn limits_rows(state: &State, tools: &[ToolId], columns: i32) -> i32 {
    let lines = box_lines(state, tools, columns - FRAME_COLUMNS).len() as i32;
    MIN_ROWS.max(FRAME_ROWS + lines)
}

fn window_label(tool: ToolId, window: &LimitWindow, with_tool: bool) -> (&'static str, String) {
    let label = printable(&window.label);
    if with_tool {
        (tool.as_str(), format!(" {label}"))
    } else {
        ("", label.into_owned())
    }
}

fn draw_heading(
    out: &mut Surface,
    x: i32,
    y: i32,
    tool: ToolId,
    state: &State,
    inner: Rect,
    look: &Inks,
) {
    let clip = Some(inner);
    let x = text(out.buf, x, y, MARK, &color_ink(tool_color(tool)), clip);
    let title = card_title(tool, &limits_for(tool, state));
    let room = i32::from(inner.x) + i32::from(inner.width) - x;
    text(
        out.buf,
        x,
        y,
        &truncate(&printable(&title), room),
        &look.bold,
        clip,
    );
}

struct Columns {
    /// The tools whose windows carry the tool word.
    named: Vec<ToolId>,
    label: i32,
    meter: i32,
    reset: bool,
}

fn headed(lines: &[Line]) -> Vec<ToolId> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Heading(tool) => Some(*tool),
            _ => None,
        })
        .collect()
}

fn widest_label(lines: &[Line], named: &[ToolId]) -> i32 {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Window(tool, window) => {
                let (word, rest) = window_label(*tool, window, named.contains(tool));
                Some(i32::from(width_of(word)) + i32::from(width_of(&rest)))
            }
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// A narrow box drops the tool word from the windows of tools whose heading names them, before
/// the meter gets shorter than `READABLE_METER` or a window's label is cut.
fn columns_for(lines: &[Line], width: i32) -> Columns {
    let room = (width - 1 - PERCENT_WIDTH - MIN_METER).max(0);
    let headed = headed(lines);
    let all = ToolId::ALL.to_vec();
    let with_tool_fixed = widest_label(lines, &all) + 1 + 1 + PERCENT_WIDTH + RESET_WIDTH;
    let named = if width - with_tool_fixed >= READABLE_METER {
        all
    } else {
        ToolId::ALL
            .into_iter()
            .filter(|tool| !headed.contains(tool))
            .collect()
    };
    let label = (widest_label(lines, &named) + 1).min(room);
    let fixed = label + 1 + PERCENT_WIDTH;
    let reset = width - fixed - RESET_WIDTH >= MIN_METER;
    let meter = width - fixed - if reset { RESET_WIDTH } else { 0 };
    Columns {
        named,
        label,
        meter: meter.clamp(0, MAX_METER),
        reset,
    }
}

fn draw_window(
    out: &mut Surface,
    row: Rect,
    tool: ToolId,
    window: &LimitWindow,
    columns: &Columns,
    now: f64,
    look: &Inks,
) {
    let (x, y) = (i32::from(row.x), i32::from(row.y));
    let label_clip = Rect {
        width: (columns.label - 1).max(0) as u16,
        ..row
    };
    let (word, rest) = window_label(tool, window, columns.named.contains(&tool));
    let after = text(
        out.buf,
        x,
        y,
        word,
        &color_ink(tool_color(tool)),
        Some(label_clip),
    );
    let room = i32::from(label_clip.x) + i32::from(label_clip.width) - after;
    text(
        out.buf,
        after,
        y,
        &truncate(&rest, room),
        &look.muted,
        Some(label_clip),
    );
    let reset = has_reset(window, now);
    let share = if reset {
        0.0
    } else {
        window.used_percent / 100.0
    };
    let meter_x = x + columns.label;
    let meter_rect = Rect {
        x: meter_x as u16,
        width: columns.meter as u16,
        ..row
    };
    meter(out.buf, meter_rect, share, PANEL);
    let percent = if reset {
        FAINT
    } else {
        alert_or(window.used_percent, TEXT)
    };
    let percent_x = meter_x + columns.meter + 1;
    text(
        out.buf,
        percent_x,
        y,
        &percent_text(window, now),
        &ink(percent, PANEL, false, false),
        Some(row),
    );
    let resets = format_reset(now, window.resets_at);
    if columns.reset && !resets.is_empty() {
        let end = x + i32::from(row.width);
        let reset_x = end - i32::from(width_of(&resets));
        text(out.buf, reset_x, y, &resets, &look.faint, Some(row));
    }
}

/// The lines for `rows` rows: a short box drops the gaps, then the plans' notes, then the
/// headings of tools whose windows carry the tool's name.
fn fit(mut lines: Vec<Line<'_>>, rows: usize) -> Vec<Line<'_>> {
    let passes: [fn(&Line) -> bool; 3] = [
        |line| matches!(line, Line::Gap),
        |line| matches!(line, Line::Note(_)),
        |line| matches!(line, Line::Heading(_)),
    ];
    for drops in passes {
        if lines.len() <= rows {
            break;
        }
        let windowed: Vec<ToolId> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Window(tool, _) => Some(*tool),
                _ => None,
            })
            .collect();
        lines.retain(|line| match line {
            Line::Heading(tool) => !drops(line) || !windowed.contains(tool),
            _ => !drops(line),
        });
    }
    lines
}

pub(super) fn draw_limits(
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
        accent: Some(AMBER),
        ..BoxTitle::default()
    };
    let inner = out.frame(rect, &title, look).rect;
    let lines = fit(
        box_lines(state, tools, i32::from(inner.width)),
        usize::from(inner.height),
    );
    let columns = columns_for(&lines, i32::from(inner.width));
    let x = i32::from(inner.x);
    for (index, line) in lines.iter().enumerate().take(usize::from(inner.height)) {
        let y = i32::from(inner.y) + index as i32;
        let row = Rect {
            y: y as u16,
            height: 1,
            ..inner
        };
        match line {
            Line::Heading(tool) => draw_heading(out, x, y, *tool, state, inner, look),
            Line::Window(tool, window) => {
                draw_window(out, row, *tool, window, &columns, state.now, look)
            }
            Line::Note(note) | Line::Message(note) => {
                text(out.buf, x, y, note, &look.faint, Some(row));
            }
            Line::Gap => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::{LimitsState, fixture_state, visible_tools};
    use crate::ui::draw::rgb_of;
    use crate::ui::screen::Screen;
    use crate::view::clicks::Clicks;
    use crate::view::hover::Hover;
    use crate::view::palette::{CLAY, inks};

    fn drawn(state: &State, columns: u16) -> Buffer {
        let tools = visible_tools(state);
        let rows = limits_rows(state, &tools, i32::from(columns)) as u16;
        drawn_rows(state, columns, rows)
    }

    fn drawn_rows(state: &State, columns: u16, rows: u16) -> Buffer {
        drawn_tools(state, &visible_tools(state), columns, rows)
    }

    fn drawn_tools(state: &State, tools: &[ToolId], columns: u16, rows: u16) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, rows));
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
        draw_limits(&mut out, rect, 3, state, tools, inks());
        buf
    }

    fn text_of(buf: &Buffer) -> String {
        Screen::from_buffer(buf).text.join("\n")
    }

    #[test]
    fn limits_keep_plan_names_notes_and_messages() {
        let mut state = fixture_state();
        let claude = state.limits.get_mut(&ToolId::Claude).expect("claude");
        claude.value.as_mut().expect("limits").plan = Some("max\u{1b}".to_string());
        let buf = drawn(&state, 44);
        let screen = text_of(&buf);
        for needle in [
            "³limits",
            "Claude · Max",
            "Codex · Plus",
            "Copilot · Individual",
            "claude 5h",
            "claude week Fable",
            "codex week",
            "copilot chat",
            "2 banked resets",
            "53%",
            "2h13m",
        ] {
            assert!(screen.contains(needle), "{needle}\n{screen}");
        }
        assert!(!screen.contains('␛'), "{screen}");
        let lines = Screen::from_buffer(&buf).text;
        let (y, line) = lines
            .iter()
            .enumerate()
            .find(|(_, line)| line.contains("claude 5h"))
            .expect("the claude 5h row");
        let x = crate::view::testing::column_of(line, line.find("claude").unwrap_or(0));
        assert_eq!(rgb_of(buf[(x, y as u16)].fg), Some(CLAY));

        let mut checking = fixture_state();
        checking.limits.remove(&ToolId::Claude);
        assert!(text_of(&drawn(&checking, 44)).contains("checking limits…"));

        let mut failed = fixture_state();
        let error = LimitsState {
            value: None,
            error: Some("timed out".to_string()),
            at: failed.now,
        };
        failed.limits.insert(ToolId::Claude, error);
        assert!(text_of(&drawn(&failed, 44)).contains("limits unavailable"));

        let mut none = fixture_state();
        none.detected.clear();
        let screen = text_of(&drawn(&none, 44));
        assert!(screen.contains("No AI coding tools found"), "{screen}");
    }

    fn rows_with(buf: &Buffer, needle: &str) -> Vec<String> {
        Screen::from_buffer(buf)
            .text
            .into_iter()
            .filter(|line| line.contains(needle))
            .collect()
    }

    #[test]
    fn a_wide_box_draws_twelve_cell_meters_with_the_percent_beside_them() {
        let buf = drawn(&fixture_state(), 80);
        let rows = rows_with(&buf, "■");
        assert_eq!(rows.len(), 6, "{rows:#?}");
        for row in rows {
            let cells = row.matches('■').count();
            assert_eq!(cells, 12, "{row}");
            let after = &row[row.rfind('■').map_or(0, |at| at + '■'.len_utf8())..];
            assert!(after.trim_start().starts_with(char::is_numeric), "{row}");
            assert!(after.len() - after.trim_start().len() <= 3, "{row}");
        }
    }

    #[test]
    fn a_plan_heading_too_long_for_the_box_ends_in_an_ellipsis() {
        let buf = drawn(&fixture_state(), 24);
        let heading = rows_with(&buf, "● Copilot");
        let inside = heading[0].trim_end_matches(['│', ' ']);
        assert!(inside.ends_with('…'), "{heading:?}");
    }

    #[test]
    fn a_short_box_drops_gaps_then_notes_then_headings() {
        let state = fixture_state();
        let text = |rows| text_of(&drawn_rows(&state, 44, rows));
        let without_gaps = text(12);
        assert!(without_gaps.contains("● Codex · Plus"), "{without_gaps}");
        assert!(without_gaps.contains("2 banked resets"), "{without_gaps}");
        assert!(without_gaps.contains("copilot chat"), "{without_gaps}");
        let windows = text(8);
        assert!(!windows.contains("● Claude"), "{windows}");
        assert!(!windows.contains("banked"), "{windows}");
        for window in ["claude 5h", "claude week Fable", "codex 5h", "codex week"] {
            assert!(windows.contains(window), "{window}\n{windows}");
        }
    }

    #[test]
    fn every_window_names_its_tool_when_only_message_headings_are_left() {
        let mut state = fixture_state();
        state.limits.remove(&ToolId::Copilot);
        let tools = [
            ToolId::Claude,
            ToolId::Codex,
            ToolId::Copilot,
            ToolId::Gemini,
        ];
        let buf = drawn_tools(&state, &tools, 34, 8);
        let screen = text_of(&buf);
        let rows = rows_with(&buf, "■");
        assert!(rows.len() >= 4, "{screen}");
        for row in rows {
            let label = row.trim_start_matches(['│', ' ']);
            assert!(
                label.starts_with("claude ") || label.starts_with("codex "),
                "{row}\n{screen}"
            );
        }
    }

    proptest::proptest! {
        #![proptest_config(crate::ui::arb::config(256))]

        #[test]
        fn a_window_row_fits_the_box_with_a_meter_of_four_to_twelve_cells(
            labels in proptest::collection::vec(crate::ui::arb::tricky_text(24), 1..8),
            width in 0..160_i32,
        ) {
            let mut state = fixture_state();
            let mut labels = labels.into_iter().cycle();
            for limits in state.limits.values_mut().filter_map(|entry| entry.value.as_mut()) {
                for window in &mut limits.windows {
                    window.label = labels.next().unwrap_or_default();
                }
            }
            let tools = visible_tools(&state);
            let lines = box_lines(&state, &tools, width);
            let columns = columns_for(&lines, width);
            proptest::prop_assert!((0..=MAX_METER).contains(&columns.meter));
            if width >= 1 + PERCENT_WIDTH + MIN_METER {
                let reset = if columns.reset { RESET_WIDTH } else { 0 };
                let used = columns.label + 1 + columns.meter + PERCENT_WIDTH + reset;
                proptest::prop_assert!(used <= width, "{} columns in {}", used, width);
                proptest::prop_assert!(columns.meter >= MIN_METER);
            }
        }
    }
}
