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
use crate::view::frame::{BoxTitle, Segment};
use crate::view::palette::{
    AMBER, DIM, FAINT, GREEN, Inks, MUTED, PANEL, RAISED, TEXT, WHITE, ink, tool_color,
};

pub(super) const MIN_ROWS: i32 = 3;
pub(super) const MAX_ROWS: i32 = 12;
const MARKER_COLUMNS: i32 = 2;
const GAP_COLUMNS: i32 = 2;
const MAX_NAME_COLUMNS: i32 = 20;
const MAX_PROJECT_COLUMNS: i32 = 24;
pub(super) const ALL_INTERFACES: &str = "all interfaces";

/// The box's height: one row per server inside the border, and a blank row and the stale note
/// when any is stale, within its bounds.
pub(super) fn servers_rows(servers: &[&DevServer]) -> i32 {
    let note = if servers.iter().any(|server| server.stale) {
        2
    } else {
        0
    };
    (servers.len() as i32 + 2 + note).clamp(MIN_ROWS, MAX_ROWS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    Ports,
    Name,
    Project,
    Uptime,
    Launcher,
    Interfaces,
}

const ORDER: [Column; 5] = [
    Column::Ports,
    Column::Name,
    Column::Project,
    Column::Launcher,
    Column::Interfaces,
];

/// The uptime sits against the right edge and never goes; without the launcher a stale server's
/// name turns amber instead.
const DROPPED: [Column; 4] = [
    Column::Interfaces,
    Column::Project,
    Column::Launcher,
    Column::Name,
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
        LaunchedBy::Wsl => "wsl".to_string(),
    }
}

pub(super) fn launcher_color(server: &DevServer) -> u32 {
    match &server.launched_by {
        LaunchedBy::Agent { tool, .. } => tool_color(*tool),
        LaunchedBy::AgentEnded { .. } => AMBER,
        LaunchedBy::Orphaned if server.stale => AMBER,
        LaunchedBy::Orphaned | LaunchedBy::Terminal | LaunchedBy::Docker | LaunchedBy::Wsl => DIM,
    }
}

fn cell(server: &DevServer, column: Column, now: f64) -> String {
    match column {
        Column::Ports => ports_of(server),
        Column::Name => printable(&server.name).into_owned(),
        Column::Project if server.launched_by.is_forwarder() => String::new(),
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
    let uptime = servers
        .iter()
        .map(|server| i32::from(width_of(&uptime_of(server, now))))
        .max()
        .unwrap_or(0);
    let room = width - MARKER_COLUMNS - uptime - GAP_COLUMNS;
    for dropped in DROPPED {
        if needed(&shown) <= room || shown.len() == 1 {
            break;
        }
        shown.retain(|&column| column != dropped);
    }
    let mut at = MARKER_COLUMNS;
    let mut placed: Vec<(Column, i32, i32)> = shown
        .into_iter()
        .map(|column| {
            let columns = widest(column).min((room + MARKER_COLUMNS - at).max(0));
            let placed = (column, at, columns);
            at += columns + GAP_COLUMNS;
            placed
        })
        .collect();
    placed.push((Column::Uptime, width - uptime, uptime));
    placed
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
    let launcher_shown = columns
        .iter()
        .any(|&(column, ..)| column == Column::Launcher);
    for &(column, at, width) in columns {
        let color = match column {
            Column::Name if server.stale && !launcher_shown => AMBER,
            Column::Name if server.launched_by.is_forwarder() => MUTED,
            Column::Ports | Column::Name => TEXT,
            Column::Project | Column::Uptime => FAINT,
            Column::Launcher => launcher_color(server),
            Column::Interfaces => DIM,
        };
        let bold = selected && column == Column::Name;
        let shown = truncate(&cell(server, column, now), width);
        let pad = if column == Column::Uptime {
            width - i32::from(width_of(&shown))
        } else {
            0
        };
        text(out.buf, x + at + pad, y, &shown, &pen(color, bold), clip);
    }
}

/// `1 stale` and why: what the one stale server outlived, or the ports of several.
fn stale_note(servers: &[&DevServer]) -> Option<(String, String)> {
    let stale: Vec<&&DevServer> = servers.iter().filter(|server| server.stale).collect();
    let first = stale.first()?;
    let rest = match (stale.len(), &first.launched_by) {
        (1, LaunchedBy::AgentEnded { .. }) => format!(" · {} outlived its agent", ports_of(first)),
        (1, _) => format!(" · {} has no terminal", ports_of(first)),
        _ => {
            let ports: Vec<String> = stale.iter().map(|server| ports_of(server)).collect();
            format!(" · {}", ports.join("  "))
        }
    };
    Some((format!("{} stale", stale.len()), rest))
}

/// The first server shown: the top, or far enough down that the selected one fits.
fn scroll(selected: Option<usize>, rows: usize) -> usize {
    selected.map_or(0, |at| (at + 1).saturating_sub(rows))
}

pub(super) fn draw_servers(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let servers = server_order(state);
    let ports: usize = servers.iter().map(|server| server.ports.len()).sum();
    let right = (ports > 0)
        .then(|| Segment::muted(ports.to_string()))
        .into_iter()
        .collect();
    let title = BoxTitle {
        number: Some(number),
        name: "servers",
        right,
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = out.frame(rect, &title, look).rect;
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
    let note = stale_note(&servers);
    let note_rows = if note.is_some() && usize::from(inner.height) >= servers.len() + 2 {
        2
    } else {
        0
    };
    let rows = usize::from(inner.height) - note_rows;
    if let Some((count, rest)) = note.filter(|_| note_rows > 0) {
        let y = i32::from(inner.bottom()) - 1;
        let x = text(
            out.buf,
            i32::from(inner.x),
            y,
            &count,
            &look.amber,
            Some(inner),
        );
        text(out.buf, x, y, &rest, &look.faint, Some(inner));
    }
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
    use crate::view::palette::{CLAY, FAINT, inks};
    use crate::view::testing::App;
    use proptest::prelude::*;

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
        let buf = servers_box(&with_agents(SIX), 110, 9);
        let screen = lines(&buf).join("\n");
        assert!(lines(&buf)[0].contains("┤5├"), "{screen}");
        let row = |needle: &str| find(&buf, needle).expect(needle).1;
        assert!(row(":5173 :24678") < row(":8080"), "{screen}");
        assert!(row(":8080") < row(":3000"), "{screen}");
        assert_eq!(fg(&buf, "stale · agent ended"), Some(AMBER));
        assert_eq!(fg(&buf, "stale · orphaned"), Some(AMBER));
        assert_eq!(fg(&buf, "○ claude"), Some(CLAY));
        assert_eq!(fg(&buf, "all interfaces"), Some(DIM));
    }

    #[test]
    fn the_uptime_sits_against_the_right_edge() {
        let buf = servers_box(&with_agents(SIX), 40, 9);
        for (port, uptime) in [(":8080", "9d"), (":3000", "2h")] {
            let y = find(&buf, port).expect(port).1;
            let row = lines(&buf)[usize::from(y)].clone();
            assert!(row.trim_end_matches(['│', ' ']).ends_with(uptime), "{row}");
        }
        let (x, y) = find(&buf, "9d").expect("an uptime");
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(FAINT));
    }

    #[test]
    fn a_narrow_box_turns_a_stale_name_amber() {
        let buf = servers_box(&with_agents(SIX), 40, 9);
        let screen = lines(&buf).join("\n");
        assert!(!screen.contains("stale · agent ended"), "{screen}");
        assert_eq!(fg(&buf, "vite"), Some(AMBER));
        assert_eq!(fg(&buf, "http.server"), Some(AMBER));
        assert_eq!(fg(&buf, "next dev"), Some(TEXT));
    }

    #[test]
    fn a_note_under_the_rows_counts_the_stale() {
        let buf = servers_box(&with_agents(SIX), 40, 9);
        let last = &lines(&buf)[7];
        assert!(last.contains("2 stale · :5173 :24678  :8080"), "{last}");
        assert_eq!(fg(&buf, "2 stale"), Some(AMBER));
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot
            .servers
            .retain(|server| server.launched_by != LaunchedBy::Orphaned);
        let buf = servers_box(&state, 60, 9);
        let screen = lines(&buf).join("\n");
        assert!(
            screen.contains("1 stale · :5173 :24678 outlived its agent"),
            "{screen}"
        );
    }

    #[test]
    fn docker_rows_read_docker() {
        let buf = servers_box(&with_agents(SIX), 110, 9);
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
        let buf = servers_box(&state, 110, 9);
        let screen = lines(&buf).join("\n");
        assert!(!screen.contains("stale · orphaned"), "{screen}");
        assert!(screen.contains("1 stale"), "{screen}");
        assert_eq!(fg(&buf, "orphaned"), Some(DIM));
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

    static DEMO_SERVERS: std::sync::LazyLock<Vec<DevServer>> = std::sync::LazyLock::new(|| {
        crate::demo::state(1_796_841_720_000.0, None)
            .agents
            .snapshot
            .expect("a snapshot")
            .servers
    });

    proptest! {
        #![proptest_config(crate::ui::arb::config(128))]

        #[test]
        fn columns_fit_in_order_and_only_go_in_drop_order_as_the_box_narrows(
            picks in prop::collection::vec((any::<prop::sample::Index>(), crate::ui::arb::tricky_text(30), crate::ui::arb::tricky_text(30)), 1..6),
            age in 0.0..4e8_f64,
        ) {
            let pool = &*DEMO_SERVERS;
            let servers: Vec<DevServer> = picks
                .into_iter()
                .map(|(pick, name, project)| DevServer {
                    name,
                    project,
                    ..pick.get(pool).clone()
                })
                .collect();
            let listed: Vec<&DevServer> = servers.iter().collect();
            let now = servers[0].start_ms + age;
            let mut wider: Option<Vec<Column>> = None;
            for width in (0..160).rev() {
                let placed = layout(&listed, width, now);
                let (uptime, rest) = placed.split_last().expect("the uptime");
                prop_assert!(uptime.0 == Column::Uptime && uptime.1 + uptime.2 == width);
                let mut end = 0;
                for &(column, at, columns) in rest {
                    prop_assert!(at >= end, "{:?} overlaps at {}", column, width);
                    prop_assert!(columns >= 0);
                    end = at + columns;
                }
                if rest.len() > 1 {
                    prop_assert!(end <= uptime.1, "columns run into the uptime at {}", width);
                }
                let shown: Vec<Column> = rest.iter().map(|&(column, ..)| column).collect();
                for column in &shown {
                    prop_assert!(wider.as_ref().is_none_or(|wider| wider.contains(column)));
                }
                if let Some(wider) = &wider {
                    for gone in wider.iter().filter(|column| !shown.contains(column)) {
                        let rank = |column: &Column| DROPPED.iter().position(|dropped| dropped == column);
                        prop_assert!(rank(gone).is_some(), "{:?} is never dropped", gone);
                        for kept in &shown {
                            prop_assert!(rank(kept).is_none_or(|kept| kept > rank(gone).unwrap_or(0)));
                        }
                    }
                }
                wider = Some(shown);
            }
        }
    }
}
