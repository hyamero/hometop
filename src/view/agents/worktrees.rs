//! The worktrees box: linked git worktrees, the clutter first, then the biggest.

use ratatui::layout::Rect;

use crate::collectors::worktrees::Worktree;
use crate::core::format::{disk_size, span_text};
use crate::state::{
    State, Use, agent_order, selected_worktree, server_order, uses, worktree_order,
};
use crate::ui::draw::paint;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::Surface;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame};
use crate::view::palette::{
    AMBER, DIM, GREEN, Inks, MUTED, PANEL, RAISED, TEAL, TEXT, WHITE, ink, tool_color,
};

pub(super) const MIN_ROWS: i32 = 3;
pub(super) const MAX_ROWS: i32 = 8;
const MARKER_COLUMNS: i32 = 2;
const GAP_COLUMNS: i32 = 2;
const MAX_NAME_COLUMNS: i32 = 32;
const MIN_NAME_COLUMNS: i32 = 12;
const UNMEASURED: &str = "…";
/// No dot must not read as clean when the changes could not be read.
const CHANGES_UNKNOWN: &str = "?";

/// The box's height for `worktrees` rows: one per worktree inside the border, within its bounds.
pub(super) fn worktrees_rows(worktrees: usize) -> i32 {
    (worktrees as i32 + 2).clamp(MIN_ROWS, MAX_ROWS)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Size,
    Name,
    Age,
    Marks,
}

const ORDER: [Column; 4] = [Column::Size, Column::Name, Column::Age, Column::Marks];
/// The marks say whether removing it is safe, so they outlast the age; the size stays.
const DROPPED: [Column; 3] = [Column::Age, Column::Marks, Column::Name];

pub(super) fn size_of(worktree: &Worktree) -> String {
    match worktree.size_bytes {
        _ if worktree.missing => "missing".to_string(),
        Some(bytes) => disk_size(bytes),
        None => UNMEASURED.to_string(),
    }
}

pub(super) fn name_of(worktree: &Worktree) -> String {
    let branch = worktree.branch.clone().unwrap_or_else(|| {
        std::path::Path::new(&worktree.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    printable(&format!("{}/{branch}", worktree.repo)).into_owned()
}

/// Only the largest unit: `9h`, `6d`.
fn age_of(worktree: &Worktree, now: f64) -> String {
    let Some(commit) = &worktree.last_commit else {
        return String::new();
    };
    let span = span_text(now - commit.at_ms, false);
    let end = span
        .find(|c: char| c.is_ascii_alphabetic())
        .map_or(span.len(), |at| at + 1);
    span[..end].to_string()
}

fn marks_of(worktree: &Worktree, used: &[Use]) -> Vec<(String, u32)> {
    if worktree.missing {
        return vec![("prune".to_string(), DIM)];
    }
    let mut marks = Vec::new();
    match worktree.changes {
        Some(0) => {}
        Some(_) => marks.push(("●".to_string(), AMBER)),
        None => marks.push((CHANGES_UNKNOWN.to_string(), DIM)),
    }
    if worktree.merged == Some(true) {
        marks.push(("merged".to_string(), GREEN));
    }
    if worktree.locked {
        marks.push(("locked".to_string(), DIM));
    }
    let mut tools = Vec::new();
    for found in used {
        match found {
            Use::Agent { tool, .. } if !tools.contains(tool) => {
                tools.push(*tool);
                marks.push((format!("○ {}", tool.as_str()), tool_color(*tool)));
            }
            Use::Agent { .. } => {}
            Use::Server { port } => marks.push((format!(":{port}"), DIM)),
        }
    }
    marks
}

fn marks_width(marks: &[(String, u32)]) -> i32 {
    let widths: i32 = marks
        .iter()
        .map(|(mark, _)| i32::from(width_of(mark)))
        .sum();
    widths + (marks.len() as i32 - 1).max(0)
}

struct Row<'a> {
    worktree: &'a Worktree,
    size: String,
    name: String,
    age: String,
    marks: Vec<(String, u32)>,
}

impl Row<'_> {
    fn width(&self, column: Column) -> i32 {
        match column {
            Column::Size => i32::from(width_of(&self.size)),
            Column::Name => i32::from(width_of(&self.name)).min(MAX_NAME_COLUMNS),
            Column::Age => i32::from(width_of(&self.age)),
            Column::Marks => marks_width(&self.marks),
        }
    }
}

/// Each shown column with its x offset and width. When short of room the name narrows first, to
/// `MIN_NAME_COLUMNS`, then columns drop right to left until the rest fit `width`.
fn layout(rows: &[Row], width: i32) -> Vec<(Column, i32, i32)> {
    let widest = |column: Column| rows.iter().map(|row| row.width(column)).max().unwrap_or(0);
    let mut shown: Vec<(Column, i32)> = ORDER
        .into_iter()
        .map(|column| (column, widest(column)))
        .filter(|&(_, columns)| columns > 0)
        .collect();
    let needed = |shown: &[(Column, i32)]| {
        let widths: i32 = shown.iter().map(|&(_, columns)| columns).sum();
        widths + GAP_COLUMNS * (shown.len() as i32 - 1).max(0)
    };
    let room = width - MARKER_COLUMNS;
    let excess = needed(&shown) - room;
    if let Some((_, name)) = shown.iter_mut().find(|(column, _)| *column == Column::Name) {
        *name = (*name - excess.max(0)).max(MIN_NAME_COLUMNS.min(*name));
    }
    for dropped in DROPPED {
        if needed(&shown) <= room || shown.len() == 1 {
            break;
        }
        shown.retain(|&(column, _)| column != dropped);
    }
    let mut at = MARKER_COLUMNS;
    shown
        .into_iter()
        .map(|(column, columns)| {
            let columns = columns.min((width - at).max(0));
            let placed = (column, at, columns);
            at += columns + GAP_COLUMNS;
            placed
        })
        .collect()
}

fn draw_row(
    out: &mut Surface,
    inner: Rect,
    y: i32,
    row: &Row,
    selected: bool,
    columns: &[(Column, i32, i32)],
) {
    let background = if selected { RAISED } else { PANEL };
    if selected {
        let band = Rect::new(inner.x.saturating_sub(1), y as u16, inner.width + 2, 1);
        paint(out.buf, band, &ink(TEXT, RAISED, false, false));
    }
    let clip = Some(Rect {
        y: y as u16,
        height: 1,
        ..inner
    });
    let x = i32::from(inner.x);
    let pen = |fg: u32, bold: bool| ink(fg, background, bold, false);
    if selected {
        text(out.buf, x, y, "▸", &pen(WHITE, true), clip);
    }
    let missing = row.worktree.missing;
    for &(column, at, width) in columns {
        let start = x + at;
        match column {
            Column::Size => {
                let pad = (width - i32::from(width_of(&row.size))).max(0);
                let color = if missing { DIM } else { WHITE };
                text(out.buf, start + pad, y, &row.size, &pen(color, false), clip);
            }
            Column::Name => {
                let color = if missing { DIM } else { WHITE };
                let shown = truncate(&row.name, width);
                text(out.buf, start, y, &shown, &pen(color, selected), clip);
            }
            Column::Age => {
                text(out.buf, start, y, &row.age, &pen(MUTED, false), clip);
            }
            Column::Marks => {
                let mut at = start;
                for (mark, color) in &row.marks {
                    at = text(out.buf, at, y, mark, &pen(*color, false), clip) + 1;
                }
            }
        }
    }
}

/// The first worktree shown: the top, or far enough down that the selected one fits.
fn scroll(selected: Option<usize>, rows: usize) -> usize {
    selected.map_or(0, |at| (at + 1).saturating_sub(rows))
}

fn title_right(worktrees: &[&Worktree]) -> Vec<Segment<'static>> {
    if worktrees.is_empty() {
        return Vec::new();
    }
    let measured: Vec<u64> = worktrees
        .iter()
        .filter(|worktree| !worktree.missing)
        .filter_map(|worktree| worktree.size_bytes)
        .collect();
    let mut count = worktrees.len().to_string();
    if !measured.is_empty() {
        count.push_str(&format!(" · {}", disk_size(measured.iter().sum())));
    }
    let mut right = vec![Segment::muted(count)];
    let missing = worktrees.iter().filter(|worktree| worktree.missing).count();
    if missing > 0 {
        right.push(Segment {
            text: format!(" · {missing} missing").into(),
            color: DIM,
        });
    }
    right
}

pub(super) fn draw_worktrees(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    look: &Inks,
) {
    let worktrees = worktree_order(state);
    let title = BoxTitle {
        number: Some(number),
        name: "worktrees",
        right: title_right(&worktrees),
        accent: Some(TEAL),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    if worktrees.is_empty() {
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, "no worktrees", &look.faint, Some(inner));
        return;
    }
    let rows: Vec<Row> = worktrees
        .iter()
        .map(|worktree| Row {
            worktree,
            size: size_of(worktree),
            name: name_of(worktree),
            age: age_of(worktree, state.now),
            marks: marks_of(worktree, &uses(state, worktree)),
        })
        .collect();
    let chosen = selected_worktree(state);
    let selected_at = worktrees
        .iter()
        .position(|worktree| chosen.is_some_and(|chosen| std::ptr::eq(*worktree, chosen)));
    let before = agent_order(state).len() + server_order(state).len();
    let height = usize::from(inner.height);
    let first = scroll(selected_at, height);
    let visible = &rows[first..(first + height).min(rows.len())];
    let columns = layout(visible, i32::from(inner.width));
    for (offset, row) in visible.iter().enumerate() {
        let y = i32::from(inner.y) + offset as i32;
        draw_row(
            out,
            inner,
            y,
            row,
            selected_at == Some(first + offset),
            &columns,
        );
        out.clicks.on_cells(
            i32::from(inner.x) - 1,
            y,
            i32::from(inner.width) + 2,
            1,
            Action::SelectAgent(before + first + offset),
        );
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::fixture_state;
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{
        FOUR, SIX, drawn, find, lines, with_agents, with_worktrees,
    };
    use crate::view::palette::{CLAY, FAINT, inks};

    fn worktrees_box(state: &State, columns: u16, rows: u16) -> Buffer {
        drawn(columns, rows, |out, rect| {
            draw_worktrees(out, rect, 4, state, inks())
        })
    }

    fn fg(buf: &Buffer, needle: &str) -> Option<u32> {
        let (x, y) =
            find(buf, needle).unwrap_or_else(|| panic!("{needle}\n{}", lines(buf).join("\n")));
        rgb_of(buf[(x, y)].fg)
    }

    fn four() -> State {
        with_worktrees(with_agents(SIX), FOUR)
    }

    #[test]
    fn an_empty_box_says_so() {
        let buf = worktrees_box(&fixture_state(), 50, 3);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("⁴worktrees"), "{screen}");
        assert_eq!(fg(&buf, "no worktrees"), Some(FAINT));
    }

    #[test]
    fn the_title_sums_measured_sizes() {
        let buf = worktrees_box(&four(), 70, 6);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("4 · 20 GB · 1 missing"), "{screen}");
        assert_eq!(fg(&buf, "· 1 missing"), Some(DIM));
    }

    #[test]
    fn missing_comes_first_then_the_biggest() {
        let buf = worktrees_box(&four(), 70, 6);
        let row = |needle: &str| find(&buf, needle).expect(needle).1;
        assert!(row("referenta/fix/images") < row("19 GB"));
        assert!(row("19 GB") < row("684 MB"));
        assert!(row("684 MB") < row("181 MB"));
        assert_eq!(fg(&buf, "missing"), Some(DIM));
        assert_eq!(fg(&buf, "prune"), Some(DIM));
    }

    #[test]
    fn an_unmeasured_size_shows_an_ellipsis() {
        let mut state = four();
        state.worktrees[0].size_bytes = None;
        let buf = worktrees_box(&state, 70, 6);
        let y = find(&buf, "hometop/feat/agents-tab").expect("the row").1;
        assert!(lines(&buf)[usize::from(y)].contains('…'));
    }

    #[test]
    fn a_dirty_worktree_shows_an_amber_dot() {
        let buf = worktrees_box(&four(), 70, 6);
        assert_eq!(fg(&buf, "●"), Some(AMBER));
        let y = find(&buf, "●").expect("the dot").1;
        assert!(lines(&buf)[usize::from(y)].contains("platform/fix/dns"));
    }

    #[test]
    fn unknown_changes_do_not_read_as_clean() {
        let mut state = four();
        let rust = state
            .worktrees
            .iter_mut()
            .find(|w| w.repo == "hometop")
            .unwrap();
        rust.changes = None;
        let buf = worktrees_box(&state, 70, 6);
        let y = find(&buf, "hometop/feat/agents-tab").expect("the row").1;
        let row = &lines(&buf)[usize::from(y)];
        assert!(row.contains(" ?"), "{row}");
        let x = crate::view::testing::column_of(row, row.rfind('?').unwrap());
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(DIM));
    }

    #[test]
    fn merged_and_age_are_shown() {
        let buf = worktrees_box(&four(), 70, 6);
        assert_eq!(fg(&buf, "merged"), Some(GREEN));
        let y = find(&buf, "hometop/feat/agents-tab").expect("the row").1;
        assert!(
            lines(&buf)[usize::from(y)].contains(" 9h"),
            "{}",
            lines(&buf)[usize::from(y)]
        );
        let y = find(&buf, "referenta/chore/v5").expect("the row").1;
        assert!(lines(&buf)[usize::from(y)].contains(" 6d"));
    }

    #[test]
    fn an_agent_inside_marks_the_row() {
        let buf = worktrees_box(&four(), 70, 6);
        assert_eq!(fg(&buf, "○ claude"), Some(CLAY));
        let y = find(&buf, "○ claude").expect("the mark").1;
        assert!(lines(&buf)[usize::from(y)].contains("platform/fix/dns"));
    }

    #[test]
    fn a_server_inside_marks_the_row() {
        let mut state = four();
        state.worktrees[2].path = "/Users/octo/Documents/Projects/personal/blog".into();
        state.worktrees[2].real_path = state.worktrees[2].path.clone();
        let buf = worktrees_box(&state, 70, 6);
        let y = find(&buf, ":3000").expect("the mark").1;
        assert!(lines(&buf)[usize::from(y)].contains("referenta/chore/v5"));
        assert_eq!(fg(&buf, ":3000"), Some(DIM));
    }

    #[test]
    fn a_half_width_box_shrinks_names_before_dropping_marks() {
        let buf = worktrees_box(&four(), 39, 6);
        let screen = lines(&buf).join("\n");
        for kept in ["19 GB", "●", "merged", "○ claude", "hometop/"] {
            assert!(screen.contains(kept), "{kept}\n{screen}");
        }
    }

    #[test]
    fn columns_fit_the_rows_on_screen() {
        let buf = worktrees_box(&four(), 38, 4);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("prune"), "{screen}");
        assert!(screen.contains(" 9h"), "{screen}");
    }

    #[test]
    fn the_selected_worktree_is_raised_and_marked() {
        let mut state = four();
        state.agents.selected = Some(crate::state::Selected::Worktree {
            path: "/Users/octo/work/infra".into(),
        });
        let buf = worktrees_box(&state, 70, 6);
        let (x, y) = find(&buf, "684 MB").expect("the row");
        assert!(lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(crate::view::palette::RAISED));
    }

    #[test]
    fn clicking_a_worktree_selects_it() {
        let mut state = four();
        state.tab = 2;
        let mut app = crate::view::testing::App::open(state, 120, 40);
        let (x, y) = app.find("684 MB").expect("the row");
        app.click(x, y);
        assert_eq!(
            app.state.agents.selected,
            Some(crate::state::Selected::Worktree {
                path: "/Users/octo/work/infra".into()
            })
        );
        assert!(app.text().contains("²worktree"), "{}", app.text());
    }

    #[test]
    fn narrow_rows_drop_marks_before_size() {
        let buf = worktrees_box(&four(), 30, 6);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("19 GB"), "{screen}");
        assert!(
            !screen.contains("merged") && !screen.contains('●'),
            "{screen}"
        );
    }
}
