//! The Overview's agents box: one line a session, saying what each is doing, and each tool's
//! limits along the bottom.

use ratatui::layout::Rect;

use crate::collectors::agents::model::{AgentSession, AgentState};
use crate::core::format::span_text;
use crate::core::num::pad_end;
use crate::core::types::{LimitWindow, ToolId};
use crate::state::{State, agent_order, needs_you};
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::{BoxSize, Rows, Surface};
use crate::view::frame::{BoxTitle, Segment};
use crate::view::palette::{
    DIM, GREEN, Inks, MUTED, PANEL, TEXT, WHITE, alert_or, color_ink, fade, ink, tool_color,
};
use crate::view::widgets::{has_reset, limits_for, meter, overview_windows, percent_text};

use super::list::{state_color, state_dot};

const FRAME_ROWS: i32 = 2;
const MARK: &str = "● ";
const PROJECT_GAP: i32 = 2;
const TOOL_GAP: i32 = 4;
const NAME_GAP: i32 = 3;
const WINDOW_LABEL: i32 = 5;
const WINDOW_GAP: i32 = 3;
const METER_LEAST: i32 = 4;
const PERCENT: i32 = 4;

enum Limit<'a> {
    Windows(Vec<&'a LimitWindow>),
    Note(&'static str),
}

/// A line for each tool that has limits, or will once its probe returns.
fn limit_lines<'a>(state: &'a State, tools: &[ToolId]) -> Vec<(ToolId, Limit<'a>)> {
    tools
        .iter()
        .filter_map(|&tool| {
            let resolved = limits_for(tool, state);
            let limit = match resolved.limits {
                Some(limits) => Limit::Windows(overview_windows(limits)),
                None if !tool.has_limits() => return None,
                None if state.limits.contains_key(&tool) => Limit::Note("limits unavailable"),
                None => Limit::Note("checking limits…"),
            };
            Some((tool, limit))
        })
        .collect()
}

/// Sessions the box makes room for before the rest are counted on one line; a taller box lists
/// every session that fits.
const SESSIONS_MOST: i32 = 6;
/// Sessions the box keeps on a short screen, which gives up other boxes before these.
const SESSIONS_LEAST: i32 = 3;

/// The blank row between the sessions and the limits, when both show.
fn limits_gap(limits: i32) -> i32 {
    i32::from(limits > 0)
}

/// The session rows a short screen keeps, which the gap above the limits never takes.
fn least_sessions(sessions: i32) -> i32 {
    sessions.clamp(1, SESSIONS_LEAST)
}

/// As tall as its sessions and limits, so the tokens chart beside it stays short; it grows to
/// list more sessions only when the tab has rows no other box wants.
pub fn glance_size(state: &State, tools: &[ToolId]) -> BoxSize {
    let limits = limit_lines(state, tools).len() as i32;
    let sessions = agent_order(state).len() as i32;
    let rows = |sessions: i32| FRAME_ROWS + sessions.max(1) + limits_gap(limits) + limits;
    BoxSize {
        min_rows: FRAME_ROWS + least_sessions(sessions) + limits,
        min_columns: 30,
        rows: Rows::Fixed(rows(sessions.min(SESSIONS_MOST))),
        max_rows: Some(rows(sessions)),
        weight: None,
    }
}

fn needs_attention(state: AgentState) -> bool {
    matches!(
        state,
        AgentState::Approve | AgentState::YourTurn | AgentState::Stuck
    )
}

/// What a session is doing, in a few words: `approve Bash`, `your turn`, `silent 9m`, or its
/// current call.
fn activity(session: &AgentSession, now: f64) -> String {
    let call = session.doing.as_ref().map(|call| {
        let name = printable(&call.name);
        match call.arg.as_deref().filter(|arg| !arg.is_empty()) {
            Some(arg) => format!("{name} {}", printable(arg)),
            None => name.into_owned(),
        }
    });
    match session.state {
        AgentState::Approve => session
            .doing
            .as_ref()
            .map_or("approve".to_string(), |call| {
                format!("approve {}", printable(&call.name))
            }),
        AgentState::YourTurn => "your turn".to_string(),
        AgentState::Stuck => format!("silent {}", span_text(now - session.state_since, false)),
        AgentState::Working => call.unwrap_or_else(|| "working".to_string()),
        AgentState::Background => call.unwrap_or_else(|| "background".to_string()),
        AgentState::Idle => "idle".to_string(),
    }
}

fn title_segments(state: &State) -> Vec<Segment<'static>> {
    let running = agent_order(state).len();
    if running == 0 {
        return Vec::new();
    }
    let text = match needs_you(state) {
        0 => format!("{running} running"),
        1 => format!("1 needs you · {running} running"),
        need => format!("{need} need you · {running} running"),
    };
    vec![Segment::muted(text)]
}

fn widest(sessions: &[&AgentSession], field: impl Fn(&AgentSession) -> String) -> i32 {
    sessions
        .iter()
        .map(|session| i32::from(width_of(&field(session))))
        .fold(0, i32::max)
}

fn draw_sessions(out: &mut Surface, area: Rect, state: &State, look: &Inks) {
    let (x, y) = (i32::from(area.x), i32::from(area.y));
    let order = agent_order(state);
    if order.is_empty() {
        let note = if state.agents.snapshot.is_none() {
            "looking for agents…"
        } else {
            "no agents running"
        };
        text(out.buf, x, y, note, &look.faint, Some(area));
        return;
    }
    let rows = usize::from(area.height);
    let shown = if order.len() > rows {
        rows.saturating_sub(1)
    } else {
        order.len()
    };
    let listed = &order[..shown];
    let project_x = x + i32::from(width_of(MARK));
    let tool_x = project_x
        + widest(listed, |session| printable(&session.project).into_owned())
        + PROJECT_GAP;
    let activity_x =
        tool_x + widest(listed, |session| session.tool.as_str().to_string()) + TOOL_GAP;
    let right = x + i32::from(area.width);
    let faded: Vec<usize> = (0..listed.len())
        .filter(|&row| !needs_attention(listed[row].state))
        .collect();
    for (row, session) in listed.iter().enumerate() {
        let line_y = y + row as i32;
        let clip = Some(Rect {
            y: line_y as u16,
            height: 1,
            ..area
        });
        let rank = faded
            .iter()
            .position(|&faded| faded == row)
            .map_or(0.0, |at| (at + 1) as f64 / (faded.len() + 1) as f64);
        let (name, doing) = if needs_attention(session.state) {
            (WHITE, TEXT)
        } else {
            (fade(rank, WHITE), fade(rank, MUTED))
        };
        let dot = if needs_attention(session.state) {
            state_color(session.state)
        } else {
            DIM
        };
        text(
            out.buf,
            x,
            line_y,
            state_dot(session.state),
            &ink(dot, PANEL, true, false),
            clip,
        );
        let project = printable(&session.project);
        text(out.buf, project_x, line_y, &project, &color_ink(name), clip);
        let tool = session.tool;
        text(
            out.buf,
            tool_x,
            line_y,
            tool.as_str(),
            &color_ink(tool_color(tool)),
            clip,
        );
        let age = span_text(state.now - session.state_since, false);
        let age_x = right - i32::from(width_of(&age));
        text(out.buf, age_x, line_y, &age, &look.muted, clip);
        let room = age_x - 1 - activity_x;
        let what = truncate(&activity(session, state.now), room.max(0));
        text(out.buf, activity_x, line_y, &what, &color_ink(doing), clip);
    }
    let more = order.len() - shown;
    if more > 0 {
        let line = format!("+{more} more on the Agents tab");
        let line_y = y + shown as i32;
        text(out.buf, x, line_y, &line, &look.faint, Some(area));
    }
}

fn draw_limit(
    out: &mut Surface,
    line: Rect,
    name_width: i32,
    tool: ToolId,
    limit: &Limit,
    now: f64,
    look: &Inks,
) {
    let (x, y) = (i32::from(line.x), i32::from(line.y));
    let clip = Some(line);
    let mut cursor = text(out.buf, x, y, MARK, &color_ink(tool_color(tool)), clip);
    let name = pad_end(tool.display_name(), name_width as usize, " ");
    cursor = text(out.buf, cursor, y, &name, &look.plain, clip);
    let windows = match limit {
        Limit::Note(note) => {
            text(out.buf, cursor, y, note, &look.faint, clip);
            return;
        }
        Limit::Windows(windows) => windows,
    };
    let room = i32::from(line.width) - (cursor - x);
    let fixed = |count: i32| count * (WINDOW_LABEL + 1 + PERCENT) + (count - 1) * WINDOW_GAP;
    let meter_for = |count: i32| (room - fixed(count)) / count.max(1);
    let count = if meter_for(2) >= METER_LEAST { 2 } else { 1 };
    let meter_width = meter_for(count).max(METER_LEAST);
    let leftover = (room - fixed(count) - count * meter_width).max(0);
    for (index, window) in windows.iter().take(count as usize).enumerate() {
        if index > 0 {
            cursor += WINDOW_GAP + leftover;
        }
        let label = pad_end(&printable(&window.label), WINDOW_LABEL as usize, " ");
        cursor = text(out.buf, cursor, y, &label, &look.muted, clip);
        let cells = Rect::new(cursor as u16, line.y, meter_width as u16, 1);
        let share = if has_reset(window, now) {
            0.0
        } else {
            window.used_percent / 100.0
        };
        meter(out.buf, cells, share, PANEL);
        cursor += meter_width + 1;
        let percent = percent_text(window, now);
        let calm = if has_reset(window, now) { MUTED } else { TEXT };
        let ink = color_ink(alert_or(window.used_percent, calm));
        cursor = text(out.buf, cursor, y, &percent, &ink, clip);
    }
}

pub fn draw_glance(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "agents",
        right: title_segments(state),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = out.frame(rect, &title, look).rect;
    let limits = limit_lines(state, tools);
    let rows = i32::from(inner.height);
    let limit_rows = (limits.len() as i32).min(rows - 1).max(0);
    let session_rows = least_sessions(agent_order(state).len() as i32);
    let gap = i32::from(limit_rows > 0 && rows - limit_rows > session_rows);
    let sessions = Rect {
        height: (rows - limit_rows - gap).max(0) as u16,
        ..inner
    };
    draw_sessions(out, sessions, state, look);
    let name_width = limits
        .iter()
        .map(|(tool, _)| i32::from(width_of(tool.display_name())))
        .fold(0, i32::max)
        + NAME_GAP;
    let first = i32::from(inner.y) + rows - limit_rows;
    for (index, (tool, limit)) in limits.iter().take(limit_rows as usize).enumerate() {
        let line = Rect {
            y: (first + index as i32) as u16,
            height: 1,
            ..inner
        };
        draw_limit(out, line, name_width, *tool, limit, state.now, look);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::Limits;
    use crate::state::{LimitsState, LogLimits, fixture_state};
    use crate::view::agents::fixtures::{SIX, with_agents};
    use crate::view::testing::App;

    fn overview(state: State, columns: u16, rows: u16) -> App {
        let mut state = state;
        state.tab = 0;
        App::open(state, columns, rows)
    }

    fn line_with<'a>(lines: &'a [String], needle: &str) -> &'a str {
        lines
            .iter()
            .find(|line| line.contains(needle))
            .map_or("", String::as_str)
    }

    /// The column of the last character before the agents box's right border.
    fn agents_text_end(line: &str) -> usize {
        let chars: Vec<char> = line.chars().collect();
        let border = (2..chars.len())
            .find(|&at| chars[at] == '│')
            .expect("a border");
        (0..border)
            .rev()
            .find(|&at| chars[at] != ' ')
            .expect("text")
    }

    #[test]
    fn limit_rows_end_flush_with_the_session_ages_however_wide_the_box() {
        for columns in [120, 154] {
            let lines = overview(with_agents(SIX), columns, 40).screen();
            let ages = agents_text_end(line_with(&lines, "● hometop"));
            let codex = lines
                .iter()
                .find(|line| line.contains("● Codex") && line.contains('■'))
                .expect("the codex limit row");
            let limit = agents_text_end(codex);
            assert_eq!(limit, ages, "at {columns} columns");
        }
    }

    /// The six fixture sessions twice over, the copies under ids of their own.
    fn twelve_sessions() -> State {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        let copies: Vec<_> = snapshot
            .sessions
            .iter()
            .map(|session| AgentSession {
                id: format!("{}-copy", session.id),
                ..session.clone()
            })
            .collect();
        snapshot.sessions.extend(copies);
        state
    }

    fn session_lines(screen: &str) -> usize {
        screen
            .lines()
            .filter(|line| line.contains("│ ● ") || line.contains("│ ○ "))
            .filter(|line| !line.contains('■'))
            .count()
    }

    #[test]
    fn the_box_makes_room_for_six_sessions_and_counts_the_rest_on_one_line() {
        let all_six = overview(with_agents(SIX), 120, 56).text();
        assert_eq!(session_lines(&all_six), 6, "{all_six}");
        assert!(!all_six.contains("more on the Agents tab"), "{all_six}");
        let twelve = overview(twelve_sessions(), 120, 56).text();
        assert_eq!(session_lines(&twelve), 5, "{twelve}");
        assert!(twelve.contains("+7 more on the Agents tab"), "{twelve}");
    }

    #[test]
    fn with_the_row_below_hidden_the_box_lists_every_session_that_fits() {
        let mut app = overview(twelve_sessions(), 154, 59);
        app.press("6");
        app.press("7");
        let tall = app.text();
        assert!(!tall.contains("more on the Agents tab"), "{tall}");
        assert_eq!(session_lines(&tall), 12, "{tall}");
    }

    #[test]
    fn each_tools_limits_sit_on_one_line_along_the_bottom() {
        let lines = overview(with_agents(SIX), 120, 40).screen();
        let claude = line_with(&lines, "│ ● Claude ");
        assert!(
            claude.contains("5h ") && claude.contains("week "),
            "{claude}"
        );
        assert!(claude.contains("5%") && claude.contains("53%"), "{claude}");
        assert!(line_with(&lines, "│ ● Codex ").contains("31%"));
        let top = lines
            .iter()
            .position(|line| line.contains("┤²agents├"))
            .expect("top");
        let bottom = (top + 1..lines.len())
            .find(|&row| lines[row].starts_with(" ╰"))
            .expect("bottom");
        assert!(
            lines[bottom - 1].contains("│ ● Copilot"),
            "{}",
            lines[bottom - 1]
        );
    }

    #[test]
    fn a_window_label_from_a_probe_draws_without_its_control_characters() {
        let mut state = fixture_state();
        let claude = state
            .limits
            .get_mut(&ToolId::Claude)
            .expect("claude limits");
        let windows = &mut claude.value.as_mut().expect("windows").windows;
        windows[0].label = "5h\u{202e}\u{2028}".to_string();
        let app = overview(state, 120, 40);
        let line = line_with(&app.screen(), "│ ● Claude ").to_string();
        assert!(line.contains("5h "), "{line}");
        assert!(!line.contains(['\u{202e}', '\u{2028}']), "{line:?}");
    }

    #[test]
    fn a_tool_whose_probe_has_not_returned_says_so() {
        let mut state = fixture_state();
        state.limits.remove(&ToolId::Claude);
        let lines = overview(state, 120, 40).screen();
        assert!(line_with(&lines, "│ ● Claude").contains("checking limits…"));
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
        let lines = overview(state, 120, 40).screen();
        assert!(line_with(&lines, "│ ● Codex").contains("44%"));
    }

    #[test]
    fn a_window_that_has_reset_shows_a_dash_not_its_old_percentage() {
        let mut state = fixture_state();
        let now = state.now;
        let claude = state.limits.get_mut(&ToolId::Claude).expect("claude");
        let limits = claude.value.as_mut().expect("limits");
        let five_hour = limits
            .windows
            .iter_mut()
            .find(|window| window.id == "5h")
            .expect("5h");
        five_hour.used_percent = 95.0;
        five_hour.resets_at = Some(now - 60_000.0);
        let lines = overview(state, 120, 40).screen();
        let claude = line_with(&lines, "│ ● Claude");
        assert!(!claude.contains("95%") && claude.contains('—'), "{claude}");
    }

    #[test]
    fn with_no_agents_the_box_says_so() {
        let mut state = with_agents(SIX);
        if let Some(snapshot) = state.agents.snapshot.as_mut() {
            snapshot.sessions.clear();
        }
        let screen = overview(state, 120, 40).text();
        assert!(screen.contains("no agents running"), "{screen}");
        assert!(
            overview(fixture_state(), 120, 40)
                .text()
                .contains("looking for agents…")
        );
    }

    #[test]
    fn the_80x24_overview_still_shows_the_agents_box() {
        let screen = overview(with_agents(SIX), 80, 24).text();
        assert!(screen.contains("²agents"), "{screen}");
        assert!(screen.contains("hometop"), "{screen}");
    }

    #[test]
    fn however_short_the_screen_the_box_lists_its_least_sessions() {
        for rows in 20..60 {
            let screen = overview(with_agents(SIX), 120, rows).text();
            if screen.contains("┤²agents├") {
                let counted = usize::from(screen.contains("more on the Agents tab"));
                let session_rows = session_lines(&screen) + counted;
                assert!(
                    session_rows >= SESSIONS_LEAST as usize,
                    "{rows} rows:\n{screen}"
                );
            }
        }
    }
}
