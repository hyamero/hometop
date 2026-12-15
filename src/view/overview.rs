//! The Overview tab's boxes: mac, agents, tokens and github.

use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::github::calendar_stats;
use crate::core::format::age_text;
use crate::core::greeting::display_name;
use crate::core::num::{grouped, js_number_string};
use crate::core::time::{day_offset, local_day, short_day};
use crate::core::types::ToolId;
use crate::state::{Calendar, State, hidden_boxes, visible_tools};
use crate::tabs::WALLPAPER_BOX;
use crate::ui::draw::Ink;
use crate::ui::layout::{Dir, split};
use crate::ui::text::{text, width_of};
use crate::view::agents::glance::{draw_glance, glance_size};
use crate::view::ai::draw_token_chart;
use crate::view::banner::{BANNER_ROWS, draw_banner};
use crate::view::boxes::{BoxSize, BoxViews, GAP, Rows, Surface};
use crate::view::chart::ChartStyle;
use crate::view::frame::{BoxTitle, Segment};
use crate::view::machine::{
    MACHINE_ROWS_LEAST, draw_machine_rows, machine_row_count, machine_title,
};
use crate::view::palette::{BORDER, CONTRIBUTION_GREENS, GREEN, Inks, PANEL, WHITE, color_ink};
use crate::view::wallpaper::{WINDOW_COLUMNS, wants_wallpaper, window_rows};
use crate::view::widgets::{contribution_grid, grid_layout, month_marks};

const BANNER_BESIDE_COLUMNS: i32 = 96;
const FRAME_COLUMNS: i32 = 1;
const TEXT_INDENT: i32 = 1;
const WINDOW_GAP: i32 = 2;
const METERS_BESIDE_WINDOW: i32 = 40;
/// The blank row between a window above the meters and the meters.
const WINDOW_GAP_ROWS: i32 = 1;
/// The shortest window worth drawing above the meters; with fewer rows the meters keep the box.
const WINDOW_ROWS_LEAST: i32 = 4;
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

/// Whether the wallpaper's window goes above the meters, across a mac box too narrow to hold it
/// beside them.
fn window_above(state: &State, columns: i32) -> bool {
    wants_wallpaper(state)
        && !hidden_boxes(state).contains(WALLPAPER_BOX)
        && !window_beside(state, columns)
}

fn mac_size(state: &State, columns: i32) -> BoxSize {
    let rows = machine_row_count(state);
    let beside = if window_beside(state, columns) {
        window_rows(window_columns(columns))
    } else if window_above(state, columns) {
        window_rows(columns - 2 * FRAME_COLUMNS) + WINDOW_GAP_ROWS
    } else if banner_beside(state, columns - 4) {
        BANNER_ROWS
    } else {
        0
    };
    let tallest = if window_above(state, columns) {
        rows + beside
    } else {
        rows.max(beside)
    };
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
        name: state.os_name,
        right: right.as_deref().map(Segment::muted).into_iter().collect(),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = out.frame(rect, &title, look).rect;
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
    let room = i32::from(inner.height) - machine_row_count(state) - WINDOW_GAP_ROWS;
    if window_above(state, columns) && room >= WINDOW_ROWS_LEAST {
        let width = rect.width.saturating_sub(2 * FRAME_COLUMNS as u16);
        let rows = room.min(window_rows(i32::from(width))) as u16;
        let window = Rect::new(rect.x + FRAME_COLUMNS as u16, inner.y, width, rows);
        out.window = Some(window);
        let below = window.bottom() + WINDOW_GAP_ROWS as u16;
        let meters = Rect::new(
            inner.x,
            below,
            inner.width,
            inner.bottom().saturating_sub(below),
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

fn github_inner(inner: Rect) -> Rect {
    Rect {
        x: inner.x + GITHUB_PADDING,
        width: inner.width.saturating_sub(2 * GITHUB_PADDING),
        ..inner
    }
}

fn github_rows(state: &State) -> i32 {
    match state.github.calendar {
        Some(_) => FRAME_ROWS + 1 + WEEKDAYS,
        None => 3,
    }
}

const WEEKDAYS: i32 = 7;
/// The squares and figures sit a column further in than other boxes' text, and the box takes a
/// blank row under them when the tab has one to spare.
const GITHUB_PADDING: u16 = 1;
const WEEKDAY_COLUMNS: i32 = 5;
const WEEKDAY_LABELS: [(i32, &str); 3] = [(1, "mon"), (3, "wed"), (5, "fri")];
/// The columns a figure's label takes before the values, which share a right edge after it.
const FIGURE_LABEL_COLUMNS: i32 = 12;
/// The columns between the figures and the line that sets them apart from the grid.
const FIGURES_GAP: i32 = 2;
/// The divider and the blank column after it.
const DIVIDER_COLUMNS: i32 = 2;
/// The fewest weeks the grid keeps beside the figures: half a year.
const WEEKS_BESIDE_LEAST: i32 = 26;
const LEGEND_ROW: i32 = 7;

/// A figure in the column left of the grid: what it counts, its value, and a note after it.
struct Figure {
    label: &'static str,
    value: String,
    note: Option<(String, Ink)>,
}

/// The column the figures' values end on, counted from their labels.
fn value_end(figures: &[Option<Figure>]) -> i32 {
    let widest = figures
        .iter()
        .flatten()
        .map(|figure| i32::from(width_of(&figure.value)))
        .max()
        .unwrap_or(0);
    FIGURE_LABEL_COLUMNS + widest
}

fn note_width(figure: &Figure) -> i32 {
    figure
        .note
        .as_ref()
        .map_or(0, |(note, _)| 1 + i32::from(width_of(note)))
}

fn day_counts(calendar: &Calendar) -> HashMap<&str, f64> {
    calendar
        .days
        .iter()
        .map(|day| (day.date.as_str(), day.count))
        .collect()
}

/// The contributions in the `days` days that end `back` days before `today`.
fn contributions_in(counts: &HashMap<&str, f64>, today: &str, back: i64, days: i64) -> f64 {
    (back..back + days)
        .map(|offset| {
            let day = day_offset(today, -offset);
            counts.get(day.as_str()).copied().unwrap_or(0.0)
        })
        .sum()
}

/// This week's change on the week before, as a percentage, when there was a week before to
/// compare with and the count moved.
fn week_change(this_week: f64, last_week: f64, look: &Inks) -> Option<(String, Ink)> {
    if last_week <= 0.0 || this_week == last_week {
        return None;
    }
    let change = ((this_week - last_week) / last_week * 100.0).round().abs();
    Some(if this_week > last_week {
        (format!("↑{change}%"), look.green)
    } else {
        (format!("↓{change}%"), look.faint)
    })
}

fn days_figure(label: &'static str, days: u32, look: &Inks) -> Figure {
    let unit = if days == 1 { "day" } else { "days" };
    Figure {
        label,
        value: days.to_string(),
        note: Some((unit.to_string(), look.faint)),
    }
}

/// The rows of figures down the left of the box; `None` leaves a blank row between groups.
fn github_figures(state: &State, calendar: &Calendar, look: &Inks) -> Vec<Option<Figure>> {
    let today = local_day(state.now);
    let counts = day_counts(calendar);
    let this_week = contributions_in(&counts, &today, 0, 7);
    let last_week = contributions_in(&counts, &today, 7, 7);
    let stats = calendar_stats(calendar, &today);
    let busiest = stats.busiest.map(|busiest| Figure {
        label: "busiest",
        value: locale_count(busiest.count),
        note: Some((short_day(&busiest.date), look.faint)),
    });
    vec![
        Some(Figure {
            label: "today",
            value: locale_count(counts.get(today.as_str()).copied().unwrap_or(0.0)),
            note: None,
        }),
        Some(Figure {
            label: "7 days",
            value: locale_count(this_week),
            note: week_change(this_week, last_week, look),
        }),
        None,
        Some(days_figure("streak", stats.current, look)),
        Some(days_figure("longest", stats.longest, look)),
        busiest,
    ]
}

const LEGEND_LESS: &str = "less ";
const LEGEND_MORE: &str = " more";

fn legend_width() -> i32 {
    let squares = CONTRIBUTION_GREENS.len() as i32 * 2 - 1;
    i32::from(width_of(LEGEND_LESS)) + squares + i32::from(width_of(LEGEND_MORE))
}

fn figures_width(figures: &[Option<Figure>]) -> i32 {
    let end = value_end(figures);
    figures
        .iter()
        .flatten()
        .map(|figure| end + note_width(figure))
        .chain([legend_width()])
        .max()
        .unwrap_or(0)
}

/// The figures, their values right-aligned on one column, and the shades key on the last row.
fn draw_github_figures(buf: &mut Buffer, x: i32, y: i32, figures: &[Option<Figure>], look: &Inks) {
    let value_end = x + value_end(figures);
    for (row, figure) in figures.iter().enumerate() {
        let Some(figure) = figure else {
            continue;
        };
        let row = y + row as i32;
        text(buf, x, row, figure.label, &look.muted, None);
        let after = value_end - i32::from(width_of(&figure.value));
        let after = text(buf, after, row, &figure.value, &look.bold, None);
        if let Some((note, ink)) = &figure.note {
            text(buf, after + 1, row, note, ink, None);
        }
    }
    let row = y + LEGEND_ROW;
    let mut cursor = text(buf, x, row, LEGEND_LESS, &look.faint, None);
    for (index, green) in CONTRIBUTION_GREENS.into_iter().enumerate() {
        if index > 0 {
            cursor += 1;
        }
        cursor = text(buf, cursor, row, "■", &color_ink(green), None);
    }
    text(buf, cursor, row, LEGEND_MORE, &look.faint, None);
}

/// The year's figures as title pieces, when the box has no room for them beside its grid.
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

/// The columns the figures and their divider take, counted from the box's inside, when the grid
/// beside them still shows half a year; `None` keeps the figures in the title.
fn figures_beside(figures: &[Option<Figure>], calendar: &Calendar, columns: i32) -> Option<i32> {
    let taken = figures_width(figures) + FIGURES_GAP + DIVIDER_COLUMNS;
    let layout = grid_layout(calendar, columns - taken - WEEKDAY_COLUMNS);
    let enough = layout.shown >= WEEKS_BESIDE_LEAST.min(layout.week_count);
    enough.then_some(taken)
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
        let inner = out.frame(rect, &title, look).rect;
        let note = match github.error.as_deref().filter(|error| !error.is_empty()) {
            Some(error) => format!("GitHub unavailable: {error}"),
            None => "loading contributions…".to_string(),
        };
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, &note, &look.faint, Some(inner));
        return;
    };
    let inside = github_inner(out.inner(rect));
    let (columns, rows) = (i32::from(inside.width), i32::from(inside.height));
    let figures = github_figures(state, calendar, look);
    let beside = figures_beside(&figures, calendar, columns).filter(|_| rows > LEGEND_ROW);
    let age = github_age(state);
    let right = match beside {
        Some(_) => {
            let mut right = vec![
                Segment {
                    text: locale_count(calendar.total).into(),
                    color: WHITE,
                },
                Segment::muted(" this year"),
            ];
            right.extend(age.map(|age| Segment::muted(format!(" · {age}"))));
            right
        }
        None => {
            let mut parts = github_title(state, calendar);
            parts.extend(age);
            vec![Segment::muted(parts.join(" · "))]
        }
    };
    let title = BoxTitle {
        number: Some(number),
        name: "github",
        right,
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = github_inner(out.frame(rect, &title, look).rect);
    let (left, y) = (i32::from(inner.x), i32::from(inner.y));
    let taken = beside.unwrap_or(0);
    if beside.is_some() {
        draw_github_figures(out.buf, left, y, &figures, look);
        let divider = left + taken - DIVIDER_COLUMNS;
        let ink = color_ink(BORDER);
        for row in y..y + rows.min(1 + WEEKDAYS) {
            text(out.buf, divider, row, "│", &ink, None);
        }
    }
    let room = columns - taken - WEEKDAY_COLUMNS;
    let layout = grid_layout(calendar, room);
    let spare = (room - layout.width).max(0);
    let x = match beside {
        Some(_) => left + taken + spare,
        None => left + spare / 2,
    };
    let months = rows > WEEKDAYS;
    let grid_y = y + i32::from(months);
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
    let today = local_day(state.now);
    let stats = calendar_stats(calendar, &today);
    let mut marks = vec![(today.as_str(), "◂", color_ink(WHITE))];
    if let Some(busiest) = &stats.busiest {
        marks.push((busiest.date.as_str(), "★", look.amber));
    }
    contribution_grid(out.buf, out.hover, grid, calendar, &layout, &marks, look);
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
                let rows = github_rows(state);
                BoxSize {
                    min_rows: rows,
                    min_columns: 40,
                    rows: Rows::Fixed(rows),
                    max_rows: Some(rows + i32::from(GITHUB_PADDING)),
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

    /// The mac box spaces its banner and window itself.
    fn title_gap(&self, id: &str) -> bool {
        id != "mac"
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
    fn the_machine_box_is_named_after_the_os() {
        let mut state = fixture_state();
        state.os_name = "linux";
        let screen = screen_of(state, 120, 40);
        let title = screen
            .lines()
            .find(|line| line.contains('¹'))
            .expect("first box title");
        assert!(title.contains("¹linux├"), "{title}");
        assert!(!title.contains("mac"), "{title}");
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
        assert_eq!((top, bottom), (12, 26));
        assert_eq!(github_rows(&lines), (27, 38));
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

    #[test]
    fn a_mac_box_too_narrow_for_the_window_beside_its_meters_stacks_the_window_above_them() {
        let lines = App::open(fixture_state(), 100, 50).screen();
        let (columns, rows) = window_size(&lines);
        assert_eq!(columns, 96, "border to border");
        assert!(rows >= 4, "{rows} rows of window");
        let top = position(&lines, 0, |line| line.contains("┤¹mac├"));
        let window_row = |line: &String| line.chars().nth(2) == Some('▀');
        assert!(window_row(&lines[top + 1]), "{}", lines[top + 1]);
        let last = top + rows;
        assert!(window_row(&lines[last]) && !window_row(&lines[last + 1]));
        let cpu = position(&lines, top, |line| line.contains(" cpu "));
        assert_eq!(cpu, last + 2, "one blank row under the window");
        assert!(lines[cpu].starts_with(" │ cpu"), "{}", lines[cpu]);
    }

    #[test]
    fn a_short_narrow_mac_box_leaves_the_window_out_for_its_meters() {
        let lines = App::open(fixture_state(), 100, 40).screen();
        assert_eq!(window_size(&lines), (0, 0));
        assert!(lines.iter().any(|line| line.contains(" cpu ")));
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

    /// The part of `line` left of the github box's divider, past its border and padding.
    fn figures_of(line: &str) -> &str {
        line.split('│').nth(1).map_or("", |figures| figures.trim())
    }

    #[test]
    fn a_github_box_too_narrow_for_half_a_year_beside_its_figures_centres_its_grid() {
        let lines = App::open(fixture_state(), 80, 40).screen();
        let (top, _) = github_rows(&lines);
        let title = &lines[top];
        assert!(
            title.contains("┤932 this year · longest streak 2 · busiest 27 Dec├"),
            "{title}"
        );
        let mon = &lines[top + 3];
        assert!(!mon.contains("today"), "{mon}");
        let label = column_of(mon, mon.find("mon").expect("mon"));
        let left = label - 2;
        let right = mon.chars().count() as u16 - 3 - last_square(mon);
        assert!(
            left.abs_diff(right) <= 1,
            "{left} columns left, {right} right: {mon}"
        );
    }

    #[test]
    fn the_github_box_lists_its_figures_left_of_a_divider() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let (top, bottom) = github_rows(&lines);
        assert_eq!(
            bottom - top - 1,
            10,
            "a blank row, a month row, a row per weekday and a blank row"
        );
        assert!(lines[top].contains("┤932 this year├"), "{}", lines[top]);
        let content = top + 2..bottom - 1;
        let figures: Vec<&str> = content.clone().map(|row| figures_of(&lines[row])).collect();
        assert_eq!(
            figures,
            [
                "today        1",
                "7 days      26 ↑73%",
                "",
                "streak       2 days",
                "longest      2 days",
                "busiest      8 27 Dec",
                "",
                "less ■ ■ ■ ■ ■ more",
            ]
        );
        for line in &lines[content] {
            assert_eq!(line.matches('│').count(), 3, "{line}");
        }
        for line in [&lines[top + 1], &lines[bottom - 1]] {
            assert_eq!(line.matches('│').count(), 2, "{line}");
        }
    }

    #[test]
    fn a_wide_github_box_sets_its_grid_a_column_in_from_the_right_edge() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let (top, _) = github_rows(&lines);
        let mon = &lines[top + 4];
        let right = mon.chars().count() as u16 - 3 - last_square(mon);
        assert_eq!(right, GITHUB_PADDING, "{mon}");
        let label = column_of(mon, mon.find("mon").expect("mon"));
        assert_eq!(
            column_of(mon, mon.find("■").expect("■")),
            label + 5,
            "{mon}"
        );
    }

    #[test]
    fn the_github_grid_points_at_today() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let (top, _) = github_rows(&lines);
        let wednesday = &lines[top + 6];
        assert!(wednesday.contains("■◂"), "{wednesday}");
        assert_eq!(lines.join("\n").matches('◂').count(), 1);
    }

    #[test]
    fn a_wide_github_box_still_names_the_age_of_stale_contributions_in_its_title() {
        let mut state = fixture_state();
        state.github.at = state.now - 2.0 * 3_600_000.0;
        let lines = App::open(state, 172, 50).screen();
        let (top, _) = github_rows(&lines);
        assert!(
            lines[top].contains("┤932 this year · updated 2h ago├"),
            "{}",
            lines[top]
        );
    }

    #[test]
    fn the_github_box_names_the_months_above_and_the_weekdays_beside_its_squares() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let (top, _) = github_rows(&lines);
        let months = &lines[top + 2];
        for month in ["Jun", "Sep", "Nov"] {
            assert!(months.contains(month), "{month} in {months}");
        }
        for (row, day) in [(4, "mon  ■"), (6, "wed  ■"), (8, "fri  ■")] {
            assert!(lines[top + row].contains(day), "{}", lines[top + row]);
        }
        assert!(
            lines[top + 3].contains(&"■ ".repeat(4)),
            "squares sit one column apart"
        );
        assert!(
            lines[top + 3].contains("■  ■"),
            "months sit two columns apart"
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
    fn the_tokens_legend_sits_in_the_title_and_the_chart_starts_under_a_blank_row() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let top = position(&lines, 0, |line| line.contains("³tokens · per day"));
        assert!(lines[top].contains("┤● Claude  ● Codex├"), "{}", lines[top]);
        let blank = lines[top + 1].split('│').nth(3).unwrap_or("");
        assert_eq!(blank.trim(), "", "{}", lines[top + 1]);
        let first = lines[top + 2].split('│').nth(3).unwrap_or("");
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
