//! The session box with a server selected: what it runs, where, who started it and what `x` stops.

use std::borrow::Cow;

use ratatui::layout::Rect;

use crate::collectors::agents::model::{DevServer, LaunchedBy, StopTarget};
use crate::core::format::span_text;
use crate::core::procinfo::Bind;
use crate::state::{State, selected_server, stop_line};
use crate::ui::text::{printable, truncate, width_of, wrap};
use crate::view::agents::servers::ALL_INTERFACES;
use crate::view::agents::session::{
    Run, TITLE_CHROME_COLUMNS, bold, draw_runs, flexible, run, split_home,
};
use crate::view::boxes::Surface;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, superscript};
use crate::view::palette::{AMBER, GREEN, Inks, MUTED, TEXT, WHITE, tool_color};

const THIS_MACHINE_ONLY: &str = "this machine only";
const STOPPED_IN_DOCKER: &str = "docker servers are stopped in docker";

fn bind_text(bind: &Bind) -> String {
    match bind {
        Bind::All => ALL_INTERFACES.to_string(),
        Bind::Loopback => THIS_MACHINE_ONLY.to_string(),
        Bind::Other(address) => printable(address).into_owned(),
    }
}

fn folder_of(cwd: &str, home: &str) -> String {
    let cwd = printable(cwd);
    let (root, rest) = split_home(&cwd, home);
    format!("{root}{rest}")
}

fn launched_by_of(server: &DevServer, state: &State) -> Vec<Run<'static>> {
    match &server.launched_by {
        LaunchedBy::Agent { session, tool } => {
            let found = state
                .agents
                .snapshot
                .iter()
                .flat_map(|snapshot| &snapshot.sessions)
                .find(|candidate| &candidate.id == session);
            let mut runs = vec![run(tool.as_str(), tool_color(*tool))];
            if let Some(found) = found {
                let title = found.title.as_deref().unwrap_or(&found.project);
                runs.push(flexible(format!(" · {}", printable(title)), TEXT));
            }
            runs
        }
        LaunchedBy::AgentEnded { name } => vec![
            flexible(printable(name).into_owned(), TEXT),
            run(" · ", TEXT),
            run("agent ended", AMBER),
        ],
        LaunchedBy::Orphaned => {
            let color = if server.stale { AMBER } else { TEXT };
            vec![run("a process that has exited", color)]
        }
        LaunchedBy::Terminal => vec![run("launched from a terminal", TEXT)],
        LaunchedBy::Docker => vec![run("run by docker", TEXT)],
    }
}

/// `launched from a terminal` and `run by docker` read as whole phrases, so only the rest has the label.
fn launched_by_line(server: &DevServer, state: &State) -> Vec<Run<'static>> {
    let mut runs = Vec::new();
    if !matches!(
        server.launched_by,
        LaunchedBy::Terminal | LaunchedBy::Docker
    ) {
        runs.push(bold("launched by ", WHITE));
    }
    runs.extend(launched_by_of(server, state));
    runs
}

fn target_text(stop: &StopTarget) -> String {
    match stop {
        StopTarget::Job { names, .. } => {
            let names: Vec<_> = names.iter().map(|name| printable(name)).collect();
            let count = names.len();
            let noun = if count == 1 { "process" } else { "processes" };
            format!("stops its job: {} · {count} {noun}", names.join(", "))
        }
        StopTarget::Process { reason } => {
            format!("stops only this process: {}", printable(reason))
        }
        StopTarget::Never => STOPPED_IN_DOCKER.to_string(),
    }
}

fn labelled<'a>(label: &'static str, value: String, color: u32) -> Vec<Run<'a>> {
    vec![bold(label, WHITE), flexible(value, color)]
}

fn title_label(server: &DevServer, room: i32) -> Vec<Segment<'static>> {
    let project = printable(&server.project);
    let label = match &server.branch {
        Some(branch) => format!("{project} · {}", printable(branch)),
        None => project.into_owned(),
    };
    vec![Segment::muted(truncate(&label, room.max(0)))]
}

pub(super) fn draw_server(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let Some(server) = selected_server(state) else {
        return;
    };
    let name = "server";
    let room = i32::from(rect.width)
        - TITLE_CHROME_COLUMNS
        - i32::from(width_of(&superscript(number)))
        - i32::from(width_of(name));
    let title = BoxTitle {
        number: Some(number),
        name,
        right: title_label(server, room),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (x, columns) = (i32::from(inner.x), i32::from(inner.width));
    let mut y = i32::from(inner.y);
    let mut line = |out: &mut Surface, runs: &[Run]| {
        draw_runs(out, x, y, columns, runs, inner);
        y += 1;
    };
    let args: Vec<Cow<str>> = server.args.iter().map(|arg| printable(arg)).collect();
    for part in wrap(&args.join(" "), columns) {
        line(out, &[run(part, WHITE)]);
    }
    line(out, &[]);
    line(
        out,
        &labelled("folder ", folder_of(&server.cwd, &state.agents.home), TEXT),
    );
    let started = span_text(state.now - server.start_ms, false);
    line(out, &labelled("started ", format!("{started} ago"), TEXT));
    line(out, &launched_by_line(server, state));
    let ports: Vec<String> = server.ports.iter().map(|port| format!(":{port}")).collect();
    let ports = format!("{} · {}", ports.join(" "), bind_text(&server.bind));
    line(out, &labelled("ports ", ports, TEXT));
    line(out, &[]);
    for part in wrap(&target_text(&server.stop), columns) {
        line(out, &[run(part, MUTED)]);
    }
    if let Some((note, amber)) = stop_line(state) {
        let color = if amber { AMBER } else { TEXT };
        for part in wrap(&printable(&note), columns) {
            line(out, &[run(part, color)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Selected;
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{SIX, drawn, find, lines, with_agents};
    use crate::view::palette::inks;
    use crate::view::testing::App;
    use ratatui::buffer::Buffer;

    fn server_box(state: &State, columns: u16, rows: u16) -> Buffer {
        drawn(columns, rows, |out, rect| {
            draw_server(out, rect, 2, state, inks())
        })
    }

    fn selecting(pid: u32, port: u16) -> State {
        let mut state = with_agents(SIX);
        state.agents.selected = Some(Selected::Server { pid, port });
        state
    }

    #[test]
    fn a_selected_server_shows_what_x_stops() {
        let state = selecting(30877, 5173);
        let screen = lines(&server_box(&state, 70, 14)).join("\n");
        for needle in [
            "²server",
            "hometop-web · feat/landing",
            "node vite",
            "folder ~/Documents/Projects/personal/hometop-web",
            "started 3d ago",
            "launched by agents tab design · agent ended",
            "ports :5173 :24678 · this machine only",
            "stops its job: npm run dev, node vite · 2 processes",
        ] {
            assert!(screen.contains(needle), "{needle}\n{screen}");
        }
    }

    #[test]
    fn other_targets_read_their_own_words() {
        let screen = lines(&server_box(&selecting(22045, 8080), 70, 14)).join("\n");
        assert!(screen.contains("python3 -m http.server 8080"), "{screen}");
        assert!(screen.contains("· all interfaces"), "{screen}");
        assert!(
            screen.contains("launched by a process that has exited"),
            "{screen}"
        );
        assert!(
            screen.contains("stops only this process: it has no job of its own"),
            "{screen}"
        );
        let screen = lines(&server_box(&selecting(1412, 54321), 70, 14)).join("\n");
        assert!(screen.contains(STOPPED_IN_DOCKER), "{screen}");
        assert!(screen.contains("run by docker"), "{screen}");
    }

    #[test]
    fn an_armed_stop_shows_the_confirm_line_in_amber() {
        let mut state = selecting(30877, 5173);
        state.tab = 2;
        let mut app = App::open(state, 120, 40);
        app.press("x");
        app.draw();
        let (x, y) = app
            .find("stop its job? x to confirm")
            .unwrap_or_else(|| panic!("{}", app.text()));
        assert!(app.text().contains("x to confirm"), "{}", app.text());
        assert_eq!(rgb_of(app.buf[(x, y)].fg), Some(AMBER));
    }

    #[test]
    fn an_agent_launched_server_names_its_session() {
        let mut state = selecting(41210, 3000);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.servers[0].launched_by = LaunchedBy::Agent {
            session: "claude:a1".to_string(),
            tool: crate::core::types::ToolId::Claude,
        };
        let screen = lines(&server_box(&state, 70, 14)).join("\n");
        assert!(
            screen.contains("launched by claude · agents tab design"),
            "{screen}"
        );
    }

    #[test]
    fn a_long_command_wraps_inside_the_box() {
        let folder_row = |state: &State| {
            let buf = server_box(state, 40, 14);
            find(&buf, "folder")
                .unwrap_or_else(|| panic!("{}", lines(&buf).join("\n")))
                .1
        };
        let mut state = selecting(30877, 5173);
        let short = folder_row(&state);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.servers[1].args = vec!["node".into(); 30];
        assert!(folder_row(&state) >= short + 3);
    }
}
