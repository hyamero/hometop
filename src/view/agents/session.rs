//! The session box: what the selected session needs, its context and tokens, and its last tool
//! calls.

use std::borrow::Cow;

use ratatui::layout::Rect;

use crate::collectors::agents::model::{AgentSession, AgentState, Outcome, ToolCall};
use crate::core::format::{compact_tokens, money, span_text};
use crate::core::num::pad_start;
use crate::core::time::local;
use crate::core::types::ToolId;
use crate::state::{State, selected_agent};
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::agents::list::{state_color, state_dot};
use crate::view::boxes::Surface;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, superscript};
use crate::view::palette::{
    FAINT, GREEN, Inks, MUTED, PANEL, RED, TEXT, WHITE, alert_or, fade, ink, tool_color,
};
use crate::view::widgets::{meter, tool_summary, usage_text};

const OPENCODE_HIDES_CALLS: &str = "OpenCode doesn't share its tool calls with hometop";
const NO_CALLS: &str = "no tool calls yet";
/// What `draw_box_frame` draws on the title row besides the name and the right-hand label: the
/// corners, the rule beside each, both pairs of brackets and the space between them.
pub(super) const TITLE_CHROME_COLUMNS: i32 = 9;
const TITLE_PART_COLUMNS: i32 = 24;
const TOOL_NAME_COLUMNS: i32 = 24;
/// A call that took longer than this shows how long.
const SLOW_CALL_MS: f64 = 5_000.0;
const MIN_TIMELINE_ROWS: i32 = 3;
/// The title, the context and its meter, the tokens and the timeline's heading.
const SECTION_ROWS: i32 = 5;
const SECTION_GAPS: i32 = 4;
/// Older timeline rows fade towards the floor, but never all the way.
const OLDEST_FADE: f64 = 0.8;

/// A run of text in one colour. Runs that may be cut give way, lowest `cut` first, so the runs
/// after them still fit.
pub(super) struct Run<'a> {
    text: Cow<'a, str>,
    color: u32,
    bold: bool,
    cut: Option<u8>,
}

/// Arguments give way before tool names.
const ARGUMENT_CUT: u8 = 0;
const NAME_CUT: u8 = 1;
/// A run cut narrower than this is left out: a lone `…` says nothing.
const MIN_CUT_COLUMNS: i32 = 2;

pub(super) fn run<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        text: text.into(),
        color,
        bold: false,
        cut: None,
    }
}

pub(super) fn bold<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        bold: true,
        ..run(text, color)
    }
}

pub(super) fn flexible<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        cut: Some(ARGUMENT_CUT),
        ..run(text, color)
    }
}

fn width(text: &str) -> i32 {
    i32::from(width_of(text))
}

/// Each run's text, cut so all of them fit in `columns` where cutting can make them fit.
fn fitted<'a>(runs: &'a [Run], columns: i32) -> Vec<Cow<'a, str>> {
    let mut widths: Vec<i32> = runs.iter().map(|run| width(&run.text)).collect();
    let mut over = widths.iter().sum::<i32>() - columns;
    let mut order: Vec<usize> = (0..runs.len())
        .filter(|&at| runs[at].cut.is_some())
        .collect();
    order.sort_by_key(|&at| runs[at].cut);
    for at in order {
        if over <= 0 {
            break;
        }
        let cut = over.min(widths[at]);
        widths[at] -= cut;
        over -= cut;
    }
    runs.iter()
        .zip(widths)
        .map(|(run, columns)| {
            if columns >= width(&run.text) {
                Cow::Borrowed(run.text.as_ref())
            } else if columns < MIN_CUT_COLUMNS {
                Cow::Borrowed("")
            } else {
                Cow::Owned(truncate(&run.text, columns))
            }
        })
        .collect()
}

/// Draws `runs` from `x` within `columns`; returns the column after the last.
pub(super) fn draw_runs(
    out: &mut Surface,
    x: i32,
    y: i32,
    columns: i32,
    runs: &[Run],
    clip: Rect,
) -> i32 {
    let mut cursor = x;
    for (run, shown) in runs.iter().zip(fitted(runs, columns)) {
        let ink = ink(run.color, PANEL, run.bold, false);
        cursor = text(out.buf, cursor, y, &shown, &ink, Some(clip));
    }
    cursor
}

/// `runs` on the left of row `y` and `right` against the right edge, the left cut to leave it room.
fn draw_split(out: &mut Surface, inner: Rect, y: i32, runs: &[Run], right: &[Run]) {
    let right_width: i32 = right.iter().map(|run| width(&run.text)).sum();
    let x = i32::from(inner.x);
    let columns = i32::from(inner.width);
    let room = if right_width > 0 {
        columns - right_width - 1
    } else {
        columns
    };
    draw_runs(out, x, y, room, runs, inner);
    if right_width > 0 && right_width <= columns {
        draw_runs(out, x + columns - right_width, y, right_width, right, inner);
    }
}

fn clock_of(at: f64) -> String {
    local(at).map_or_else(
        || "--:--".to_string(),
        |at| {
            let hours = pad_start(&at.hours.to_string(), 2, "0");
            let minutes = pad_start(&at.minutes.to_string(), 2, "0");
            format!("{hours}:{minutes}")
        },
    )
}

fn call_runs<'a>(call: &'a ToolCall, name: u32, arg: u32) -> Vec<Run<'a>> {
    let mut runs = vec![Run {
        cut: Some(NAME_CUT),
        ..run(truncate(&printable(&call.name), TOOL_NAME_COLUMNS), name)
    }];
    if let Some(argument) = call.arg.as_deref().filter(|arg| !arg.is_empty()) {
        runs.push(flexible(format!(" {}", printable(argument)), arg));
    }
    runs
}

fn last_call(session: &AgentSession) -> Option<&ToolCall> {
    session.doing.as_ref().or(session.timeline.last())
}

fn state_lines<'a>(session: &'a AgentSession, now: f64) -> Vec<Vec<Run<'a>>> {
    let dot = dot_run(session);
    let lasted = span_text(now - session.state_since, false);
    let finished = || {
        vec![run(
            format!("  finished its turn at {}", clock_of(session.state_since)),
            FAINT,
        )]
    };
    let doing = |label: &'static str| {
        let mut first = vec![dot_run(session), bold(label, WHITE), run(" · ", MUTED)];
        let since = session
            .doing
            .as_ref()
            .map_or(session.state_since, |call| call.at);
        if let Some(call) = &session.doing {
            first.extend(call_runs(call, MUTED, TEXT));
            first.push(run(" · ", MUTED));
        }
        first.push(run(span_text(now - since, false), MUTED));
        vec![first]
    };
    match session.state {
        AgentState::Approve => {
            let precise = span_text(now - session.state_since, true);
            let mut lines = vec![vec![
                dot,
                bold(" waiting for your approval", WHITE),
                run(format!(" · for {precise}"), MUTED),
            ]];
            if let Some(call) = &session.doing {
                let mut pending = vec![run("  ", TEXT)];
                pending.extend(call_runs(call, MUTED, TEXT));
                lines.push(pending);
            }
            lines.push(vec![flexible(
                "  answer it in the terminal running this session",
                FAINT,
            )]);
            lines
        }
        AgentState::YourTurn => vec![
            vec![
                dot,
                bold(" your turn", WHITE),
                run(format!(" · for {lasted}"), MUTED),
            ],
            finished(),
        ],
        AgentState::Idle => vec![
            vec![
                dot,
                bold(" idle", WHITE),
                run(format!(" · for {lasted}"), MUTED),
            ],
            finished(),
        ],
        AgentState::Stuck => {
            let mut lines = vec![vec![
                dot,
                bold(" looks stuck", WHITE),
                run(format!(" · silent for {lasted}"), MUTED),
            ]];
            if let Some(call) = last_call(session) {
                let mut seen = vec![run("  last seen ", FAINT)];
                seen.extend(call_runs(call, MUTED, TEXT));
                lines.push(seen);
            }
            lines
        }
        AgentState::Working => doing(" working"),
        AgentState::Background => doing(" background"),
    }
}

fn dot_run(session: &AgentSession) -> Run<'static> {
    run(state_dot(session.state), state_color(session.state))
}

fn outcome_text(call: &ToolCall, now: f64) -> (String, u32) {
    match &call.outcome {
        Outcome::Pending => (span_text(now - call.at, false), TEXT),
        Outcome::Done {
            took_ms: Some(took),
        } if *took > SLOW_CALL_MS => (format!("✓ {}", span_text(*took, false)), FAINT),
        Outcome::Done { .. } => ("✓".to_string(), FAINT),
        Outcome::Failed => ("✗".to_string(), RED),
        Outcome::Subagent { calls: Some(1) } => ("↳ 1 call · done".to_string(), FAINT),
        Outcome::Subagent { calls: Some(calls) } => (format!("↳ {calls} calls · done"), FAINT),
        Outcome::Subagent { calls: None } => ("↳ done".to_string(), FAINT),
    }
}

fn draw_timeline(
    out: &mut Surface,
    inner: Rect,
    y: i32,
    rows: i32,
    session: &AgentSession,
    now: f64,
) {
    let shown = rows.max(0) as usize;
    let calls = &session.timeline[session.timeline.len().saturating_sub(shown)..];
    let last = calls.len().saturating_sub(1).max(1) as f64;
    for (index, call) in calls.iter().enumerate() {
        let age = (1.0 - index as f64 / last) * OLDEST_FADE;
        let pending = call.outcome == Outcome::Pending;
        let (mark, mark_color) = if pending {
            (state_dot(session.state), state_color(session.state))
        } else {
            ("·", FAINT)
        };
        let (result, result_color) = outcome_text(call, now);
        let result_color = if pending {
            state_color(session.state)
        } else {
            result_color
        };
        let mut runs = vec![
            run(clock_of(call.at), FAINT),
            run(" ", FAINT),
            run(mark, mark_color),
            run(" ", FAINT),
        ];
        let name = if pending { WHITE } else { fade(age, WHITE) };
        runs.extend(call_runs(call, name, fade(age, TEXT)));
        draw_split(
            out,
            inner,
            y + index as i32,
            &runs,
            &[run(result, result_color)],
        );
    }
}

fn context_runs(session: &AgentSession) -> (Vec<Run<'static>>, Option<f64>) {
    match session.context.filter(|(_, window)| *window > 0.0) {
        Some((used, window)) => {
            let percent = (used / window * 100.0).round();
            let numbers = format!(
                "{} of {} · {}%",
                compact_tokens(used),
                compact_tokens(window),
                percent
            );
            (
                vec![run(numbers, alert_or(percent, TEXT))],
                Some(used / window),
            )
        }
        None => (vec![run("—", FAINT)], None),
    }
}

/// The tokens line in groups that are drawn whole or not at all, as a cut number would read as
/// a different one; a narrow line leaves out the highest `drop` first.
fn tokens_groups(session: &AgentSession) -> Vec<(u8, Vec<Run<'static>>)> {
    let counts = session.tokens;
    let cost = session
        .cost
        .map_or_else(|| "—".to_string(), |cost| money(cost, false));
    let mut groups = vec![(0, vec![bold("tokens", WHITE)])];
    for (drop, label, value) in [
        (2, "in", counts.input),
        (3, "out", counts.output),
        (4, "cache read", counts.cache_read),
        (5, "cache write", counts.cache_write),
    ] {
        let label = run(format!("  {label} "), FAINT);
        groups.push((drop, vec![label, bold(compact_tokens(value), TEXT)]));
    }
    groups.push((1, vec![run("  ", FAINT), bold(cost, TEXT)]));
    groups
}

fn draw_whole_groups(out: &mut Surface, inner: Rect, y: i32, groups: &[(u8, Vec<Run>)]) {
    let group_width = |runs: &[Run]| runs.iter().map(|run| width(&run.text)).sum::<i32>();
    let mut kept: Vec<&(u8, Vec<Run>)> = groups.iter().collect();
    while kept.len() > 1
        && kept.iter().map(|(_, runs)| group_width(runs)).sum::<i32>() > i32::from(inner.width)
    {
        let last = kept.iter().enumerate().max_by_key(|(_, (drop, _))| *drop);
        if let Some((at, _)) = last {
            kept.remove(at);
        }
    }
    let mut x = i32::from(inner.x);
    for (_, runs) in kept {
        x = draw_runs(out, x, y, group_width(runs), runs, inner);
    }
}

/// `cwd` as `~` and the path below it when it is under `home`, else as the empty root and `cwd`.
pub(super) fn split_home<'a>(cwd: &'a str, home: &str) -> (&'static str, &'a str) {
    let home = home.trim_end_matches('/');
    let in_home = cwd
        .strip_prefix(home)
        .filter(|rest| !home.is_empty() && (rest.is_empty() || rest.starts_with('/')));
    match in_home {
        Some(rest) => ("~", rest),
        None => ("", cwd),
    }
}

/// Where a session runs, shorter: `home` as `~` and only the last two folders.
fn short_cwd(cwd: &str, home: &str) -> String {
    let (root, rest) = split_home(cwd, home);
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    match parts.len() {
        0 if root.is_empty() => "/".to_string(),
        0 => root.to_string(),
        1 | 2 => format!("{root}/{}", parts.join("/")),
        count => format!("{root}/…/{}", parts[count - 2..].join("/")),
    }
}

/// The title's right-hand label, dropping parts from the end until it fits `room`.
fn title_parts(session: &AgentSession, home: &str, room: i32) -> Vec<Segment<'static>> {
    let tool = session.tool;
    let mut parts = vec![Segment {
        text: Cow::Borrowed(tool.as_str()),
        color: tool_color(tool),
    }];
    let extras = [
        session
            .model
            .as_deref()
            .map(|model| printable(model).into_owned()),
        Some(short_cwd(&printable(&session.cwd), home)),
        session
            .branch
            .as_deref()
            .map(|branch| printable(branch).into_owned()),
    ];
    for extra in extras.into_iter().flatten().filter(|part| !part.is_empty()) {
        let part = truncate(&extra, TITLE_PART_COLUMNS);
        parts.push(Segment::muted(format!(" · {part}")));
    }
    while parts.iter().map(|part| width(&part.text)).sum::<i32>() > room {
        if parts.pop().is_none() {
            break;
        }
    }
    parts
}

fn draw_selected(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    session: &AgentSession,
    state: &State,
    look: &Inks,
) {
    let now = state.now;
    let columns = i32::from(rect.width);
    let labels = columns - TITLE_CHROME_COLUMNS - width(&superscript(number));
    let name = truncate(&printable(&session.project), labels.min(columns / 2));
    let room = labels - width(&name);
    let title = BoxTitle {
        number: Some(number),
        name: &name,
        right: title_parts(session, &state.agents.home, room),
        accent: Some(tool_color(session.tool)),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let states = state_lines(session, now);
    let rows = i32::from(inner.height);
    let fixed = states.len() as i32 + SECTION_ROWS;
    let calls = if session.timeline_hidden {
        1
    } else {
        session.timeline.len().max(1) as i32
    };
    let gap = i32::from(rows - fixed >= SECTION_GAPS + calls.min(MIN_TIMELINE_ROWS));
    let mut y = i32::from(inner.y);
    for line in &states {
        draw_runs(
            out,
            i32::from(inner.x),
            y,
            i32::from(inner.width),
            line,
            inner,
        );
        y += 1;
    }
    y += gap;
    let heading = session.title.as_deref().map(printable).unwrap_or_default();
    let started = format!("started {} ago", span_text(now - session.started_at, false));
    draw_split(
        out,
        inner,
        y,
        &[Run {
            bold: true,
            ..flexible(heading, WHITE)
        }],
        &[run(started, FAINT)],
    );
    y += 1 + gap;
    let (context, share) = context_runs(session);
    draw_split(out, inner, y, &[bold("context", WHITE)], &context);
    if let Some(share) = share
        && y + 1 < i32::from(inner.bottom())
    {
        let bar = Rect {
            y: (y + 1) as u16,
            height: 1,
            ..inner
        };
        meter(out.buf, bar, share, PANEL);
    }
    y += 2 + gap;
    draw_whole_groups(out, inner, y, &tokens_groups(session));
    y += 1 + gap;
    draw_runs(
        out,
        i32::from(inner.x),
        y,
        i32::from(inner.width),
        &[bold("timeline", WHITE)],
        inner,
    );
    y += 1;
    let left = i32::from(inner.bottom()) - y;
    let note = if session.timeline_hidden {
        Some(OPENCODE_HIDES_CALLS)
    } else if session.timeline.is_empty() {
        Some(NO_CALLS)
    } else {
        None
    };
    match note {
        Some(note) => {
            draw_runs(
                out,
                i32::from(inner.x),
                y,
                i32::from(inner.width),
                &[flexible(note, FAINT)],
                inner,
            );
        }
        None => draw_timeline(out, inner, y, left, session, now),
    }
}

/// With no session to show: today's tokens and cost for each tool that logs usage.
fn draw_today(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    let title = BoxTitle {
        number: Some(number),
        name: "session",
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let mut y = i32::from(inner.y);
    draw_runs(
        out,
        i32::from(inner.x),
        y,
        i32::from(inner.width),
        &[bold("today", WHITE)],
        inner,
    );
    for &tool in tools.iter().filter(|tool| tool.has_usage()) {
        y += 1;
        let usage = usage_text(&tool_summary(state, tool, 1));
        let name = [run("● ", tool_color(tool)), run(tool.display_name(), TEXT)];
        draw_split(out, inner, y, &name, &[run(usage, MUTED)]);
    }
}

pub(super) fn draw_session(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    tools: &[ToolId],
    look: &Inks,
) {
    match selected_agent(state) {
        Some(session) => draw_selected(out, rect, number, session, state, look),
        None => draw_today(out, rect, number, state, tools, look),
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::{Selected, visible_tools};
    use crate::ui::draw::rgb_of;
    use crate::view::agents::fixtures::{EACH_TOOL, SIX, drawn, find, lines, with_agents};
    use crate::view::palette::{CLAY, FAINT, inks};

    fn session(state: &State, columns: u16, rows: u16) -> Buffer {
        let tools = visible_tools(state);
        drawn(columns, rows, |out, rect| {
            draw_session(out, rect, 2, state, &tools, inks())
        })
    }

    #[test]
    fn approval_shows_the_pending_command_and_where_to_answer() {
        let buf = session(&with_agents(SIX), 100, 30);
        let screen = lines(&buf).join("\n");
        for needle in [
            "²hometop",
            "claude · opus · ~/…/personal/hometop · main",
            "● waiting for your approval · for 4m12s",
            "Bash cargo test --release",
            "answer it in the terminal running this session",
            "agents tab design",
            "started 47m ago",
            "128K of 200K · 64%",
            "tokens  in 412K  out 38.0K  cache read 2.1M  cache write 96.0K  $3.41",
            "18:24 · Read docs/superpowers/specs/agents-design.md",
            "18:36 · Bash cargo clippy --all-targets",
            "✓ 31s",
            "↳ 6 calls · done",
            "✗",
            "18:37 ● Bash cargo test --release",
        ] {
            assert!(screen.contains(needle), "{needle}\n{screen}");
        }
        let (x, y) = find(&buf, "answer it in the terminal").expect("the hint");
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(FAINT));
        let (x, y) = find(&buf, "claude · opus").expect("the tool in the title");
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(CLAY));
        let clippy = find(&buf, "18:36").expect("the clippy row").1;
        let pending = find(&buf, "18:37").expect("the pending row").1;
        assert!(clippy < pending, "the pending call comes last\n{screen}");
    }

    #[test]
    fn opencode_hides_its_timeline() {
        let mut state = with_agents(EACH_TOOL);
        state.agents.selected = Some(Selected::Session("opencode:c".to_string()));
        let buf = session(&state, 100, 30);
        let screen = lines(&buf).join("\n");
        let note = "OpenCode doesn't share its tool calls with hometop";
        let (x, y) = find(&buf, note).unwrap_or_else(|| panic!("{screen}"));
        assert_eq!(rgb_of(buf[(x, y)].fg), Some(FAINT));
        assert!(screen.contains("²blog"), "{screen}");
        assert!(screen.contains("○ working"), "{screen}");
    }

    #[test]
    fn no_sessions_shows_todays_tokens_per_tool() {
        let state = crate::state::fixture_state();
        let screen = lines(&session(&state, 80, 12)).join("\n");
        assert!(screen.contains("today"), "{screen}");
        assert!(
            screen.contains("Claude") && screen.contains("Codex"),
            "{screen}"
        );
        assert!(screen.contains(" tok "), "{screen}");
    }

    const MCP_TOOL: &str = "mcp__claude_ai_Claude_Docs__batch_update";

    fn inside(row: &str) -> &str {
        row.trim_start_matches(['│', ' '])
            .trim_end_matches(['│', ' '])
    }

    #[test]
    fn long_tool_names_are_cut_before_the_span_and_the_result() {
        let mut state = with_agents(EACH_TOOL);
        state.agents.selected = Some(Selected::Session("codex:b".to_string()));
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        let codex = &mut snapshot.sessions[1];
        if let Some(doing) = codex.doing.as_mut() {
            doing.name = MCP_TOOL.to_string();
        }
        codex.timeline[0].name = MCP_TOOL.to_string();
        codex.timeline[0].outcome = Outcome::Done {
            took_ms: Some(12_000.0),
        };
        let buf = session(&state, 43, 24);
        let rows = lines(&buf);
        let screen = rows.join("\n");
        let working = rows
            .iter()
            .find(|row| row.contains("○ working"))
            .unwrap_or_else(|| panic!("{screen}"));
        assert!(inside(working).ends_with(" · 2m"), "{working}\n{screen}");
        let timeline = rows
            .iter()
            .find(|row| row.contains("✓ 12s"))
            .unwrap_or_else(|| panic!("{screen}"));
        assert!(inside(timeline).ends_with(" ✓ 12s"), "{timeline}");
    }

    #[test]
    fn a_narrow_tokens_line_keeps_the_cost_before_the_cache_numbers() {
        let screen = lines(&session(&with_agents(SIX), 43, 24)).join("\n");
        let tokens = screen
            .lines()
            .find(|row| row.contains("tokens"))
            .unwrap_or_else(|| panic!("{screen}"));
        assert!(
            tokens.contains("in 412K") && tokens.contains("$3.41"),
            "{tokens}"
        );
        assert!(!tokens.contains("cache write"), "{tokens}");
    }

    #[test]
    fn only_the_home_folder_reads_as_a_tilde() {
        let home = "/Users/octo";
        assert_eq!(short_cwd("/Users/octo/a/b/c", home), "~/…/b/c");
        assert_eq!(short_cwd("/Users/octo/dotfiles", home), "~/dotfiles");
        assert_eq!(short_cwd("/Users/octo", home), "~");
        assert_eq!(short_cwd("/Users/Shared/a/b/c", home), "/…/b/c");
        assert_eq!(short_cwd("/Users/octopus/a", home), "/…/octopus/a");
        assert_eq!(short_cwd("/Users/octo/a/b/c", ""), "/…/b/c");
    }
}
