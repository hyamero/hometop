//! The process list: PID, program, command, user, a braille CPU history, memory and CPU, for
//! the sort and selection the state holds. Rows fade the further down the list they sit.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::format::compact_bytes;
use crate::core::num::{js_max, js_min, js_sort_by, to_fixed};
use crate::core::types::ToolId;
use crate::state::{Proc, ProcSort, State};
use crate::ui::text::{text, truncate, width_of};
use crate::view::boxes::Surface;
use crate::view::braille::braille_columns;
use crate::view::clicks::Action;
use crate::view::frame::{BoxTitle, Button, Segment, draw_box_frame};
use crate::view::palette::{
    BACKGROUND, FAINT, Inks, MUTED, PANEL, PINK, RAISED, TEXT, WHITE, fade, heat, ink, tool_color,
};

pub fn sorted_processes(processes: &[Proc], sort: ProcSort, reverse: bool) -> Vec<&Proc> {
    let mut sorted: Vec<&Proc> = processes.iter().collect();
    js_sort_by(&mut sorted, |a, b| match sort {
        ProcSort::Cpu => b.cpu - a.cpu,
        ProcSort::Mem => b.rss - a.rss,
    });
    if reverse {
        sorted.reverse();
    }
    sorted
}

const PID_WIDTH: i32 = 6;
const PROGRAM_WIDTH: i32 = 22;
const USER_WIDTH: i32 = 13;
const MEM_WIDTH: i32 = 6;
const HISTORY_WIDTH: i32 = 12;
const CPU_WIDTH: i32 = 6;
const QUIET_CEILING: f64 = 25.0;
/// The CPU percentage a history's colour runs to red at.
const HOT_CPU: f64 = 50.0;

struct Columns {
    program: i32,
    command: i32,
    user: i32,
    history: i32,
}

/// Every cell is followed by one space, as `draw_line` lays them out.
fn columns_for(width: i32) -> Columns {
    let history = if width >= 50 { HISTORY_WIDTH } else { 0 };
    let user = if width >= 80 { USER_WIDTH } else { 0 };
    let fixed = PID_WIDTH
        + 1
        + if user > 0 { user + 1 } else { 0 }
        + MEM_WIDTH
        + 2
        + if history > 0 { history + 1 } else { 0 }
        + CPU_WIDTH
        + 1;
    let rest = width - fixed - 1;
    let command = if width >= 90 {
        rest - PROGRAM_WIDTH - 1
    } else {
        0
    };
    Columns {
        program: if command > 0 { PROGRAM_WIDTH } else { rest },
        command,
        user,
        history,
    }
}

struct Cell {
    text: String,
    width: i32,
    color: u32,
    right: bool,
    bold: bool,
}

impl Cell {
    fn new(text: impl Into<String>, width: i32, color: u32) -> Cell {
        Cell {
            text: text.into(),
            width,
            color,
            right: false,
            bold: false,
        }
    }

    fn right(self) -> Cell {
        Cell {
            right: true,
            ..self
        }
    }

    fn bold(self, bold: bool) -> Cell {
        Cell { bold, ..self }
    }
}

fn draw_line(buf: &mut Buffer, x: i32, y: i32, cells: &[Cell], background: u32) {
    let mut cursor = x;
    for (index, cell) in cells.iter().enumerate() {
        if cell.width <= 0 {
            continue;
        }
        let shown = truncate(&cell.text, cell.width);
        let start = if cell.right {
            cursor + cell.width - i32::from(width_of(&shown))
        } else {
            cursor
        };
        let style = ink(cell.color, background, cell.bold, false);
        text(buf, start, y, &shown, &style, None);
        let last = index == cells.len() - 1;
        cursor += cell.width + i32::from(!last);
    }
}

/// One row of braille dots for a process's recent CPU, two samples a cell, scaled to its own peak
/// so its rhythm shows, in a colour from how busy it is now that fades down the list.
fn draw_history(buf: &mut Buffer, x: i32, y: i32, values: &[f64], depth: f64, background: u32) {
    let dots = HISTORY_WIDTH as usize * 2;
    let recent = &values[values.len().saturating_sub(dots)..];
    let ceiling = recent.iter().fold(QUIET_CEILING, |top, &v| js_max(top, v));
    let mut padded = vec![0.0; dots - recent.len()];
    padded.extend_from_slice(recent);
    let now = recent.last().copied().unwrap_or(0.0);
    let color = mix(
        heat(js_min(1.0, now / HOT_CPU)),
        BACKGROUND,
        0.15 + 0.5 * depth,
    );
    for cell in 0..HISTORY_WIDTH {
        let start = cell as usize * 2;
        let pair = &padded[start..start + 2];
        let glyph = braille_columns(pair, ceiling, 1)
            .into_iter()
            .next()
            .unwrap_or_else(|| " ".to_string());
        let shown = if glyph == " " { "⣀" } else { glyph.as_str() };
        text(
            buf,
            x + cell,
            y,
            shown,
            &ink(color, background, false, false),
            None,
        );
    }
}

fn sort_name(sort: ProcSort) -> &'static str {
    match sort {
        ProcSort::Cpu => "cpu",
        ProcSort::Mem => "mem",
    }
}

/// The sorted column is bright, and marked only when the order is reversed.
fn header(state: &State, layout: &Columns) -> Vec<Cell> {
    let sorted = |name: &str, sort: ProcSort, width: i32| {
        let chosen = sort == state.proc_sort;
        let mark = if chosen && state.proc_reverse {
            "▲"
        } else {
            ""
        };
        let color = if chosen { WHITE } else { FAINT };
        Cell::new(format!("{mark}{name}"), width, color)
            .right()
            .bold(chosen)
    };
    vec![
        Cell::new("PID", PID_WIDTH, FAINT).right(),
        Cell::new("PROGRAM", layout.program, FAINT),
        Cell::new("COMMAND", layout.command, FAINT),
        Cell::new("USER", layout.user, FAINT),
        Cell::new("CPU HISTORY", layout.history, FAINT),
        sorted("MEM", ProcSort::Mem, MEM_WIDTH + 1),
        sorted("CPU%", ProcSort::Cpu, CPU_WIDTH + 1),
    ]
}

/// A coding agent's own process takes its tool's colour.
fn program_color(proc: &Proc, depth: f64) -> u32 {
    ToolId::from_name(&proc.name).map_or_else(|| fade(depth, WHITE), tool_color)
}

/// `depth` runs from 0 at the top of the list to 1 at its foot.
fn row(proc: &Proc, layout: &Columns, selected: bool, depth: f64) -> Vec<Cell> {
    let quiet = |color: u32| if selected { WHITE } else { fade(depth, color) };
    vec![
        Cell::new(proc.pid.to_string(), PID_WIDTH, quiet(MUTED)).right(),
        Cell::new(
            proc.name.as_str(),
            layout.program,
            program_color(proc, depth),
        )
        .bold(selected),
        Cell::new(proc.command.as_str(), layout.command, FAINT),
        Cell::new(proc.user.as_str(), layout.user, quiet(MUTED)),
        Cell::new("", layout.history, MUTED),
        Cell::new(compact_bytes(proc.rss), MEM_WIDTH + 1, quiet(MUTED)).right(),
        Cell::new(to_fixed(proc.cpu, 1), CPU_WIDTH + 1, quiet(TEXT)).right(),
    ]
}

fn draw_counter(buf: &mut Buffer, rect: Rect, label: &str, look: &Inks) {
    let y = i32::from(rect.y) + i32::from(rect.height) - 1;
    let x = i32::from(rect.x) + i32::from(rect.width) - 3 - i32::from(width_of(label));
    text(buf, x, y, "┤", &look.border, None);
    text(buf, x + 1, y, label, &look.muted, None);
    text(
        buf,
        x + 1 + i32::from(width_of(label)),
        y,
        "├",
        &look.border,
        None,
    );
}

/// Draws the box and leaves the scroll offset it settled on in `out.proc_offset`.
pub fn draw_processes(out: &mut Surface, rect: Rect, number: u32, state: &State, look: &Inks) {
    let sort_label = format!("← {} →", sort_name(state.proc_sort));
    let count = format!("{} running", state.processes.len());
    let title = BoxTitle {
        number: Some(number),
        name: "proc",
        buttons: vec![Button {
            label: &sort_label,
            hotkey: Some("←→"),
            on_press: Some(Action::CycleSort),
        }],
        right: vec![Segment::muted(&count)],
        border: None,
        accent: Some(PINK),
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (left, top) = (i32::from(inner.x), i32::from(inner.y));
    let layout = columns_for(i32::from(inner.width));
    draw_line(out.buf, left, top, &header(state, &layout), PANEL);
    if state.processes.is_empty() {
        text(out.buf, left, top + 1, "loading…", &look.faint, Some(inner));
        return;
    }
    let visible = i64::from(inner.height.saturating_sub(1));
    let selected = state.proc_selected.min(state.processes.len() - 1) as i64;
    let offset = selected.min((state.proc_offset as i64).max(selected - visible + 1));
    out.proc_offset = Some(offset as usize);
    let history_x = left
        + PID_WIDTH
        + 1
        + layout.program
        + 1
        + if layout.command > 0 {
            layout.command + 1
        } else {
            0
        }
        + if layout.user > 0 { layout.user + 1 } else { 0 };
    let sorted = sorted_processes(&state.processes, state.proc_sort, state.proc_reverse);
    let shown = sorted.iter().skip(offset as usize).take(visible as usize);
    let foot = (visible - 1).max(1) as f64;
    for (index, proc) in shown.enumerate() {
        let y = top + 1 + index as i32;
        let depth = js_min(1.0, index as f64 / foot);
        let chosen = offset + index as i64 == selected;
        let background = if chosen { RAISED } else { PANEL };
        if chosen {
            let bar = " ".repeat(usize::from(inner.width) + 2);
            text(
                out.buf,
                left - 1,
                y,
                &bar,
                &ink(TEXT, RAISED, false, false),
                None,
            );
        }
        draw_line(
            out.buf,
            left,
            y,
            &row(proc, &layout, chosen, depth),
            background,
        );
        if layout.history > 0 {
            let alone = [proc.cpu];
            let values = state
                .proc_history
                .get(&proc.pid)
                .map_or(&alone[..], Vec::as_slice);
            draw_history(out.buf, history_x, y, values, depth, background);
        }
    }
    let counter = format!("{}/{}", selected + 1, state.processes.len());
    draw_counter(out.buf, rect, &counter, look);
}

#[cfg(test)]
mod tests {
    use crate::state::{Proc, fixture_state, record_processes};
    use crate::view::testing::App;

    fn system_tab(columns: u16, rows: u16) -> App {
        let mut state = fixture_state();
        state.tab = 1;
        App::open(state, columns, rows)
    }

    fn header_row(lines: &[String]) -> usize {
        lines
            .iter()
            .position(|line| squeezed(line).contains("PID PROGRAM"))
            .expect("the PID PROGRAM header")
    }

    /// Each run of spaces as one, so a row matches whatever its columns are padded to.
    fn squeezed(line: &str) -> String {
        line.split(' ')
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn proc_bottom(lines: &[String], header: usize) -> usize {
        (header + 1..lines.len())
            .find(|&index| lines[index].trim_end().ends_with("├╯"))
            .expect("the bottom border")
    }

    #[test]
    fn a_wide_proc_box_shows_pid_program_command_user_history_memory_and_cpu() {
        let mut state = fixture_state();
        state.tab = 1;
        for id in ["mem", "disks", "net"] {
            crate::state::toggle_box(&mut state, id);
        }
        let lines = App::open(state, 200, 50).screen();
        let header = header_row(&lines);
        let squeezed_header = squeezed(&lines[header]);
        assert!(
            squeezed_header.contains("PID PROGRAM COMMAND USER CPU HISTORY MEM CPU%"),
            "{squeezed_header}"
        );
        let first = &lines[header + 1];
        assert!(first.contains("409 WindowServer "), "{first}");
        assert!(
            first.contains("/System/Library/PrivateFrameworks"),
            "{first}"
        );
        let cells = squeezed(first);
        assert!(cells.contains(" _windowserver ⣀"), "{first}");
        assert!(cells.ends_with(" 70M 45.7 │"), "{first}");
    }

    #[test]
    fn a_narrow_proc_box_keeps_pid_program_history_memory_and_cpu() {
        let lines = system_tab(120, 40).screen();
        let header = squeezed(&lines[header_row(&lines)]);
        assert!(
            header.contains("PID PROGRAM CPU HISTORY MEM CPU%"),
            "{header}"
        );
        assert!(!header.contains("COMMAND") && !header.contains("USER"));
    }

    #[test]
    fn the_sorted_column_is_bright_and_r_reverses_the_order_with_a_mark() {
        let mut app = system_tab(200, 50);
        let lines = app.screen();
        let header = header_row(&lines);
        assert!(!lines[header].contains('▲') && !lines[header].contains('▼'));
        let at = lines[header].find("CPU%").expect("CPU%");
        let column = crate::view::testing::column_of(&lines[header], at);
        let cell = &app.buf[(column, header as u16)];
        assert_eq!(
            cell.fg,
            crate::ui::draw::color(Some(crate::view::palette::WHITE))
        );
        app.press("r");
        let lines = app.screen();
        let header = header_row(&lines);
        assert!(lines[header].contains("▲CPU%"));
        assert!(lines[header + 1].contains("Dock"), "{}", lines[header + 1]);
    }

    #[test]
    fn up_and_down_move_a_highlighted_row_and_the_bottom_border_counts_it() {
        let mut app = system_tab(200, 50);
        app.press("down");
        app.press("down");
        let lines = app.screen();
        let header = header_row(&lines);
        assert!(lines[proc_bottom(&lines, header)].contains("┤3/8├"));
        let at = lines[header + 3].find("node").expect("node");
        let column = crate::view::testing::column_of(&lines[header + 3], at);
        assert_ne!(
            app.buf[(column, header as u16 + 3)].bg,
            app.buf[(column, header as u16 + 2)].bg,
            "the third row is highlighted"
        );
    }

    #[test]
    fn each_process_keeps_a_short_cpu_history_and_gone_processes_drop_theirs() {
        let mut state = fixture_state();
        let (first, second) = (state.processes[0].clone(), state.processes[1].clone());
        record_processes(&mut state, vec![first.clone(), second.clone()]);
        let mut busier = first.clone();
        busier.cpu = 50.0;
        record_processes(&mut state, vec![busier]);
        assert_eq!(state.proc_history[&first.pid], [first.cpu, 50.0]);
        assert!(!state.proc_history.contains_key(&second.pid));
    }

    #[test]
    fn the_scroll_offset_follows_a_selection_below_the_visible_rows() {
        let mut state = fixture_state();
        state.tab = 1;
        let more = state.processes.iter().map(|proc| Proc {
            pid: proc.pid + 100_000,
            cpu: proc.cpu / 10.0,
            ..proc.clone()
        });
        state.processes = state.processes.iter().cloned().chain(more).collect();
        state.proc_selected = 15;
        let mut app = App::open(state, 100, 20);
        assert!(app.state.proc_offset > 0);
        let lines = app.screen();
        let header = header_row(&lines);
        assert!(lines[proc_bottom(&lines, header)].contains("┤16/16├"));
        app.press("up");
        assert!(app.state.proc_offset > 0);
    }

    #[test]
    fn the_title_button_cycles_the_sort() {
        let mut app = system_tab(120, 40);
        assert!(app.find("reverse").is_none());
        let (x, y) = app.find("cpu →").expect("sort button");
        assert!(app.ui.click(x, y, &mut app.state));
        assert_eq!(app.state.proc_sort, crate::state::ProcSort::Mem);
    }

    #[test]
    fn a_coding_agents_process_takes_its_tools_colour() {
        let mut state = fixture_state();
        state.tab = 1;
        state.processes[1].name = "claude".into();
        let app = App::open(state, 120, 40);
        let (x, y) = app.find(" claude ").expect("claude row");
        let cell = &app.buf[(x + 1, y)];
        let clay = crate::view::palette::tool_color(crate::core::types::ToolId::Claude);
        assert_eq!(cell.fg, crate::ui::draw::color(Some(clay)));
    }

    #[test]
    fn an_empty_list_says_it_is_loading() {
        let mut state = fixture_state();
        state.tab = 1;
        state.processes.clear();
        assert!(App::open(state, 100, 30).text().contains("loading…"));
    }
}
