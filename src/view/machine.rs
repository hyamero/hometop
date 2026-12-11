//! The mac box's rows (`machine.ts`): CPU, GPU, memory, network and disk, one dotted meter each.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::format::{compact_bytes, uptime_text};
use crate::core::num::{js_number_string, js_round, to_fixed};
use crate::state::{Pressure, State, SystemSample};
use crate::ui::text::{text, truncate, width_of};
use crate::view::palette::{AMBER, Inks, RED, color_ink};
use crate::view::widgets::{dot_meter, temp_color};

struct Row {
    label: &'static str,
    share: Option<f64>,
    value: String,
    value_color: Option<u32>,
    inline: String,
    aside: String,
    degrees: Option<f64>,
}

impl Row {
    fn blank(label: &'static str) -> Row {
        Row {
            label,
            share: None,
            value: String::new(),
            value_color: None,
            inline: String::new(),
            aside: String::new(),
            degrees: None,
        }
    }
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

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

fn cpu_row(state: &State, sample: &SystemSample) -> Row {
    Row {
        share: Some(sample.cpu_total / 100.0),
        value: percent(sample.cpu_total),
        degrees: state.temps.and_then(|temps| temps.cpu).map(|cpu| cpu.mean),
        ..Row::blank("CPU")
    }
}

fn gpu_row(gpu: f64) -> Row {
    Row {
        share: Some(gpu / 100.0),
        value: percent(gpu),
        ..Row::blank("GPU")
    }
}

fn memory_row(sample: &SystemSample) -> Row {
    let memory = &sample.memory;
    let share = if memory.total > 0.0 {
        memory.used / memory.total
    } else {
        0.0
    };
    let used = to_fixed(memory.used / GIB, 1);
    let total = js_number_string(js_round(memory.total / GIB));
    Row {
        share: Some(share),
        value: format!("{used}/{total}G"),
        value_color: sample.pressure.and_then(pressure_color),
        ..Row::blank("MEM")
    }
}

fn network_row(sample: &SystemSample) -> Row {
    let inbound = compact_bytes(sample.net_in);
    let outbound = compact_bytes(sample.net_out);
    Row {
        inline: format!("↓ {inbound}/s   ↑ {outbound}/s"),
        ..Row::blank("NET")
    }
}

fn disk_row(state: &State, sample: &SystemSample) -> Row {
    let disk = &sample.disk;
    let used = if disk.size > 0.0 {
        (disk.used / disk.size) * 100.0
    } else {
        0.0
    };
    Row {
        share: Some(used / 100.0),
        value: percent(used),
        aside: format!("{} free", compact_bytes(disk.size - disk.used)),
        degrees: state.temps.and_then(|temps| temps.ssd),
        ..Row::blank("DISK")
    }
}

fn all_rows(state: &State, sample: &SystemSample) -> Vec<Row> {
    let mut rows = vec![cpu_row(state, sample)];
    rows.extend(sample.gpu.map(gpu_row));
    rows.push(memory_row(sample));
    rows.push(network_row(sample));
    rows.push(disk_row(state, sample));
    rows
}

const KEPT_FIRST: [&str; 5] = ["CPU", "MEM", "NET", "GPU", "DISK"];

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

/// How many rows the mac box may show, fewest first.
pub const MACHINE_ROWS_LEAST: i32 = 3;

pub fn machine_row_count(state: &State) -> i32 {
    state
        .system
        .as_ref()
        .map_or(1, |sample| all_rows(state, sample).len() as i32)
}

const LABEL_WIDTH: i32 = 5;
const DEGREES_WIDTH: i32 = 5;
const GAP: i32 = 2;

struct Columns {
    meter: i32,
    value: i32,
    aside: i32,
    degrees: i32,
}

fn widest(rows: &[Row], field: impl Fn(&Row) -> &str) -> i32 {
    rows.iter()
        .map(|row| i32::from(width_of(field(row))))
        .fold(0, i32::max)
}

fn columns_for(rows: &[Row], columns: i32) -> Columns {
    let value = widest(rows, |row| &row.value);
    let aside = widest(rows, |row| &row.aside);
    let degrees = if rows.iter().any(|row| row.degrees.is_some()) {
        DEGREES_WIDTH
    } else {
        0
    };
    let aside_columns = if aside > 0 { GAP + aside } else { 0 };
    let degrees_columns = if degrees > 0 { GAP + degrees } else { 0 };
    let meter = (columns - LABEL_WIDTH - 1 - value - aside_columns - degrees_columns).max(4);
    Columns {
        meter,
        value,
        aside,
        degrees,
    }
}

fn draw_row(buf: &mut Buffer, line: Rect, row: &Row, layout: &Columns, look: &Inks) {
    let (x, y) = (i32::from(line.x), i32::from(line.y));
    text(buf, x, y, row.label, &look.muted, None);
    let meter_x = x + LABEL_WIDTH;
    match row.share {
        Some(share) => {
            let meter = Rect::new(meter_x as u16, line.y, layout.meter as u16, 1);
            dot_meter(buf, meter, share, look);
        }
        None => {
            let inline = truncate(&row.inline, layout.meter + 1 + layout.value);
            text(buf, meter_x, y, &inline, &look.plain, None);
        }
    }
    let value_end = meter_x + layout.meter + 1 + layout.value;
    let value_ink = row.value_color.map_or(look.plain, color_ink);
    let value_x = value_end - i32::from(width_of(&row.value));
    text(buf, value_x, y, &row.value, &value_ink, None);
    if layout.aside > 0 {
        text(buf, value_end + GAP, y, &row.aside, &look.faint, None);
    }
    if let (true, Some(celsius)) = (layout.degrees > 0, row.degrees) {
        let reading = degrees(celsius);
        let reading_x = x + i32::from(line.width) - i32::from(width_of(&reading));
        text(
            buf,
            reading_x,
            y,
            &reading,
            &color_ink(temp_color(celsius)),
            None,
        );
    }
}

pub fn machine_title(sample: Option<&SystemSample>) -> Option<String> {
    let sample = sample?;
    let mut parts = Vec::new();
    if let Some(battery) = sample.battery {
        let arrow = if battery.charging { "▴" } else { "▾" };
        parts.push(format!("BAT{arrow} {}%", js_number_string(battery.percent)));
    }
    parts.push(format!("up {}", uptime_text(sample.uptime)));
    Some(parts.join(" · "))
}

pub fn draw_machine_rows(buf: &mut Buffer, rect: Rect, state: &State, look: &Inks) {
    let Some(sample) = &state.system else {
        let (x, y) = (i32::from(rect.x), i32::from(rect.y));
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
    let rows = rows_that_fit(all_rows(state, sample), usize::from(rect.height));
    let spare = i32::from(rect.height) - rows.len() as i32;
    let top = i32::from(rect.y) + spare.div_euclid(2).max(0);
    let layout = columns_for(&rows, i32::from(rect.width));
    for (index, row) in rows.iter().enumerate() {
        let line = Rect {
            y: (top + index as i32) as u16,
            height: 1,
            ..rect
        };
        draw_row(buf, line, row, &layout, look);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CpuTemps, Temps, fixture_state};
    use crate::view::testing::App;

    const BRAILLE: std::ops::RangeInclusive<char> = '\u{2801}'..='\u{28ff}';

    /// The panel row for `label`: after a border or two spaces, then a meter or the network arrow.
    fn row_of<'a>(lines: &'a [String], label: &str) -> &'a str {
        let starts_row = |line: &&String| {
            ["│ ", "  "].iter().any(|before| {
                line.match_indices(&format!("{before}{label}"))
                    .any(|(at, found)| {
                        let rest = line[at + found.len()..].trim_start_matches(' ');
                        rest.len() < line.len() - at - found.len()
                            && (rest.starts_with('⠶') || rest.starts_with('↓'))
                    })
            })
        };
        lines.iter().find(starts_row).map_or("", String::as_str)
    }

    fn after_label<'a>(row: &'a str, label: &str) -> &'a str {
        let at = row.find(label).expect(label) + label.len();
        row[at..].trim_start_matches(' ')
    }

    #[test]
    fn the_overview_shows_cpu_gpu_memory_network_and_disk_in_one_compact_panel() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        let screen = lines.join("\n");
        assert!(screen.contains("¹mac"));
        assert!(screen.contains("BAT▾ 84% · up 7d 4h"));
        assert!(row_of(&lines, "CPU").contains("23%"));
        assert!(row_of(&lines, "GPU").contains("62%"));
        let memory = row_of(&lines, "MEM");
        assert!(memory.contains("14.2/32G"), "{memory}");
        assert!(
            !memory.contains("normal"),
            "pressure only shows as colour, and only when it is up"
        );
        let network = row_of(&lines, "NET");
        let down = network.find("↓").expect("↓");
        let up = network.find("↑").expect("↑");
        assert!(network[down..up].contains("1.2M/s"), "{network}");
        assert!(network[up..].contains("80K/s"), "{network}");
        assert!(row_of(&lines, "DISK").contains("61%"));
    }

    #[test]
    fn the_compact_panel_replaces_the_big_cpu_and_network_graphs() {
        let screen = App::open(fixture_state(), 120, 40).text();
        assert!(!screen.contains("¹cpu") && !screen.contains("³net"));
    }

    #[test]
    fn the_panel_has_no_gpu_row_when_the_gpu_is_unknown() {
        let mut state = fixture_state();
        state.system.as_mut().expect("system").gpu = None;
        assert_eq!(row_of(&App::open(state, 120, 40).screen(), "GPU"), "");
    }

    #[test]
    fn the_80x24_overview_keeps_cpu_memory_and_network_in_the_panel() {
        let lines = App::open(fixture_state(), 80, 24).screen();
        for label in ["CPU", "MEM", "NET"] {
            assert_ne!(row_of(&lines, label), "", "{label}");
        }
    }

    #[test]
    fn machine_rows_show_no_hover_tip_and_draw_their_history_in_braille_dots() {
        let mut app = App::open(fixture_state(), 120, 40);
        let before = app.text();
        let (x, y) = app.find("MEM").expect("MEM");
        app.hover(x + 10, y);
        assert_eq!(app.text(), before);
        let lines = app.screen();
        let ai = lines
            .iter()
            .position(|line| line.contains("²ai"))
            .expect("ai");
        let mac = lines[1..ai].join("\n");
        assert!(mac.chars().any(|ch| BRAILLE.contains(&ch)));
    }

    #[test]
    fn mac_rows_end_with_the_value_and_temperature_with_no_history_beside_them() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        for label in ["CPU", "GPU", "MEM", "NET"] {
            let rest = after_label(row_of(&lines, label), label).trim_start_matches('⠶');
            assert!(
                !rest
                    .chars()
                    .any(|ch| BRAILLE.contains(&ch) || ch == '\u{2800}'),
                "{label} has no history dots"
            );
        }
    }

    #[test]
    fn mac_rows_sit_on_consecutive_lines_centred_in_the_box_beside_the_name() {
        let lines = App::open(fixture_state(), 200, 50).screen();
        let at: Vec<usize> = ["CPU", "GPU", "MEM", "NET", "DISK"]
            .iter()
            .map(|label| {
                let row = row_of(&lines, label);
                lines.iter().position(|line| line == row).expect(label)
            })
            .collect();
        let consecutive: Vec<usize> = (0..at.len()).map(|index| at[0] + index).collect();
        assert_eq!(at, consecutive);
        let top = lines
            .iter()
            .position(|line| line.contains("┤¹mac├"))
            .expect("mac");
        let bottom = (top + 1..lines.len())
            .find(|&index| lines[index].starts_with(" ╰"))
            .expect("bottom");
        let above = at[0] as i32 - top as i32 - 1;
        let below = bottom as i32 - at[4] as i32 - 1;
        assert!((above - below).abs() <= 1, "{above} above, {below} below");
    }

    #[test]
    fn each_value_sits_one_space_after_its_meter() {
        let lines = App::open(fixture_state(), 120, 40).screen();
        assert!(row_of(&lines, "MEM").contains("⠶ 14.2/32G"));
    }

    #[test]
    fn the_mac_box_shows_the_cpu_and_ssd_temperatures() {
        let mut state = fixture_state();
        state.temps = Some(Temps {
            cpu: Some(CpuTemps {
                mean: 46.3,
                max: 51.3,
            }),
            ssd: Some(43.0),
            battery: Some(35.1),
        });
        let lines = App::open(state, 100, 40).screen();
        let ends_with = |label: &str, tail: &str| {
            let row = row_of(&lines, label);
            let row = row.trim_end_matches('│').trim_end();
            assert!(row.ends_with(tail), "{label}: {row}");
        };
        ends_with("CPU", "46°C");
        ends_with("DISK", "43°C");
        let disk = row_of(&lines, "DISK");
        let free = disk.find("194G free").expect("194G free");
        assert_eq!(
            disk[free + "194G free".len()..]
                .trim()
                .trim_end_matches('│')
                .trim(),
            "43°C"
        );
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
            rows_that_fit(all_rows(&state, sample), count)
                .iter()
                .map(|row| row.label)
                .collect()
        };
        assert_eq!(labels(3), ["CPU", "MEM", "NET"]);
        assert_eq!(labels(4), ["CPU", "GPU", "MEM", "NET"]);
        assert_eq!(labels(9), ["CPU", "GPU", "MEM", "NET", "DISK"]);
        assert_eq!(machine_row_count(&state), 5);
    }

    #[test]
    fn the_title_shows_the_battery_and_uptime() {
        let state = fixture_state();
        let mut sample = state.system.clone().expect("system");
        assert_eq!(
            machine_title(Some(&sample)).as_deref(),
            Some("BAT▾ 84% · up 7d 4h")
        );
        sample.battery = None;
        assert_eq!(machine_title(Some(&sample)).as_deref(), Some("up 7d 4h"));
        assert_eq!(machine_title(None), None);
        assert_eq!(degrees(45.5), "46°C");
        assert_eq!(degrees(-2.5), "-2°C");
    }
}
