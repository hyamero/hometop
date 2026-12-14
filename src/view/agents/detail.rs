//! Under the agents table: the picked row's detail. A session shows the worktree it runs in, a
//! server what it runs and what `x` stops, a worktree whether removing it loses anything; then
//! the keys the row answers to, or what the last of them did.

use crate::actions::{action_line, row_keys};
use crate::collectors::agents::model::{AgentSession, DevServer, LaunchedBy, StopTarget};
use crate::collectors::worktrees::Worktree;
use crate::core::format::{disk_size, span_text};
use crate::core::procinfo::Bind;
use crate::core::types::ToolId;
use crate::state::{
    State, Use, selected_agent, selected_server, selected_worktree, stop_line, uses, worktree_of,
};
use crate::ui::text::printable;
use crate::view::agents::runs::{Run, bold, flexible, home_path, run};
use crate::view::agents::servers::ALL_INTERFACES;
use crate::view::palette::{AMBER, FAINT, GREEN, HOTKEY, MUTED, TEXT, WHITE, tool_color};

/// The lines under the table at most: four of detail and one of keys.
pub(super) const PANEL_ROWS: usize = 5;
const THIS_MACHINE_ONLY: &str = "this machine only";
const STOPPED_IN_DOCKER: &str = "docker servers are stopped in docker";
const KEY_GAP: &str = "   ";

/// One line of the panel: runs from the left, and runs against the right edge.
#[derive(Default)]
pub(super) struct PanelLine<'a> {
    pub(super) left: Vec<Run<'a>>,
    pub(super) right: Vec<Run<'a>>,
}

impl<'a> PanelLine<'a> {
    fn of(left: Vec<Run<'a>>) -> PanelLine<'a> {
        PanelLine {
            left,
            right: Vec::new(),
        }
    }
}

/// What the panel is about, as its left-hand label, and its lines.
pub(super) struct Panel<'a> {
    pub(super) label: &'static str,
    pub(super) lines: Vec<PanelLine<'a>>,
}

pub(super) fn panel(state: &State) -> Option<Panel<'_>> {
    if let Some(server) = selected_server(state) {
        return Some(Panel {
            label: "server",
            lines: server_lines(server, state),
        });
    }
    if let Some(worktree) = selected_worktree(state) {
        return Some(Panel {
            label: "worktree",
            lines: worktree_lines(worktree, state),
        });
    }
    let session = selected_agent(state)?;
    Some(Panel {
        label: "session",
        lines: session_lines(session, state),
    })
}

fn keys<'a>(pairs: &[(&'static str, &'static str)]) -> PanelLine<'a> {
    let mut runs = Vec::new();
    for (at, (key, label)) in pairs.iter().enumerate() {
        if at > 0 {
            runs.push(run(KEY_GAP, MUTED));
        }
        runs.push(bold(*key, HOTKEY));
        runs.push(run(format!(" {label}"), MUTED));
    }
    PanelLine::of(runs)
}

fn session_lines<'a>(session: &'a AgentSession, state: &'a State) -> Vec<PanelLine<'a>> {
    let mut lines = session_facts(session, state);
    lines.extend(last_line(state, &[]));
    lines
}

fn session_facts<'a>(session: &'a AgentSession, state: &'a State) -> Vec<PanelLine<'a>> {
    match worktree_of(state, &session.cwd) {
        Some(worktree) => worktree_facts(worktree, state),
        None => {
            let mut lines = vec![PanelLine::of(vec![flexible(
                home_path(&session.cwd, &state.agents.home),
                TEXT,
            )])];
            if let Some(branch) = &session.branch {
                lines.push(PanelLine::of(vec![
                    run("on ", MUTED),
                    flexible(printable(branch).into_owned(), TEXT),
                ]));
            }
            lines
        }
    }
}

fn worktree_lines<'a>(worktree: &'a Worktree, state: &'a State) -> Vec<PanelLine<'a>> {
    let mut lines = worktree_facts(worktree, state);
    lines.extend(last_line(state, &[]));
    lines
}

fn size_runs(worktree: &Worktree) -> Vec<Run<'static>> {
    let size = worktree
        .size_bytes
        .map_or_else(|| "measuring…".to_string(), disk_size);
    vec![run(format!("size  {size}"), FAINT)]
}

/// The path and size, the last commit, the changes and merge, and who uses it.
fn worktree_facts<'a>(worktree: &'a Worktree, state: &'a State) -> Vec<PanelLine<'a>> {
    let path = flexible(home_path(&worktree.path, &state.agents.home), TEXT);
    if worktree.missing {
        return vec![
            PanelLine::of(vec![path]),
            PanelLine::of(vec![run("folder is gone", AMBER)]),
        ];
    }
    let mut lines = vec![PanelLine {
        left: vec![path],
        right: size_runs(worktree),
    }];
    lines.push(PanelLine::of(commit_runs(worktree, state.now)));
    lines.push(PanelLine::of(state_runs(worktree)));
    let used = uses(state, worktree);
    if !used.is_empty() {
        lines.push(PanelLine::of(use_runs(&used)));
    }
    lines
}

fn commit_runs(worktree: &Worktree, now: f64) -> Vec<Run<'static>> {
    let mut runs = vec![bold("last commit ", WHITE)];
    match &worktree.last_commit {
        Some(commit) => {
            runs.push(run(
                format!("{} ago · ", span_text(now - commit.at_ms, false)),
                MUTED,
            ));
            runs.push(flexible(printable(&commit.subject).into_owned(), TEXT));
        }
        None => runs.push(run("not read", MUTED)),
    }
    runs
}

fn state_runs(worktree: &Worktree) -> Vec<Run<'static>> {
    let (changes, color) = match worktree.changes {
        Some(0) => ("clean".to_string(), FAINT),
        Some(1) => ("1 uncommitted change".to_string(), AMBER),
        Some(count) => (format!("{count} uncommitted changes"), AMBER),
        None => ("changes unknown".to_string(), MUTED),
    };
    let mut runs = vec![run(changes, color)];
    let default = worktree.default_branch.as_deref().map(printable);
    match (worktree.merged, default) {
        (Some(true), Some(default)) => {
            runs.push(run(format!(" · merged into {default}"), GREEN));
        }
        (Some(false), Some(default)) => {
            runs.push(run(format!(" · not merged into {default}"), MUTED));
        }
        _ => {}
    }
    if worktree.locked {
        runs.push(run(" · locked", AMBER));
    }
    runs
}

/// `claude ×3 · title, title` and the ports of servers running there.
fn use_runs(used: &[Use]) -> Vec<Run<'static>> {
    let mut tools: Vec<(ToolId, usize)> = Vec::new();
    let mut titles: Vec<String> = Vec::new();
    let mut ports: Vec<String> = Vec::new();
    for found in used {
        match found {
            Use::Agent { tool, title } => {
                match tools.iter_mut().find(|(seen, _)| seen == tool) {
                    Some((_, count)) => *count += 1,
                    None => tools.push((*tool, 1)),
                }
                titles.push(printable(title).into_owned());
            }
            Use::Server { port } => ports.push(format!(":{port}")),
        }
    }
    let mut runs = vec![run("in use by ", MUTED)];
    for (at, (tool, count)) in tools.iter().enumerate() {
        if at > 0 {
            runs.push(run(", ", MUTED));
        }
        let label = match count {
            1 => tool.as_str().to_string(),
            count => format!("{} ×{count}", tool.as_str()),
        };
        runs.push(run(label, tool_color(*tool)));
    }
    if !ports.is_empty() {
        let lead = if tools.is_empty() { "" } else { " · " };
        runs.push(run(format!("{lead}{}", ports.join(" ")), TEXT));
    }
    if !titles.is_empty() {
        runs.push(flexible(format!(" · {}", titles.join(", ")), FAINT));
    }
    runs
}

fn bind_text(bind: &Bind) -> String {
    match bind {
        Bind::All => ALL_INTERFACES.to_string(),
        Bind::Loopback => THIS_MACHINE_ONLY.to_string(),
        Bind::Other(address) => printable(address).into_owned(),
    }
}

fn launched_by_runs(server: &DevServer, state: &State) -> Vec<Run<'static>> {
    let label = bold("launched by ", WHITE);
    match &server.launched_by {
        LaunchedBy::Agent { session, tool } => {
            let found = state
                .agents
                .snapshot
                .iter()
                .flat_map(|snapshot| &snapshot.sessions)
                .find(|candidate| &candidate.id == session);
            let mut runs = vec![label, run(tool.as_str(), tool_color(*tool))];
            if let Some(found) = found {
                let title = found.title.as_deref().unwrap_or(&found.project);
                runs.push(flexible(format!(" · {}", printable(title)), TEXT));
            }
            runs
        }
        LaunchedBy::AgentEnded { name } => vec![
            label,
            flexible(printable(name).into_owned(), TEXT),
            run(" · ", TEXT),
            run("agent ended", AMBER),
        ],
        LaunchedBy::Orphaned => {
            let color = if server.stale { AMBER } else { TEXT };
            vec![label, run("a process that has exited", color)]
        }
        LaunchedBy::Terminal => vec![run("launched from a terminal", TEXT)],
        LaunchedBy::Docker => vec![run("run by docker", TEXT)],
    }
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

fn server_lines<'a>(server: &'a DevServer, state: &'a State) -> Vec<PanelLine<'a>> {
    let args: Vec<_> = server.args.iter().map(|arg| printable(arg)).collect();
    let ports: Vec<String> = server.ports.iter().map(|port| format!(":{port}")).collect();
    let uptime = span_text(state.now - server.start_ms, false);
    let mut lines = vec![
        PanelLine {
            left: vec![flexible(args.join(" "), WHITE)],
            right: vec![run(format!("up {uptime}"), FAINT)],
        },
        PanelLine::of(vec![
            bold("folder ", WHITE),
            flexible(home_path(&server.cwd, &state.agents.home), TEXT),
            run(
                format!(" · {} · {}", ports.join(" "), bind_text(&server.bind)),
                TEXT,
            ),
        ]),
        PanelLine::of(launched_by_runs(server, state)),
        PanelLine::of(vec![flexible(target_text(&server.stop), MUTED)]),
    ];
    let stop: &[(&str, &str)] = match server.stop {
        StopTarget::Never => &[],
        _ => &[("x", "stop")],
    };
    lines.extend(
        stop_line(state)
            .map(note)
            .or_else(|| last_line(state, stop)),
    );
    lines
}

fn note<'a>((text, amber): (String, bool)) -> PanelLine<'a> {
    let color = if amber { AMBER } else { TEXT };
    PanelLine::of(vec![flexible(printable(&text).into_owned(), color)])
}

/// A job's notice or a removal waiting on `x`, else the keys the picked row answers to.
fn last_line<'a>(state: &State, more: &[(&'static str, &'static str)]) -> Option<PanelLine<'a>> {
    if let Some(said) = action_line(state) {
        return Some(note(said));
    }
    let mut pairs = row_keys(state);
    pairs.extend_from_slice(more);
    (!pairs.is_empty()).then(|| keys(&pairs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Selected;
    use crate::view::agents::fixtures::{FOUR, SIX, with_agents, with_worktrees};

    fn texts(panel: &Panel) -> Vec<String> {
        panel
            .lines
            .iter()
            .map(|line| {
                let left: String = line.left.iter().map(|run| run.text.as_ref()).collect();
                let right: String = line.right.iter().map(|run| run.text.as_ref()).collect();
                format!("{left}|{right}")
            })
            .collect()
    }

    fn picked(selected: Selected) -> State {
        let mut state = with_worktrees(with_agents(SIX), FOUR);
        state.agents.selected = Some(selected);
        state
    }

    #[test]
    fn a_session_shows_the_worktree_it_runs_in() {
        let state = picked(Selected::Session("claude:e5".to_string()));
        let panel = panel(&state).expect("a panel");
        assert_eq!(panel.label, "session");
        let lines = texts(&panel);
        assert_eq!(lines[0], "~/work/infra|size  684 MB", "{lines:?}");
        assert!(lines[1].starts_with("last commit "), "{lines:?}");
        assert!(
            lines[2].starts_with("4 uncommitted changes · not merged into"),
            "{lines:?}"
        );
        assert!(
            lines[3].starts_with("in use by claude · move state to s3"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_session_outside_any_worktree_shows_its_folder() {
        let state = picked(Selected::Session("claude:b2".to_string()));
        let lines = texts(&panel(&state).expect("a panel"));
        assert_eq!(lines[0], "~/dotfiles|");
    }

    #[test]
    fn several_agents_of_one_tool_are_counted() {
        let used = [
            Use::Agent {
                tool: ToolId::Claude,
                title: "a".to_string(),
            },
            Use::Agent {
                tool: ToolId::Claude,
                title: "b".to_string(),
            },
            Use::Server { port: 3000 },
        ];
        let text: String = use_runs(&used)
            .iter()
            .map(|run| run.text.as_ref())
            .collect();
        assert_eq!(text, "in use by claude ×2 · :3000 · a, b");
    }

    #[test]
    fn a_server_shows_its_command_and_what_x_stops() {
        let state = picked(Selected::Server {
            pid: 30877,
            port: 5173,
        });
        let panel = panel(&state).expect("a panel");
        assert_eq!(panel.label, "server");
        let lines = texts(&panel);
        assert_eq!(lines[0], "node vite|up 3d", "{lines:?}");
        assert!(lines[2].contains("agent ended"), "{lines:?}");
        assert!(lines[3].starts_with("stops"), "{lines:?}");
        assert_eq!(lines[4], "enter jump   f open   c copy path   x stop|");
    }

    #[test]
    fn a_missing_worktree_says_its_folder_is_gone() {
        let state = picked(Selected::Worktree {
            path: "/Users/octo/.worktrees/referenta/fix-images".to_string(),
        });
        let panel = panel(&state).expect("a panel");
        assert_eq!(panel.label, "worktree");
        assert_eq!(texts(&panel)[1], "folder is gone|");
    }
}
