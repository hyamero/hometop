//! The agents box: the running sessions grouped by what each needs, the selected one raised.

use ratatui::layout::Rect;

use crate::collectors::agents::model::{AGENT_TOOLS, AgentSession, AgentState};
use crate::core::format::span_text;
use crate::state::{State, agent_order, selected_agent};
use crate::ui::draw::paint;
use crate::ui::text::{printable, text, truncate, width_of, wrap};
use crate::view::boxes::Surface;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, menu_button};
use crate::view::palette::{
    AMBER, DIM, GREEN, Inks, MUTED, PANEL, RAISED, RED, TEXT, WHITE, alert_or, fade, ink,
    tool_color,
};

const MARKER_COLUMNS: i32 = 4;
const MIN_PROJECT_COLUMNS: i32 = 6;
const FINISHED_NAMES: usize = 3;

/// The group a state is listed under, and its heading's colour.
fn group(state: AgentState) -> (&'static str, u32) {
    match state {
        AgentState::Approve | AgentState::YourTurn => ("needs you", WHITE),
        AgentState::Stuck => ("looks stuck", WHITE),
        AgentState::Working => ("working", MUTED),
        AgentState::Background => ("background", MUTED),
        AgentState::Idle => ("idle", MUTED),
    }
}

pub(super) fn state_color(state: AgentState) -> u32 {
    match state {
        AgentState::Approve | AgentState::YourTurn => AMBER,
        AgentState::Stuck => RED,
        AgentState::Working => MUTED,
        AgentState::Background | AgentState::Idle => DIM,
    }
}

pub(super) fn state_dot(state: AgentState) -> &'static str {
    match state {
        AgentState::Approve | AgentState::YourTurn | AgentState::Stuck => "●",
        AgentState::Working | AgentState::Background | AgentState::Idle => "○",
    }
}

fn needs_attention(state: AgentState) -> bool {
    matches!(
        state,
        AgentState::Approve | AgentState::YourTurn | AgentState::Stuck
    )
}

enum Line<'a> {
    Heading(&'static str, usize, u32),
    Session {
        row: usize,
        session: &'a AgentSession,
        /// How far down the fade ramp the project name sits.
        rank: f64,
    },
    Title(usize, &'a AgentSession),
    Gap,
}

/// The list's lines for `rows` rows of a box `box_rows` tall inside: titles only when every
/// session can have one (`box_rows ≥ 2 × sessions + groups + 2`), and a gap between groups when
/// that still fits.
fn list_lines<'a>(order: &[&'a AgentSession], rows: i32, box_rows: i32) -> Vec<Line<'a>> {
    let mut groups: Vec<(&'static str, u32, Vec<usize>)> = Vec::new();
    for (row, session) in order.iter().enumerate() {
        let (label, color) = group(session.state);
        match groups.last_mut() {
            Some((last, _, rows)) if *last == label => rows.push(row),
            _ => groups.push((label, color, vec![row])),
        }
    }
    let sessions = order.len() as i32;
    let titles = box_rows >= 2 * sessions + groups.len() as i32 + 2;
    let used = sessions * if titles { 2 } else { 1 } + groups.len() as i32;
    let gaps = titles && used + groups.len() as i32 - 1 < rows;
    let faded: Vec<usize> = (0..order.len())
        .filter(|&row| !needs_attention(order[row].state))
        .collect();
    let rank = |row: usize| {
        let at = faded.iter().position(|&faded| faded == row);
        at.map_or(0.0, |at| (at + 1) as f64 / (faded.len() + 1) as f64)
    };
    let mut lines = Vec::new();
    for (index, (label, color, rows)) in groups.iter().enumerate() {
        if gaps && index > 0 {
            lines.push(Line::Gap);
        }
        lines.push(Line::Heading(label, rows.len(), *color));
        for &row in rows {
            let session = order[row];
            lines.push(Line::Session {
                row,
                session,
                rank: rank(row),
            });
            if titles {
                lines.push(Line::Title(row, session));
            }
        }
    }
    lines
}

/// The first line shown: the top, or far enough down that the selected session and its title
/// fit.
fn scroll(lines: &[Line], selected: usize, rows: usize) -> usize {
    let at = lines
        .iter()
        .position(|line| matches!(line, Line::Session { row, .. } if *row == selected));
    let Some(at) = at else {
        return 0;
    };
    let end = match lines.get(at + 1) {
        Some(Line::Title(..)) => at + 1,
        _ => at,
    };
    (end + 1).saturating_sub(rows)
}

struct Columns {
    project: i32,
    tool: Option<i32>,
    age: i32,
    share: i32,
}

fn share_of(session: &AgentSession) -> Option<f64> {
    let (used, window) = session.context.filter(|(_, window)| *window > 0.0)?;
    Some((used / window * 100.0).round()).filter(|percent| percent.is_finite())
}

fn share_label(percent: f64) -> String {
    format!("{percent}%")
}

fn share_text(session: &AgentSession) -> String {
    share_of(session).map_or_else(String::new, share_label)
}

fn age_of(session: &AgentSession, now: f64) -> String {
    span_text(now - session.state_since, false)
}

fn columns_for(order: &[&AgentSession], width: i32, now: f64) -> Columns {
    let widest = |text: &dyn Fn(&AgentSession) -> String| {
        let widths = order
            .iter()
            .map(|session| i32::from(width_of(&text(session))));
        widths.max().unwrap_or(0)
    };
    let project = widest(&|session| printable(&session.project).into_owned());
    let tool = widest(&|session| session.tool.as_str().to_string());
    let age = widest(&|session| age_of(session, now));
    let share = widest(&share_text);
    let room = width - MARKER_COLUMNS - age - 1;
    let fits = |taken: i32| room - taken >= MIN_PROJECT_COLUMNS.min(project);
    let (share, with_tool) = if share > 0 && fits(tool + 1 + share + 1) {
        (share, true)
    } else if fits(tool + 1) {
        (0, true)
    } else {
        (0, false)
    };
    let beside = room - if share > 0 { share + 1 } else { 0 };
    let project_room = if with_tool { beside - tool - 1 } else { beside };
    let project = project.min(project_room).max(0);
    Columns {
        project,
        tool: with_tool.then_some(MARKER_COLUMNS + project + 1),
        age,
        share,
    }
}

struct Row<'a> {
    session: &'a AgentSession,
    rank: f64,
    selected: bool,
}

fn draw_row(out: &mut Surface, inner: Rect, y: i32, row: &Row, columns: &Columns, now: f64) {
    let session = row.session;
    let background = if row.selected { RAISED } else { PANEL };
    if row.selected {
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
    if row.selected {
        text(out.buf, x, y, "▸", &pen(WHITE, true), clip);
    }
    let dot = state_color(session.state);
    text(
        out.buf,
        x + 2,
        y,
        state_dot(session.state),
        &pen(dot, false),
        clip,
    );
    let project = if needs_attention(session.state) {
        WHITE
    } else {
        fade(row.rank, WHITE)
    };
    let name = truncate(&printable(&session.project), columns.project);
    text(
        out.buf,
        x + MARKER_COLUMNS,
        y,
        &name,
        &pen(project, row.selected),
        clip,
    );
    if let Some(tool_x) = columns.tool {
        let tool = session.tool;
        text(
            out.buf,
            x + tool_x,
            y,
            tool.as_str(),
            &pen(tool_color(tool), false),
            clip,
        );
    }
    let right = x + i32::from(inner.width);
    let age = age_of(session, now);
    text(
        out.buf,
        right - i32::from(width_of(&age)),
        y,
        &age,
        &pen(MUTED, false),
        clip,
    );
    if let Some(percent) = share_of(session).filter(|_| columns.share > 0) {
        let share = share_label(percent);
        let share_x = right - columns.age - 1 - i32::from(width_of(&share));
        text(
            out.buf,
            share_x,
            y,
            &share,
            &pen(alert_or(percent, MUTED), false),
            clip,
        );
    }
}

/// `finished today · N` and as many of the three latest projects as fit in `columns`.
fn finished_line(state: &State, columns: i32) -> Option<String> {
    let snapshot = state.agents.snapshot.as_ref()?;
    let mut finished: Vec<_> = snapshot
        .finished_today
        .iter()
        .filter(|session| !state.config.unticked_tools.contains(&session.tool))
        .collect();
    if finished.is_empty() {
        return None;
    }
    finished.sort_by(|a, b| b.finished_at.total_cmp(&a.finished_at));
    let count = format!("finished today · {}", finished.len());
    let mut line = count.clone();
    let mut names: Vec<String> = Vec::new();
    for session in finished.iter().take(FINISHED_NAMES) {
        names.push(printable(&session.project).into_owned());
        let longer = format!("{count}  {}", names.join(", "));
        if i32::from(width_of(&longer)) > columns {
            break;
        }
        line = longer;
    }
    Some(truncate(&line, columns))
}

fn looking_for(state: &State) -> String {
    let ticked: Vec<&str> = AGENT_TOOLS
        .iter()
        .filter(|tool| !state.config.unticked_tools.contains(tool))
        .map(|tool| tool.display_name())
        .collect();
    format!("looking for {}", ticked.join(", "))
}

fn draw_empty(out: &mut Surface, inner: Rect, state: &State, look: &Inks) {
    let (x, y) = (i32::from(inner.x), i32::from(inner.y));
    let clip = Some(inner);
    text(out.buf, x, y, "no agents running", &look.plain, clip);
    let lines = wrap(&looking_for(state), i32::from(inner.width));
    for (index, line) in lines.iter().enumerate() {
        text(out.buf, x, y + 1 + index as i32, line, &look.faint, clip);
    }
}

pub(super) fn draw_list(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let order = agent_order(state);
    let running = (!order.is_empty()).then(|| Segment::muted(format!("{} running", order.len())));
    let title = BoxTitle {
        number: Some(number),
        name: "agents",
        buttons: vec![menu_button()],
        right: running.into_iter().collect(),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let finished = finished_line(state, i32::from(inner.width));
    let footer = i32::from(finished.is_some());
    if let Some(line) = &finished {
        let y = i32::from(inner.bottom()) - 1;
        text(
            out.buf,
            i32::from(inner.x),
            y,
            line,
            &look.faint,
            Some(inner),
        );
    }
    if order.is_empty() {
        draw_empty(out, inner, state, look);
        return;
    }
    let rows = (i32::from(inner.height) - footer).max(0);
    let lines = list_lines(&order, rows, i32::from(inner.height));
    let selected_id = selected_agent(state).map(|session| session.id.as_str());
    let selected = order
        .iter()
        .position(|session| Some(session.id.as_str()) == selected_id);
    let first = scroll(&lines, selected.unwrap_or(0), rows as usize);
    let columns = columns_for(&order, i32::from(inner.width), state.now);
    let x = i32::from(inner.x);
    let shown = lines.iter().skip(first).take(rows as usize);
    for (index, line) in shown.enumerate() {
        let y = i32::from(inner.y) + index as i32;
        match line {
            Line::Heading(label, count, color) => {
                let heading = format!("{label} · {count}");
                text(
                    out.buf,
                    x,
                    y,
                    &heading,
                    &ink(*color, PANEL, true, false),
                    Some(inner),
                );
            }
            Line::Session { row, session, rank } => {
                let row_view = Row {
                    session,
                    rank: *rank,
                    selected: Some(*row) == selected,
                };
                draw_row(out, inner, y, &row_view, &columns, state.now);
                clicks_select(out, inner, y, *row);
            }
            Line::Title(row, session) => {
                let title = session.title.as_deref().map(printable).unwrap_or_default();
                let room = i32::from(inner.width) - MARKER_COLUMNS;
                let shown = truncate(&title, room);
                text(
                    out.buf,
                    x + MARKER_COLUMNS,
                    y,
                    &shown,
                    &look.faint,
                    Some(inner),
                );
                clicks_select(out, inner, y, *row);
            }
            Line::Gap => {}
        }
    }
}

fn clicks_select(out: &mut Surface, inner: Rect, y: i32, row: usize) {
    let x = i32::from(inner.x) - 1;
    let columns = i32::from(inner.width) + 2;
    out.clicks
        .on_cells(x, y, columns, 1, Action::SelectAgent(row));
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::core::types::ToolId;
    use crate::state::{Selected, fixture_state};
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{SIX, drawn, find, lines, with_agents};
    use crate::view::palette::{AMBER, FAINT, MUTED, PANEL, RAISED, RED, inks};

    fn list(state: &State, columns: u16, rows: u16) -> Buffer {
        drawn(columns, rows, |out, rect| {
            draw_list(out, rect, 1, state, inks())
        })
    }

    fn row_of(buf: &Buffer, needle: &str) -> u16 {
        find(buf, needle)
            .unwrap_or_else(|| panic!("{needle}\n{}", lines(buf).join("\n")))
            .1
    }

    fn fg(buf: &Buffer, x: u16, y: u16) -> Option<u32> {
        rgb_of(buf[(x, y)].fg)
    }

    fn dot_color(buf: &Buffer, project: &str) -> Option<u32> {
        let y = row_of(buf, project);
        let x = (0..buf.area.width).find(|&x| matches!(buf[(x, y)].symbol(), "●" | "○"))?;
        fg(buf, x, y)
    }

    #[test]
    fn groups_come_in_attention_order_with_counts() {
        let buf = list(&with_agents(SIX), 56, 30);
        let screen = lines(&buf).join("\n");
        let needs = row_of(&buf, "needs you · 2");
        let stuck = row_of(&buf, "looks stuck · 1");
        let working = row_of(&buf, "working · 3");
        assert!(needs < stuck && stuck < working, "{screen}");
        assert!(
            row_of(&buf, "hometop") < row_of(&buf, "dotfiles"),
            "{screen}"
        );
        assert!(stuck < row_of(&buf, "research") && row_of(&buf, "research") < working);
        assert!(!screen.contains("idle ·") && !screen.contains("background ·"));
        assert!(screen.contains("6 running"), "{screen}");
        assert!(
            screen.contains("finished today · 5  notes-site, scratch, dotfiles"),
            "{screen}"
        );
        assert_eq!(dot_color(&buf, "hometop"), Some(AMBER));
        assert_eq!(dot_color(&buf, "dotfiles"), Some(AMBER));
        assert_eq!(dot_color(&buf, "research"), Some(RED));
        assert_eq!(dot_color(&buf, "api-gateway"), Some(MUTED));
        let (x, y) = find(&buf, "claude").expect("a tool name");
        assert_eq!(fg(&buf, x, y), Some(crate::view::palette::CLAY));
    }

    #[test]
    fn titles_show_only_when_the_box_is_tall_enough() {
        let state = with_agents(SIX);
        let tall = list(&state, 40, 2 + 2 * 6 + 3 + 2);
        assert!(
            find(&tall, "agents tab design").is_some(),
            "{:#?}",
            lines(&tall)
        );
        let (x, y) = find(&tall, "agents tab design").expect("the title");
        assert_eq!(fg(&tall, x, y), Some(FAINT));
        let short = list(&state, 40, 2 + 2 * 6 + 3 + 1);
        assert!(
            find(&short, "agents tab design").is_none(),
            "{:#?}",
            lines(&short)
        );
        assert!(find(&short, "blog").is_some(), "{:#?}", lines(&short));
    }

    #[test]
    fn the_selected_row_is_raised_and_marked() {
        let mut state = with_agents(SIX);
        let first = list(&state, 40, 30);
        assert!(lines(&first)[usize::from(row_of(&first, "hometop"))].contains('▸'));
        state.agents.selected = Some(Selected::Session("claude:b2".to_string()));
        let buf = list(&state, 40, 30);
        let (x, y) = find(&buf, "dotfiles").expect("the dotfiles row");
        assert!(lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(RAISED));
        assert_eq!(rgb_of(buf[(1, y)].bg), Some(RAISED));
        let (x, y) = find(&buf, "hometop").expect("the hometop row");
        assert!(!lines(&buf)[usize::from(y)].contains('▸'));
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(PANEL));
    }

    #[test]
    fn an_empty_list_says_what_it_looks_for() {
        let mut state = fixture_state();
        let buf = list(&state, 60, 10);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("no agents running"), "{screen}");
        let looking = "looking for Claude, Codex, OpenCode, Gemini";
        let (x, y) = find(&buf, looking).unwrap_or_else(|| panic!("{screen}"));
        assert_eq!(fg(&buf, x, y), Some(FAINT));
        state.config.unticked_tools = vec![ToolId::Codex];
        let screen = lines(&list(&state, 60, 10)).join("\n");
        assert!(
            screen.contains("looking for Claude, OpenCode, Gemini"),
            "{screen}"
        );
    }

    #[test]
    fn ages_never_go_negative() {
        assert_eq!(span_text(-1.0, false), "0s");
        assert_eq!(span_text(f64::NAN, false), "0s");
        let mut state = with_agents(SIX);
        let now = state.now;
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        for session in &mut snapshot.sessions {
            session.state_since = now + 90_000.0;
        }
        snapshot.sessions[1].state_since = f64::NAN;
        let buf = list(&state, 40, 30);
        for project in [
            "hometop",
            "dotfiles",
            "research",
            "api-gateway",
            "infra",
            "blog",
        ] {
            let row = &lines(&buf)[usize::from(row_of(&buf, project))];
            assert!(row.trim_end_matches(['│', ' ']).ends_with(" 0s"), "{row}");
        }
        let screen = lines(&buf).join("\n");
        assert!(!screen.contains("NaN"), "{screen}");
    }

    #[test]
    fn each_row_shows_its_context_share() {
        let buf = list(&with_agents(SIX), 56, 30);
        let row = &lines(&buf)[usize::from(row_of(&buf, "hometop"))];
        assert!(row.contains("64%"), "{row}");
    }

    #[test]
    fn a_full_context_reads_red() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.sessions[0].context = Some((196_000.0, 200_000.0));
        let buf = list(&state, 56, 30);
        let y = row_of(&buf, "98%");
        let x = find(&buf, "98%").expect("the share").0;
        assert_eq!(fg(&buf, x, y), Some(RED));
        let calm = list(&with_agents(SIX), 56, 30);
        let (x, y) = find(&calm, "64%").expect("the share");
        assert_eq!(fg(&calm, x, y), Some(MUTED));
    }

    #[test]
    fn a_share_reads_amber_from_seventy() {
        for (used, colour) in [(138_000.0, MUTED), (140_000.0, AMBER)] {
            let mut state = with_agents(SIX);
            let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
            snapshot.sessions[0].context = Some((used, 200_000.0));
            let buf = list(&state, 56, 30);
            let share = format!("{}%", used / 2_000.0);
            let (x, y) = find(&buf, &share).expect("the share");
            assert_eq!(fg(&buf, x, y), Some(colour), "{share}");
        }
    }

    #[test]
    fn a_context_that_is_not_a_number_leaves_the_column_blank() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        for session in &mut snapshot.sessions {
            session.context = None;
        }
        snapshot.sessions[0].context = Some((f64::NAN, 200_000.0));
        snapshot.sessions[1].context = Some((f64::INFINITY, 200_000.0));
        let screen = lines(&list(&state, 56, 30)).join("\n");
        assert!(!screen.contains('%'), "{screen}");
    }

    #[test]
    fn no_context_leaves_the_column_blank() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        for session in &mut snapshot.sessions {
            session.context = None;
        }
        snapshot.sessions[0].context = Some((10.0, 0.0));
        let screen = lines(&list(&state, 56, 30)).join("\n");
        assert!(!screen.contains('%'), "{screen}");
    }

    #[test]
    fn a_narrow_row_keeps_the_age_over_the_share() {
        let state = with_agents(SIX);
        let wide = lines(&list(&state, 56, 30)).join("\n");
        assert!(wide.contains("64%"), "{wide}");
        let buf = list(&state, 28, 30);
        let row = &lines(&buf)[usize::from(row_of(&buf, "hometop"))];
        assert!(!row.contains('%'), "{row}");
        assert!(row.contains("claude"), "{row}");
        assert!(row.trim_end_matches(['│', ' ']).ends_with("4m"), "{row}");
    }

    #[test]
    fn a_narrow_list_truncates_the_project_before_dropping_the_share() {
        let buf = list(&with_agents(SIX), 34, 30);
        let screen = lines(&buf).join("\n");
        let row = &lines(&buf)[usize::from(row_of(&buf, "api-"))];
        assert!(row.contains("api-") && row.contains('…'), "{screen}");
        assert!(row.contains("codex") && row.contains("47%"), "{screen}");
        assert!(
            row.trim_end_matches(['│', ' ']).ends_with("38s"),
            "{screen}"
        );
        assert!(screen.contains("64%"), "{screen}");
    }
}
