//! The worktrees box: git worktrees, the clutter first, then the biggest, each with how long since
//! its last commit and a dot when agents work in it.

use ratatui::layout::Rect;

use crate::collectors::worktrees::Worktree;
use crate::core::format::{disk_size, span_text};
use crate::state::{
    State, Use, agent_order, selected_agent, selected_worktree, server_order, uses, worktree_of,
    worktree_order,
};
use crate::ui::draw::paint;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::Surface;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame};
use crate::view::palette::{
    DIM, FAINT, Inks, MUTED, PANEL, RAISED, TEAL, TEXT, WHITE, ink, tool_color,
};

pub(super) const MIN_ROWS: i32 = 3;
pub(super) const MAX_ROWS: i32 = 12;
const MARKER_COLUMNS: i32 = 2;
const GAP_COLUMNS: i32 = 2;
const UNMEASURED: &str = "…";
const GONE: &str = "gone";
/// One agent works in it; more than one fills the dot.
const ONE_AGENT: &str = "○";
const AGENTS: &str = "●";
const USE_COLUMNS: i32 = 1;

/// The box's height for `worktrees` rows: one per worktree inside the border, within its bounds.
pub(super) fn worktrees_rows(worktrees: usize) -> i32 {
    (worktrees as i32 + 2).clamp(MIN_ROWS, MAX_ROWS)
}

fn size_of(worktree: &Worktree) -> String {
    match worktree.size_bytes {
        _ if worktree.missing => String::new(),
        Some(bytes) => disk_size(bytes),
        None => UNMEASURED.to_string(),
    }
}

/// The repo and the branch, or the folder's name on a detached head.
fn name_parts(worktree: &Worktree) -> (String, String) {
    let branch = worktree.branch.clone().unwrap_or_else(|| {
        std::path::Path::new(&worktree.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    (
        format!("{}/", printable(&worktree.repo)),
        printable(&branch).into_owned(),
    )
}

/// Only the largest unit: `9h`, `6d`; `gone` for a missing folder.
fn age_of(worktree: &Worktree, now: f64) -> String {
    if worktree.missing {
        return GONE.to_string();
    }
    let Some(commit) = &worktree.last_commit else {
        return String::new();
    };
    let span = span_text(now - commit.at_ms, false);
    let end = span
        .find(|c: char| c.is_ascii_alphabetic())
        .map_or(span.len(), |at| at + 1);
    span[..end].to_string()
}

/// A dot in the first agent's colour: hollow for one agent, filled for more.
fn use_mark(used: &[Use]) -> Option<(&'static str, u32)> {
    let mut agents = used.iter().filter_map(|found| match found {
        Use::Agent { tool, .. } => Some(*tool),
        Use::Server { .. } => None,
    });
    let first = agents.next()?;
    let glyph = if agents.next().is_some() {
        AGENTS
    } else {
        ONE_AGENT
    };
    Some((glyph, tool_color(first)))
}

struct Row<'a> {
    worktree: &'a Worktree,
    size: String,
    name: (String, String),
    age: String,
    mark: Option<(&'static str, u32)>,
}

/// How wide the name is and, when every name fits beside it, where the size ends; the age and
/// dot sit at the right.
struct Columns {
    name: i32,
    size_end: Option<i32>,
    age_end: i32,
}

fn layout(rows: &[Row], width: i32) -> Columns {
    let widest = |cell: &dyn Fn(&Row) -> String| {
        rows.iter()
            .map(|row| i32::from(width_of(&cell(row))))
            .max()
            .unwrap_or(0)
    };
    let name = widest(&|row| format!("{}{}", row.name.0, row.name.1));
    let size = widest(&|row| row.size.clone());
    let age = widest(&|row| row.age.clone());
    let age_end = width - USE_COLUMNS - 1;
    let before_age = age_end - age - GAP_COLUMNS;
    let with_size = before_age - size - GAP_COLUMNS - MARKER_COLUMNS >= name;
    let (name_end, size_end) = if with_size && size > 0 {
        (before_age - size - GAP_COLUMNS, Some(before_age))
    } else {
        (before_age, None)
    };
    Columns {
        name: (name_end - MARKER_COLUMNS).clamp(0, name.max(0)),
        size_end,
        age_end,
    }
}

fn draw_row(out: &mut Surface, inner: Rect, y: i32, row: &Row, picked: bool, columns: &Columns) {
    let background = if picked { RAISED } else { PANEL };
    if picked {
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
    if picked {
        text(out.buf, x, y, "▸", &pen(WHITE, true), clip);
    }
    let missing = row.worktree.missing;
    let (repo, branch) = &row.name;
    let repo_shown = truncate(repo, columns.name);
    let after = text(
        out.buf,
        x + MARKER_COLUMNS,
        y,
        &repo_shown,
        &pen(FAINT, false),
        clip,
    );
    let room = columns.name - i32::from(width_of(&repo_shown));
    let branch_color = match (missing, picked) {
        (true, _) => DIM,
        (false, true) => WHITE,
        (false, false) => TEXT,
    };
    let branch = truncate(branch, room.max(0));
    text(out.buf, after, y, &branch, &pen(branch_color, picked), clip);
    if let Some(end) = columns.size_end {
        let at = end - i32::from(width_of(&row.size));
        text(out.buf, x + at, y, &row.size, &pen(MUTED, false), clip);
    }
    let age_color = if missing { DIM } else { MUTED };
    let age_x = columns.age_end - i32::from(width_of(&row.age));
    text(
        out.buf,
        x + age_x,
        y,
        &row.age,
        &pen(age_color, false),
        clip,
    );
    if let Some((glyph, color)) = row.mark {
        let mark_x = x + columns.age_end + 1;
        text(out.buf, mark_x, y, glyph, &pen(color, false), clip);
    }
}

/// The first worktree shown: the top, or far enough down that the picked one fits.
fn scroll(picked: Option<usize>, rows: usize) -> usize {
    picked.map_or(0, |at| (at + 1).saturating_sub(rows))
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

/// The selected worktree, or the one the selected session works in.
fn picked(state: &State) -> Option<&Worktree> {
    selected_worktree(state).or_else(|| {
        let session = selected_agent(state)?;
        worktree_of(state, &session.cwd)
    })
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
            name: name_parts(worktree),
            age: age_of(worktree, state.now),
            mark: use_mark(&uses(state, worktree)),
        })
        .collect();
    let chosen = picked(state);
    let picked_at = worktrees
        .iter()
        .position(|worktree| chosen.is_some_and(|chosen| std::ptr::eq(*worktree, chosen)));
    let before = agent_order(state).len() + server_order(state).len();
    let height = usize::from(inner.height);
    let first = scroll(picked_at, height);
    let visible = &rows[first..(first + height).min(rows.len())];
    let columns = layout(visible, i32::from(inner.width));
    for (offset, row) in visible.iter().enumerate() {
        let y = i32::from(inner.y) + offset as i32;
        let is_picked = picked_at == Some(first + offset);
        draw_row(out, inner, y, row, is_picked, &columns);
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
    use crate::state::{Selected, fixture_state};
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{
        FOUR, SIX, drawn, find, lines, with_agents, with_worktrees,
    };
    use crate::view::palette::{CLAY, inks};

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

    fn row_text(buf: &Buffer, needle: &str) -> String {
        let y = find(buf, needle).unwrap_or_else(|| panic!("{needle}")).1;
        lines(buf)[usize::from(y)].clone()
    }

    fn four() -> State {
        let mut state = with_worktrees(with_agents(SIX), FOUR);
        state.agents.selected = Some(Selected::Session("claude:a1".to_string()));
        state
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
    fn a_row_reads_repo_branch_and_age() {
        let buf = worktrees_box(&four(), 38, 6);
        assert_eq!(fg(&buf, "hometop/"), Some(FAINT));
        assert_eq!(fg(&buf, "feat/agents-tab"), Some(TEXT));
        let row = row_text(&buf, "feat/agents-tab");
        assert!(row.trim_end_matches(['│', ' ']).ends_with("9h"), "{row}");
        let row = row_text(&buf, "chore/v5");
        assert!(row.contains(" 6d"), "{row}");
    }

    #[test]
    fn missing_comes_first_then_the_biggest() {
        let buf = worktrees_box(&four(), 70, 6);
        let row = |needle: &str| find(&buf, needle).expect(needle).1;
        assert!(row("fix/images") < row("feat/agents-tab"));
        assert!(row("feat/agents-tab") < row("fix/dns"));
        assert!(row("fix/dns") < row("chore/v5"));
        assert_eq!(fg(&buf, "fix/images"), Some(DIM));
        assert_eq!(fg(&buf, "gone"), Some(DIM));
    }

    #[test]
    fn a_wide_box_shows_sizes_and_a_narrow_one_leaves_them_out() {
        let wide = lines(&worktrees_box(&four(), 70, 6)).join("\n");
        assert!(wide.contains("19 GB") && wide.contains("684 MB"), "{wide}");
        let narrow = lines(&worktrees_box(&four(), 30, 6)).join("\n");
        assert!(!narrow.contains("GB"), "{narrow}");
        assert!(narrow.contains(" 9h"), "{narrow}");
    }

    #[test]
    fn an_unmeasured_size_shows_an_ellipsis() {
        let mut state = four();
        state.worktrees[0].size_bytes = None;
        let buf = worktrees_box(&state, 70, 6);
        assert!(row_text(&buf, "feat/agents-tab").contains('…'));
    }

    #[test]
    fn an_agent_inside_dots_the_row_in_its_colour() {
        let buf = worktrees_box(&four(), 38, 6);
        assert_eq!(fg(&buf, ONE_AGENT), Some(CLAY));
        assert!(row_text(&buf, ONE_AGENT).contains("fix/dns"));
        let mut state = four();
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.sessions[0].cwd = "/Users/octo/work/infra/modules".to_string();
        let buf = worktrees_box(&state, 38, 6);
        assert!(row_text(&buf, AGENTS).contains("fix/dns"));
    }

    #[test]
    fn the_picked_sessions_worktree_is_raised_and_marked() {
        let mut state = four();
        state.agents.selected = Some(Selected::Session("claude:e5".to_string()));
        let buf = worktrees_box(&state, 38, 6);
        let (x, y) = find(&buf, "fix/dns").expect("the row");
        assert!(lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(RAISED));
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(WHITE));
    }

    #[test]
    fn the_selected_worktree_is_raised_and_marked() {
        let mut state = four();
        state.agents.selected = Some(Selected::Worktree {
            path: "/Users/octo/.worktrees/referenta/chore-v5".into(),
        });
        let buf = worktrees_box(&state, 38, 6);
        let (x, y) = find(&buf, "chore/v5").expect("the row");
        assert!(lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(RAISED));
    }

    #[test]
    fn clicking_a_worktree_selects_it() {
        let mut state = four();
        state.tab = 2;
        let mut app = crate::view::testing::App::open(state, 120, 40);
        let (x, y) = app.find("chore/v5").expect("the row");
        app.click(x, y);
        assert_eq!(
            app.state.agents.selected,
            Some(Selected::Worktree {
                path: "/Users/octo/.worktrees/referenta/chore-v5".into()
            })
        );
        let text = app.text();
        assert!(
            text.contains("worktree      ~/.worktrees/referenta/chore-v5"),
            "{text}"
        );
    }
}
