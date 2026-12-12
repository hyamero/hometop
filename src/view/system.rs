//! The System tab's boxes: cpu, mem, net, disks and proc.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::format::compact_bytes;
use crate::core::num::{
    js_max, js_min, js_number_string, js_round, pad_end, pad_start, to_fixed, utf16_len,
};
use crate::core::time::local;
use crate::state::{State, SystemSample};
use crate::ui::draw::Ink;
use crate::ui::layout::{Dir, split};
use crate::ui::text::{text, truncate};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::braille::{BrailleOptions, draw_braille};
use crate::view::chart::{ChartSpec, ChartStyle, Series, draw_chart, draw_legend, plot_chart};
use crate::view::frame::{BoxTitle, Button, Segment, draw_box_frame, menu_button};
use crate::view::machine::degrees;
use crate::view::palette::{AMBER, BLUE, Inks, PANEL, PURPLE, TEAL, color_ink};
use crate::view::proc::draw_processes;
use crate::view::widgets::{dot_meter, tone_ink};

const DATA_VOLUME: &str = "/System/Volumes/Data";
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const CORES_PANEL_WIDTH: i32 = 42;
const CHART_BESIDE_COLUMNS: i32 = 80;
const MEMORY_ROWS: i32 = 7;
const MIN_CHART_HEIGHT: i32 = 6;
const WAITING: &str = "collecting system stats…";

fn share(used: f64, size: f64) -> f64 {
    if size > 0.0 { used / size * 100.0 } else { 0.0 }
}

fn gib(bytes: f64) -> String {
    format!("{}G", to_fixed(bytes / GIB, 1))
}

fn percent(value: f64) -> String {
    format!("{}%", js_number_string(js_round(value)))
}

/// A run of `count` copies of `glyph`; a NaN or negative count is none, as in `"x".repeat`.
fn repeated(glyph: &str, count: f64) -> String {
    if count.is_nan() || count < 0.0 {
        String::new()
    } else {
        glyph.repeat(count as usize)
    }
}

/// `x` is a JS number: NaN draws nothing, as `text` ignores a NaN column.
fn draw_at(buf: &mut Buffer, x: f64, y: i32, value: &str, ink: &Ink) {
    if !x.is_nan() {
        text(buf, x.clamp(-1e6, 1e6) as i32, y, value, ink, None);
    }
}

fn percent_meter(buf: &mut Buffer, rect: Rect, label: &str, used: f64, look: &Inks, suffix: &str) {
    let suffix_text = pad_start(&percent(used), 4, " ") + suffix;
    let label_width = utf16_len(label) as i32;
    let meter_x = i32::from(rect.x) + label_width + 1;
    let meter_width =
        (i32::from(rect.width) - label_width - utf16_len(&suffix_text) as i32 - 2).max(0);
    let y = i32::from(rect.y);
    text(buf, i32::from(rect.x), y, label, &look.muted, None);
    let tone = tone_ink(used, PANEL);
    let meter = Rect::new(
        meter_x.clamp(0, i32::from(u16::MAX)) as u16,
        rect.y,
        meter_width as u16,
        1,
    );
    dot_meter(buf, meter, used / 100.0, look);
    text(
        buf,
        meter_x + meter_width + 1,
        y,
        &suffix_text,
        &tone,
        Some(rect),
    );
}

fn core_columns(columns: i32) -> usize {
    if columns >= 60 { 3 } else { 2 }
}

fn draw_cores(buf: &mut Buffer, rect: Rect, sample: &SystemSample, columns: usize, look: &Inks) {
    let row = Rect { height: 1, ..rect };
    let slots = split(row, Dir::Columns, &vec![-1; columns], 2);
    let label_width = (sample.cpu_cores.len() as i64 - 1).to_string().len();
    for (index, &used) in sample.cpu_cores.iter().enumerate() {
        let line = index / columns;
        let Some(slot) = slots.get(index % columns) else {
            continue;
        };
        if line >= usize::from(rect.height) {
            continue;
        }
        let slot = Rect {
            y: rect.y + line as u16,
            ..*slot
        };
        let label = pad_start(&index.to_string(), label_width, " ");
        percent_meter(buf, slot, &label, used, look, "");
    }
}

fn cpu_series(state: &State, sample: &SystemSample) -> Vec<Series> {
    let mut series = vec![Series {
        name: "CPU".to_string(),
        color: BLUE,
        values: state.cpu_history.clone(),
        legend: Some(format!("CPU {}", percent(sample.cpu_total))),
    }];
    if let Some(gpu) = sample.gpu.filter(|_| !state.gpu_history.is_empty()) {
        series.push(Series {
            name: "GPU".to_string(),
            color: PURPLE,
            values: state.gpu_history.clone(),
            legend: Some(format!("GPU {}", percent(gpu))),
        });
    }
    series
}

fn clock_time(ms: f64) -> String {
    let Some(at) = local(ms) else {
        return "Invalid ".to_string();
    };
    format!("{:02}:{:02}:{:02}", at.hours, at.minutes, at.seconds)
}

fn history_axis(points: usize, every: f64) -> Vec<String> {
    let minutes = js_round(points as f64 * every / 60_000.0);
    if minutes >= 2.0 {
        let half = js_round(minutes / 2.0);
        vec![
            format!("-{}m", js_number_string(minutes)),
            format!("-{}m", js_number_string(half)),
            "now".to_string(),
        ]
    } else {
        vec![String::new(), "now".to_string()]
    }
}

fn point_label(state: &State, sample: &SystemSample, points: usize) -> impl Fn(usize) -> String {
    let (at, every) = (sample.at, state.config.interval_ms.ms() as f64);
    move |index| clock_time(at - (points as f64 - 1.0 - index as f64) * every)
}

fn draw_cpu(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let series = cpu_series(state, sample);
    let temp_label = state
        .temps
        .and_then(|temps| temps.cpu)
        .map(|cpu| format!("{} max {}", degrees(cpu.mean), degrees(cpu.max)));
    let mut buttons = vec![menu_button()];
    buttons.extend(temp_label.as_deref().map(|label| Button {
        label,
        ..Button::default()
    }));
    let title = BoxTitle {
        number: Some(number),
        name: "cpu",
        buttons,
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks);
    draw_legend(out.buf, rect, inner.title_end, &series, look);
    let inner = inner.rect;
    if i32::from(inner.width) < CHART_BESIDE_COLUMNS {
        let columns = core_columns(i32::from(inner.width));
        draw_cores(out.buf, inner, sample, columns, look);
        return;
    }
    let halves = split(inner, Dir::Columns, &[-1, CORES_PANEL_WIDTH], 3);
    if let Some(&cores) = halves.get(1) {
        draw_cores(out.buf, cores, sample, 2, look);
    }
    let Some(&chart) = halves.first() else {
        return;
    };
    let points = series
        .iter()
        .map(|entry| entry.values.len())
        .max()
        .unwrap_or(0);
    let label = point_label(state, sample, points);
    let spec = ChartSpec {
        series,
        format: &percent,
        point_label: &label,
        axis: history_axis(points, state.config.interval_ms.ms() as f64),
        ceiling: Some(100.0),
        extra: None,
        style: ChartStyle::CLASSIC,
    };
    plot_chart(out.buf, out.hover, chart, &spec, look);
}

fn cpu_rows(state: &State, columns: i32) -> i32 {
    let cores = state
        .system
        .as_ref()
        .map_or(1, |sample| sample.cpu_cores.len()) as i32;
    let inner = columns - 4;
    let per_row = if inner < CHART_BESIDE_COLUMNS {
        core_columns(inner) as i32
    } else {
        2
    };
    2 + (cores + per_row - 1).div_euclid(per_row).max(4)
}

fn draw_memory(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let memory = &sample.memory;
    let right = format!(
        "{}/{}G",
        gib(memory.used),
        js_number_string(js_round(memory.total / GIB))
    );
    let title = BoxTitle {
        number: Some(number),
        name: "mem",
        right: vec![Segment::muted(&right)],
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (left, top) = (f64::from(inner.x), i32::from(inner.y));
    let end = left + f64::from(inner.width);
    let parts = [
        (memory.app, BLUE, "app"),
        (memory.wired, AMBER, "wired"),
        (memory.compressed, PURPLE, "compressed"),
        (memory.cached, TEAL, "cached"),
    ];
    let mut x = left;
    for &(bytes, color, _) in &parts {
        let width = js_round(bytes / js_max(1.0, memory.total) * f64::from(inner.width));
        let run = repeated("━", js_max(0.0, js_min(width, end - x)));
        draw_at(out.buf, x, top, &run, &color_ink(color));
        x += width;
    }
    if x < end {
        draw_at(out.buf, x, top, &repeated("─", end - x), &look.track);
    }
    let mut legend: Vec<(String, String, Ink)> = parts
        .iter()
        .map(|&(bytes, color, label)| (label.to_string(), gib(bytes), color_ink(color)))
        .collect();
    legend.push(("free".to_string(), gib(memory.free), look.faint));
    let swap = format!("{}/{}", gib(memory.swap_used), gib(memory.swap_total));
    legend.push(("swap".to_string(), swap, look.faint));
    let rows = i32::from(inner.height);
    let legend_columns: usize = if rows > legend.len() as i32 { 1 } else { 2 };
    let slots = split(
        Rect { height: 1, ..inner },
        Dir::Columns,
        &vec![-1; legend_columns],
        2,
    );
    for (index, (label, value, color)) in legend.iter().enumerate() {
        let Some(slot) = slots.get(index % legend_columns) else {
            continue;
        };
        let y = top + 1 + (index / legend_columns) as i32;
        if y >= top + rows {
            continue;
        }
        let slot_x = i32::from(slot.x);
        text(out.buf, slot_x, y, "● ", color, None);
        text(out.buf, slot_x + 2, y, label, &look.muted, None);
        let value_x = slot_x + i32::from(slot.width) - utf16_len(value) as i32;
        text(out.buf, value_x, y, value, &look.plain, None);
    }
    let legend_rows = 1 + legend.len().div_ceil(legend_columns) as i32;
    let strip_rows = rows - legend_rows;
    if strip_rows > 0 {
        let strip = Rect {
            y: inner.y + legend_rows as u16,
            height: strip_rows as u16,
            ..inner
        };
        draw_braille(
            out.buf,
            strip,
            &state.mem_history,
            &BrailleOptions::new(100.0),
        );
    }
}

fn draw_network(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let series = vec![
        Series {
            name: "download".to_string(),
            color: BLUE,
            values: state
                .net_history
                .iter()
                .map(|point| point.inbound)
                .collect(),
            legend: Some(format!("↓ {}/s", compact_bytes(sample.net_in))),
        },
        Series {
            name: "upload".to_string(),
            color: TEAL,
            values: state
                .net_history
                .iter()
                .map(|point| point.outbound)
                .collect(),
            legend: Some(format!("↑ {}/s", compact_bytes(sample.net_out))),
        },
    ];
    let points = state.net_history.len();
    let label = point_label(state, sample, points);
    let format = |value: f64| format!("{}/s", compact_bytes(value));
    let spec = ChartSpec {
        series,
        format: &format,
        point_label: &label,
        axis: history_axis(points, state.config.interval_ms.ms() as f64),
        ceiling: None,
        extra: None,
        style: ChartStyle::CLASSIC,
    };
    let title = BoxTitle {
        number: Some(number),
        name: "net",
        ..BoxTitle::default()
    };
    draw_chart(out.buf, out.clicks, out.hover, rect, &title, &spec, look);
}

pub fn volume_name(mount: &str) -> &str {
    if mount == DATA_VOLUME {
        "/"
    } else {
        mount.strip_prefix("/Volumes/").unwrap_or(mount)
    }
}

fn draw_disks(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let ssd = state.temps.and_then(|temps| temps.ssd);
    let ssd_label = ssd.map(|ssd| format!("ssd {}", degrees(ssd)));
    let title = BoxTitle {
        number: Some(number),
        name: "disks",
        buttons: ssd_label
            .as_deref()
            .map(|label| Button {
                label,
                ..Button::default()
            })
            .into_iter()
            .collect(),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let widest = sample
        .volumes
        .iter()
        .map(|volume| utf16_len(volume_name(&volume.mount)))
        .fold(4, usize::max);
    let name_width = widest.min(14);
    for (index, volume) in sample.volumes.iter().enumerate() {
        if index >= usize::from(inner.height) {
            break;
        }
        let size = format!(
            " {}/{}",
            compact_bytes(volume.used),
            compact_bytes(volume.size)
        );
        let row = Rect {
            y: inner.y + index as u16,
            height: 1,
            ..inner
        };
        let name = truncate(volume_name(&volume.mount), name_width as i32);
        let label = pad_end(&name, name_width, " ");
        percent_meter(
            out.buf,
            row,
            &label,
            share(volume.used, volume.size),
            look,
            &size,
        );
    }
    let row = i32::from(inner.y) + sample.volumes.len() as i32;
    let Some(battery) = sample
        .battery
        .filter(|_| row < i32::from(inner.y) + i32::from(inner.height))
    else {
        return;
    };
    let heat = state
        .temps
        .and_then(|temps| temps.battery)
        .map_or(String::new(), |celsius| format!(" · {}", degrees(celsius)));
    let mode = if battery.charging {
        "charging"
    } else {
        "on battery"
    };
    let line = format!(
        "battery {}% {mode}{heat}",
        js_number_string(battery.percent)
    );
    text(
        out.buf,
        i32::from(inner.x),
        row,
        &line,
        &look.muted,
        Some(inner),
    );
}

fn draw_waiting(out: &mut Surface, rect: Rect, number: u32, name: &str, look: &Inks) {
    let title = BoxTitle {
        number: Some(number),
        name,
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    text(
        out.buf,
        i32::from(inner.x),
        i32::from(inner.y),
        WAITING,
        &look.faint,
        Some(inner),
    );
}

/// The System tab's boxes for one frame of `state`.
pub struct System<'a> {
    state: &'a State,
    look: &'a Inks,
}

impl<'a> System<'a> {
    pub fn new(state: &'a State, look: &'a Inks) -> System<'a> {
        System { state, look }
    }
}

impl BoxViews for System<'_> {
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize> {
        let fixed = |min_rows, min_columns, rows| BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Fixed(rows),
            max_rows: None,
            weight: None,
        };
        let grow = |min_rows, min_columns, weight| BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Grow,
            max_rows: None,
            weight: Some(weight),
        };
        let volumes = self
            .state
            .system
            .as_ref()
            .map_or(1, |sample| sample.volumes.len()) as i32;
        let size = match id {
            "cpu" => fixed(5, 40, cpu_rows(self.state, columns)),
            "mem" => fixed(5, 30, MEMORY_ROWS + 2),
            "net" => fixed(MIN_CHART_HEIGHT, 30, MEMORY_ROWS + 2),
            "disks" => grow(4.min(volumes + 3), 26, 2),
            "proc" => grow(5, 40, 3),
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        if id == "proc" {
            draw_processes(out, rect, number, state, look);
            return;
        }
        let Some(sample) = &state.system else {
            if matches!(id, "cpu" | "mem" | "net" | "disks") {
                draw_waiting(out, rect, number, id, look);
            }
            return;
        };
        match id {
            "cpu" => draw_cpu(out, rect, number, state, sample, look),
            "mem" => draw_memory(out, rect, number, state, sample, look),
            "net" => draw_network(out, rect, number, state, sample, look),
            "disks" => draw_disks(out, rect, number, state, sample, look),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::state::fixture_state;
    use crate::view::testing::App;

    fn system_tab(columns: u16, rows: u16) -> App {
        let mut state = fixture_state();
        state.tab = 1;
        App::open(state, columns, rows)
    }

    /// Whether `text` holds a number, optionally with one decimal, then `K` or `M`, then `/s`.
    fn has_rate_label(text: &str) -> bool {
        text.split_whitespace().any(|word| {
            let digits = word
                .strip_suffix("K/s")
                .or_else(|| word.strip_suffix("M/s"))
                .unwrap_or("");
            !digits.is_empty()
                && digits.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
                && digits.chars().last().is_some_and(|ch| ch.is_ascii_digit())
        })
    }

    /// Whether `from` is followed, after any spaces, by `next`.
    fn followed_by(text: &str, from: &str, next: &str) -> bool {
        text.match_indices(from)
            .any(|(at, _)| text[at + from.len()..].trim_start().starts_with(next))
    }

    #[test]
    fn the_system_tab_network_chart_labels_its_axis_in_bytes_per_second() {
        assert!(has_rate_label(&system_tab(120, 40).text()));
    }

    #[test]
    fn hovering_the_cpu_chart_shows_the_samples_time_and_value() {
        let mut app = system_tab(120, 40);
        let (x, y) = app.find("¹cpu").expect("¹cpu");
        app.hover(x + 30, y + 2);
        let screen = app.text();
        let clock = screen
            .match_indices(':')
            .find(|&(at, _)| {
                let digits = |from: usize, to: usize| {
                    screen
                        .get(from..to)
                        .is_some_and(|part| part.chars().all(|ch| ch.is_ascii_digit()))
                };
                at >= 2
                    && digits(at - 2, at)
                    && digits(at + 1, at + 3)
                    && screen[at + 3..].starts_with(':')
                    && digits(at + 4, at + 6)
            })
            .map(|(at, _)| at)
            .expect("hh:mm:ss");
        let after = &screen[clock..];
        let cpu = after.find("● CPU").expect("● CPU");
        let value = after[cpu + "● CPU".len()..].trim_start();
        let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
        assert!(
            !digits.is_empty() && value[digits.len()..].starts_with('%'),
            "{screen}"
        );
    }

    #[test]
    fn a_short_chart_labels_each_axis_row_once() {
        let screen = system_tab(100, 24).text();
        assert!(!screen.contains("175%"));
        assert!(screen.contains("100%"));
    }

    #[test]
    fn a_shorter_series_lines_up_with_the_others_at_the_newest_sample() {
        let mut state = fixture_state();
        state.tab = 1;
        state.gpu_history = vec![60.0; 110];
        let mut app = App::open(state, 120, 40);
        let lines = app.screen();
        let top = lines
            .iter()
            .position(|line| line.contains("¹cpu"))
            .expect("¹cpu");
        let plot_row = &lines[top + 4];
        let newest = plot_row.rfind('⣿').expect("a full cell");
        let column = crate::view::testing::column_of(plot_row, newest);
        app.hover(column, top as u16 + 4);
        let screen = app.text();
        assert!(followed_by(&screen, "● GPU", "60%"), "{screen}");
    }

    #[test]
    fn the_legend_never_covers_a_charts_title() {
        assert!(system_tab(90, 18).text().contains("¹cpu"));
    }

    #[test]
    fn the_system_tab_shows_cpu_ssd_and_battery_temperatures() {
        let mut state = fixture_state();
        state.tab = 1;
        state.temps = Some(crate::state::Temps {
            cpu: Some(crate::state::CpuTemps {
                mean: 46.3,
                max: 51.3,
            }),
            ssd: Some(43.0),
            battery: Some(35.1),
        });
        let screen = App::open(state, 120, 40).text();
        assert!(screen.contains("┤46°C max 51°C├"), "{screen}");
        assert!(screen.contains("┤ssd 43°C├"), "{screen}");
        let battery = screen
            .lines()
            .find(|line| line.contains("battery 84%"))
            .expect("battery line");
        assert!(battery.contains("35°C"), "{battery}");
    }

    #[test]
    fn meters_token_rows_and_processes_show_no_hover_tip() {
        let mut state = fixture_state();
        state.tab = 1;
        let mut app = App::open(state, 80, 24);
        let before = app.text();
        let (x, y) = app.find("  409 ").expect("  409 ");
        app.hover(x + 2, y);
        assert_eq!(app.text(), before);
    }

    #[test]
    fn the_data_volume_is_the_root_and_volumes_drop_their_prefix() {
        assert_eq!(super::volume_name("/System/Volumes/Data"), "/");
        assert_eq!(super::volume_name("/Volumes/Backup"), "Backup");
        assert_eq!(super::volume_name("/boot"), "/boot");
    }

    #[test]
    fn a_long_volume_name_is_cut_with_an_ellipsis_and_padded_by_utf16_length() {
        let mut state = fixture_state();
        state.tab = 1;
        let sample = state.system.as_mut().expect("system");
        sample.volumes[0].mount = "/Volumes/a-very-long-volume-name".to_string();
        let screen = App::open(state, 120, 40).text();
        assert!(screen.contains("a-very-long-v…"), "{screen}");
    }

    #[test]
    fn without_a_sample_the_boxes_wait_but_the_process_list_draws() {
        let mut state = fixture_state();
        state.tab = 1;
        state.system = None;
        let screen = App::open(state, 120, 40).text();
        assert_eq!(screen.matches("collecting system stats…").count(), 4);
        assert!(screen.contains("WindowServer"));
    }
}
