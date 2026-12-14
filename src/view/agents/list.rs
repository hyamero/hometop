//! The agents box: one table of the running sessions grouped by what each needs, and the picked
//! row's detail under it.

use ratatui::layout::Rect;

use crate::collectors::agents::model::{AGENT_TOOLS, AgentSession, AgentState};
use crate::core::color::mix;
use crate::core::format::span_text;
use crate::state::{State, agent_order, selected_agent};
use crate::ui::draw::paint;
use crate::ui::text::{printable, text, truncate, width_of, wrap};
use crate::view::agents::detail::{PANEL_ROWS, Panel, panel};
use crate::view::agents::runs::{Run, call_runs, draw_runs, run, runs_width};
use crate::view::boxes::Surface;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, menu_button};
use crate::view::palette::{
    AMBER, DIM, FAINT, GREEN, Inks, MUTED, PANEL, RAISED, RED, TEXT, WHITE, alert_or, ink,
    tool_color,
};
use crate::view::widgets::meter;

const GAP: i32 = 2;
const DOT_COLUMNS: i32 = 2;
const MIN_TASK_COLUMNS: i32 = 20;
const MIN_NOW_COLUMNS: i32 = 16;
const MAX_FOLDER_COLUMNS: i32 = 20;
const METER_COLUMNS: i32 = 8;
/// ` 100%` after the meter.
const SHARE_COLUMNS: i32 = 5;
/// The task takes this much of the room it shares with `now`, unless its titles are shorter.
const TASK_SHARE: f64 = 0.62;
/// An idle session's tool fades this far into the panel.
const IDLE_TOOL_FADE: f64 = 0.4;
/// The table keeps this many session rows before the detail under it gives up lines.
const MIN_TABLE_ROWS: usize = 3;
/// The border, the column heads and the blank row above the detail.
const CHROME_ROWS: i32 = 4;

/// The group a state is listed under, and its label's colour and weight.
fn group(state: AgentState) -> (&'static str, u32, bool) {
    match state {
        AgentState::Approve | AgentState::YourTurn => ("needs you", AMBER, true),
        AgentState::Stuck => ("looks stuck", RED, true),
        AgentState::Working => ("working", MUTED, false),
        AgentState::Background => ("background", MUTED, false),
        AgentState::Idle => ("idle", MUTED, false),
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

/// The Overview's glance dims working sessions; the table lifts them to white, as they are what
/// is moving.
fn table_dot_color(state: AgentState) -> u32 {
    match state {
        AgentState::Working => WHITE,
        AgentState::Background => MUTED,
        other => state_color(other),
    }
}

pub(super) fn state_dot(state: AgentState) -> &'static str {
    match state {
        AgentState::Approve | AgentState::YourTurn | AgentState::Stuck => "●",
        AgentState::Working | AgentState::Background | AgentState::Idle => "○",
    }
}

fn needs_you(state: AgentState) -> bool {
    matches!(state, AgentState::Approve | AgentState::YourTurn)
}

fn title_color(state: AgentState) -> u32 {
    match state {
        AgentState::Background => TEXT,
        AgentState::Idle => MUTED,
        _ => WHITE,
    }
}

fn task_of(session: &AgentSession) -> String {
    let title = session.title.as_deref().filter(|title| !title.is_empty());
    printable(title.unwrap_or(&session.project)).into_owned()
}

fn share_of(session: &AgentSession) -> Option<f64> {
    let (used, window) = session.context.filter(|(_, window)| *window > 0.0)?;
    Some((used / window * 100.0).round()).filter(|percent| percent.is_finite())
}

fn age_of(session: &AgentSession, now: f64) -> String {
    span_text(now - session.state_since, false)
}

fn now_runs(session: &AgentSession) -> Vec<Run<'_>> {
    let call = session.doing.as_ref();
    match session.state {
        AgentState::Approve => {
            let mut runs = vec![run("approve ", AMBER)];
            if let Some(call) = call {
                runs.extend(call_runs(call, AMBER, AMBER));
            }
            runs
        }
        AgentState::YourTurn => vec![run("your turn", AMBER)],
        AgentState::Stuck => {
            let mut runs = vec![run("silent · ", MUTED)];
            match call.or(session.timeline.last()) {
                Some(call) => runs.extend(call_runs(call, TEXT, TEXT)),
                None => runs = vec![run("silent", MUTED)],
            }
            runs
        }
        AgentState::Working | AgentState::Background => match call {
            Some(call) => call_runs(call, TEXT, TEXT),
            None => vec![run("thinking", FAINT)],
        },
        AgentState::Idle => vec![run("finished its turn", FAINT)],
    }
}

/// Where each column starts and how wide it is; `None` for a column given up for room.
struct Columns {
    /// The group label's width, then a space before the dot; 0 when given up.
    group: i32,
    task: (i32, i32),
    folder: Option<(i32, i32)>,
    agent: (i32, i32),
    /// The meter's start, when it fits, and where the share ends.
    meter: Option<i32>,
    share_end: i32,
    /// Where the age ends: it is right-aligned.
    age_end: i32,
    age: i32,
    now: Option<(i32, i32)>,
}

impl Columns {
    fn dot(&self) -> i32 {
        if self.group > 0 { self.group + 1 } else { 0 }
    }
}

fn widest(order: &[&AgentSession], cell: impl Fn(&AgentSession) -> String) -> i32 {
    order
        .iter()
        .map(|session| i32::from(width_of(&cell(session))))
        .max()
        .unwrap_or(0)
}

/// The widest cell of each fixed column, and which of the columns that give way are shown.
struct Widths {
    group: i32,
    folder: i32,
    agent: i32,
    age: i32,
    folder_on: bool,
    meter_on: bool,
    now_on: bool,
    group_on: bool,
}

impl Widths {
    fn lead(&self) -> i32 {
        (if self.group_on { self.group + 1 } else { 0 }) + DOT_COLUMNS
    }

    fn share(&self) -> i32 {
        if self.meter_on {
            METER_COLUMNS + SHARE_COLUMNS
        } else {
            SHARE_COLUMNS - 1
        }
    }

    /// Every column but the task and `now`, with the gaps between them.
    fn fixed(&self) -> i32 {
        self.lead()
            + if self.folder_on { GAP + self.folder } else { 0 }
            + GAP
            + self.agent
            + GAP
            + self.share()
            + GAP
            + self.age
            + if self.now_on { GAP } else { 0 }
    }

    /// Gives up the folder, then the meter, then `now`, then the group labels.
    fn give_way(&mut self) -> bool {
        let next = [
            &mut self.folder_on,
            &mut self.meter_on,
            &mut self.now_on,
            &mut self.group_on,
        ]
        .into_iter()
        .find(|shown| **shown);
        next.map(|shown| *shown = false).is_some()
    }
}

fn columns_for(order: &[&AgentSession], width: i32, now: f64) -> Columns {
    let task = widest(order, task_of);
    let mut widths = Widths {
        group: widest(order, |session| group(session.state).0.to_string()),
        folder: widest(order, |session| printable(&session.project).into_owned())
            .min(MAX_FOLDER_COLUMNS),
        agent: widest(order, |session| session.tool.as_str().to_string()),
        age: widest(order, |session| age_of(session, now)).max(3),
        folder_on: true,
        meter_on: true,
        now_on: true,
        group_on: true,
    };
    let needed = |widths: &Widths| {
        let now = if widths.now_on { MIN_NOW_COLUMNS } else { 0 };
        widths.fixed() + MIN_TASK_COLUMNS.min(task) + now
    };
    while needed(&widths) > width && widths.give_way() {}
    let room = (width - widths.fixed()).max(0);
    let task_columns = if widths.now_on {
        let shared = (f64::from(room) * TASK_SHARE) as i32;
        task.min(shared.max(MIN_TASK_COLUMNS)).min(room)
    } else {
        room
    };
    let lead = widths.lead();
    let mut at = lead + task_columns;
    let mut place = |columns: i32| {
        let start = at + GAP;
        at = start + columns;
        (start, columns)
    };
    let folder = widths.folder_on.then(|| place(widths.folder));
    let agent = place(widths.agent);
    let (share_x, share_columns) = place(widths.share());
    let (age_x, age_columns) = place(widths.age);
    let now = widths.now_on.then(|| {
        let start = at + GAP;
        (start, (width - start).max(0))
    });
    Columns {
        group: if widths.group_on { widths.group } else { 0 },
        task: (lead, task_columns),
        folder,
        agent,
        meter: widths.meter_on.then_some(share_x),
        share_end: share_x + share_columns,
        age_end: age_x + age_columns,
        age: age_columns,
        now,
    }
}

fn draw_heads(out: &mut Surface, inner: Rect, y: i32, columns: &Columns) {
    let x = i32::from(inner.x);
    let pen = ink(FAINT, PANEL, false, false);
    let mut head = |at: i32, label: &str| {
        text(out.buf, x + at, y, label, &pen, Some(inner));
    };
    head(columns.task.0, "task");
    if let Some((at, _)) = columns.folder {
        head(at, "folder");
    }
    head(columns.agent.0, "agent");
    match columns.meter {
        Some(at) => head(at, "context"),
        None => head(columns.share_end - 3, "ctx"),
    }
    head(columns.age_end - 3, "for");
    if let Some((at, _)) = columns.now {
        head(at, "now");
    }
}

struct Row<'a> {
    session: &'a AgentSession,
    /// The group's label, on the first row shown of each group.
    label: Option<(&'static str, u32, bool)>,
    selected: bool,
}

fn draw_row(out: &mut Surface, inner: Rect, y: i32, row: &Row, columns: &Columns, now: f64) {
    let session = row.session;
    let background = if row.selected { RAISED } else { PANEL };
    if row.selected {
        let band = Rect::new(inner.x.saturating_sub(1), y as u16, inner.width + 2, 1);
        paint(out.buf, band, &ink(TEXT, RAISED, false, false));
    }
    let clip = Rect {
        y: y as u16,
        height: 1,
        ..inner
    };
    let x = i32::from(inner.x);
    let pen = |fg: u32, bold: bool| ink(fg, background, bold, false);
    let put = |out: &mut Surface, at: i32, value: &str, fg: u32, bold: bool| {
        text(out.buf, x + at, y, value, &pen(fg, bold), Some(clip));
    };
    if let Some((label, color, bold)) = row.label.filter(|_| columns.group > 0) {
        put(out, 0, label, color, bold);
    }
    let state = session.state;
    put(
        out,
        columns.dot(),
        state_dot(state),
        table_dot_color(state),
        true,
    );
    let (task_x, task_columns) = columns.task;
    let title_color = if row.selected {
        WHITE
    } else {
        title_color(state)
    };
    let task = truncate(&task_of(session), task_columns);
    put(
        out,
        task_x,
        &task,
        title_color,
        row.selected || needs_you(state),
    );
    if let Some((at, folder_columns)) = columns.folder {
        let folder = truncate(&printable(&session.project), folder_columns);
        put(out, at, &folder, FAINT, false);
    }
    let color = tool_color(session.tool);
    let color = if state == AgentState::Idle {
        mix(color, PANEL, IDLE_TOOL_FADE)
    } else {
        color
    };
    put(out, columns.agent.0, session.tool.as_str(), color, false);
    let share = share_of(session);
    if let Some(at) = columns.meter {
        let cells = Rect::new((x + at) as u16, y as u16, METER_COLUMNS as u16, 1);
        meter(out.buf, cells, share.unwrap_or(0.0) / 100.0, background);
    }
    let (share_text, share_color) = match share {
        Some(percent) => (format!("{percent}%"), alert_or(percent, MUTED)),
        None => ("—".to_string(), FAINT),
    };
    let share_x = columns.share_end - i32::from(width_of(&share_text));
    put(out, share_x, &share_text, share_color, false);
    let age = truncate(&age_of(session, now), columns.age);
    put(
        out,
        columns.age_end - i32::from(width_of(&age)),
        &age,
        MUTED,
        false,
    );
    if let Some((at, now_columns)) = columns.now {
        let runs = now_runs(session);
        draw_runs(out, (x + at, y), now_columns, &runs, clip, background);
    }
}

/// `7 running · 4 finished today`, leaving out what is none.
fn title_counts(state: &State, running: usize) -> Option<String> {
    let finished = state.agents.snapshot.as_ref().map_or(0, |snapshot| {
        snapshot
            .finished_today
            .iter()
            .filter(|session| !state.config.unticked_tools.contains(&session.tool))
            .count()
    });
    let parts: Vec<String> = [
        (running > 0).then(|| format!("{running} running")),
        (finished > 0).then(|| format!("{finished} finished today")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn looking_for(state: &State) -> String {
    let ticked: Vec<&str> = AGENT_TOOLS
        .iter()
        .filter(|tool| !state.config.unticked_tools.contains(tool))
        .map(|tool| tool.display_name())
        .collect();
    format!("looking for {}", ticked.join(", "))
}

fn draw_empty(out: &mut Surface, inner: Rect, rows: i32, state: &State, look: &Inks) {
    let (x, y) = (i32::from(inner.x), i32::from(inner.y));
    let area = Rect {
        height: rows.clamp(0, i32::from(inner.height)) as u16,
        ..inner
    };
    text(out.buf, x, y, "no agents running", &look.plain, Some(area));
    let lines = wrap(&looking_for(state), i32::from(inner.width));
    for (index, line) in lines.iter().enumerate() {
        text(
            out.buf,
            x,
            y + 1 + index as i32,
            line,
            &look.faint,
            Some(area),
        );
    }
}

/// The box's height for `sessions` rows, the heads, and the detail under them.
pub(super) fn agents_rows(sessions: usize) -> i32 {
    CHROME_ROWS + sessions.max(2) as i32 + PANEL_ROWS as i32
}

/// The first session row shown: the top, or far enough down that the selected row fits.
fn scroll(selected: Option<usize>, rows: usize) -> usize {
    selected.map_or(0, |row| (row + 1).saturating_sub(rows))
}

fn draw_panel(out: &mut Surface, inner: Rect, top: i32, panel: &Panel, rows: usize, task_x: i32) {
    let x = i32::from(inner.x);
    let label_pen = ink(MUTED, PANEL, false, false);
    if task_x > 0 {
        text(out.buf, x, top, panel.label, &label_pen, Some(inner));
    }
    let left = x + task_x;
    let columns = i32::from(inner.right()) - left;
    for (index, line) in panel.lines.iter().take(rows).enumerate() {
        let y = top + index as i32;
        let right = runs_width(&line.right);
        let room = if right > 0 {
            columns - right - 1
        } else {
            columns
        };
        draw_runs(out, (left, y), room, &line.left, inner, PANEL);
        if right > 0 && right < columns {
            draw_runs(
                out,
                (left + columns - right, y),
                right,
                &line.right,
                inner,
                PANEL,
            );
        }
    }
}

pub(super) fn draw_list(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let order = agent_order(state);
    let counts = title_counts(state, order.len()).map(Segment::muted);
    let title = BoxTitle {
        number: Some(number),
        name: "agents",
        buttons: vec![menu_button()],
        right: counts.into_iter().collect(),
        accent: Some(GREEN),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let height = usize::from(inner.height);
    let picked = panel(state);
    let panel_lines = picked.as_ref().map_or(0, |panel| panel.lines.len());
    let table_wants = 1 + order.len().max(2);
    let table_floor = 1 + order.len().clamp(1, MIN_TABLE_ROWS);
    let panel_rows = panel_lines.min(height.saturating_sub(table_floor + 1));
    let below = if panel_rows > 0 { panel_rows + 1 } else { 0 };
    let table_rows = table_wants.min(height - below);
    let columns = columns_for(&order, i32::from(inner.width), state.now);
    if let Some(panel) = &picked {
        let top = i32::from(inner.y) + (table_rows + 1) as i32;
        draw_panel(out, inner, top, panel, panel_rows, columns.task.0);
    }
    if order.is_empty() {
        draw_empty(out, inner, table_rows as i32, state, look);
        return;
    }
    let top = i32::from(inner.y);
    draw_heads(out, inner, top, &columns);
    let selected_id = selected_agent(state).map(|session| session.id.as_str());
    let selected = order
        .iter()
        .position(|session| Some(session.id.as_str()) == selected_id);
    let rows = table_rows.saturating_sub(1);
    let first = scroll(selected, rows);
    let mut last_label = None;
    for (index, session) in order.iter().enumerate().skip(first).take(rows) {
        let label = group(session.state);
        let row = Row {
            session,
            label: (last_label != Some(label.0)).then_some(label),
            selected: Some(index) == selected,
        };
        last_label = Some(label.0);
        let y = top + 1 + (index - first) as i32;
        draw_row(out, inner, y, &row, &columns, state.now);
        clicks_select(out, inner, y, index);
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
    use crate::view::agents::fixtures::{
        FOUR, SIX, drawn, find, lines, with_agents, with_worktrees,
    };
    use crate::view::palette::{CLAY, inks};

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

    fn row_text(buf: &Buffer, needle: &str) -> String {
        lines(buf)[usize::from(row_of(buf, needle))].clone()
    }

    fn fg(buf: &Buffer, x: u16, y: u16) -> Option<u32> {
        rgb_of(buf[(x, y)].fg)
    }

    fn fg_of(buf: &Buffer, needle: &str) -> Option<u32> {
        let (x, y) = find(buf, needle)?;
        fg(buf, x, y)
    }

    fn dot_color(buf: &Buffer, task: &str) -> Option<u32> {
        let y = row_of(buf, task);
        let x = (0..buf.area.width).find(|&x| matches!(buf[(x, y)].symbol(), "●" | "○"))?;
        fg(buf, x, y)
    }

    #[test]
    fn the_table_has_faint_column_heads() {
        let buf = list(&with_agents(SIX), 118, 16);
        let heads = &lines(&buf)[1];
        let words: Vec<&str> = heads.split_whitespace().collect();
        assert_eq!(
            words,
            ["│", "task", "folder", "agent", "context", "for", "now", "│"],
            "{heads}"
        );
        assert_eq!(fg_of(&buf, "folder"), Some(FAINT));
    }

    #[test]
    fn each_group_is_named_once_in_attention_order() {
        let buf = list(&with_agents(SIX), 118, 16);
        let screen = lines(&buf).join("\n");
        assert_eq!(screen.matches("needs you").count(), 1, "{screen}");
        assert_eq!(screen.matches("working").count(), 1, "{screen}");
        let needs = row_of(&buf, "needs you");
        assert_eq!(needs, row_of(&buf, "agents tab design"));
        assert!(
            row_text(&buf, "zsh startup profiling")
                .trim_start_matches('│')
                .starts_with("  ")
        );
        assert!(needs < row_of(&buf, "looks stuck"));
        assert!(row_of(&buf, "looks stuck") < row_of(&buf, "working"));
        assert_eq!(fg_of(&buf, "needs you"), Some(AMBER));
        assert_eq!(fg_of(&buf, "looks stuck"), Some(RED));
        assert_eq!(fg_of(&buf, "working"), Some(MUTED));
        assert_eq!(dot_color(&buf, "agents tab design"), Some(AMBER));
        assert_eq!(dot_color(&buf, "orbital decay notes"), Some(RED));
        assert_eq!(dot_color(&buf, "move state to s3"), Some(WHITE));
    }

    #[test]
    fn a_row_reads_task_folder_agent_context_age_and_now() {
        let buf = list(&with_agents(SIX), 118, 16);
        let row = row_text(&buf, "move state to s3");
        let words: Vec<&str> = row.split_whitespace().collect();
        assert_eq!(
            &words[3..],
            [
                "move",
                "state",
                "to",
                "s3",
                "infra",
                "claude",
                "■■■■■■■■",
                "88%",
                "6s",
                "Read",
                "terraform/main.tf",
                "│"
            ],
            "{row}"
        );
        assert_eq!(fg_of(&buf, "claude"), Some(CLAY));
        let turn = row_text(&buf, "zsh startup profiling");
        assert!(turn.contains("your turn"), "{turn}");
        assert_eq!(fg_of(&buf, "your turn"), Some(AMBER));
        let approve = row_text(&buf, "agents tab design");
        assert!(
            approve.contains("approve Bash cargo test --release"),
            "{approve}"
        );
    }

    #[test]
    fn the_title_counts_running_and_finished_today() {
        let buf = list(&with_agents(SIX), 118, 16);
        assert!(
            lines(&buf)[0].contains("6 running · 5 finished today"),
            "{}",
            lines(&buf)[0]
        );
    }

    #[test]
    fn the_selected_row_is_raised_and_bold() {
        let mut state = with_agents(SIX);
        state.agents.selected = Some(Selected::Session("claude:b2".to_string()));
        let buf = list(&state, 118, 16);
        let (x, y) = find(&buf, "zsh startup profiling").expect("the row");
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(RAISED));
        assert_eq!(rgb_of(buf[(1, y)].bg), Some(RAISED));
        assert_eq!(fg(&buf, x, y), Some(WHITE));
        let (x, y) = find(&buf, "agents tab design").expect("another row");
        assert_eq!(rgb_of(buf[(x, y)].bg), Some(PANEL));
    }

    #[test]
    fn the_picked_session_shows_its_worktree_under_the_table() {
        let mut state = with_worktrees(with_agents(SIX), FOUR);
        state.agents.selected = Some(Selected::Session("claude:e5".to_string()));
        let buf = list(&state, 118, 16);
        let label = row_of(&buf, "session");
        assert!(label > row_of(&buf, "draft: rust port notes") + 1);
        let path = row_text(&buf, "~/work/infra");
        assert_eq!(row_of(&buf, "~/work/infra"), label);
        assert!(
            path.trim_end_matches(['│', ' ']).ends_with("size  684 MB"),
            "{path}"
        );
        assert_eq!(fg_of(&buf, "4 uncommitted changes"), Some(AMBER));
    }

    #[test]
    fn a_narrow_table_gives_up_the_folder_then_the_meter() {
        let state = with_agents(SIX);
        let buf = list(&state, 78, 16);
        let screen = lines(&buf).join("\n");
        assert!(!lines(&buf)[1].contains("folder"), "{screen}");
        assert!(lines(&buf)[1].contains("ctx"), "{screen}");
        let row = row_text(&buf, "move state to s3");
        assert!(
            !row.contains('■') && row.contains("88%") && row.contains("6s"),
            "{row}"
        );
        assert!(row.contains("Read"), "{row}");
    }

    #[test]
    fn a_short_box_keeps_the_selected_row_in_view() {
        let mut state = with_agents(SIX);
        state.agents.selected = Some(Selected::Session("opencode:f6".to_string()));
        let buf = list(&state, 118, 9);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("draft: rust port notes"), "{screen}");
    }

    #[test]
    fn an_empty_list_says_what_it_looks_for() {
        let mut state = fixture_state();
        let buf = list(&state, 60, 12);
        let screen = lines(&buf).join("\n");
        assert!(screen.contains("no agents running"), "{screen}");
        let looking = "looking for Claude, Codex, OpenCode, Gemini";
        assert_eq!(fg_of(&buf, looking), Some(FAINT), "{screen}");
        state.config.unticked_tools = vec![ToolId::Codex];
        let screen = lines(&list(&state, 60, 12)).join("\n");
        assert!(
            screen.contains("looking for Claude, OpenCode, Gemini"),
            "{screen}"
        );
    }

    #[test]
    fn ages_never_go_negative() {
        let mut state = with_agents(SIX);
        let now = state.now;
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        for session in &mut snapshot.sessions {
            session.state_since = now + 90_000.0;
        }
        snapshot.sessions[1].state_since = f64::NAN;
        let screen = lines(&list(&state, 118, 16)).join("\n");
        assert!(!screen.contains("NaN"), "{screen}");
        assert_eq!(screen.matches(" 0s ").count(), 6, "{screen}");
    }

    #[test]
    fn a_full_context_reads_red_and_a_calm_one_muted() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.sessions[0].context = Some((196_000.0, 200_000.0));
        let buf = list(&state, 118, 16);
        assert_eq!(fg_of(&buf, "98%"), Some(RED));
        assert_eq!(fg_of(&buf, "31%"), Some(MUTED));
    }

    #[test]
    fn no_context_reads_as_a_dash() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        for session in &mut snapshot.sessions {
            session.context = None;
        }
        snapshot.sessions[0].context = Some((f64::NAN, 200_000.0));
        snapshot.sessions[1].context = Some((10.0, 0.0));
        let buf = list(&state, 118, 16);
        let screen = lines(&buf).join("\n");
        assert!(!screen.contains('%'), "{screen}");
        assert!(
            row_text(&buf, "agents tab design").contains(" — "),
            "{screen}"
        );
    }

    #[test]
    fn an_idle_session_fades() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot.sessions[4].state = AgentState::Idle;
        let buf = list(&state, 118, 16);
        assert_eq!(fg_of(&buf, "move state to s3"), Some(MUTED));
        assert_eq!(fg_of(&buf, "finished its turn"), Some(FAINT));
        let y = row_of(&buf, "move state to s3");
        let x = find(&buf, "idle").expect("the idle group").0;
        let tool_x = (x..buf.area.width)
            .find(|&at| buf[(at, y)].symbol() == "c" && buf[(at + 1, y)].symbol() == "l")
            .expect("the tool");
        assert_eq!(fg(&buf, tool_x, y), Some(mix(CLAY, PANEL, IDLE_TOOL_FADE)));
    }
}
