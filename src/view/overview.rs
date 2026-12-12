//! The Overview tab's boxes: mac, ai, tokens and github.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::github::{CalendarStats, calendar_stats};
use crate::core::format::age_text;
use crate::core::greeting::display_name;
use crate::core::num::{grouped, js_number_string};
use crate::core::time::{format_day, local_day};
use crate::core::types::ToolId;
use crate::state::{Calendar, State, visible_tools};
use crate::ui::layout::{Dir, split};
use crate::ui::text::text;
use crate::view::ai::draw_token_chart;
use crate::view::banner::{BANNER_ROWS, draw_banner};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, menu_button};
use crate::view::machine::{
    MACHINE_ROWS_LEAST, draw_machine_rows, machine_row_count, machine_title,
};
use crate::view::palette::{Inks, PANEL};
use crate::view::widgets::{
    card_rows, contribution_grid, grid_layout, has_usage, tool_line, tool_section,
};

const BANNER_BESIDE_COLUMNS: i32 = 96;
const MACHINE_COLUMNS_LEAST: i32 = 56;
const MACHINE_COLUMNS_MOST: i32 = 72;
const SECTION_WIDTH: i32 = 30;
const SECTION_GAP: i32 = 3;
const STALE_GITHUB_MS: f64 = 15.0 * 60_000.0;
const STATS_COLUMN_WIDTH: i32 = 30;
const FRAME_ROWS: i32 = 2;
const TOKEN_CHART_ROWS: i32 = 11;
const NO_TOOLS: &str =
    "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).";

/// `toLocaleString("en-US")` for a count: whole numbers grouped by thousands.
fn locale_count(count: f64) -> String {
    let whole = count.is_finite() && count.fract() == 0.0 && count.abs() < 1e19;
    match (whole, count < 0.0) {
        (true, false) => grouped(count as u64),
        (true, true) => format!("-{}", grouped(-count as u64)),
        (false, _) => js_number_string(count),
    }
}

fn owner_name(state: &State) -> Option<String> {
    let login = state
        .github
        .calendar
        .as_ref()
        .map(|calendar| calendar.login.as_str());
    display_name(&state.owner, login)
}

fn banner_beside(state: &State, inner_columns: i32) -> bool {
    owner_name(state).is_some() && inner_columns >= BANNER_BESIDE_COLUMNS
}

fn mac_size(state: &State, columns: i32) -> BoxSize {
    let rows = machine_row_count(state);
    let banner = if banner_beside(state, columns - 4) {
        BANNER_ROWS
    } else {
        0
    };
    let tallest = rows.max(banner);
    BoxSize {
        min_rows: FRAME_ROWS + rows.min(MACHINE_ROWS_LEAST),
        min_columns: 40,
        rows: Rows::Grow,
        max_rows: Some(FRAME_ROWS + tallest),
        weight: None,
    }
}

fn draw_mac(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let right = machine_title(state.system.as_ref());
    let title = BoxTitle {
        number: Some(number),
        name: "mac",
        buttons: vec![menu_button()],
        right: right.as_deref().map(Segment::muted).into_iter().collect(),
        border: None,
        accent: None,
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let name = owner_name(state);
    let Some(name) = name.filter(|_| banner_beside(state, i32::from(inner.width))) else {
        draw_machine_rows(out.buf, inner, state, look);
        return;
    };
    let share = (f64::from(inner.width) * 0.45).floor() as i32;
    let machine_width = share.clamp(MACHINE_COLUMNS_LEAST, MACHINE_COLUMNS_MOST);
    let halves = split(inner, Dir::Columns, &[-1, machine_width], 2);
    if let Some(&banner) = halves.first() {
        out.greeted |= draw_banner(out.buf, banner, state, &name, PANEL);
    }
    if let Some(&machine) = halves.get(1) {
        draw_machine_rows(out.buf, machine, state, look);
    }
}

fn section_rows(tools: &[ToolId], state: &State) -> i32 {
    let tallest = tools
        .iter()
        .map(|&tool| card_rows(tool, state).len() as i32)
        .fold(0, i32::max);
    1 + tallest
}

fn sections_per_row(inner_columns: i32) -> usize {
    let fits = (inner_columns + SECTION_GAP).div_euclid(SECTION_WIDTH + SECTION_GAP);
    fits.max(1) as usize
}

fn ai_rows(state: &State, tools: &[ToolId], columns: i32) -> i32 {
    if tools.is_empty() {
        return FRAME_ROWS + 1;
    }
    let per_row = sections_per_row(columns - 4).min(tools.len());
    let rest = (tools.len() - per_row) as i32;
    let rest_rows = if rest > 0 { 1 + rest } else { 0 };
    FRAME_ROWS + section_rows(&tools[..per_row], state) + rest_rows
}

fn draw_ai_box(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "ai",
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (x, y) = (i32::from(inner.x), i32::from(inner.y));
    if tools.is_empty() {
        text(out.buf, x, y, NO_TOOLS, &look.faint, Some(inner));
        return;
    }
    let per_row = sections_per_row(i32::from(inner.width)).min(tools.len());
    let (sectioned, rest) = tools.split_at(per_row);
    let height = section_rows(sectioned, state);
    let rest_rows = if rest.is_empty() {
        0
    } else {
        1 + rest.len() as i32
    };
    let rows = i32::from(inner.height);
    if height + rest_rows.min(2) > rows {
        draw_tool_lines(out.buf, inner, tools, state, look);
        return;
    }
    let band = Rect {
        height: height as u16,
        ..inner
    };
    let shares = vec![-1; sectioned.len()];
    let slots = split(band, Dir::Columns, &shares, SECTION_GAP as u16);
    for (&tool, &slot) in sectioned.iter().zip(&slots) {
        tool_section(out.buf, slot, tool, state, look);
    }
    if !rest.is_empty() {
        let below = Rect {
            y: inner.y + height as u16 + 1,
            height: (rows - height - 1) as u16,
            ..inner
        };
        draw_tool_lines(out.buf, below, rest, state, look);
    }
}

/// One line a tool, and how many more there are when they don't all fit.
fn draw_tool_lines(buf: &mut Buffer, rect: Rect, tools: &[ToolId], state: &State, look: &Inks) {
    let rows = usize::from(rect.height);
    let lined = if tools.len() > rows {
        &tools[..rows.saturating_sub(1)]
    } else {
        tools
    };
    for (index, &tool) in lined.iter().enumerate() {
        let line = Rect {
            y: rect.y + index as u16,
            height: 1,
            ..rect
        };
        tool_line(buf, line, tool, state, look);
    }
    if lined.len() < tools.len() {
        let more = format!("+{} more", tools.len() - lined.len());
        let (x, y) = (i32::from(rect.x), i32::from(rect.y) + lined.len() as i32);
        text(buf, x, y, &more, &look.faint, Some(rect));
    }
}

fn stat_lines(stats: &CalendarStats, total: f64, beside: bool) -> Vec<String> {
    let busiest = stats.busiest.as_ref().map(|busiest| {
        format!(
            "busiest {} ({})",
            format_day(&busiest.date),
            js_number_string(busiest.count)
        )
    });
    let longest = format!("longest streak {} days", stats.longest);
    if !beside {
        let parts: Vec<String> = [Some(longest), busiest].into_iter().flatten().collect();
        return vec![parts.join("  ·  ")];
    }
    let mut lines = vec![
        format!("{} contributions", locale_count(total)),
        format!("current streak {} days", stats.current),
        longest,
    ];
    lines.extend(busiest);
    lines
}

fn stats_beside(calendar: &Calendar, inner_columns: i32) -> bool {
    inner_columns - grid_layout(calendar, inner_columns).width - 3 >= STATS_COLUMN_WIDTH
}

fn github_rows(state: &State, columns: i32) -> i32 {
    match &state.github.calendar {
        None => 3,
        Some(calendar) if stats_beside(calendar, columns - 4) => 9,
        Some(_) => 10,
    }
}

fn draw_github(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let github = &state.github;
    let Some(calendar) = &github.calendar else {
        let title = BoxTitle {
            number: Some(number),
            name: "github",
            ..BoxTitle::default()
        };
        let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
        let note = match github.error.as_deref().filter(|error| !error.is_empty()) {
            Some(error) => format!("GitHub unavailable: {error}"),
            None => "loading contributions…".to_string(),
        };
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, &note, &look.faint, Some(inner));
        return;
    };
    let stats = calendar_stats(calendar, &local_day(state.now));
    let age = state.now - github.at;
    let stale = if age > STALE_GITHUB_MS {
        format!(" · {} old", age_text(age))
    } else {
        String::new()
    };
    let right = format!(
        "{} this year · {} day streak{stale}",
        locale_count(calendar.total),
        stats.current
    );
    let title = BoxTitle {
        number: Some(number),
        name: "github",
        right: vec![Segment::muted(&right)],
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (x, y, rows) = (
        i32::from(inner.x),
        i32::from(inner.y),
        i32::from(inner.height),
    );
    let grid_rows = rows.min(7);
    let beside = stats_beside(calendar, i32::from(inner.width));
    let lines = stat_lines(&stats, calendar.total, beside);
    if beside {
        for (index, line) in lines.iter().enumerate() {
            text(out.buf, x, y + index as i32, line, &look.faint, Some(inner));
        }
    } else if rows > grid_rows {
        let line = lines.first().map_or("", String::as_str);
        text(out.buf, x, y + rows - 1, line, &look.faint, Some(inner));
    }
    let grid = Rect {
        height: grid_rows as u16,
        ..inner
    };
    contribution_grid(out.buf, out.hover, grid, calendar, look);
}

/// The Overview's boxes for one frame of `state`.
pub struct Overview<'a> {
    state: &'a State,
    tools: Vec<ToolId>,
    look: &'a Inks,
}

impl<'a> Overview<'a> {
    pub fn new(state: &'a State, look: &'a Inks) -> Overview<'a> {
        Overview {
            state,
            tools: visible_tools(state),
            look,
        }
    }
}

impl BoxViews for Overview<'_> {
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize> {
        let state = self.state;
        let size = match id {
            "mac" => mac_size(state, columns),
            "ai" => BoxSize {
                min_rows: FRAME_ROWS + (self.tools.len() as i32).clamp(1, 5),
                min_columns: SECTION_WIDTH + 2,
                rows: Rows::Fixed(ai_rows(state, &self.tools, columns)),
                max_rows: None,
                weight: Some(3),
            },
            "tokens" => BoxSize {
                min_rows: 6,
                min_columns: 30,
                rows: Rows::Grow,
                max_rows: Some(TOKEN_CHART_ROWS),
                weight: Some(2),
            },
            "github" => {
                let rows = github_rows(state, columns);
                BoxSize {
                    min_rows: rows,
                    min_columns: 40,
                    rows: Rows::Fixed(rows),
                    max_rows: None,
                    weight: None,
                }
            }
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        match id {
            "mac" => draw_mac(out, rect, number, state, look),
            "ai" => draw_ai_box(out, rect, number, state, &self.tools, look),
            "tokens" => {
                let usage_tools: Vec<ToolId> = self
                    .tools
                    .iter()
                    .copied()
                    .filter(|&tool| has_usage(tool))
                    .collect();
                draw_token_chart(out, rect, number, "tokens", state, &usage_tools, look);
            }
            "github" => draw_github(out, rect, number, state, look),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::{LimitWindow, Limits};
    use crate::state::{Github, Indexing, LimitsState, LogLimits, fixture_state};
    use crate::view::palette::RED;
    use crate::view::testing::{App, column_of};

    fn screen_of(state: State, columns: u16, rows: u16) -> String {
        App::open(state, columns, rows).text()
    }

    fn line_containing<'a>(lines: &'a [String], needle: &str) -> &'a str {
        lines
            .iter()
            .find(|line| line.contains(needle))
            .map_or("", String::as_str)
    }

    fn position(lines: &[String], from: usize, found: impl Fn(&str) -> bool) -> usize {
        (from..lines.len())
            .find(|&index| found(&lines[index]))
            .unwrap_or_else(|| panic!("nothing found from row {from}"))
    }

    /// Whether some `from` in `text` is followed, after any spaces, by `next`.
    fn followed_by(text: &str, from: &str, next: &str) -> bool {
        text.match_indices(from)
            .any(|(at, _)| text[at + from.len()..].trim_start().starts_with(next))
    }

    #[test]
    fn a_card_shows_the_time_until_its_window_resets() {
        let screen = screen_of(fixture_state(), 120, 40);
        let found = screen.lines().any(|line| {
            let five_hour = line.find("5h ").map_or("", |at| &line[at..]);
            five_hour
                .match_indices("5% ")
                .any(|(at, _)| five_hour[at + 2..].trim_start().starts_with("↻ 2h13m"))
        });
        assert!(found, "{screen}");
    }

    #[test]
    fn a_window_above_90_percent_is_drawn_in_red() {
        let mut state = fixture_state();
        let claude = state.limits.get_mut(&ToolId::Claude).expect("claude");
        claude.value.as_mut().expect("limits").windows[0].used_percent = 95.0;
        let app = App::open(state, 80, 24);
        let (x, y) = app.find("95%").expect("95%");
        assert_eq!(app.fg(x, y), Some(RED));
    }

    #[test]
    fn a_failed_probe_keeps_the_usage_lines() {
        let mut state = fixture_state();
        let failed = LimitsState {
            value: None,
            error: Some("timed out".to_string()),
            at: state.now,
        };
        state.limits.insert(ToolId::Claude, failed);
        let screen = screen_of(state, 120, 40);
        assert!(screen.contains("limits unavailable"));
        assert!(screen.contains("today"));
    }

    #[test]
    fn tools_beyond_two_cards_get_one_line_each_at_80_columns() {
        let lines = App::open(fixture_state(), 80, 24).screen();
        let copilot = line_containing(&lines, "Copilot");
        assert!(followed_by(copilot, "chat ", "12%"), "{copilot}");
        assert!(!copilot.contains('╭') && !copilot.contains('╮'));
    }

    #[test]
    fn without_ai_tools_there_are_no_usage_lines() {
        let mut state = fixture_state();
        state.detected.clear();
        assert!(!screen_of(state, 80, 24).contains("today"));
    }

    #[test]
    fn cards_show_indexing_progress_before_the_first_usage() {
        let mut state = fixture_state();
        state.usage = None;
        state.indexing = Some(Indexing {
            done: 37,
            total: 100,
        });
        assert!(screen_of(state, 120, 40).contains("indexing… 37%"));
    }

    #[test]
    fn codex_falls_back_to_limits_from_its_logs() {
        let mut state = fixture_state();
        let failed = LimitsState {
            value: None,
            error: Some("codex exited".to_string()),
            at: state.now,
        };
        state.limits.insert(ToolId::Codex, failed);
        let fallback = Limits {
            plan: Some("team".to_string()),
            windows: vec![LimitWindow {
                id: "5h".to_string(),
                label: "5h".to_string(),
                used_percent: 44.0,
                resets_at: None,
            }],
            notes: Vec::new(),
        };
        let at = state.now - 60_000.0;
        state.usage.as_mut().expect("usage").codex_limits = Some(LogLimits {
            at,
            limits: fallback,
        });
        let screen = screen_of(state, 120, 40);
        assert!(screen.contains("Codex · Team · from logs"), "{screen}");
        assert!(screen.contains("44%"));
    }

    #[test]
    fn github_unavailable_is_one_line() {
        let mut state = fixture_state();
        state.github = Github {
            calendar: None,
            at: 0.0,
            error: Some("gh not found".to_string()),
        };
        assert!(screen_of(state, 80, 24).contains("GitHub unavailable: gh not found"));
    }

    #[test]
    fn a_wide_overview_fits_the_whole_year_and_its_stats() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let top = position(&lines, 0, |line| line.contains("github"));
        assert!(lines[top..].join("\n").contains("longest streak"));
        let sundays = lines[top + 1].matches('▀').count();
        assert!(sundays >= 52, "{sundays} weeks shown");
    }

    #[test]
    fn a_card_says_it_is_checking_limits_before_the_first_probe_returns() {
        let mut state = fixture_state();
        state.limits.remove(&ToolId::Claude);
        let screen = screen_of(state, 120, 40);
        assert!(screen.contains("checking limits…"));
        assert!(!screen.contains("limits unavailable"));
    }

    #[test]
    fn a_usage_error_replaces_the_indexing_note_on_cards() {
        let mut state = fixture_state();
        state.usage = None;
        state.indexing = None;
        state.usage_error = Some("cache not saved: ENOTDIR".to_string());
        let screen = screen_of(state, 120, 40);
        assert!(screen.contains("usage unavailable"));
        assert!(!screen.contains("indexing…"));
    }

    #[test]
    fn a_kept_limit_whose_window_has_reset_shows_no_percentage_and_is_marked_stale() {
        let mut state = fixture_state();
        let now = state.now;
        let claude = state.limits.get_mut(&ToolId::Claude).expect("claude");
        let mut kept = claude.value.clone().expect("limits");
        let five_hour = kept
            .windows
            .iter_mut()
            .find(|window| window.id == "5h")
            .expect("5h");
        five_hour.used_percent = 95.0;
        five_hour.resets_at = Some(now - 60_000.0);
        *claude = LimitsState {
            value: Some(kept),
            error: Some("timed out".to_string()),
            at: now,
        };
        let lines = App::open(state, 120, 40).screen();
        assert!(line_containing(&lines, "Claude ·").contains("stale"));
        let row = line_containing(&lines, "5h");
        assert!(!row.contains("95%"), "{row}");
        assert!(row.contains('—'), "{row}");
    }

    #[test]
    fn a_reset_ten_or_more_hours_away_fits_inside_the_card() {
        let mut state = fixture_state();
        let now = state.now;
        let codex = state.limits.get_mut(&ToolId::Codex).expect("codex");
        let limits = codex.value.as_mut().expect("limits");
        let week = limits
            .windows
            .iter_mut()
            .find(|window| window.id == "week")
            .expect("week");
        week.resets_at = Some(now + (14.0 * 60.0 + 55.0) * 60_000.0);
        let lines = App::open(state, 120, 40).screen();
        let row = line_containing(&lines, "↻ 14h55m");
        assert!(followed_by(row, "↻ 14h55m", "│"), "{row}");
    }

    #[test]
    fn the_tokens_chart_never_grows_past_its_cap_on_a_big_terminal() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let top = position(&lines, 0, |line| line.contains("³tokens"));
        let bottom = position(&lines, top + 1, |line| line.contains('╰'));
        assert!(bottom - top < 14, "tokens box is {} rows", bottom - top + 1);
    }

    /// The column of the last `▀` on `line`, which ends in a border.
    fn last_square(line: &str) -> u16 {
        assert!(line.ends_with('│'), "{line}");
        column_of(line, line.rfind('▀').expect("a square"))
    }

    fn shows_a_day_tip(screen: &str) -> bool {
        let Some(at) = screen.find("Wed 9 Dec 2026") else {
            return false;
        };
        let rest = &screen[at..];
        let digits = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
        digits.iter().any(|digit| {
            followed_by(rest, "contribution", digit) || followed_by(rest, "contributions", digit)
        })
    }

    #[test]
    fn meters_and_token_rows_show_no_hover_tip() {
        for label in ["5h ", "today "] {
            let mut app = App::open(fixture_state(), 80, 24);
            let before = app.text();
            let (x, y) = app.find(label).expect(label);
            app.hover(x + 2, y);
            assert_eq!(app.text(), before, "{label}");
        }
    }

    #[test]
    fn hovering_a_contribution_square_shows_its_day_and_count() {
        let mut app = App::open(fixture_state(), 120, 40);
        let lines = app.screen();
        let grid_top = position(&lines, 0, |line| line.contains("▀ ▀ ▀ "));
        assert!(grid_top > 0);
        let row = grid_top + 3;
        app.hover(last_square(&lines[row]), row as u16);
        assert!(shows_a_day_tip(&app.text()), "{}", app.text());
    }

    #[test]
    fn a_wide_github_box_draws_squares_seven_rows_tall_with_stats_beside_and_hover_still_works() {
        let mut app = App::open(fixture_state(), 200, 60);
        let lines = app.screen();
        let top = position(&lines, 0, |line| line.contains("github"));
        let bottom = position(&lines, top + 1, |line| line.contains('╰'));
        assert_eq!(bottom - top - 1, 7, "one row per weekday");
        let rows = &lines[top + 1..bottom];
        let ten_squares = "▀ ".repeat(10);
        assert!(
            rows.iter().all(|line| line.contains(&ten_squares)),
            "squares sit one column apart"
        );
        let stats = rows.join("\n");
        assert!(stats.contains("932 contributions"));
        assert!(stats.contains("current streak"));
        let row = top + 1 + 3;
        app.hover(last_square(&lines[row]), row as u16);
        assert!(shows_a_day_tip(&app.text()));
    }

    #[test]
    fn spare_overview_rows_hold_a_daily_token_chart_with_axes_and_a_legend() {
        let screen = screen_of(fixture_state(), 160, 50);
        assert!(screen.contains("tokens · per day"));
        assert!(followed_by(&screen, "● Claude ", "● Codex"), "{screen}");
        assert!(screen.contains("today"));
        let labelled = screen.split(' ').any(|word| {
            word.strip_suffix('M')
                .is_some_and(|number| !number.is_empty() && number.parse::<f64>().is_ok())
        });
        assert!(labelled, "{screen}");
    }

    #[test]
    fn hovering_the_token_chart_shows_that_days_tokens_per_tool() {
        let mut app = App::open(fixture_state(), 160, 50);
        let lines = app.screen();
        let top = position(&lines, 0, |line| line.contains("tokens · per day"));
        let right = column_of(&lines[top], lines[top].rfind('╮').expect("╮"));
        app.hover(right - 2, top as u16 + 4);
        let screen = app.text();
        assert!(screen.contains("9 Dec 2026"), "{screen}");
        assert!(followed_by(&screen, "● Claude", "1.7M"), "{screen}");
        assert!(followed_by(&screen, "total", "2.0M · $"), "{screen}");
    }

    #[test]
    fn charts_draw_their_series_in_braille_dots_not_blocks() {
        let lines = App::open(fixture_state(), 160, 50).screen();
        let top = position(&lines, 0, |line| line.contains("tokens · per day"));
        let chart = lines[top + 1..top + 11].join("\n");
        assert!(
            chart
                .chars()
                .any(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch))
        );
        assert!(!chart.chars().any(|ch| "▀▁▂▃▄▅▆▇█".contains(ch)));
    }

    #[test]
    fn a_tiny_terminal_asks_for_more_room() {
        let lines = App::open(fixture_state(), 50, 14).screen();
        let shown: Vec<&str> = lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(shown, ["hometop needs at least 60×16"]);
        for tab in 0..3 {
            let mut state = fixture_state();
            state.tab = tab;
            App::open(state.clone(), 60, 16);
            App::open(state, 61, 17);
        }
    }

    #[test]
    fn counts_are_grouped_by_thousands() {
        assert_eq!(locale_count(932.0), "932");
        assert_eq!(locale_count(1234567.0), "1,234,567");
        assert_eq!(locale_count(-1234.0), "-1,234");
        assert_eq!(locale_count(f64::NAN), "NaN");
    }
}
