//! The servers box: dev servers listening on this machine, stale ones first.

use ratatui::layout::Rect;

use crate::collectors::agents::model::{DevServer, LaunchedBy};
use crate::core::format::span_text;
use crate::core::procinfo::Bind;
use crate::state::{State, agent_order, selected_server, server_order};
use crate::ui::draw::paint;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::Surface;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame};
use crate::view::palette::{
    AMBER, DIM, GREEN, Inks, MUTED, PANEL, RAISED, TEXT, WHITE, ink, tool_color,
};

pub(super) const MIN_ROWS: i32 = 3;
pub(super) const MAX_ROWS: i32 = 8;
const MARKER_COLUMNS: i32 = 2;
const GAP_COLUMNS: i32 = 2;
const MAX_NAME_COLUMNS: i32 = 20;
const MAX_PROJECT_COLUMNS: i32 = 24;
pub(super) const ALL_INTERFACES: &str = "all interfaces";

/// The box's height for `servers` rows: one per server inside the border, within its bounds.
pub(super) fn servers_rows(servers: usize) -> i32 {
    (servers as i32 + 2).clamp(MIN_ROWS, MAX_ROWS)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Ports,
    Name,
    Project,
    Uptime,
    Launcher,
    Interfaces,
}

const ORDER: [Column; 6] = [
    Column::Ports,
    Column::Name,
    Column::Project,
    Column::Uptime,
    Column::Launcher,
    Column::Interfaces,
];

/// The launcher goes last: it is what marks a server stale.
const DROPPED: [Column; 5] = [
    Column::Interfaces,
    Column::Uptime,
    Column::Project,
    Column::Name,
    Column::Launcher,
];

fn ports_of(server: &DevServer) -> String {
    let ports: Vec<String> = server.ports.iter().map(|port| format!(":{port}")).collect();
    ports.join(" ")
}

fn uptime_of(server: &DevServer, now: f64) -> String {
    span_text(now - server.start_ms, false)
}

pub(super) fn launcher_of(server: &DevServer) -> String {
    match &server.launched_by {
        LaunchedBy::Agent { tool, .. } => format!("○ {}", tool.as_str()),
        LaunchedBy::AgentEnded { .. } => "stale · agent ended".to_string(),
        LaunchedBy::Orphaned if server.stale => "stale · orphaned".to_string(),
        LaunchedBy::Orphaned => "orphaned".to_string(),
        LaunchedBy::Terminal => "terminal".to_string(),
        LaunchedBy::Docker => "docker".to_string(),
    }
}

pub(super) fn launcher_color(server: &DevServer) -> u32 {
    match &server.launched_by {
        LaunchedBy::Agent { tool, .. } => tool_color(*tool),
        LaunchedBy::AgentEnded { .. } => AMBER,
        LaunchedBy::Orphaned if server.stale => AMBER,
        LaunchedBy::Orphaned | LaunchedBy::Terminal | LaunchedBy::Docker => DIM,
    }
}

fn cell(server: &DevServer, column: Column, now: f64) -> String {
    match column {
        Column::Ports => ports_of(server),
        Column::Name => printable(&server.name).into_owned(),
        Column::Project if server.launched_by == LaunchedBy::Docker => String::new(),
        Column::Project => printable(&server.project).into_owned(),
        Column::Uptime => uptime_of(server, now),
        Column::Launcher => launcher_of(server),
        Column::Interfaces if server.bind == Bind::All => ALL_INTERFACES.to_string(),
        Column::Interfaces => String::new(),
    }
}

/// Each shown column with its x offset and width, dropping columns until the rest fit `width`.
fn layout(servers: &[&DevServer], width: i32, now: f64) -> Vec<(Column, i32, i32)> {
    let widest = |column: Column| {
        let cap = match column {
            Column::Name => MAX_NAME_COLUMNS,
            Column::Project => MAX_PROJECT_COLUMNS,
            _ => i32::MAX,
        };
        let widths = servers
            .iter()
            .map(|server| i32::from(width_of(&cell(server, column, now))));
        widths.max().unwrap_or(0).min(cap)
    };
    let mut shown: Vec<Column> = ORDER
        .into_iter()
        .filter(|&column| widest(column) > 0)
        .collect();
    let needed = |shown: &[Column]| {
        let widths: i32 = shown.iter().map(|&column| widest(column)).sum();
        widths + GAP_COLUMNS * (shown.len() as i32 - 1).max(0)
    };
    let room = width - MARKER_COLUMNS;
    for dropped in DROPPED {
        if needed(&shown) <= room || shown.len() == 1 {
            break;
        }
        shown.retain(|&column| column != dropped);
    }
    let mut at = MARKER_COLUMNS;
    shown
        .into_iter()
        .map(|column| {
            let columns = widest(column).min((width - at).max(0));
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
    server: &DevServer,
    selected: bool,
    columns: &[(Column, i32, i32)],
    now: f64,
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
    for &(column, at, width) in columns {
        let color = match column {
            Column::Ports | Column::Name => WHITE,
            Column::Project | Column::Uptime => MUTED,
            Column::Launcher => launcher_color(server),
            Column::Interfaces => DIM,
        };
        let bold = selected && column == Column::Name;
        let shown = truncate(&cell(server, column, now), width);
        text(out.buf, x + at, y, &shown, &pen(color, bold), clip);
    }
}

/// The first server shown: the top, or far enough down that the selected one fits.
fn scroll(selected: Option<usize>, rows: usize) -> usize {
    selected.map_or(0, |at| (at + 1).saturating_sub(rows))
}

pub(super) fn draw_servers(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let servers = server_order(state);
    let stale = servers.iter().filter(|server| server.stale).count();
    let mut right = Vec::new();
    if !servers.is_empty() {
        right.push(Segment::muted(format!("{} listening", servers.len())));
    }
    if stale > 0 {
        right.push(Segment {
            text: format!(" · {stale} stale").into(),
            color: AMBER,
        });
    }
    let title = BoxTitle {
        number: Some(number),
        name: "servers",
        right,
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    if servers.is_empty() {
        let (x, y) = (i32::from(inner.x), i32::from(inner.y));
        let line = "no dev servers listening";
        text(out.buf, x, y, line, &look.faint, Some(inner));
        return;
    }
    let sessions = agent_order(state).len();
    let selected = selected_server(state);
    let selected_at = servers
        .iter()
        .position(|server| selected.is_some_and(|chosen| std::ptr::eq(*server, chosen)));
    let rows = usize::from(inner.height);
    let columns = layout(&servers, i32::from(inner.width), state.now);
    let first = scroll(selected_at, rows);
    for (offset, server) in servers.iter().skip(first).take(rows).enumerate() {
        let index = first + offset;
        let y = i32::from(inner.y) + offset as i32;
        let chosen = selected_at == Some(index);
        draw_row(out, inner, y, server, chosen, &columns, state.now);
        out.clicks.on_cells(
            i32::from(inner.x) - 1,
            y,
            i32::from(inner.width) + 2,
            1,
            Action::SelectAgent(sessions + index),
        );
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::{Selected, fixture_state};
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{SIX, drawn, find, lines, with_agents};
    use crate::view::palette::{CLAY, FAINT, RAISED, inks};
    use crate::view::testing::App;

    fn servers_box(state: &State, columns: u16, rows: u16) -> Buffer {
        drawn(columns, rows, |out, rect| {
            draw_servers(out, rect, 3, state, inks())
        })
    }

    fn fg(buf: &Buffer, needle: &str) -> Option<u32> {
        let (x, y) =
            find(buf, needle).unwrap_or_else(|| panic!("{needle}\n{}", lines(buf).join("\n")));
        rgb_of(buf[(x, y)].fg)
    }

    #[test]
    fn an_empty_box_says_so() {
        let buf = servers_box(&fixture_state(), 60, 3);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("³servers"), "{screen}");
        assert!(
            !screen.contains("listening ·") && !screen.contains("0 listening"),
            "{screen}"
        );
        assert_eq!(fg(&buf, "no dev servers listening"), Some(FAINT));
    }

    #[test]
    fn stale_rows_come_first_in_amber() {
        let buf = servers_box(&with_agents(SIX), 110, 8);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("4 listening · 2 stale"), "{screen}");
        let row = |needle: &str| find(&buf, needle).expect(needle).1;
        assert!(row(":5173 :24678") < row(":8080"), "{screen}");
        assert!(row(":8080") < row(":3000"), "{screen}");
        assert_eq!(fg(&buf, "stale · agent ended"), Some(AMBER));
        assert_eq!(fg(&buf, "stale · orphaned"), Some(AMBER));
        assert_eq!(fg(&buf, "· 2 stale"), Some(AMBER));
        assert_eq!(fg(&buf, "○ claude"), Some(CLAY));
        assert_eq!(fg(&buf, "all interfaces"), Some(DIM));
        assert!(
            screen.contains("3d") && screen.contains("9d") && screen.contains("2h"),
            "{screen}"
        );
    }

    #[test]
    fn docker_rows_read_docker() {
        let buf = servers_box(&with_agents(SIX), 110, 8);
        let y = find(&buf, ":54321").expect("the docker row").1;
        let row = &lines(&buf)[usize::from(y)];
        assert!(row.contains("docker"), "{row}");
        assert!(!row.contains('/'), "{row}");
        let docker_at = row.rfind("docker").expect("docker");
        let x = crate::view::testing::column_of(row, docker_at);
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(DIM));
    }

    #[test]
    fn a_daemon_from_home_reads_orphaned_not_stale() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        let daemon = snapshot
            .servers
            .iter_mut()
            .find(|server| server.launched_by == LaunchedBy::Orphaned)
            .expect("an orphaned server");
        daemon.stale = false;
        let buf = servers_box(&state, 110, 8);
        let screen = lines(&buf).join("\n");
        assert!(!screen.contains("stale · orphaned"), "{screen}");
        assert!(screen.contains("1 stale"), "{screen}");
        assert_eq!(fg(&buf, "orphaned"), Some(DIM));
    }

    #[test]
    fn a_narrow_box_keeps_port_name_and_launcher() {
        let buf = servers_box(&with_agents(SIX), 56, 8);
        let screen = lines(&buf).join("\n");
        for kept in [
            ":3000",
            "next dev",
            "○ claude",
            ":5173 :24678",
            "stale · agent ended",
        ] {
            assert!(screen.contains(kept), "{kept}\n{screen}");
        }
        for dropped in ["blog", "all interfaces", "2h"] {
            assert!(!screen.contains(dropped), "{dropped}\n{screen}");
        }
    }

    #[test]
    fn the_launcher_outlasts_the_name() {
        let buf = servers_box(&with_agents(SIX), 44, 8);
        let screen = lines(&buf).join("\n");
        for kept in [":5173 :24678", "stale · agent ended", "○ claude"] {
            assert!(screen.contains(kept), "{kept}\n{screen}");
        }
        for dropped in ["next dev", "http.server"] {
            assert!(!screen.contains(dropped), "{dropped}\n{screen}");
        }
    }

    #[test]
    fn the_selected_server_is_raised_and_marked() {
        let mut state = with_agents(SIX);
        state.agents.selected = Some(Selected::Server {
            pid: 41210,
            port: 3000,
        });
        let buf = servers_box(&state, 110, 8);
        let (x, y) = find(&buf, ":3000").expect("the row");
        assert!(lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(RAISED));
        let (x, y) = find(&buf, ":8080").expect("the row");
        assert!(!lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(PANEL));
    }

    #[test]
    fn clicking_a_server_selects_it() {
        let mut state = with_agents(SIX);
        state.tab = 2;
        let mut app = App::open(state, 120, 40);
        let (x, y) = app.find(":8080").expect("the http.server row");
        app.click(x, y);
        assert_eq!(
            app.state.agents.selected,
            Some(Selected::Server {
                pid: 22045,
                port: 8080
            })
        );
        assert!(app.screen()[usize::from(y)].contains('▸'));
    }
}
