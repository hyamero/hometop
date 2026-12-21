//! The Overview's servers · worktrees box: the dev servers listening, then the git worktrees, each
//! a short table under its own header.

use ratatui::layout::Rect;

use crate::collectors::agents::model::{DevServer, LaunchedBy};
use crate::collectors::worktrees::Worktree;
use crate::core::format::{disk_size, span_text};
use crate::state::{State, Use, server_order, uses, worktree_order};
use crate::ui::draw::Ink;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::{BoxSize, Rows, Surface};
use crate::view::frame::{BoxTitle, Segment};
use crate::view::palette::{AMBER, DIM, FAINT, GREEN, Inks, MUTED, TEXT, color_ink, tool_color};

const FRAME_ROWS: i32 = 2;
const GAP_COLUMNS: i32 = 2;
/// A header and a row for each table, and the blank row between them.
const LEAST_INNER_ROWS: i32 = 4;
const PORTS_MOST: i32 = 12;
const PROGRAM_MOST: i32 = 16;
const BRANCH_MOST: i32 = 24;
const UNMEASURED: &str = "…";

pub fn workspace_size() -> BoxSize {
    BoxSize {
        min_rows: FRAME_ROWS + LEAST_INNER_ROWS,
        min_columns: 36,
        rows: Rows::Grow,
        max_rows: None,
        weight: None,
    }
}

#[derive(Clone, Copy)]
enum Width {
    /// As wide as its widest cell or header.
    Natural,
    /// As wide as its widest cell or header, up to this.
    AtMost(i32),
    /// The room the other columns leave.
    Rest,
}

/// A table column: its header, how wide it gets, and whether its cells hug its right edge.
struct Column {
    header: &'static str,
    width: Width,
    right: bool,
}

type Cell = (String, u32);

/// Each column's x offset and width in `width` columns.
fn place(columns: &[Column], rows: &[Vec<Cell>], width: i32) -> Vec<(i32, i32)> {
    let natural = |index: usize| {
        rows.iter()
            .map(|row| i32::from(width_of(&row[index].0)))
            .chain([i32::from(width_of(columns[index].header))])
            .max()
            .unwrap_or(0)
    };
    let widths: Vec<Option<i32>> = columns
        .iter()
        .enumerate()
        .map(|(index, column)| match column.width {
            Width::Natural => Some(natural(index)),
            Width::AtMost(most) => Some(natural(index).min(most)),
            Width::Rest => None,
        })
        .collect();
    let gaps = GAP_COLUMNS * (columns.len() as i32 - 1);
    let fixed: i32 = widths.iter().flatten().sum();
    let rest = (width - fixed - gaps).max(0);
    let mut x = 0;
    widths
        .iter()
        .map(|width| {
            let width = width.unwrap_or(rest);
            let at = x;
            x += width + GAP_COLUMNS;
            (at, width)
        })
        .collect()
}

/// Draws a header and as many of `rows` as `height - 1` rows hold, the last of them counting the
/// rest when some don't fit. Gives the rows it took.
fn draw_table(
    out: &mut Surface,
    area: Rect,
    columns: &[Column],
    rows: &[Vec<Cell>],
    look: &Inks,
) -> i32 {
    let height = i32::from(area.height);
    if height <= 0 {
        return 0;
    }
    let placed = place(columns, rows, i32::from(area.width));
    let (x, y) = (i32::from(area.x), i32::from(area.y));
    let cell =
        |out: &mut Surface, row_y: i32, spot: (i32, i32), right: bool, value: &str, ink: &Ink| {
            let (at, width) = spot;
            let shown = truncate(value, width);
            let pad = if right {
                width - i32::from(width_of(&shown))
            } else {
                0
            };
            let clip = Rect {
                y: row_y as u16,
                height: 1,
                ..area
            };
            text(out.buf, x + at + pad, row_y, &shown, ink, Some(clip));
        };
    for (column, &spot) in columns.iter().zip(&placed) {
        cell(out, y, spot, column.right, column.header, &look.faint);
    }
    let room = (height - 1).max(0) as usize;
    let shown = if rows.len() > room {
        room.saturating_sub(1)
    } else {
        rows.len()
    };
    for (offset, row) in rows.iter().take(shown).enumerate() {
        let row_y = y + 1 + offset as i32;
        for ((column, &spot), (value, color)) in columns.iter().zip(&placed).zip(row) {
            cell(out, row_y, spot, column.right, value, &color_ink(*color));
        }
    }
    let more = rows.len() - shown;
    if more > 0 && room > 0 {
        let row_y = y + 1 + shown as i32;
        text(
            out.buf,
            x,
            row_y,
            &format!("+{more} more"),
            &look.faint,
            Some(area),
        );
    }
    1 + (shown + usize::from(more > 0 && room > 0)) as i32
}

const SERVER_COLUMNS: [Column; 4] = [
    Column {
        header: "PORT",
        width: Width::AtMost(PORTS_MOST),
        right: false,
    },
    Column {
        header: "PROGRAM",
        width: Width::AtMost(PROGRAM_MOST),
        right: false,
    },
    Column {
        header: "AGENT",
        width: Width::Rest,
        right: false,
    },
    Column {
        header: "UP",
        width: Width::Natural,
        right: true,
    },
];

const WORKTREE_COLUMNS: [Column; 4] = [
    Column {
        header: "WORKTREE",
        width: Width::AtMost(BRANCH_MOST),
        right: false,
    },
    Column {
        header: "STATE",
        width: Width::Natural,
        right: false,
    },
    Column {
        header: "AGENTS",
        width: Width::Rest,
        right: false,
    },
    Column {
        header: "SIZE",
        width: Width::Natural,
        right: true,
    },
];

/// Who started a server: the project of the agent that launched it, or why none did.
fn launched_by(server: &DevServer, state: &State) -> Cell {
    match &server.launched_by {
        LaunchedBy::Agent { session, tool } => {
            let project = state
                .agents
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.sessions.iter().find(|found| &found.id == session))
                .map_or(server.project.as_str(), |found| found.project.as_str());
            (printable(project).into_owned(), tool_color(*tool))
        }
        LaunchedBy::AgentEnded { .. } => ("agent ended".to_string(), AMBER),
        LaunchedBy::Orphaned => {
            let color = if server.stale { AMBER } else { MUTED };
            ("no agent · orphaned".to_string(), color)
        }
        LaunchedBy::Terminal => ("terminal".to_string(), DIM),
        LaunchedBy::Docker => ("docker".to_string(), DIM),
        LaunchedBy::Wsl => ("wsl".to_string(), DIM),
    }
}

fn server_row(server: &DevServer, state: &State) -> Vec<Cell> {
    let ports: Vec<String> = server.ports.iter().map(|port| format!(":{port}")).collect();
    let name_color = if server.launched_by.is_forwarder() {
        MUTED
    } else {
        TEXT
    };
    vec![
        (ports.join(" "), TEXT),
        (printable(&server.name).into_owned(), name_color),
        launched_by(server, state),
        (span_text(state.now - server.start_ms, false), FAINT),
    ]
}

fn branch_of(worktree: &Worktree) -> String {
    let branch = worktree.branch.clone().unwrap_or_else(|| {
        std::path::Path::new(&worktree.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    printable(&branch).into_owned()
}

fn state_of(worktree: &Worktree) -> Cell {
    if worktree.missing {
        ("gone".to_string(), DIM)
    } else if worktree.changes.is_some_and(|changes| changes > 0) {
        ("dirty".to_string(), AMBER)
    } else if worktree.merged == Some(true) {
        ("merged".to_string(), MUTED)
    } else {
        (String::new(), MUTED)
    }
}

/// A dot for each agent working inside, in the first one's colour.
fn agents_in(worktree: &Worktree, state: &State) -> Cell {
    let tools: Vec<_> = uses(state, worktree)
        .into_iter()
        .filter_map(|found| match found {
            Use::Agent { tool, .. } => Some(tool),
            Use::Server { .. } => None,
        })
        .collect();
    let dots = vec!["●"; tools.len()].join(" ");
    (dots, tools.first().map_or(MUTED, |&tool| tool_color(tool)))
}

fn size_of(worktree: &Worktree) -> String {
    match worktree.size_bytes {
        _ if worktree.missing => String::new(),
        Some(bytes) => disk_size(bytes),
        None => UNMEASURED.to_string(),
    }
}

fn worktree_row(worktree: &Worktree, state: &State) -> Vec<Cell> {
    let branch_color = if worktree.missing { DIM } else { TEXT };
    vec![
        (branch_of(worktree), branch_color),
        state_of(worktree),
        agents_in(worktree, state),
        (size_of(worktree), MUTED),
    ]
}

/// `1 orphaned · 3 merged`: the servers nobody owns and the worktrees safe to remove.
fn title_right(servers: &[&DevServer], worktrees: &[&Worktree]) -> Vec<Segment<'static>> {
    let orphaned = servers
        .iter()
        .filter(|server| server.launched_by == LaunchedBy::Orphaned)
        .count();
    let merged = worktrees
        .iter()
        .filter(|worktree| worktree.merged == Some(true) && !worktree.missing)
        .count();
    let mut parts = Vec::new();
    if orphaned > 0 {
        parts.push(format!("{orphaned} orphaned"));
    }
    if merged > 0 {
        parts.push(format!("{merged} merged"));
    }
    if parts.is_empty() {
        return Vec::new();
    }
    vec![Segment::muted(parts.join(" · "))]
}

/// The rows each table gets of `inner` rows: the servers as many as they need while leaving the
/// worktrees at least half.
fn split_rows(inner: i32, servers: usize, worktrees: usize) -> (i32, i32) {
    match (servers, worktrees) {
        (0, _) => (0, inner),
        (_, 0) => (inner, 0),
        _ => {
            let both = inner - 1;
            let wanted = 1 + servers as i32;
            let top = wanted.min(both - both / 2);
            (top, (both - top).max(0))
        }
    }
}

pub fn draw_workspace(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let servers = server_order(state);
    let worktrees = worktree_order(state);
    let title = BoxTitle {
        number: Some(number),
        name: "servers · worktrees",
        right: title_right(&servers, &worktrees),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = out.frame(rect, &title, look).rect;
    if servers.is_empty() && worktrees.is_empty() {
        let note = if state.agents.snapshot.is_none() {
            "looking for servers…"
        } else {
            "no dev servers or worktrees"
        };
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        text(out.buf, x, y, note, &look.faint, Some(inner));
        return;
    }
    let (top, bottom) = split_rows(i32::from(inner.height), servers.len(), worktrees.len());
    let server_rows: Vec<Vec<Cell>> = servers
        .iter()
        .map(|server| server_row(server, state))
        .collect();
    let taken = draw_table(
        out,
        Rect {
            height: top.max(0) as u16,
            ..inner
        },
        &SERVER_COLUMNS,
        &server_rows,
        look,
    );
    if worktrees.is_empty() || bottom <= 0 {
        return;
    }
    let gap = i32::from(taken > 0);
    let below = inner.y + (taken + gap) as u16;
    let worktree_rows: Vec<Vec<Cell>> = worktrees
        .iter()
        .map(|worktree| worktree_row(worktree, state))
        .collect();
    draw_table(
        out,
        Rect {
            y: below,
            height: inner.bottom().saturating_sub(below),
            ..inner
        },
        &WORKTREE_COLUMNS,
        &worktree_rows,
        look,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::fixture_state;
    use crate::view::agents::fixtures::{FOUR, SIX, drawn, lines, with_agents, with_worktrees};
    use crate::view::palette::inks;

    fn workspace(state: &State, columns: u16, rows: u16) -> Vec<String> {
        lines(&drawn(columns, rows, |out, rect| {
            draw_workspace(out, rect, 7, state, inks());
        }))
    }

    fn squeezed(line: &str) -> String {
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_empty_box_says_whether_the_agents_were_looked_for() {
        let looking = workspace(&fixture_state(), 60, 6);
        assert!(looking[1].contains("looking for servers…"), "{looking:?}");
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.servers.clear();
        let none = workspace(&state, 60, 6);
        assert!(none[1].contains("no dev servers or worktrees"), "{none:?}");
    }

    #[test]
    fn servers_then_worktrees_each_under_a_header_with_the_clutter_counted_in_the_title() {
        let state = with_worktrees(with_agents(SIX), FOUR);
        let rows = workspace(&state, 60, 16);
        assert!(rows[0].contains("┤⁷servers · worktrees├"), "{}", rows[0]);
        assert!(rows[0].contains("┤1 orphaned · 1 merged├"), "{}", rows[0]);
        assert_eq!(squeezed(&rows[1]), "│ PORT PROGRAM AGENT UP │");
        let worktrees = rows
            .iter()
            .position(|row| row.contains("WORKTREE"))
            .expect("the worktrees header");
        assert_eq!(
            rows[worktrees - 1].trim_matches(['│', ' ']),
            "",
            "a blank row above"
        );
        assert_eq!(squeezed(&rows[worktrees]), "│ WORKTREE STATE AGENTS SIZE │");
        let screen = rows.join("\n");
        assert!(screen.contains("no agent · orphaned"), "{screen}");
        assert!(screen.contains(":3000"), "{screen}");
    }

    #[test]
    fn a_server_an_agent_started_names_that_agents_project_in_its_colour() {
        let state = with_agents(SIX);
        let (server, tool) = server_order(&state)
            .into_iter()
            .find_map(|server| match server.launched_by {
                LaunchedBy::Agent { tool, .. } => Some((server, tool)),
                _ => None,
            })
            .expect("a server an agent started");
        let (project, color) = launched_by(server, &state);
        assert_eq!(color, tool_color(tool));
        assert!(!project.is_empty());
    }

    #[test]
    fn a_worktree_reads_gone_then_dirty_then_merged() {
        let state = with_worktrees(fixture_state(), FOUR);
        let mut worktree = state.worktrees[0].clone();
        worktree.missing = false;
        worktree.changes = Some(2);
        worktree.merged = Some(true);
        assert_eq!(state_of(&worktree).0, "dirty");
        worktree.changes = Some(0);
        assert_eq!(state_of(&worktree).0, "merged");
        worktree.missing = true;
        assert_eq!(state_of(&worktree).0, "gone");
    }

    #[test]
    fn the_servers_take_the_rows_they_need_and_leave_the_worktrees_at_least_half() {
        assert_eq!(split_rows(14, 3, 9), (4, 9));
        assert_eq!(split_rows(9, 4, 4), (4, 4));
        assert_eq!(split_rows(9, 0, 4), (0, 9));
        assert_eq!(split_rows(9, 4, 0), (9, 0));
    }
}
