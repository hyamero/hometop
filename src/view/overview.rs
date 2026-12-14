//! The Overview tab's boxes: mac, agents, tokens and github.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::github::calendar_stats;
use crate::core::format::age_text;
use crate::core::greeting::display_name;
use crate::core::num::{grouped, js_number_string};
use crate::core::time::{local_day, short_day};
use crate::core::types::ToolId;
use crate::state::{Calendar, State, hidden_boxes, visible_tools};
use crate::tabs::WALLPAPER_BOX;
use crate::ui::layout::{Dir, split};
use crate::ui::text::{text, width_of};
use crate::view::agents::glance::{draw_glance, glance_size};
use crate::view::ai::draw_token_chart;
use crate::view::banner::{BANNER_ROWS, draw_banner};
use crate::view::boxes::{BoxSize, BoxViews, GAP, Rows, Surface};
use crate::view::chart::ChartStyle;
use crate::view::frame::{BoxTitle, Segment, box_inner, draw_box_frame};
use crate::view::machine::{
    MACHINE_ROWS_LEAST, draw_machine_rows, machine_row_count, machine_title,
};
use crate::view::palette::{GREEN, Inks, PANEL};
use crate::view::wallpaper::{WINDOW_COLUMNS, wants_wallpaper, window_rows};
use crate::view::widgets::{contribution_grid, grid_layout, month_marks};

const BANNER_BESIDE_COLUMNS: i32 = 96;
const FRAME_COLUMNS: i32 = 1;
const TEXT_INDENT: i32 = 1;
const WINDOW_GAP: i32 = 2;
const METERS_BESIDE_WINDOW: i32 = 40;
const MACHINE_COLUMNS_LEAST: i32 = 56;
const MACHINE_COLUMNS_MOST: i32 = 72;
const STALE_GITHUB_MS: f64 = 15.0 * 60_000.0;
const FRAME_ROWS: i32 = 2;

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

/// Columns from a mac box's left edge to where the text starts in the second of two boxes sharing
/// a row as wide, as the tokens box does beside the agents box.
fn second_text_column(columns: i32) -> i32 {
    let row = Rect::new(0, 0, columns.clamp(0, i32::from(u16::MAX)) as u16, 1);
    let halves = split(row, Dir::Columns, &[-1, -1], GAP);
    let second = halves.get(1).map_or(0, |half| i32::from(half.x));
    second + FRAME_COLUMNS + TEXT_INDENT
}

/// The window's columns in a mac box `columns` wide: up to the meters, which start on the tokens
/// box's text column, and never narrower than the scenes are painted.
fn window_columns(columns: i32) -> i32 {
    (second_text_column(columns) - WINDOW_GAP - FRAME_COLUMNS).max(WINDOW_COLUMNS)
}

/// Whether the wallpaper's window fits beside the meters in a mac box `columns` wide.
fn window_beside(state: &State, columns: i32) -> bool {
    let meters = columns - 2 * FRAME_COLUMNS - window_columns(columns) - WINDOW_GAP;
    wants_wallpaper(state)
        && !hidden_boxes(state).contains(WALLPAPER_BOX)
        && meters >= METERS_BESIDE_WINDOW
}

fn mac_size(state: &State, columns: i32) -> BoxSize {
    let rows = machine_row_count(state);
    let beside = if window_beside(state, columns) {
        window_rows(window_columns(columns))
    } else if banner_beside(state, columns - 4) {
        BANNER_ROWS
    } else {
        0
    };
    let tallest = rows.max(beside);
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
        right: right.as_deref().map(Segment::muted).into_iter().collect(),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let columns = i32::from(rect.width);
    if window_beside(state, columns) {
        let left = rect.x + FRAME_COLUMNS as u16;
        let width = window_columns(columns) as u16;
        let rows = inner.height.min(window_rows(i32::from(width)) as u16);
        let window = Rect::new(left, inner.bottom() - rows, width, rows);
        out.window = Some(window);
        let meters_x = window.right() + WINDOW_GAP as u16;
        let meters = Rect::new(
            meters_x,
            inner.y,
            inner.right().saturating_sub(meters_x),
            inner.height,
        );
        draw_machine_rows(out.buf, meters, state, look);
        return;
    }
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

/// The box's height in a box `columns` wide: padded when its figures sit beside the grid.
fn github_rows(state: &State, columns: i32) -> i32 {
    let Some(calendar) = &state.github.calendar else {
        return 3;
    };
    let inside = box_inner(Rect::new(
        0,
        0,
        columns.clamp(0, i32::from(u16::MAX)) as u16,
        1,
    ));
    match figures_beside(state, calendar, i32::from(inside.width)) {
        Some(_) => FRAME_ROWS + PADDED_GRID_ROWS,
        None => FRAME_ROWS + 1 + WEEKDAYS,
    }
}

const WEEKDAYS: i32 = 7;
const WEEKDAY_COLUMNS: i32 = 5;
const WEEKDAY_LABELS: [(i32, &str); 3] = [(1, "mon"), (3, "wed"), (5, "fri")];
/// A figure's value, its label and the blank row before the next figure.
const STAT_ROWS: i32 = 3;
/// The least room kept between the figures and the grid, and between the grid and the border.
const STATS_GAP: i32 = 3;
/// The blank rows above and below the grid when the figures sit beside it.
const GITHUB_PADDING: i32 = 1;
const PADDED_GRID_ROWS: i32 = 2 * GITHUB_PADDING + 1 + WEEKDAYS;

/// The year's figures, each a value and what it counts.
fn github_stats(state: &State, calendar: &Calendar) -> Vec<(String, &'static str)> {
    let stats = calendar_stats(calendar, &local_day(state.now));
    let days = if stats.longest == 1 { "day" } else { "days" };
    let mut figures = vec![
        (locale_count(calendar.total), "contributions this year"),
        (format!("{} {days}", stats.longest), "longest streak"),
    ];
    figures.extend(
        stats
            .busiest
            .map(|busiest| (short_day(&busiest.date), "busiest day")),
    );
    figures
}

/// The figures as title pieces, when the box has no room for them beside its grid.
fn github_title(state: &State, calendar: &Calendar) -> Vec<String> {
    let stats = calendar_stats(calendar, &local_day(state.now));
    let mut parts = vec![
        format!("{} this year", locale_count(calendar.total)),
        format!("longest streak {}", stats.longest),
    ];
    parts.extend(
        stats
            .busiest
            .map(|busiest| format!("busiest {}", short_day(&busiest.date))),
    );
    parts
}

fn github_age(state: &State) -> Option<String> {
    let age = state.now - state.github.at;
    (age > STALE_GITHUB_MS).then(|| format!("updated {}", age_text(age)))
}

/// Where the grid's weekday labels start, counted from the box's inside, when the figures fit
/// left of the grid with room to spare on its right too; `None` keeps them in the title.
fn figures_beside(state: &State, calendar: &Calendar, columns: i32) -> Option<i32> {
    let layout = grid_layout(calendar, columns - WEEKDAY_COLUMNS);
    let widest = github_stats(state, calendar)
        .iter()
        .map(|(value, label)| i32::from(width_of(value)).max(i32::from(width_of(label))))
        .max()
        .unwrap_or(0);
    let spare = (columns - WEEKDAY_COLUMNS - layout.width).max(0);
    let left = (spare / 2).max(widest + STATS_GAP);
    (spare - left >= STATS_GAP).then_some(left)
}

/// The figures down the left of the box, a value over its label with a row between figures.
fn draw_github_stats(buf: &mut Buffer, x: i32, y: i32, stats: &[(String, &str)], look: &Inks) {
    for (index, (value, label)) in stats.iter().enumerate() {
        let row = y + index as i32 * STAT_ROWS;
        text(buf, x, row, value, &look.bold, None);
        text(buf, x, row + 1, label, &look.faint, None);
    }
}

fn inset_rows(rect: Rect, rows: i32) -> Rect {
    let rows = rows.clamp(0, i32::from(rect.height) / 2) as u16;
    Rect::new(rect.x, rect.y + rows, rect.width, rect.height - 2 * rows)
}

fn draw_github(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let github = &state.github;
    let Some(calendar) = &github.calendar else {
        let title = BoxTitle {
            number: Some(number),
            name: "github",
            accent: Some(GREEN),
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
    let inside = box_inner(rect);
    let (columns, rows) = (i32::from(inside.width), i32::from(inside.height));
    let layout = grid_layout(calendar, columns - WEEKDAY_COLUMNS);
    let spare = (columns - WEEKDAY_COLUMNS - layout.width).max(0);
    let beside = figures_beside(state, calendar, columns).filter(|_| rows >= PADDED_GRID_ROWS);
    let mut right = match beside {
        Some(_) => Vec::new(),
        None => github_title(state, calendar),
    };
    right.extend(github_age(state));
    let right = right.join(" · ");
    let title = BoxTitle {
        number: Some(number),
        name: "github",
        right: if right.is_empty() {
            Vec::new()
        } else {
            vec![Segment::muted(&right)]
        },
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let framed = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let inner = match beside {
        Some(_) => inset_rows(framed, GITHUB_PADDING),
        None => framed,
    };
    let (y, rows) = (i32::from(inner.y), i32::from(inner.height));
    let months = rows > WEEKDAYS;
    let grid_y = y + i32::from(months);
    let x = match beside {
        Some(left) => {
            let stats = github_stats(state, calendar);
            draw_github_stats(out.buf, i32::from(inner.x), y, &stats, look);
            i32::from(inner.x) + left
        }
        None => i32::from(inner.x) + spare / 2,
    };
    let grid_x = x + WEEKDAY_COLUMNS;
    let grid = Rect::new(
        grid_x as u16,
        grid_y as u16,
        layout.width.max(0) as u16,
        (rows - i32::from(months)).clamp(0, WEEKDAYS) as u16,
    );
    if months {
        for (offset, month) in month_marks(calendar, &layout) {
            text(out.buf, grid_x + offset, y, month, &look.faint, Some(inner));
        }
    }
    for (row, label) in WEEKDAY_LABELS {
        if row < i32::from(grid.height) {
            text(out.buf, x, grid_y + row, label, &look.faint, Some(inner));
        }
    }
    contribution_grid(out.buf, out.hover, grid, calendar, &layout, look);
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
            "agents" => glance_size(state, &self.tools),
            "tokens" => BoxSize {
                min_rows: 6,
                min_columns: 30,
                rows: Rows::Grow,
                max_rows: None,
                weight: None,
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
            "agents" => draw_glance(out, rect, number, state, &self.tools, look),
            "tokens" => draw_token_chart(
                out,
                rect,
                number,
                "tokens",
                state,
                look,
                ChartStyle::RESTYLED,
            ),
            "github" => draw_github(out, rect, number, state, look),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Github, fixture_state};
    use crate::view::testing::{App, column_of};

    fn screen_of(state: State, columns: u16, rows: u16) -> String {
        App::open(state, columns, rows).text()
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
    fn the_agents_and_tokens_row_takes_every_row_the_mac_and_github_leave() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let top = position(&lines, 0, |line| line.contains("³tokens"));
        let bottom = position(&lines, top + 1, |line| line.contains('╰'));
        assert_eq!((top, bottom), (12, 28));
        assert_eq!(github_rows(&lines), (29, 38));
    }

    /// The column the tokens box's text starts on: past its left border and one space.
    fn tokens_text_column(lines: &[String]) -> u16 {
        let title = &lines[position(lines, 0, |line| line.contains("³tokens"))];
        let border = title
            .find("╮ ╭")
            .expect("the tokens box beside the agents box")
            + "╮ ".len();
        column_of(title, border) + 2
    }

    /// The window's columns and rows: the cells drawn in upper half blocks from its left edge.
    fn window_size(lines: &[String]) -> (usize, usize) {
        let rows: Vec<usize> = lines
            .iter()
            .map(|line| line.chars().skip(2).take_while(|&c| c == '▀').count())
            .filter(|&columns| columns > 0)
            .collect();
        (rows.iter().copied().max().unwrap_or(0), rows.len())
    }

    #[test]
    fn the_mac_meters_start_on_the_tokens_text_column_however_wide() {
        for (columns, rows) in [(120, 40), (154, 59), (200, 50)] {
            let lines = App::open(fixture_state(), columns, rows).screen();
            let cpu = lines
                .iter()
                .find(|line| line.contains(" cpu "))
                .expect("cpu");
            let label = column_of(cpu, cpu.find("cpu").expect("cpu"));
            assert_eq!(
                label,
                tokens_text_column(&lines),
                "at {columns} columns: {cpu}"
            );
        }
    }

    #[test]
    fn the_window_widens_to_the_meters_and_grows_taller_to_keep_its_shape() {
        let size = |columns, rows| window_size(&App::open(fixture_state(), columns, rows).screen());
        assert_eq!(size(120, 40), (58, 8));
        assert_eq!(size(154, 59), (75, 10));
        assert_eq!(size(200, 50), (98, 13));
    }

    /// The column of the last `■` on `line`, which ends in a border.
    fn last_square(line: &str) -> u16 {
        assert!(line.ends_with('│'), "{line}");
        column_of(line, line.rfind('■').expect("a square"))
    }

    fn github_rows(lines: &[String]) -> (usize, usize) {
        let top = position(lines, 0, |line| line.contains("┤⁴github├"));
        let bottom = position(lines, top + 1, |line| line.contains('╰'));
        (top, bottom)
    }

    #[test]
    fn a_github_box_too_narrow_for_its_stats_centres_its_grid() {
        let lines = App::open(fixture_state(), 130, 50).screen();
        let (top, _) = github_rows(&lines);
        let mon = &lines[top + 3];
        assert!(mon.contains("mon"), "{mon}");
        let label = column_of(mon, mon.find("mon").expect("mon"));
        let left = label - 2;
        let right = mon.chars().count() as u16 - 3 - last_square(mon);
        assert!(
            left.abs_diff(right) <= 1,
            "{left} columns left, {right} right: {mon}"
        );
    }

    #[test]
    fn a_wide_github_box_lists_its_stats_left_of_its_centred_grid_instead_of_in_its_title() {
        let lines = App::open(fixture_state(), 172, 50).screen();
        let (top, _) = github_rows(&lines);
        assert!(!lines[top].contains("this year"), "{}", lines[top]);
        let stats = [
            "932",
            "contributions this year",
            "",
            "2 days",
            "longest streak",
            "",
            "27 Dec",
            "busiest day",
        ];
        for (row, stat) in stats
            .iter()
            .enumerate()
            .filter(|(_, stat)| !stat.is_empty())
        {
            let line = &lines[top + 2 + row];
            let left = line.trim_start_matches(['│', ' ']);
            assert!(left.starts_with(stat), "{stat:?} on row {row}: {line}");
            assert_eq!(column_of(line, line.len() - left.len()), 3, "{line}");
        }
        let mon = &lines[top + 4];
        let label = column_of(mon, mon.find("mon").expect("mon"));
        assert!(label >= 3 + 23 + 3, "the grid clears the figures: {mon}");
        let right = mon.chars().count() as u16 - 3 - last_square(mon);
        assert!((label - 3).abs_diff(right) <= 1, "still centred: {mon}");
    }

    #[test]
    fn a_github_box_with_its_figures_beside_the_grid_keeps_a_blank_row_above_and_below() {
        let lines = App::open(fixture_state(), 172, 50).screen();
        let (top, bottom) = github_rows(&lines);
        let blank = |line: &str| line.trim_matches([' ', '│']).is_empty();
        assert!(blank(&lines[top + 1]), "{}", lines[top + 1]);
        assert!(blank(&lines[bottom - 1]), "{}", lines[bottom - 1]);
        assert_eq!(
            bottom - top - 1,
            10,
            "two padding rows, a month row, seven weekdays"
        );
    }

    #[test]
    fn a_wide_github_box_still_names_the_age_of_stale_contributions_in_its_title() {
        let mut state = fixture_state();
        state.github.at = state.now - 2.0 * 3_600_000.0;
        let lines = App::open(state, 172, 50).screen();
        let (top, _) = github_rows(&lines);
        assert!(lines[top].contains("┤updated 2h ago├"), "{}", lines[top]);
    }

    #[test]
    fn the_github_title_carries_the_years_stats() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let (top, _) = github_rows(&lines);
        let title = &lines[top];
        assert!(
            title.contains("┤932 this year · longest streak 2 · busiest 27 Dec├"),
            "{title}"
        );
        assert!(!lines.join("\n").contains("longest streak 2 days"));
    }

    #[test]
    fn the_github_box_names_the_months_above_and_the_weekdays_beside_its_squares() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let (top, bottom) = github_rows(&lines);
        assert_eq!(bottom - top - 1, 8, "a month row and a row per weekday");
        let months = &lines[top + 1];
        for month in ["Jan", "Jun", "Dec"] {
            assert!(months.contains(month), "{month} in {months}");
        }
        for (row, day) in [(3, "mon  ■"), (5, "wed  ■"), (7, "fri  ■")] {
            assert!(lines[top + row].contains(day), "{}", lines[top + row]);
        }
        assert!(
            lines[top + 2].contains(&"■ ".repeat(10)),
            "squares sit one column apart"
        );
    }

    #[test]
    fn a_wide_overview_fits_the_whole_year() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let (top, _) = github_rows(&lines);
        let sundays = lines[top + 3].matches('■').count();
        assert!(sundays >= 52, "{sundays} weeks shown");
    }

    #[test]
    fn the_tokens_legend_sits_in_the_title_and_the_chart_starts_on_the_first_row() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let top = position(&lines, 0, |line| line.contains("³tokens · per day"));
        assert!(lines[top].contains("┤● Claude  ● Codex├"), "{}", lines[top]);
        let first = lines[top + 1].split('│').nth(3).unwrap_or("");
        assert!(first.starts_with(" 5.0M   · · "), "{first}");
    }

    #[test]
    fn the_tokens_dates_end_with_today_against_the_right_edge() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let top = position(&lines, 0, |line| line.contains("³tokens · per day"));
        let bottom = position(&lines, top + 1, |line| line.contains('╰'));
        let dates = &lines[bottom - 1];
        assert!(dates.ends_with("today │"), "{dates}");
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
    fn hovering_a_contribution_square_shows_its_day_and_count() {
        let mut app = App::open(fixture_state(), 120, 40);
        let lines = app.screen();
        let grid_top = position(&lines, 0, |line| line.contains("■ ■ ■ "));
        assert!(grid_top > 0);
        let row = grid_top + 3;
        app.hover(last_square(&lines[row]), row as u16);
        assert!(shows_a_day_tip(&app.text()), "{}", app.text());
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
