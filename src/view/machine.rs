//! The mac box's meter column: CPU, GPU, memory and disk as square meters, the network, and
//! today's stats.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::collectors::github::calendar_stats;
use crate::core::format::{compact_bytes, compact_tokens, uptime_text};
use crate::core::num::{js_number_string, js_round, to_fixed};
use crate::core::time::local_day;
use crate::state::{Pressure, State, SystemSample, visible_tools};
use crate::ui::text::{text, width_of};
use crate::view::palette::{AMBER, BLUE, Inks, PANEL, PURPLE, RED, color_ink};
use crate::view::summaries::summary_across;
use crate::view::widgets::meter;

struct Row {
    label: &'static str,
    share: Option<f64>,
    value: String,
    value_color: Option<u32>,
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const NETWORK: &str = "net";

fn pressure_color(pressure: Pressure) -> Option<u32> {
    match pressure {
        Pressure::Normal => None,
        Pressure::Warn => Some(AMBER),
        Pressure::Critical => Some(RED),
    }
}

fn percent(value: f64) -> String {
    format!("{}%", js_number_string(js_round(value)))
}

pub fn degrees(value: f64) -> String {
    format!("{}°C", js_number_string(js_round(value)))
}

fn meter_row(label: &'static str, share: f64, value: String) -> Row {
    Row {
        label,
        share: Some(share),
        value,
        value_color: None,
    }
}

fn memory_row(sample: &SystemSample, separator: &str) -> Row {
    let memory = &sample.memory;
    let share = if memory.total > 0.0 {
        memory.used / memory.total
    } else {
        0.0
    };
    let used = to_fixed(memory.used / GIB, 1);
    let total = js_number_string(js_round(memory.total / GIB));
    Row {
        value_color: sample.pressure.and_then(pressure_color),
        ..meter_row("mem", share, format!("{used}{separator}{total}G"))
    }
}

fn disk_row(sample: &SystemSample) -> Row {
    let disk = &sample.disk;
    let share = if disk.size > 0.0 {
        disk.used / disk.size
    } else {
        0.0
    };
    let free = format!("{} free", compact_bytes(disk.size - disk.used));
    meter_row("disk", share, free)
}

fn network_row() -> Row {
    Row {
        label: NETWORK,
        share: None,
        value: String::new(),
        value_color: None,
    }
}

fn all_rows(sample: &SystemSample) -> Vec<Row> {
    let mut rows = meter_rows(sample, " / ");
    rows.push(network_row());
    rows
}

fn meter_rows(sample: &SystemSample, memory_separator: &str) -> Vec<Row> {
    let mut rows = vec![meter_row(
        "cpu",
        sample.cpu_total / 100.0,
        percent(sample.cpu_total),
    )];
    rows.extend(
        sample
            .gpu
            .map(|gpu| meter_row("gpu", gpu / 100.0, percent(gpu))),
    );
    rows.push(memory_row(sample, memory_separator));
    rows.push(disk_row(sample));
    rows
}

const KEPT_FIRST: [&str; 5] = ["cpu", "mem", NETWORK, "gpu", "disk"];

fn rows_that_fit(rows: Vec<Row>, count: usize) -> Vec<Row> {
    let kept: Vec<&str> = KEPT_FIRST
        .into_iter()
        .filter(|label| rows.iter().any(|row| row.label == *label))
        .take(count)
        .collect();
    rows.into_iter()
        .filter(|row| kept.contains(&row.label))
        .collect()
}

/// `2-day streak · 2.0M tokens today · 46°C`, each part only when it is known.
fn stats_line(state: &State) -> String {
    let today = local_day(state.now);
    let mut parts = Vec::new();
    if let Some(calendar) = &state.github.calendar {
        let streak = calendar_stats(calendar, &today).current;
        parts.push(format!("{streak}-day streak"));
    }
    let tools = visible_tools(state);
    let tokens = summary_across(state.usage.as_ref(), &tools, &today, &today).tokens;
    if tokens > 0.0 {
        parts.push(format!("{} tokens today", compact_tokens(tokens)));
    }
    let cpu = state.temps.and_then(|temps| temps.cpu);
    parts.extend(cpu.map(|cpu| degrees(cpu.mean)));
    parts.join(" · ")
}

/// How many rows, whether blank rows set the network and the stats apart, and whether the stats
/// show, for a column `height` rows tall: gaps go first, then the stats, then rows.
fn plan(rows: Vec<Row>, has_stats: bool, height: usize) -> (usize, bool, bool) {
    let count = rows.len();
    let stats = usize::from(has_stats);
    if height >= count + 1 + 2 * stats {
        (count, true, has_stats)
    } else if height >= count + stats {
        (count, false, has_stats)
    } else {
        (count.min(height), false, false)
    }
}

/// How many rows the mac box may show, fewest first.
pub const MACHINE_ROWS_LEAST: i32 = 3;

pub fn machine_row_count(state: &State) -> i32 {
    let Some(sample) = &state.system else {
        return 1;
    };
    let rows = all_rows(sample).len() as i32;
    let stats = !stats_line(state).is_empty();
    rows + 1 + 2 * i32::from(stats)
}

const LABEL_WIDTH: i32 = 5;
/// Columns W2 leaves after the widest value, so the values never crowd the box's border.
const ROOM_AFTER_VALUES: i32 = 6;
const METER_LEAST: i32 = 4;

fn widest_value(rows: &[Row]) -> i32 {
    rows.iter()
        .map(|row| i32::from(width_of(&row.value)))
        .fold(0, i32::max)
}

/// `↓ 1.2M/s   ↑ 80K/s`, with `between` the arrows; gives the column after it.
fn draw_network(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    sample: &SystemSample,
    between: &str,
    look: &Inks,
) -> i32 {
    let inbound = format!(" {}/s{between}", compact_bytes(sample.net_in));
    let outbound = format!(" {}/s", compact_bytes(sample.net_out));
    let x = text(buf, x, y, "↓", &color_ink(BLUE), None);
    let x = text(buf, x, y, &inbound, &look.plain, None);
    let x = text(buf, x, y, "↑", &color_ink(PURPLE), None);
    text(buf, x, y, &outbound, &look.plain, None)
}

fn draw_row(
    buf: &mut Buffer,
    line: Rect,
    row: &Row,
    meter_width: i32,
    sample: &SystemSample,
    look: &Inks,
) {
    let (x, y) = (i32::from(line.x), i32::from(line.y));
    text(buf, x, y, row.label, &look.muted, Some(line));
    let meter_x = x + LABEL_WIDTH;
    let Some(share) = row.share else {
        draw_network(buf, meter_x, y, sample, "   ", look);
        return;
    };
    let cells = Rect::new(meter_x as u16, line.y, meter_width as u16, 1);
    meter(buf, cells, share, PANEL);
    let value_ink = row.value_color.map_or(look.plain, color_ink);
    text(
        buf,
        meter_x + meter_width + 1,
        y,
        &row.value,
        &value_ink,
        Some(line),
    );
}

/// The strip under a wide window: the meters side by side, a blank row, then the network with
/// today's stats against the right edge.
pub const STRIP_ROWS: i32 = 3;
const STRIP_GAP: i32 = 3;
const STRIP_MEMORY_SEPARATOR: &str = "/";

/// Each meter's column in a strip `width` wide, or `None` when they don't fit side by side.
fn strip_column(rows: &[Row], width: i32) -> Option<i32> {
    let count = rows.len() as i32;
    let column = (width - STRIP_GAP * (count - 1)) / count.max(1);
    let least = LABEL_WIDTH + METER_LEAST + 1 + widest_value(rows);
    (column >= least).then_some(column)
}

/// Whether the meters fit side by side in a strip `width` wide.
pub fn strip_fits(state: &State, width: i32) -> bool {
    state.system.as_ref().is_none_or(|sample| {
        strip_column(&meter_rows(sample, STRIP_MEMORY_SEPARATOR), width).is_some()
    })
}

pub fn draw_machine_strip(buf: &mut Buffer, rect: Rect, state: &State, look: &Inks) {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let Some(sample) = &state.system else {
        let note = "collecting system stats…";
        text(buf, x, y, note, &look.faint, Some(rect));
        return;
    };
    let rows = meter_rows(sample, STRIP_MEMORY_SEPARATOR);
    let width = i32::from(rect.width);
    let Some(column) = strip_column(&rows, width) else {
        return;
    };
    let meter_width = column - LABEL_WIDTH - 1 - widest_value(&rows);
    for (index, row) in rows.iter().enumerate() {
        let line = Rect {
            x: (x + index as i32 * (column + STRIP_GAP)) as u16,
            width: column as u16,
            height: 1,
            ..rect
        };
        draw_row(buf, line, row, meter_width, sample, look);
    }
    let net_y = y + STRIP_ROWS - 1;
    if net_y >= i32::from(rect.bottom()) {
        return;
    }
    let after = text(buf, x, net_y, "net ", &look.muted, Some(rect));
    let after = draw_network(buf, after, net_y, sample, "  ", look);
    let stats = stats_line(state);
    let stats_x = x + width - i32::from(width_of(&stats));
    if !stats.is_empty() && stats_x >= after + STRIP_GAP {
        text(buf, stats_x, net_y, &stats, &look.faint, Some(rect));
    }
}

pub fn machine_title(sample: Option<&SystemSample>) -> Option<String> {
    let sample = sample?;
    let mut parts = Vec::new();
    if let Some(battery) = sample.battery {
        let charging = if battery.charging { " charging" } else { "" };
        parts.push(format!(
            "battery {}%{charging}",
            js_number_string(battery.percent)
        ));
    }
    parts.push(format!("up {}", uptime_text(sample.uptime)));
    Some(parts.join(" · "))
}

pub fn draw_machine_rows(buf: &mut Buffer, rect: Rect, state: &State, look: &Inks) {
    let (x, y) = (i32::from(rect.x), i32::from(rect.y));
    let Some(sample) = &state.system else {
        text(
            buf,
            x,
            y,
            "collecting system stats…",
            &look.faint,
            Some(rect),
        );
        return;
    };
    let stats = stats_line(state);
    let height = usize::from(rect.height);
    let (count, gaps, show_stats) = plan(all_rows(sample), !stats.is_empty(), height);
    let rows = rows_that_fit(all_rows(sample), count);
    let used = count + usize::from(show_stats) + if gaps { 1 + usize::from(show_stats) } else { 0 };
    let top = y + (height.saturating_sub(used) / 2) as i32;
    let room = i32::from(rect.width) - LABEL_WIDTH - 1 - widest_value(&rows);
    let meter_width = (room - ROOM_AFTER_VALUES).max(METER_LEAST);
    let mut row_y = top;
    for row in &rows {
        if gaps && row.label == NETWORK {
            row_y += 1;
        }
        let line = Rect {
            y: row_y as u16,
            height: 1,
            ..rect
        };
        draw_row(buf, line, row, meter_width, sample, look);
        row_y += 1;
    }
    if show_stats {
        let stats_y = row_y + i32::from(gaps);
        text(buf, x, stats_y, &stats, &look.faint, Some(rect));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CpuTemps, Temps, fixture_state};
    use crate::view::testing::{App, column_of};

    const LABELS: [&str; 5] = ["cpu", "gpu", "mem", "disk", "net"];

    /// The panel row for `label`: after a border or two spaces, then a meter or the network arrow.
    fn row_of<'a>(lines: &'a [String], label: &str) -> &'a str {
        let starts_row = |line: &&String| {
            ["│ ", "  "].iter().any(|before| {
                line.match_indices(&format!("{before}{label} "))
                    .any(|(at, found)| {
                        let rest = line[at + found.len()..].trim_start_matches(' ');
                        rest.starts_with('■') || rest.starts_with('↓')
                    })
            })
        };
        lines.iter().find(starts_row).map_or("", String::as_str)
    }

    fn line_index(lines: &[String], row: &str) -> usize {
        lines.iter().position(|line| line == row).expect(row)
    }

    #[test]
    fn the_panel_has_no_gpu_row_when_the_gpu_is_unknown() {
        let mut state = fixture_state();
        state.system.as_mut().expect("system").gpu = None;
        assert_eq!(row_of(&App::open(state, 120, 40).screen(), "gpu"), "");
    }

    #[test]
    fn the_80x24_overview_keeps_cpu_memory_and_network_in_the_panel() {
        let lines = App::open(fixture_state(), 80, 24).screen();
        for label in ["cpu", "mem", "net"] {
            assert_ne!(row_of(&lines, label), "", "{label}");
        }
    }

    #[test]
    fn machine_rows_show_no_hover_tip() {
        let mut app = App::open(fixture_state(), 120, 40);
        let before = app.text();
        let (x, y) = app.find("mem ").expect("mem");
        app.hover(x + 10, y);
        assert_eq!(app.text(), before);
    }

    #[test]
    fn meters_come_first_then_the_network_then_todays_stats_each_after_a_blank_row() {
        let mut app = App::open(fixture_state(), 200, 50);
        app.press("5");
        let lines = app.screen();
        let at: Vec<usize> = LABELS
            .iter()
            .map(|label| line_index(&lines, row_of(&lines, label)))
            .collect();
        assert_eq!(at[..4], [at[0], at[0] + 1, at[0] + 2, at[0] + 3]);
        assert_eq!(at[4], at[3] + 2, "a blank row above the network");
        let stats = &lines[at[4] + 2];
        assert!(
            stats.contains("2-day streak · 2.0M tokens today"),
            "{stats}"
        );
        let cpu = &lines[at[0]];
        let label_column = column_of(cpu, cpu.find("cpu").expect("cpu"));
        assert_eq!(
            column_of(stats, stats.find("2-day").expect("stats")),
            label_column
        );
    }

    #[test]
    fn todays_stats_leave_the_greeting_for_the_meter_column() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let stats = lines
            .iter()
            .filter(|line| line.contains("2-day streak"))
            .count();
        assert_eq!(stats, 1);
    }

    #[test]
    fn meters_side_by_side_share_the_width_of_the_box() {
        let squares = |columns: u16| {
            let lines = App::open(fixture_state(), columns, 40).screen();
            let row = row_of(&lines, "cpu");
            assert!(row.contains(" gpu "), "{row}");
            row.matches('■').count()
        };
        assert_eq!(squares(120), 4 * 11);
        assert_eq!(squares(200), 4 * 31);
    }

    #[test]
    fn under_a_wide_window_todays_stats_end_the_network_row_on_the_right() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let net = row_of(&lines, "net");
        assert!(net.starts_with(" │ net ↓ 1.2M/s  ↑ 80K/s "), "{net}");
        assert!(
            net.ends_with(" 2-day streak · 2.0M tokens today │"),
            "{net}"
        );
    }

    #[test]
    fn the_cpu_temperature_ends_todays_stats_and_rows_carry_none() {
        let mut state = fixture_state();
        state.temps = Some(Temps {
            cpu: Some(CpuTemps {
                mean: 46.3,
                max: 51.3,
            }),
            ssd: Some(43.0),
            battery: Some(35.1),
        });
        let lines = App::open(state, 120, 40).screen();
        let stats = lines
            .iter()
            .find(|line| line.contains("2-day streak"))
            .expect("stats");
        let stats = stats.trim_end_matches('│').trim_end();
        assert!(stats.ends_with("2.0M tokens today · 46°C"), "{stats}");
        for label in ["cpu", "gpu", "mem", "disk"] {
            assert!(!row_of(&lines, label).contains("°C"), "{label}");
        }
    }

    #[test]
    fn no_reading_draws_no_temperatures() {
        assert!(!App::open(fixture_state(), 120, 40).text().contains("°C"));
        let mut state = fixture_state();
        state.tab = 1;
        assert!(!App::open(state, 120, 40).text().contains("°C"));
    }

    #[test]
    fn rows_that_fit_keep_cpu_memory_and_network_first() {
        let state = fixture_state();
        let sample = state.system.as_ref().expect("system");
        let labels = |count| -> Vec<&str> {
            rows_that_fit(all_rows(sample), count)
                .iter()
                .map(|row| row.label)
                .collect()
        };
        assert_eq!(labels(3), ["cpu", "mem", "net"]);
        assert_eq!(labels(4), ["cpu", "gpu", "mem", "net"]);
        assert_eq!(labels(9), ["cpu", "gpu", "mem", "disk", "net"]);
        assert_eq!(
            machine_row_count(&state),
            8,
            "five rows, two gaps and the stats"
        );
    }

    #[test]
    fn a_short_box_drops_the_gaps_then_the_stats_before_any_meter() {
        let state = fixture_state();
        let sample = state.system.as_ref().expect("system");
        let shape = |rows| plan(all_rows(sample), true, rows);
        assert_eq!(shape(8), (5, true, true));
        assert_eq!(shape(7), (5, false, true));
        assert_eq!(shape(6), (5, false, true));
        assert_eq!(shape(5), (5, false, false));
        assert_eq!(shape(3), (3, false, false));
        assert_eq!(plan(all_rows(sample), false, 8), (5, true, false));
    }

    #[test]
    fn the_title_shows_the_battery_and_uptime() {
        let state = fixture_state();
        let mut sample = state.system.clone().expect("system");
        assert_eq!(
            machine_title(Some(&sample)).as_deref(),
            Some("battery 84% · up 7d 4h")
        );
        if let Some(battery) = sample.battery.as_mut() {
            battery.charging = true;
        }
        assert_eq!(
            machine_title(Some(&sample)).as_deref(),
            Some("battery 84% charging · up 7d 4h")
        );
        sample.battery = None;
        assert_eq!(machine_title(Some(&sample)).as_deref(), Some("up 7d 4h"));
        assert_eq!(machine_title(None), None);
        assert_eq!(degrees(45.5), "46°C");
        assert_eq!(degrees(-2.5), "-2°C");
    }
}
