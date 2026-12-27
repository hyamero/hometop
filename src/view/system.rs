//! The System tab's boxes: cpu and gpu, mem and disks in one frame over net, and proc beside them.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::format::compact_bytes;
use crate::core::num::{js_max, js_number_string, js_round, pad_start, to_fixed, utf16_len};
use crate::core::time::local;
use crate::state::{Memory, Pressure, State, SystemSample, Volume};
use crate::ui::draw::Ink;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::braille::{braille_bits, braille_glyph};
use crate::view::chart::{
    ChartSpec, ChartStyle, Glow, Series, TickRow, glow, nice_ceiling, plot_chart, resample,
};
use crate::view::frame::{BoxTitle, Segment};
use crate::view::hover::{Tip, TipLine};
use crate::view::machine::degrees;
use crate::view::palette::{
    AMBER, BACKGROUND, BLUE, FAINT, GREEN, GRID_DOTS, Inks, MUTED, PANEL, PINK, PURPLE, RED, TEAL,
    TEXT, WHITE, color_ink, fade, heat, ink, tint,
};
use crate::view::proc::draw_processes;
use crate::view::widgets::meter;

const DATA_VOLUME: &str = "/System/Volumes/Data";
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MIB: f64 = 1024.0 * 1024.0;
const WAITING: &str = "collecting system stats…";

const CORE_METER: i32 = 4;
const CORE_GAP: i32 = 1;
const CORES_BESIDE_GAP: i32 = 3;
const CHART_BESIDE_CORES: i32 = 56;
const LEAST_CPU_ROWS: i32 = 7;
const TEMP_METER: i32 = 10;
/// Degrees below the coolest reading a temperature trace starts from.
const TEMP_SWING_FLOOR: f64 = 2.0;

const MEM_ROWS: i32 = 13;
/// The rows the cpu and gpu charts grow by when the screen has them to spare.
const CPU_SPARE_ROWS: i32 = 6;
const MEM_TEXT_ROWS: i32 = 6;
/// Which chart takes the next spare row: used, cached, free, used, cached, and round again.
const MEM_CHART_TURNS: [usize; 5] = [0, 1, 2, 0, 1];

const VOLUME_ROWS: i32 = 3;
/// The most rows a volume's io chart grows to.
const IO_MAX_ROWS: i32 = 6;
const BATTERY: &str = "battery";
const NET_PANEL: i32 = 22;
const NET_PANEL_ROWS: i32 = 9;
/// The net chart stops growing here and leaves the rest of a tall screen to memory.
const NET_MAX_ROWS: i32 = 20;
const NET_CHART_LEAST: i32 = 16;

const CPU_STYLE: ChartStyle = ChartStyle {
    stacked: false,
    ticks: &[1.0, 0.5],
    glow: Glow::Background,
    label_gap: 1,
    tick_row: TickRow::Above,
    labelled: true,
};
const GPU_STYLE: ChartStyle = ChartStyle {
    labelled: false,
    label_gap: 0,
    ticks: &[1.0],
    ..CPU_STYLE
};

fn share(used: f64, size: f64) -> f64 {
    if size > 0.0 { used / size * 100.0 } else { 0.0 }
}

fn gib(bytes: f64) -> String {
    format!("{}G", to_fixed(bytes / GIB, 1))
}

fn percent(value: f64) -> String {
    format!("{}%", js_number_string(js_round(value)))
}

/// A percentage right-aligned in four columns, as the meters end.
fn percent_cell(value: f64) -> String {
    pad_start(&percent(value), 4, " ")
}

fn rate(bytes: f64) -> String {
    format!("{}/s", compact_bytes(bytes))
}

fn temp_color(celsius: f64) -> u32 {
    heat(((celsius - 35.0) / 65.0).clamp(0.0, 1.0))
}

fn bold_ink(color: u32) -> Ink {
    ink(color, PANEL, true, false)
}

fn row_at(rect: Rect, y: i32) -> Rect {
    Rect {
        y: y.clamp(0, i32::from(u16::MAX)) as u16,
        height: 1,
        ..rect
    }
}

fn right(rect: Rect) -> i32 {
    i32::from(rect.x) + i32::from(rect.width)
}

fn put_right(buf: &mut Buffer, end: i32, y: i32, value: &str, ink: &Ink) {
    text(buf, end - utf16_len(value) as i32, y, value, ink, None);
}

/// How an area chart shades: brightest at its top, brightest at its bottom, or flat.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shade {
    Rising,
    Hanging,
    Flat,
}

/// Turns a cell's dots upside down, so an area can hang from the top of its rows.
fn flipped(bits: u32) -> u32 {
    const PAIRS: [(u32, u32); 4] = [(0x01, 0x40), (0x02, 0x04), (0x08, 0x80), (0x10, 0x20)];
    PAIRS.iter().fold(0, |out, &(a, b)| {
        out | if bits & a != 0 { b } else { 0 } | if bits & b != 0 { a } else { 0 }
    })
}

/// `values` stretched across `rect` as braille dots under `ceiling`.
fn draw_area(buf: &mut Buffer, rect: Rect, values: &[f64], ceiling: f64, color: u32, shade: Shade) {
    if rect.width == 0 || rect.height == 0 || values.is_empty() {
        return;
    }
    let rows = usize::from(rect.height);
    let samples = resample(values, i64::from(rect.width) * 2);
    let mut grid = braille_bits(&samples, ceiling, rows);
    if shade == Shade::Hanging {
        grid.reverse();
        for line in &mut grid {
            for bits in line.iter_mut() {
                *bits = flipped(*bits);
            }
        }
    }
    for (row, line) in grid.iter().enumerate() {
        let tone = match shade {
            Shade::Rising => glow(color, row, rows),
            Shade::Hanging => glow(color, rows - 1 - row, rows),
            Shade::Flat => color,
        };
        for (cell, &bits) in line.iter().enumerate() {
            if bits != 0 {
                let glyph = braille_glyph(bits).to_string();
                let (x, y) = (
                    i32::from(rect.x) + cell as i32,
                    i32::from(rect.y) + row as i32,
                );
                text(buf, x, y, &glyph, &color_ink(tone), None);
            }
        }
    }
}

/// A ceiling a little over the peak, so a chart of small shares still shows its shape.
fn headroom(values: &[f64]) -> f64 {
    js_max(1.0, peak(values.iter().copied()) * 1.15)
}

/// `values` measured from just under their lowest, with the ceiling to plot them under.
fn swing(values: &[f64]) -> (Vec<f64>, f64) {
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let floor = low - TEMP_SWING_FLOOR;
    let lifted: Vec<f64> = values.iter().map(|value| value - floor).collect();
    let ceiling = headroom(&lifted);
    (lifted, ceiling)
}

fn spark(buf: &mut Buffer, rect: Rect, values: &[f64], ceiling: f64, color: u32) {
    draw_area(
        buf,
        Rect { height: 1, ..rect },
        values,
        ceiling,
        color,
        Shade::Flat,
    );
}

fn dotted_line(buf: &mut Buffer, x: i32, y: i32, width: i32) {
    let dots = color_ink(GRID_DOTS);
    for column in (x + 1..x + width).step_by(2) {
        text(buf, column, y, "·", &dots, None);
    }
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

fn history_chart(
    out: &mut Surface,
    rect: Rect,
    state: &State,
    sample: &SystemSample,
    series: Series,
    style: ChartStyle,
    look: &Inks,
) {
    let points = series.values.len();
    let label = point_label(state, sample, points);
    let axis = if style.labelled {
        history_axis(points, state.config.interval_ms.ms() as f64)
    } else {
        Vec::new()
    };
    let spec = ChartSpec {
        series: vec![series],
        format: &percent,
        point_label: &label,
        axis,
        ceiling: Some(100.0),
        extra: None,
        style,
    };
    plot_chart(out.buf, out.hover, rect, &spec, look);
}

fn accent_title<'a>(
    number: u32,
    name: &'a str,
    accent: u32,
    right: Vec<Segment<'a>>,
) -> BoxTitle<'a> {
    BoxTitle {
        number: Some(number),
        name,
        right,
        accent: Some(accent),
        ..BoxTitle::default()
    }
}

/// The cpu box's label: the chip, its cores, its fans and how busy it is.
fn cpu_label(sample: &SystemSample) -> String {
    let mut parts: Vec<String> = sample
        .cpu_name
        .iter()
        .map(|name| printable(name).into_owned())
        .collect();
    parts.push(format!("{} cores", sample.cpu_cores.len()));
    if !sample.fans.is_empty() {
        let mean = sample.fans.iter().sum::<f64>() / sample.fans.len() as f64;
        parts.push(format!("fans {} rpm", js_number_string(js_round(mean))));
    }
    parts.push(percent(sample.cpu_total));
    parts.join(" · ")
}

fn label_width(cores: usize) -> i32 {
    (cores.saturating_sub(1).to_string().len() as i32).max(2)
}

fn core_entry(cores: usize) -> i32 {
    label_width(cores) + 1 + CORE_METER + 4
}

fn draw_core(buf: &mut Buffer, x: i32, y: i32, index: usize, used: f64, cores: usize) {
    let label = pad_start(&index.to_string(), label_width(cores) as usize, " ");
    let mut cursor = text(buf, x, y, &label, &color_ink(FAINT), None) + 1;
    let bar = Rect::new(cursor.max(0) as u16, y.max(0) as u16, CORE_METER as u16, 1);
    meter(buf, bar, used / 100.0, PANEL);
    cursor += CORE_METER;
    let busy = fade(1.0 - used / 45.0, TEXT);
    text(buf, cursor, y, &percent_cell(used), &color_ink(busy), None);
}

/// Cores in `columns` columns, counting down each column first.
fn draw_core_columns(buf: &mut Buffer, rect: Rect, sample: &SystemSample, columns: usize) -> i32 {
    let cores = sample.cpu_cores.len();
    let rows = cores.div_ceil(columns.max(1)).max(1);
    let step = core_entry(cores) + CORE_GAP;
    for (index, &used) in sample.cpu_cores.iter().enumerate() {
        let (column, row) = (index / rows, index % rows);
        if row >= usize::from(rect.height) {
            continue;
        }
        let x = i32::from(rect.x) + column as i32 * step;
        draw_core(buf, x, i32::from(rect.y) + row as i32, index, used, cores);
    }
    rows as i32
}

fn load_text(sample: &SystemSample) -> Option<String> {
    let load = sample.load?;
    Some(format!(
        "load {}",
        load.map(|value| to_fixed(value, 2)).join(" ")
    ))
}

/// The rows under the cores: the temperature meter and its history, then the load.
fn cpu_extras(state: &State, sample: &SystemSample) -> i32 {
    let temps = state.temps.and_then(|temps| temps.cpu).map_or(0, |_| 2);
    temps + i32::from(sample.load.is_some())
}

fn draw_cpu_extras(buf: &mut Buffer, rect: Rect, state: &State, sample: &SystemSample) {
    let (x, mut y) = (i32::from(rect.x), i32::from(rect.y));
    let bottom = y + i32::from(rect.height);
    let width = i32::from(rect.width);
    if let Some(cpu) = state.temps.and_then(|temps| temps.cpu) {
        if y < bottom {
            let cursor = text(buf, x, y, "temp", &color_ink(MUTED), None) + 1;
            let bar = Rect::new(cursor as u16, y as u16, TEMP_METER as u16, 1);
            meter(buf, bar, (cpu.mean - 20.0) / 80.0, PANEL);
            let heat = bold_ink(temp_color(cpu.mean));
            text(
                buf,
                cursor + TEMP_METER + 1,
                y,
                &degrees(cpu.mean),
                &heat,
                None,
            );
            y += 1;
        }
        if y < bottom && !state.cpu_temp_history.is_empty() {
            let tone = mix(temp_color(cpu.mean), BACKGROUND, 0.3);
            let line = Rect::new(x as u16, y as u16, width as u16, 1);
            let (swing, ceiling) = swing(&state.cpu_temp_history);
            spark(buf, line, &swing, ceiling, tone);
            y += 1;
        }
    }
    if let Some(load) = load_text(sample).filter(|_| y < bottom) {
        text(buf, x, y, &load, &color_ink(FAINT), Some(rect));
    }
}

fn draw_cpu(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let label = cpu_label(sample);
    let title = accent_title(number, "cpu", GREEN, vec![Segment::muted(&label)]);
    let inner = out.frame(rect, &title, look).rect;
    let cores = sample.cpu_cores.len();
    let width = i32::from(inner.width);
    let panel = 2 * core_entry(cores) + CORE_GAP;
    if width >= CHART_BESIDE_CORES {
        let chart_width = width - panel - CORES_BESIDE_GAP;
        let chart = Rect {
            width: chart_width as u16,
            ..inner
        };
        let series = Series {
            name: "CPU".to_string(),
            color: GREEN,
            values: state.cpu_history.clone(),
        };
        history_chart(out, chart, state, sample, series, CPU_STYLE, look);
        let side = Rect {
            x: (right(inner) - panel) as u16,
            width: panel as u16,
            ..inner
        };
        let rows = draw_core_columns(out.buf, side, sample, 2);
        let below = Rect {
            y: side.y + rows as u16,
            height: side.height.saturating_sub(rows as u16),
            ..side
        };
        draw_cpu_extras(out.buf, below, state, sample);
        return;
    }
    let columns = ((width + CORE_GAP) / (core_entry(cores) + CORE_GAP)).max(1) as usize;
    let rows = draw_core_columns(out.buf, inner, sample, columns);
    let y = i32::from(inner.y) + rows;
    if y < right_bottom(inner) {
        let mut parts = Vec::new();
        if let Some(cpu) = state.temps.and_then(|temps| temps.cpu) {
            parts.push(format!("temp {}", degrees(cpu.mean)));
        }
        parts.extend(load_text(sample));
        text(
            out.buf,
            i32::from(inner.x),
            y,
            &parts.join(" · "),
            &look.faint,
            Some(inner),
        );
    }
}

fn right_bottom(rect: Rect) -> i32 {
    i32::from(rect.y) + i32::from(rect.height)
}

fn cpu_rows(state: &State, columns: i32) -> i32 {
    let Some(sample) = &state.system else {
        return LEAST_CPU_ROWS + 2;
    };
    let cores = sample.cpu_cores.len().max(1) as i32;
    let inner = columns - 4;
    let extras = cpu_extras(state, sample);
    if inner >= CHART_BESIDE_CORES {
        return ((cores + 1) / 2 + extras).max(LEAST_CPU_ROWS) + 2;
    }
    let entry = core_entry(cores as usize) + CORE_GAP;
    let per_row = ((inner + CORE_GAP) / entry).max(1);
    (cores + per_row - 1) / per_row + i32::from(extras > 0) + 2
}

fn gpu_label(sample: &SystemSample) -> String {
    let mut parts: Vec<String> = sample
        .gpu_cores
        .iter()
        .map(|cores| format!("{cores} cores"))
        .collect();
    parts.extend(sample.gpu.map(percent));
    parts.join(" · ")
}

fn gpu_clock(sample: &SystemSample) -> Option<String> {
    let clock = sample
        .gpu_mhz
        .map(|mhz| format!("{} GHz", to_fixed(mhz / 1000.0, 1)));
    let power = sample
        .gpu_watts
        .map(|watts| format!("{} W", to_fixed(watts, 1)));
    let parts: Vec<String> = clock.into_iter().chain(power).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

const GPU_LABEL_WIDTH: i32 = 9;
const PERCENT_WIDTH: i32 = 5;
const LEAST_GPU_METER: i32 = 8;

/// A meter row for each GPU by name where the platform names them, otherwise one for the load.
fn gpu_rows(sample: &SystemSample, used: f64) -> Vec<(String, f64)> {
    if sample.gpus.is_empty() {
        return vec![("usage".to_string(), used)];
    }
    sample
        .gpus
        .iter()
        .map(|gpu| (printable(&gpu.name).into_owned(), gpu.load))
        .collect()
}

fn draw_gpu(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let label = gpu_label(sample);
    let title = accent_title(number, "gpu", PURPLE, vec![Segment::muted(&label)]);
    let inner = out.frame(rect, &title, look).rect;
    let (x, top) = (i32::from(inner.x), i32::from(inner.y));
    let Some(used) = sample.gpu else {
        text(out.buf, x, top, "no GPU reading", &look.faint, Some(inner));
        return;
    };
    let clock = gpu_clock(sample);
    let mut bottom = right_bottom(inner);
    if let Some(clock) = clock.filter(|_| inner.height >= 2) {
        bottom -= 1;
        text(out.buf, x, bottom, &clock, &look.faint, Some(inner));
    }
    let width = i32::from(inner.width);
    let rows = gpu_rows(sample, used);
    let label_width = rows
        .iter()
        .map(|(name, _)| i32::from(width_of(name)) + 1)
        .max()
        .unwrap_or(0)
        .clamp(
            GPU_LABEL_WIDTH,
            (width - PERCENT_WIDTH - LEAST_GPU_METER).max(GPU_LABEL_WIDTH),
        );
    let bar_width = (width - label_width - PERCENT_WIDTH).max(0);
    for (name, load) in rows.iter().rev() {
        if bottom <= top {
            break;
        }
        bottom -= 1;
        let name = truncate(name, label_width - 1);
        text(out.buf, x, bottom, &name, &look.muted, Some(inner));
        meter(
            out.buf,
            Rect::new((x + label_width) as u16, bottom as u16, bar_width as u16, 1),
            load / 100.0,
            PANEL,
        );
        put_right(
            out.buf,
            right(inner),
            bottom,
            &percent_cell(*load),
            &look.plain,
        );
    }
    let chart_rows = bottom - top;
    if chart_rows >= 2 {
        let chart = Rect {
            height: chart_rows as u16,
            ..inner
        };
        dotted_line(out.buf, x, top, width);
        let series = Series {
            name: "GPU".to_string(),
            color: PURPLE,
            values: state.gpu_history.clone(),
        };
        history_chart(out, chart, state, sample, series, GPU_STYLE, look);
    }
}

fn pressure_label(pressure: Option<Pressure>) -> Option<Segment<'static>> {
    let (word, color) = match pressure? {
        Pressure::Normal => ("normal", MUTED),
        Pressure::Warn => ("warn", AMBER),
        Pressure::Critical => ("critical", RED),
    };
    Some(Segment {
        text: format!("pressure {word}").into(),
        color,
    })
}

/// A label on the left, a value ending five columns from the right and a percentage after it.
fn value_row(
    buf: &mut Buffer,
    rect: Rect,
    y: i32,
    label: &str,
    value: &str,
    used: Option<f64>,
    look: &Inks,
) {
    text(buf, i32::from(rect.x), y, label, &look.muted, None);
    let end = right(rect) - if used.is_some() { 5 } else { 0 };
    put_right(buf, end, y, value, &look.plain);
    if let Some(used) = used {
        put_right(buf, right(rect), y, &percent_cell(used), &look.plain);
    }
}

/// How many of the spare rows each memory chart takes: used, cached and free.
fn mem_chart_rows(spare: i32) -> [i32; 3] {
    let mut rows = [0; 3];
    for turn in 0..spare.max(0) as usize {
        rows[MEM_CHART_TURNS[turn % MEM_CHART_TURNS.len()]] += 1;
    }
    rows
}

fn memory_parts(memory: &Memory) -> [String; 3] {
    [
        ("app", memory.app),
        ("wired", memory.wired),
        ("cmp", memory.compressed),
    ]
    .map(|(name, bytes)| format!("{name} {}", to_fixed(bytes / GIB, 1)))
}

/// Parts two spaces apart, or one when that's all the room there is.
fn fitted(parts: &[String], width: i32) -> String {
    let wide = parts.join("  ");
    if utf16_len(&wide) as i32 <= width {
        wide
    } else {
        parts.join(" ")
    }
}

fn swap_text(sample: &SystemSample) -> String {
    let memory = &sample.memory;
    format!(
        "{} / {}G · {}/s",
        to_fixed(memory.swap_used / GIB, 1),
        to_fixed(memory.swap_total / GIB, 1),
        js_number_string(js_round(sample.swap_rate))
    )
}

fn draw_memory(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let right_label: Vec<Segment> = pressure_label(sample.pressure).into_iter().collect();
    let title = accent_title(number, "mem", BLUE, right_label);
    let inner = out.frame(rect, &title, look).rect;
    let memory = &sample.memory;
    let height = i32::from(inner.height);
    let full = height >= MEM_TEXT_ROWS;
    let charts = mem_chart_rows(height - MEM_TEXT_ROWS);
    let mut y = i32::from(inner.y);
    let used = format!(
        "{} of {}G",
        gib(memory.used),
        js_number_string(js_round(memory.total / GIB))
    );
    value_row(
        out.buf,
        inner,
        y,
        "used",
        &used,
        Some(share(memory.used, memory.total)),
        look,
    );
    y += 1;
    if height >= MEM_TEXT_ROWS - 1 {
        let parts = fitted(&memory_parts(memory), i32::from(inner.width));
        text(
            out.buf,
            i32::from(inner.x),
            y,
            &parts,
            &look.faint,
            Some(inner),
        );
        y += 1;
    }
    let area =
        |buf: &mut Buffer, y: &mut i32, rows: i32, values: &[f64], color: u32, shade: Shade| {
            if rows > 0 {
                let rect = Rect {
                    y: *y as u16,
                    height: rows as u16,
                    ..inner
                };
                draw_area(buf, rect, values, headroom(values), color, shade);
                *y += rows;
            }
        };
    area(
        out.buf,
        &mut y,
        charts[0],
        &state.mem_history,
        BLUE,
        Shade::Rising,
    );
    let cached = share(memory.cached, memory.total);
    value_row(
        out.buf,
        inner,
        y,
        "cached",
        &gib(memory.cached),
        Some(cached),
        look,
    );
    y += 1;
    area(
        out.buf,
        &mut y,
        charts[1],
        &state.cached_history,
        TEAL,
        Shade::Rising,
    );
    let free = share(memory.free, memory.total);
    value_row(
        out.buf,
        inner,
        y,
        "free",
        &gib(memory.free),
        Some(free),
        look,
    );
    y += 1;
    area(
        out.buf,
        &mut y,
        charts[2],
        &state.free_history,
        FAINT,
        Shade::Flat,
    );
    let swap_y = if full { right_bottom(inner) - 1 } else { y };
    if swap_y < right_bottom(inner) {
        value_row(
            out.buf,
            inner,
            swap_y,
            "swap",
            &swap_text(sample),
            None,
            look,
        );
    }
}

pub fn volume_name(mount: &str) -> &str {
    if mount == DATA_VOLUME {
        "/"
    } else {
        mount.strip_prefix("/Volumes/").unwrap_or(mount)
    }
}

/// `used/size` with the unit written once when both share it: `300/494G`.
fn space_text(volume: &Volume) -> String {
    let (used, size) = (compact_bytes(volume.used), compact_bytes(volume.size));
    match (used.chars().last(), size.chars().last()) {
        (Some(a), Some(b)) if a == b && !a.is_ascii_digit() => {
            format!("{}/{size}", &used[..used.len() - a.len_utf8()])
        }
        _ => format!("{used}/{size}"),
    }
}

/// The lines under the volumes: the SSD's temperature with the disks' rates, then the battery.
fn disk_footer(state: &State, sample: &SystemSample, width: i32) -> Vec<Vec<(String, Ink)>> {
    let faint = color_ink(FAINT);
    let mut lines = Vec::new();
    let mut ssd: Vec<(String, Ink)> = Vec::new();
    if let Some(celsius) = state.temps.and_then(|temps| temps.ssd) {
        ssd.push(("ssd ".into(), color_ink(MUTED)));
        ssd.push((degrees(celsius), bold_ink(temp_color(celsius))));
    }
    if let (Some(read), Some(write)) = (sample.disk_read, sample.disk_write) {
        let lead = if ssd.is_empty() { "" } else { " · " };
        let (read, write) = (compact_bytes(read), compact_bytes(write));
        ssd.push((format!("{lead}r {read} · w {write}"), faint));
    }
    if !ssd.is_empty() {
        lines.push(ssd);
    }
    if let Some(battery) = sample.battery {
        let mut line = vec![(format!(" {}%", js_number_string(battery.percent)), faint)];
        if battery.charging {
            line.push((" · charging".into(), faint));
        } else if let Some(minutes) = battery.minutes_left {
            let minutes = js_round(minutes) as i64;
            line.push((format!(" · {}h{:02}m", minutes / 60, minutes % 60), faint));
        }
        if let Some(celsius) = state.temps.and_then(|temps| temps.battery) {
            line.push((" · ".into(), faint));
            line.push((degrees(celsius), color_ink(temp_color(celsius))));
        }
        let rest: i32 = line.iter().map(|(part, _)| utf16_len(part) as i32).sum();
        let label = if rest + BATTERY.len() as i32 <= width {
            BATTERY
        } else {
            "bat"
        };
        line.insert(0, (label.into(), faint));
        lines.push(line);
    }
    lines
}

fn io_ceiling(values: &[f64]) -> f64 {
    js_max(
        MIB,
        nice_ceiling(values.iter().fold(0.0, |top, &value| js_max(top, value))),
    )
}

fn draw_volume(
    buf: &mut Buffer,
    inner: Rect,
    y: i32,
    rows: i32,
    volume: &Volume,
    state: &State,
    look: &Inks,
) {
    let (x, width) = (i32::from(inner.x), i32::from(inner.width));
    let used = share(volume.used, volume.size);
    let space = space_text(volume);
    let name_room = width - utf16_len(&space) as i32 - 1;
    let name = truncate(&printable(volume_name(&volume.mount)), name_room.max(1));
    if rows == 1 {
        let name_width = width.min(8);
        text(
            buf,
            x,
            y,
            &truncate(&name, name_width - 1),
            &look.bold,
            None,
        );
        let bar_width = (width - name_width - 5 - utf16_len(&space) as i32 - 1).max(0);
        meter(
            buf,
            Rect::new((x + name_width) as u16, y as u16, bar_width as u16, 1),
            used / 100.0,
            PANEL,
        );
        text(
            buf,
            x + name_width + bar_width,
            y,
            &percent_cell(used),
            &look.plain,
            None,
        );
        put_right(buf, right(inner), y, &space, &look.muted);
        return;
    }
    text(buf, x, y, &name, &look.bold, None);
    put_right(buf, right(inner), y, &space, &look.muted);
    let mut bar_y = y + 1;
    if rows >= VOLUME_ROWS {
        let io_rows = rows - 2;
        draw_volume_io(buf, inner, bar_y, io_rows, volume, state, look);
        bar_y += io_rows;
    }
    let bar = Rect::new(x as u16, bar_y as u16, (width - 5).max(0) as u16, 1);
    meter(buf, bar, used / 100.0, PANEL);
    put_right(buf, right(inner), bar_y, &percent_cell(used), &look.plain);
}

/// A volume's io chart on its `rows` rows from `y`, with the rate it reads and writes at.
fn draw_volume_io(
    buf: &mut Buffer,
    inner: Rect,
    y: i32,
    rows: i32,
    volume: &Volume,
    state: &State,
    look: &Inks,
) {
    let (x, width) = (i32::from(inner.x), i32::from(inner.width));
    let baseline = y + rows - 1;
    text(buf, x, baseline, "io", &look.faint, None);
    let now = volume.io.map(rate).unwrap_or_default();
    let rate_room = if now.is_empty() {
        0
    } else {
        utf16_len(&now) as i32 + 1
    };
    put_right(buf, right(inner), baseline, &now, &look.muted);
    let history = state
        .disk_io_history
        .get(&volume.mount)
        .map_or(&[][..], Vec::as_slice);
    let chart = Rect::new(
        (x + 3) as u16,
        y as u16,
        (width - 3 - rate_room).max(0) as u16,
        rows as u16,
    );
    let color = mix(AMBER, BACKGROUND, 0.45);
    let shade = if rows == 1 {
        Shade::Flat
    } else {
        Shade::Rising
    };
    draw_area(buf, chart, history, io_ceiling(history), color, shade);
}

/// How the disks box lays out its volumes and the lines under them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VolumePlan {
    /// Rows each volume takes.
    rows: i32,
    /// A blank row parts one volume from the next.
    spaced: bool,
    /// A blank row parts the volumes from the lines under them.
    gap: bool,
}

/// The tallest io charts that fit with a blank row after each volume, else the old tight rows.
fn volume_plan(height: i32, volumes: i32, footer: i32) -> VolumePlan {
    let gap = footer > 0;
    for io in (1..=IO_MAX_ROWS).rev() {
        let rows = 2 + io;
        let needed = volumes * rows + (volumes - 1).max(0) + footer + i32::from(gap);
        if needed <= height {
            return VolumePlan {
                rows,
                spaced: true,
                gap,
            };
        }
    }
    for rows in [VOLUME_ROWS, 2, 1] {
        let needed = volumes * rows + footer;
        if needed <= height {
            return VolumePlan {
                rows,
                spaced: false,
                gap: gap && needed < height,
            };
        }
    }
    VolumePlan {
        rows: 1,
        spaced: false,
        gap: false,
    }
}

fn disks_rows(state: &State, sample: &SystemSample) -> i32 {
    let footer = disk_footer(state, sample, i32::MAX).len() as i32;
    sample.volumes.len() as i32 * VOLUME_ROWS + footer + i32::from(footer > 0) + 2
}

fn draw_disks(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let title = accent_title(number, "disks", AMBER, Vec::new());
    let inner = out.frame(rect, &title, look).rect;
    let footer = disk_footer(state, sample, i32::from(inner.width));
    let height = i32::from(inner.height);
    let count = sample.volumes.len() as i32;
    let plan = volume_plan(height, count, footer.len() as i32);
    let mut y = i32::from(inner.y);
    let bottom = right_bottom(inner);
    for (index, volume) in sample.volumes.iter().enumerate() {
        if index > 0 && plan.spaced {
            y += 1;
        }
        if y + plan.rows > bottom {
            break;
        }
        draw_volume(out.buf, inner, y, plan.rows, volume, state, look);
        y += plan.rows;
    }
    y += i32::from(plan.gap);
    for line in footer {
        if y >= bottom {
            break;
        }
        let mut x = i32::from(inner.x);
        for (part, ink) in &line {
            x = text(out.buf, x, y, part, ink, Some(row_at(inner, y)));
        }
        y += 1;
    }
}

fn peak(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(0.0, js_max)
}

struct NetLine {
    arrow: Option<(&'static str, u32)>,
    label: &'static str,
    value: String,
}

/// The download and upload figures beside the net chart, most wanted first when rows run short.
fn net_lines(state: &State, sample: &SystemSample, rows: i32) -> Vec<Option<NetLine>> {
    let top_in = peak(state.net_history.iter().map(|point| point.inbound));
    let top_out = peak(state.net_history.iter().map(|point| point.outbound));
    let line = |arrow, label, value| {
        Some(NetLine {
            arrow,
            label,
            value,
        })
    };
    let down = Some(("↓", BLUE));
    let up = Some(("↑", PURPLE));
    let full = vec![
        line(down, "now", rate(sample.net_in)),
        line(None, "top", rate(top_in)),
        line(None, "boot", compact_bytes(sample.net_received)),
        None,
        line(up, "now", rate(sample.net_out)),
        line(None, "top", rate(top_out)),
        line(None, "boot", compact_bytes(sample.net_sent)),
    ];
    let keep: &[usize] = match rows {
        7.. => &[0, 1, 2, 3, 4, 5, 6],
        6 => &[0, 1, 2, 4, 5, 6],
        4 | 5 => &[0, 1, 4, 5],
        2 | 3 => &[0, 4],
        _ => &[],
    };
    full.into_iter()
        .enumerate()
        .filter(|(index, _)| keep.contains(index))
        .map(|(_, line)| line)
        .collect()
}

fn draw_net_panel(
    buf: &mut Buffer,
    panel: Rect,
    state: &State,
    sample: &SystemSample,
    look: &Inks,
) {
    let (x, top) = (i32::from(panel.x), i32::from(panel.y));
    let (width, height) = (i32::from(panel.width), i32::from(panel.height));
    let bottom = top + height - 1;
    let edge = color_ink(tint(TEAL));
    let heading = bold_ink(WHITE);
    let tab = |buf: &mut Buffer, y: i32, open: &str, name: &str, close: &str| {
        let mut cursor = text(buf, x, y, &format!("{open}─┤"), &edge, None);
        cursor = text(buf, cursor, y, name, &heading, None);
        cursor = text(buf, cursor, y, "├", &edge, None);
        let rule = "─".repeat((x + width - 1 - cursor).max(0) as usize);
        cursor = text(buf, cursor, y, &rule, &edge, None);
        text(buf, cursor, y, close, &edge, None);
    };
    tab(buf, top, "╭", "download", "╮");
    tab(buf, bottom, "╰", "upload", "╯");
    for y in top + 1..bottom {
        text(buf, x, y, "│", &edge, None);
        text(buf, x + width - 1, y, "│", &edge, None);
    }
    for (index, line) in net_lines(state, sample, height - 2).into_iter().enumerate() {
        let Some(line) = line else {
            continue;
        };
        let y = top + 1 + index as i32;
        if let Some((arrow, color)) = line.arrow {
            text(buf, x + 2, y, arrow, &color_ink(color), None);
        }
        let now = line.label == "now";
        let (label_ink, value_ink) = if now {
            (look.plain, bold_ink(TEXT))
        } else {
            (look.muted, look.muted)
        };
        text(buf, x + 4, y, line.label, &label_ink, None);
        put_right(buf, x + width - 2, y, &line.value, &value_ink);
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
    let (width, height) = {
        let inner = out.inner(rect);
        (i32::from(inner.width), i32::from(inner.height))
    };
    let with_panel = width >= NET_PANEL + 2 + NET_CHART_LEAST && height >= 4;
    let rates = format!("↓ {}  ↑ {}", rate(sample.net_in), rate(sample.net_out));
    let right = if with_panel {
        Vec::new()
    } else {
        vec![Segment::muted(&rates)]
    };
    let title = accent_title(number, "net", TEAL, right);
    let inner = out.frame(rect, &title, look).rect;
    let (x, top) = (i32::from(inner.x), i32::from(inner.y));
    let chart_width = if with_panel {
        width - NET_PANEL - 2
    } else {
        width
    };
    if with_panel {
        let rows = height.min(NET_PANEL_ROWS);
        let panel = Rect::new(
            (x + width - NET_PANEL) as u16,
            top as u16,
            NET_PANEL as u16,
            rows as u16,
        );
        draw_net_panel(out.buf, panel, state, sample, look);
    }
    if height < 2 || chart_width < 2 {
        return;
    }
    dotted_line(out.buf, x, top, chart_width);
    let rising = height / 2 + 1;
    let inbound: Vec<f64> = state
        .net_history
        .iter()
        .map(|point| point.inbound)
        .collect();
    let outbound: Vec<f64> = state
        .net_history
        .iter()
        .map(|point| point.outbound)
        .collect();
    let chart = |y: i32, rows: i32| Rect::new(x as u16, y as u16, chart_width as u16, rows as u16);
    let ceiling = |values: &[f64]| nice_ceiling(peak(values.iter().copied()));
    draw_area(
        out.buf,
        chart(top, rising),
        &inbound,
        ceiling(&inbound),
        BLUE,
        Shade::Rising,
    );
    let hanging = chart(top + rising, height - rising);
    draw_area(
        out.buf,
        hanging,
        &outbound,
        ceiling(&outbound),
        PURPLE,
        Shade::Hanging,
    );
    let points = state.net_history.len();
    let Some((pointer_x, _)) = out.hover.pointer_in(chart(top, height)) else {
        return;
    };
    if points == 0 {
        return;
    }
    let across =
        f64::from(pointer_x - x) * (points as f64 - 1.0) / f64::from((chart_width - 1).max(1));
    let index = (js_round(across) as usize).min(points - 1);
    let point = state.net_history[index];
    out.hover.show(Tip {
        title: point_label(state, sample, points)(index),
        lines: vec![
            TipLine {
                label: "download".into(),
                value: rate(point.inbound),
                color: Some(BLUE),
            },
            TipLine {
                label: "upload".into(),
                value: rate(point.outbound),
                color: Some(PURPLE),
            },
        ],
    });
}

fn draw_waiting(out: &mut Surface, rect: Rect, number: u32, name: &str, accent: u32, look: &Inks) {
    let title = accent_title(number, name, accent, Vec::new());
    let inner = out.frame(rect, &title, look).rect;
    text(
        out.buf,
        i32::from(inner.x),
        i32::from(inner.y),
        WAITING,
        &look.faint,
        Some(inner),
    );
}

fn accent_of(id: &str) -> Option<u32> {
    Some(match id {
        "cpu" => GREEN,
        "gpu" => PURPLE,
        "mem" => BLUE,
        "disks" => AMBER,
        "proc" => PINK,
        "net" => TEAL,
        _ => return None,
    })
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
        let fixed = |min_rows, min_columns, rows, weight| BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Fixed(rows),
            max_rows: None,
            weight: Some(weight),
        };
        let grow = |min_rows, min_columns, max_rows| BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Grow,
            max_rows,
            weight: None,
        };
        let state = self.state;
        let disks = state
            .system
            .as_ref()
            .map_or(MEM_ROWS, |sample| disks_rows(state, sample));
        let cpu = |min_columns, weight| {
            let rows = cpu_rows(state, columns);
            BoxSize {
                max_rows: Some(rows + CPU_SPARE_ROWS),
                ..fixed(5, min_columns, rows, weight)
            }
        };
        let size = match id {
            "cpu" => cpu(64, 2),
            "gpu" => cpu(34, 1),
            "mem" => grow(6, 26, None),
            "disks" => fixed(5, 24, disks.max(MEM_ROWS), 1),
            "net" => BoxSize {
                min_rows: 6,
                min_columns: 30,
                rows: Rows::Fixed(NET_PANEL_ROWS + 2),
                max_rows: Some(NET_MAX_ROWS),
                weight: None,
            },
            "proc" => grow(5, 34, None),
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
            if let Some(accent) = accent_of(id) {
                draw_waiting(out, rect, number, id, accent, look);
            }
            return;
        };
        match id {
            "cpu" => draw_cpu(out, rect, number, state, sample, look),
            "gpu" => draw_gpu(out, rect, number, state, sample, look),
            "mem" => draw_memory(out, rect, number, state, sample, look),
            "disks" => draw_disks(out, rect, number, state, sample, look),
            "net" => draw_network(out, rect, number, state, sample, look),
            _ => {}
        }
    }

    fn accent(&self, id: &str) -> Option<u32> {
        accent_of(id)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::percent_cell;
    use crate::state::{GpuLoad, State, fixture_state};
    use crate::ui::text::width_of;
    use crate::view::testing::{App, followed_by};

    fn system_state() -> State {
        let mut state = fixture_state();
        state.tab = 1;
        state
    }

    fn system_tab(columns: u16, rows: u16) -> App {
        App::open(system_state(), columns, rows)
    }

    fn line_with<'a>(screen: &'a str, needle: &str) -> &'a str {
        screen
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no line with {needle:?} in\n{screen}"))
    }

    fn gpu(name: &str, load: f64) -> GpuLoad {
        GpuLoad {
            name: name.to_string(),
            load,
        }
    }

    fn with_gpus(gpus: Vec<GpuLoad>) -> State {
        let mut state = system_state();
        state.system.as_mut().expect("a sample").gpus = gpus;
        state
    }

    #[test]
    fn each_named_gpu_gets_its_own_meter_in_place_of_usage() {
        let gpus = vec![gpu("Radeon Graphics", 0.0), gpu("RTX 5060 Ti", 21.0)];
        let screen = App::open(with_gpus(gpus), 120, 40).text();
        let radeon = line_with(&screen, "Radeon Graphics");
        assert!(radeon.contains("■") && radeon.contains(" 0%"), "{radeon}");
        let rtx = line_with(&screen, "RTX 5060 Ti");
        assert!(rtx.contains(" 21%"), "{rtx}");
        let row = |name: &str| screen.lines().position(|line| line.contains(name));
        assert_eq!(row("RTX 5060 Ti"), row("Radeon Graphics").map(|at| at + 1));
        assert!(!screen.contains(" usage "), "{screen}");
        assert!(system_tab(120, 40).text().contains(" usage "));
    }

    #[test]
    fn a_long_gpu_name_is_cut_short_of_its_meter() {
        let long = "Radeon Pro W7900 Dual Slot Workstation Edition";
        let screen = App::open(with_gpus(vec![gpu(long, 50.0)]), 120, 40).text();
        let row = line_with(&screen, "Radeon Pro");
        assert!(
            !row.contains(long) && row.contains("■") && row.contains(" 50%"),
            "{row}"
        );
    }

    #[test]
    fn names_the_machine_and_other_programs_give_draw_without_control_characters() {
        let mut state = system_state();
        state.owner.override_name = Some("ann\u{202e}".to_string());
        let sample = state.system.as_mut().expect("a sample");
        sample.cpu_name = Some("chip\u{202e}".to_string());
        sample.volumes[0].mount = "/Volumes/usb\u{2066}".to_string();
        let proc = &mut state.processes[0];
        proc.name = "evil\u{202e}".to_string();
        proc.command = "evil \u{2067}--flag".to_string();
        proc.user = "root\u{200f}".to_string();
        state.system.as_mut().expect("a sample").gpus = vec![gpu("gpu\u{202e}", 3.0)];
        for tab in ["o", "s"] {
            let mut app = App::open(state.clone(), 200, 50);
            app.press(tab);
            let screen = app.text();
            let named = screen.contains("chip") && screen.contains("evil");
            assert!(tab == "o" || named, "{screen}");
            assert!(
                !screen.contains(['\u{202e}', '\u{2066}', '\u{2067}', '\u{200f}']),
                "{screen:?}"
            );
        }
    }

    #[test]
    fn readings_the_mac_lacks_are_left_out() {
        let mut state = system_state();
        let sample = state.system.as_mut().expect("a sample");
        sample.fans.clear();
        sample.load = None;
        sample.cpu_name = None;
        sample.gpu_mhz = None;
        sample.gpu_watts = None;
        sample.disk_read = None;
        let screen = App::open(state, 120, 40).text();
        assert!(screen.contains("┤10 cores · 23%├"), "{screen}");
        for gone in ["fans", "load 2", "GHz", "8.1 W", "r 12M", "temp", "ssd"] {
            assert!(!screen.contains(gone), "{gone:?} in\n{screen}");
        }
    }

    #[test]
    fn mem_and_disks_share_one_wall() {
        let screen = system_tab(120, 40).text();
        let top = line_with(&screen, "³mem");
        assert!(top.contains("├─┬─┤⁴disks├"), "{top}");
        let lines: Vec<&str> = screen.lines().collect();
        let row = lines
            .iter()
            .position(|line| line.contains("³mem"))
            .expect("mem");
        let wall = top.chars().position(|ch| ch == '┬').expect("a tee");
        let bottom = lines[row + 1..]
            .iter()
            .find(|line| line.chars().nth(wall) != Some('│'))
            .expect("the bottom border");
        assert_eq!(bottom.chars().nth(wall), Some('┴'), "{screen}");
    }

    fn without_proc(columns: u16, rows: u16) -> Vec<String> {
        let mut state = system_state();
        state
            .config
            .hidden
            .get_mut(crate::tabs::TabId::System)
            .push("proc".to_string());
        App::open(state, columns, rows).screen()
    }

    /// The rows from the top border of the box titled `title` to its bottom border.
    fn box_height(lines: &[String], title: &str) -> usize {
        let top = lines
            .iter()
            .position(|line| line.contains(title))
            .unwrap_or_else(|| panic!("no {title}"));
        let corner = lines[top]
            .chars()
            .position(|ch| ch == '╭')
            .expect("a corner");
        let bottom = (top + 1..lines.len())
            .find(|&row| matches!(lines[row].chars().nth(corner), Some('╰' | '╭')))
            .expect("a bottom border");
        bottom - top + 1
    }

    #[test]
    fn cpu_and_gpu_take_some_of_the_rows_a_tall_screen_has_to_spare() {
        let short = box_height(&without_proc(154, 45), "¹cpu");
        let tall = box_height(&without_proc(154, 80), "¹cpu");
        assert!(tall > short, "{short} rows, then {tall}");
        assert!(tall <= short + 6, "{short} rows, then {tall}");
    }

    #[test]
    fn memory_grows_with_net_instead_of_leaving_it_the_rows() {
        let lines = without_proc(154, 80);
        let (mem, net) = (box_height(&lines, "³mem"), box_height(&lines, "⁶net"));
        assert!(
            mem >= net,
            "mem {mem} rows, net {net}\n{}",
            lines.join("\n")
        );
    }

    #[test]
    fn a_tall_disks_box_gives_each_volume_a_taller_io_chart_and_its_rate() {
        let lines = without_proc(154, 80);
        let screen = lines.join("\n");
        assert!(
            followed_by(&screen, "io", "9.0M/s") || screen.contains("9.0M/s"),
            "{screen}"
        );
        assert!(screen.contains("6.0M/s"), "{screen}");
        let disks = lines
            .iter()
            .position(|line| line.contains("⁴disks"))
            .expect("disks");
        let column = lines[disks]
            .chars()
            .position(|ch| ch == '┬')
            .expect("the shared wall")
            + 2;
        let io_rows = lines[disks..]
            .iter()
            .take_while(|line| !line.contains('╰'))
            .filter(|line| {
                line.chars()
                    .skip(column)
                    .take(30)
                    .any(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch))
            })
            .count();
        assert!(io_rows >= 4, "{io_rows} rows of io\n{screen}");
    }

    #[test]
    fn a_narrow_net_box_carries_its_rates_in_the_title() {
        let screen = system_tab(80, 24).text();
        assert!(screen.contains("┤↓ 1.2M/s  ↑ 80K/s├"), "{screen}");
        assert!(!system_tab(120, 40).text().contains("┤↓ 1.2M/s"));
    }

    #[test]
    fn proc_runs_down_beside_mem_disks_and_net() {
        let lines = system_tab(120, 40).screen();
        let mem = lines
            .iter()
            .position(|line| line.contains("³mem"))
            .expect("mem");
        let net = lines
            .iter()
            .position(|line| line.contains("⁶net"))
            .expect("net");
        assert!(lines[mem].contains("⁵proc"), "{}", lines[mem]);
        assert!(
            net > mem && lines[net].trim_end().ends_with('│'),
            "{}",
            lines[net]
        );
    }

    #[test]
    fn hovering_the_cpu_chart_shows_the_samples_time_and_value() {
        let mut app = system_tab(120, 40);
        let (x, y) = app.find("¹cpu").expect("¹cpu");
        app.hover(x + 20, y + 3);
        let screen = app.text();
        assert!(followed_by(&screen, "● CPU", ""), "{screen}");
        let after = &screen[screen.find("● CPU").expect("● CPU") + "● CPU".len()..];
        let value = after.trim_start();
        let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
        assert!(
            !digits.is_empty() && value[digits.len()..].starts_with('%'),
            "{screen}"
        );
    }

    #[test]
    fn hovering_the_net_chart_shows_both_directions() {
        let mut app = system_tab(120, 40);
        let (x, y) = app.find("⁶net").expect("⁶net");
        app.hover(x + 10, y + 3);
        let screen = app.text();
        assert!(
            screen.contains("● download") && screen.contains("● upload"),
            "{screen}"
        );
    }

    #[test]
    fn meters_token_rows_and_processes_show_no_hover_tip() {
        let mut app = system_tab(80, 24);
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
    fn a_long_volume_name_is_cut_with_an_ellipsis() {
        let mut state = system_state();
        let sample = state.system.as_mut().expect("system");
        sample.volumes[0].mount = "/Volumes/a-very-long-volume-name-for-this".to_string();
        let screen = App::open(state, 120, 40).text();
        assert!(screen.contains("a-very-long-vol…"), "{screen}");
    }

    #[test]
    fn spare_memory_rows_go_to_the_charts_used_and_cached_first() {
        assert_eq!(super::mem_chart_rows(0), [0, 0, 0]);
        assert_eq!(super::mem_chart_rows(5), [2, 2, 1]);
        assert_eq!(super::mem_chart_rows(7), [3, 3, 1]);
    }

    #[test]
    fn a_swing_starts_just_under_the_lowest_value() {
        let (lifted, ceiling) = super::swing(&[50.0, 54.0]);
        assert_eq!(lifted, [2.0, 6.0]);
        assert!(ceiling > 6.0);
    }

    #[test]
    fn a_hanging_area_turns_each_cell_upside_down() {
        assert_eq!(super::flipped(0x40 | 0x80), 0x01 | 0x08);
        assert_eq!(super::flipped(0x01 | 0x02 | 0x04 | 0x40), 0x47);
    }

    #[test]
    fn without_a_sample_the_boxes_wait_but_the_process_list_draws() {
        let mut state = system_state();
        state.system = None;
        let screen = App::open(state, 154, 59).text();
        assert_eq!(
            screen.matches("collecting system stats…").count(),
            5,
            "{screen}"
        );
        assert!(screen.contains("WindowServer"));
    }

    #[test]
    fn every_whole_percent_up_to_999_fills_four_columns_in_reading_order() {
        let cells: Vec<String> = (0..=999)
            .map(|whole| percent_cell(f64::from(whole)))
            .collect();
        for (whole, cell) in cells.iter().enumerate() {
            assert_eq!(width_of(cell), 4, "{cell:?}");
            assert_eq!(cell.trim_start(), format!("{whole}%"));
        }
        assert!(cells.windows(2).all(|pair| pair[0] < pair[1]));
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(4096))]

        #[test]
        fn a_percent_cell_shows_the_nearest_whole_and_keeps_order(
            low in -0.5..999.49_f64,
            high in -0.5..999.49_f64,
        ) {
            let (low, high) = (low.min(high), low.max(high));
            let shown = |value: f64| -> f64 {
                percent_cell(value).trim().trim_end_matches('%').parse().expect("a number")
            };
            prop_assert!((shown(low) - low).abs() <= 0.5);
            prop_assert!(shown(low) >= 0.0);
            prop_assert!(percent_cell(low) <= percent_cell(high));
        }
    }
}
